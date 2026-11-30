//! A fetched document that is more than one file: the files its `use` lines
//! and `<style src>` name, fetched from beside it.
//!
//! What is fetched is decided here and does no I/O, so every shell (a thread
//! on the desktop and Android, the browser's `fetch` on the web) drives the
//! same [`Gatherer`]: it says which address to ask for next, and is told what
//! came. A file is only ever fetched from the address of the entry's own
//! folder, on its own host, so a document reaches nothing it was not served
//! beside.
//!
//! Limits: at most [`MAX_FILES`] files, [`MAX_BYTES`] in all, and each as long
//! as the terms let one file be. A file that is not there is left to the load,
//! which says it at the line that named it.

use std::collections::{BTreeMap, VecDeque};

use crate::fetch::check_url;

/// The name a bundle's entry is filed under: not one that marks a project.
pub const ENTRY: &str = "document.rux";

/// How many files a bundle may hold, the entry included.
pub const MAX_FILES: usize = 32;

/// How much text a bundle may hold in all.
pub const MAX_BYTES: usize = 4 << 20;

/// The files of one fetched document, by the path they are filed under (the
/// entry is [`ENTRY`]), and the address the entry came from.
#[derive(Clone, Debug, Default)]
pub struct Bundle {
    pub url: String,
    pub files: BTreeMap<String, String>,
    /// Something to tell the page: the files are a copy kept earlier because
    /// the server could not be reached.
    pub warning: Option<String>,
}

impl Bundle {
    /// A document that is one file.
    pub fn single(url: &str, text: String) -> Self {
        Self { url: url.to_string(), files: BTreeMap::from([(ENTRY.to_string(), text)]), warning: None }
    }

    /// The text of the entry.
    pub fn entry(&self) -> &str {
        self.files.get(ENTRY).map_or("", String::as_str)
    }
}

/// What came of asking for one address.
pub enum Answer {
    Text(String),
    /// The server said there is nothing there (404).
    Missing,
    Failed(String),
}

/// A file the document names, with the places it may be, in the order a load
/// looks.
struct Need {
    candidates: Vec<String>,
}

/// Which files to fetch next, and what has come.
pub struct Gatherer {
    url: String,
    files: BTreeMap<String, String>,
    todo: VecDeque<Need>,
    current: Option<(Need, usize)>,
    bytes: usize,
    max_file: usize,
}

impl Gatherer {
    /// Start from the entry's text, which was fetched from `url`.
    pub fn new(url: &str, entry: String, max_file: usize) -> Result<Self, String> {
        check_url(url)?;
        let mut me = Self {
            url: url.to_string(),
            files: BTreeMap::new(),
            todo: VecDeque::new(),
            current: None,
            bytes: 0,
            max_file,
        };
        me.add(ENTRY.to_string(), entry)?;
        Ok(me)
    }

    fn add(&mut self, path: String, text: String) -> Result<(), String> {
        if text.len() > self.max_file {
            return Err(format!(
                "{path} is longer than a sandboxed document may be (at most {} bytes)",
                self.max_file
            ));
        }
        if self.files.len() >= MAX_FILES {
            return Err(format!(
                "the document at {} is made of more than {MAX_FILES} files, which is all a fetched document may have",
                self.url
            ));
        }
        self.bytes += text.len();
        if self.bytes > MAX_BYTES {
            return Err(format!(
                "the document at {} is more than {} MiB of text in all, which is all a fetched document may have",
                self.url,
                MAX_BYTES >> 20
            ));
        }
        self.todo.extend(needs_of(&text, &path));
        self.files.insert(path, text);
        Ok(())
    }

    /// The address to ask for next, `None` when everything is here.
    pub fn next_url(&mut self) -> Option<String> {
        loop {
            if self.current.is_none() {
                let need = self.todo.pop_front()?;
                self.current = Some((need, 0));
            }
            let (need, at) = self.current.as_ref()?;
            let Some(candidate) = need.candidates.get(*at) else {
                self.current = None;
                continue;
            };
            // One of its places is already here: that is the file.
            if need.candidates[..=*at].iter().any(|c| self.files.contains_key(c)) {
                self.current = None;
                continue;
            }
            match join_url(&self.url, candidate) {
                Ok(url) => return Some(url),
                // Not an address inside the folder: not looked for.
                Err(_) => {
                    if let Some((_, at)) = self.current.as_mut() {
                        *at += 1;
                    }
                }
            }
        }
    }

    /// What came for the address [`Gatherer::next_url`] last gave. `Err` ends
    /// the fetch and says why.
    pub fn answer(&mut self, answer: Answer) -> Result<(), String> {
        let Some((need, at)) = self.current.take() else { return Ok(()) };
        match answer {
            Answer::Text(text) => {
                let path = need.candidates[at].clone();
                self.add(path, text)
            }
            Answer::Missing => {
                if at + 1 < need.candidates.len() {
                    self.current = Some((need, at + 1));
                }
                Ok(())
            }
            Answer::Failed(why) => Err(why),
        }
    }

    pub fn finish(self) -> Bundle {
        Bundle { url: self.url, files: self.files, warning: None }
    }
}

/// The files `text` (filed under `path`) names: what it imports and the
/// stylesheets it includes.
fn needs_of(text: &str, path: &str) -> Vec<Need> {
    let Ok(sfc) = rux_parser::parse_sfc(text) else { return Vec::new() };
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    let mut out = Vec::new();
    for import in crate::imports_written(&sfc.script) {
        // The order a load looks: the exact spelling beside the file and
        // then from the entry's folder, then the hyphenated one at both.
        let mut spellings = vec![import.clone()];
        let swapped = import.replace('_', "-");
        if swapped != import {
            spellings.push(swapped);
        }
        let mut candidates: Vec<String> = Vec::new();
        for spelling in &spellings {
            for base in [dir, ""] {
                if let Some(p) = join_path(base, spelling) {
                    if !candidates.contains(&p) {
                        candidates.push(p);
                    }
                }
            }
        }
        out.push(Need { candidates });
    }
    for relative in &sfc.style_src {
        if let Some(p) = join_path(dir, relative) {
            out.push(Need { candidates: vec![p] });
        }
    }
    out
}

/// `name` under `dir`, with `.` and `..` settled; `None` when it climbs out of
/// the folder the entry is in.
fn join_path(dir: &str, name: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The address of `relative` (a file path, or a path from the host's root when
/// it begins with `/`), beside the document fetched from `url`. `Err` when it
/// climbs out of the document's folder or is not an address a document may
/// be fetched from.
pub fn join_url(url: &str, relative: &str) -> Result<String, String> {
    let (scheme, rest) = url.split_once("://").ok_or_else(|| format!("`{url}` is not an address"))?;
    let path_at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..path_at];
    let path = rest[path_at..].split(['?', '#']).next().unwrap_or("");
    let folder = path.rsplit_once('/').map_or("", |(d, _)| d);
    let joined = if relative.starts_with('/') {
        join_path("", relative)
    } else {
        join_path(folder, relative)
    };
    let joined = joined.ok_or_else(|| format!("`{relative}` is not inside the folder the document came from"))?;
    let at = format!("{scheme}://{authority}/{joined}");
    check_url(&at)?;
    Ok(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://example.com/apps/shop/app.rux";

    #[test]
    fn a_relative_name_is_beside_the_document_and_never_above_the_host() {
        assert_eq!(join_url(URL, "pages/home.rux").unwrap(), "https://example.com/apps/shop/pages/home.rux");
        assert_eq!(join_url(URL, "../shared/a.css").unwrap(), "https://example.com/apps/shared/a.css");
        assert_eq!(join_url(URL, "/logo.png").unwrap(), "https://example.com/logo.png");
        assert!(join_url(URL, "../../../x").is_err());
        assert!(join_url(URL, "../../../../x").is_err());
    }

    #[test]
    fn imports_and_stylesheets_are_what_a_file_needs() {
        let text = "<template><view/></template>\n<style src=\"look.css\"></style>\n<script>\nuse pages::home;\nuse native::shop;\n</script>";
        let needs = needs_of(text, ENTRY);
        let names: Vec<_> = needs.iter().map(|n| n.candidates.clone()).collect();
        assert!(names.contains(&vec!["pages/home.rux".to_string()]), "{names:?}");
        assert!(names.contains(&vec!["look.css".to_string()]), "{names:?}");
        assert_eq!(names.len(), 2, "a native module is not a file: {names:?}");
    }

    #[test]
    fn a_file_in_a_folder_looks_beside_itself_and_then_at_the_entry() {
        let text = "<template><view/></template>\n<script>\nuse components::card;\n</script>";
        let needs = needs_of(text, "pages/home.rux");
        assert_eq!(needs[0].candidates, vec!["pages/components/card.rux".to_string(), "components/card.rux".to_string()]);
    }

    #[test]
    fn the_gatherer_asks_for_each_file_once_and_stops_at_the_limit() {
        let entry = "<template><view/></template>\n<script>\nuse a::b;\n</script>".to_string();
        let mut g = Gatherer::new(URL, entry, 1 << 20).unwrap();
        assert_eq!(g.next_url().unwrap(), "https://example.com/apps/shop/a/b.rux");
        g.answer(Answer::Text("<template><view/></template>".into())).unwrap();
        assert!(g.next_url().is_none());
        let bundle = g.finish();
        assert_eq!(bundle.files.len(), 2);

        // Past the count, it fails with what to do.
        let mut text = String::from("<template><view/></template>\n<script>\n");
        for i in 0..40 {
            text.push_str(&format!("use f{i}::x;\n"));
        }
        text.push_str("</script>");
        let mut g = Gatherer::new(URL, text, 1 << 20).unwrap();
        let mut failed = None;
        while g.next_url().is_some() {
            if let Err(why) = g.answer(Answer::Text("<template><view/></template>".into())) {
                failed = Some(why);
                break;
            }
        }
        assert!(failed.is_some_and(|w| w.contains("more than 32 files")));
    }

    #[test]
    fn a_missing_file_goes_on_to_the_next_place_and_then_to_the_load() {
        let text = "<template><view/></template>\n<script>\nuse components::card;\n</script>";
        let mut g = Gatherer::new("https://example.com/p/pages/home.rux", String::new(), 1 << 20).unwrap();
        g.files.clear();
        g.add("pages/home.rux".into(), text.into()).unwrap();
        assert_eq!(g.next_url().unwrap(), "https://example.com/p/pages/pages/components/card.rux");
        g.answer(Answer::Missing).unwrap();
        assert_eq!(g.next_url().unwrap(), "https://example.com/p/pages/components/card.rux");
        g.answer(Answer::Missing).unwrap();
        assert!(g.next_url().is_none(), "nothing more to ask; the load says what is missing");
    }
}
