//! Fetched documents kept on disk, so one shown again is not fetched again
//! when the server says it need not be, and one whose server is out of reach
//! can still be shown for a while.
//!
//! **What is kept:** every file of a bundle, by its address, with the
//! validators the server sent (`ETag`, `Last-Modified`). An answer marked
//! `no-store` is not kept.
//!
//! **Freshness.** Documents are code, so an answer that says nothing about
//! keeping it is asked about again each time it is shown, with its validators:
//! a 304 reuses the copy. `max-age=N` is believed for N seconds, and nothing
//! is asked meanwhile. A document is re-fetched only when its view is shown,
//! never while it is, since its state would be lost.
//!
//! **Offline.** When the server cannot be reached, a copy up to [`STALE_LIFE`]
//! old is shown, with a warning that says how old.
//!
//! **Integrity.** https carries the document; each kept file also carries a
//! checksum, so a file that was damaged on disk is a miss, not a document.
//! **How much:** [`CAP`] in all; the entries touched longest ago go first.
//!
//! The web keeps nothing of its own: the browser's `fetch` has a cache.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::bundle::{Answer, Bundle, Gatherer};
use crate::fetch::Got;

/// The most kept on disk.
pub const CAP: u64 = 50 * 1024 * 1024;

/// How old a copy may be and still be shown when the server cannot be reached.
pub const STALE_LIFE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

const MAGIC: &str = "rux-doc 1";

/// What the server said about one answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub cache_control: Option<String>,
}

/// One kept file.
#[derive(Clone, Debug)]
struct Kept {
    text: String,
    meta: Meta,
}

/// Everything kept for one document's address.
#[derive(Clone, Debug, Default)]
struct Entry {
    stored: u64,
    /// Until when nothing need be asked; 0 asks each time.
    fresh_until: u64,
    /// By the address of each file.
    files: BTreeMap<String, Kept>,
}

static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Keep fetched documents in `dir`.
pub fn set_dir(dir: PathBuf) {
    *DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir);
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A folder documents are kept in.
pub struct DocCache {
    dir: PathBuf,
    cap: u64,
}

impl DocCache {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, cap: CAP }
    }

    /// The folder [`set_dir`] named, if it did.
    pub fn global() -> Option<Self> {
        DIR.lock().unwrap_or_else(|e| e.into_inner()).clone().map(Self::new)
    }

    fn file_for(&self, url: &str) -> PathBuf {
        use std::hash::{Hash, Hasher};
        let mut a = std::collections::hash_map::DefaultHasher::new();
        url.hash(&mut a);
        let mut b = std::collections::hash_map::DefaultHasher::new();
        (url, 0x0d0c_u32).hash(&mut b);
        self.dir.join(format!("{:016x}{:016x}.doc", a.finish(), b.finish()))
    }

    fn read(&self, url: &str) -> Option<Entry> {
        let path = self.file_for(url);
        let data = std::fs::read(&path).ok()?;
        let entry = parse(&data, url);
        match entry {
            Some(entry) => {
                // Touched, so it is the last to go.
                if let Ok(file) = std::fs::File::options().write(true).open(&path) {
                    let _ = file.set_modified(SystemTime::now());
                }
                Some(entry)
            }
            None => {
                let _ = std::fs::remove_file(&path);
                None
            }
        }
    }

    fn write(&self, url: &str, entry: &Entry) {
        if url.contains('\n') || std::fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let data = render(url, entry);
        if data.len() as u64 > self.cap / 4 {
            return;
        }
        let path = self.file_for(url);
        let part = path.with_extension("part");
        if std::fs::write(&part, &data).is_err() || std::fs::rename(&part, &path).is_err() {
            let _ = std::fs::remove_file(&part);
            return;
        }
        self.trim();
    }

    fn forget(&self, url: &str) {
        let _ = std::fs::remove_file(self.file_for(url));
    }

    /// Remove the entries touched longest ago until nine tenths of the cap is left.
    fn trim(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return };
        let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "doc"))
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((m.modified().ok()?, m.len(), e.path()))
            })
            .collect();
        let mut held: u64 = files.iter().map(|f| f.1).sum();
        if held <= self.cap {
            return;
        }
        files.sort();
        for (_, len, path) in files {
            if held <= self.cap / 10 * 9 {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                held = held.saturating_sub(len);
            }
        }
    }
}

/// FNV-1a over the bytes: not a defence against anyone, a way to find a file
/// that was cut short or damaged on disk.
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn dash(v: &Option<String>) -> String {
    v.clone().filter(|s| !s.contains('\n') && !s.is_empty()).unwrap_or_else(|| "-".into())
}

fn undash(v: &str) -> Option<String> {
    (v != "-").then(|| v.to_string())
}

fn render(url: &str, entry: &Entry) -> Vec<u8> {
    let mut out = format!("{MAGIC}\n{url}\n{}\n{}\n{}\n", entry.stored, entry.fresh_until, entry.files.len()).into_bytes();
    for (at, kept) in &entry.files {
        let head = format!(
            "{at}\n{}\n{}\n{}\n{:016x}\n{}\n",
            dash(&kept.meta.etag),
            dash(&kept.meta.last_modified),
            dash(&kept.meta.cache_control),
            checksum(kept.text.as_bytes()),
            kept.text.len()
        );
        out.extend_from_slice(head.as_bytes());
        out.extend_from_slice(kept.text.as_bytes());
        out.push(b'\n');
    }
    out
}

fn parse(data: &[u8], url: &str) -> Option<Entry> {
    let mut rest = data;
    fn line<'a>(rest: &mut &'a [u8]) -> Option<&'a str> {
        let end = rest.iter().position(|&b| b == b'\n')?;
        let (head, tail) = rest.split_at(end);
        *rest = &tail[1..];
        std::str::from_utf8(head).ok()
    }
    if line(&mut rest)? != MAGIC || line(&mut rest)? != url {
        return None;
    }
    let stored = line(&mut rest)?.parse().ok()?;
    let fresh_until = line(&mut rest)?.parse().ok()?;
    let count: usize = line(&mut rest)?.parse().ok()?;
    if count > crate::bundle::MAX_FILES * 4 {
        return None;
    }
    let mut files = BTreeMap::new();
    for _ in 0..count {
        let at = line(&mut rest)?.to_string();
        let etag = undash(line(&mut rest)?);
        let last_modified = undash(line(&mut rest)?);
        let cache_control = undash(line(&mut rest)?);
        let sum = u64::from_str_radix(line(&mut rest)?, 16).ok()?;
        let len: usize = line(&mut rest)?.parse().ok()?;
        if rest.len() <= len || rest[len] != b'\n' {
            return None;
        }
        let body = &rest[..len];
        if checksum(body) != sum {
            return None;
        }
        let text = String::from_utf8(body.to_vec()).ok()?;
        rest = &rest[len + 1..];
        files.insert(at, Kept { text, meta: Meta { etag, last_modified, cache_control } });
    }
    Some(Entry { stored, fresh_until, files })
}

/// Until when an answer with this `Cache-Control` need not be asked about:
/// `Some(0)` asks each time, `None` is not kept at all.
fn fresh_for(cache_control: Option<&str>) -> Option<u64> {
    let mut secs = 0;
    for part in cache_control.unwrap_or("").split(',').map(|p| p.trim().to_ascii_lowercase()) {
        if part == "no-store" {
            return None;
        }
        if part == "no-cache" {
            return Some(0);
        }
        if let Some(n) = part.strip_prefix("max-age=") {
            secs = n.trim_matches('"').parse().unwrap_or(0);
        }
    }
    Some(secs)
}

/// What is kept for the files of a bundle, answered as a server would, so the
/// same gathering reads it.
fn from_kept(entry: &Entry) -> impl FnMut(&str) -> Result<Answer, String> + '_ {
    |at| Ok(entry.files.get(at).map_or(Answer::Missing, |k| Answer::Text(k.text.clone())))
}

/// Gather `url`'s bundle through `cache` and `get`, at time `now`.
///
/// `get(address, held)` asks the network, with the validators of the copy
/// held for that address.
pub fn fetch_cached(
    url: &str,
    max_bytes: usize,
    cache: Option<&DocCache>,
    now: u64,
    mut get: impl FnMut(&str, Option<&Meta>) -> Result<Got, String>,
) -> Result<Bundle, String> {
    let held = cache.and_then(|c| c.read(url));
    // Believed still: nothing is asked.
    if let Some(entry) = held.as_ref().filter(|e| e.fresh_until > now) {
        if let Ok(bundle) = gather(url, max_bytes, from_kept(entry)) {
            return Ok(bundle);
        }
    }
    let mut seen: BTreeMap<String, Kept> = BTreeMap::new();
    let fetched = gather(url, max_bytes, |at| {
        let have = held.as_ref().and_then(|e| e.files.get(at));
        match get(at, have.map(|k| &k.meta)) {
            Ok(Got::Text(text, meta)) => {
                seen.insert(at.to_string(), Kept { text: text.clone(), meta });
                Ok(Answer::Text(text))
            }
            Ok(Got::NotModified) => match have {
                Some(kept) => {
                    seen.insert(at.to_string(), kept.clone());
                    Ok(Answer::Text(kept.text.clone()))
                }
                None => Err(format!("{at} answered 304 for a copy that is not held")),
            },
            Err(why) if why.ends_with(" answered 404") => Ok(Answer::Missing),
            Err(why) => Err(why),
        }
    });
    match fetched {
        Ok(bundle) => {
            if let Some(cache) = cache {
                let life = seen.get(url).and_then(|k| fresh_for(k.meta.cache_control.as_deref()));
                match life {
                    Some(secs) => cache.write(
                        url,
                        &Entry { stored: now, fresh_until: if secs == 0 { 0 } else { now + secs }, files: seen },
                    ),
                    None => cache.forget(url),
                }
            }
            Ok(bundle)
        }
        Err(why) => {
            // The server cannot be reached: a copy that is not too old stands in.
            let Some(entry) = held.as_ref().filter(|e| now.saturating_sub(e.stored) <= STALE_LIFE.as_secs()) else {
                return Err(why);
            };
            let Ok(mut bundle) = gather(url, max_bytes, from_kept(entry)) else { return Err(why) };
            let age = now.saturating_sub(entry.stored);
            bundle.warning = Some(format!(
                "{url} could not be fetched ({why}); showing the copy kept {}",
                if age >= 3600 { format!("{} hours ago", age / 3600) } else { "a few minutes ago".to_string() }
            ));
            Ok(bundle)
        }
    }
}

/// The bundle at `url`, each address read through `read`.
fn gather(
    url: &str,
    max_bytes: usize,
    mut read: impl FnMut(&str) -> Result<Answer, String>,
) -> Result<Bundle, String> {
    let entry = match read(url)? {
        Answer::Text(text) => text,
        Answer::Missing => return Err(format!("{url} answered 404")),
        Answer::Failed(why) => return Err(why),
    };
    let mut gather = Gatherer::new(url, entry, max_bytes)?;
    while let Some(next) = gather.next_url() {
        gather.answer(read(&next)?)?;
    }
    Ok(gather.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const URL: &str = "https://example.com/app/card.rux";
    const DOC: &str = "<template><view><text>hi</text></view></template>";

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rux_doc_cache_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn served(cc: &'static str) -> impl FnMut(&str, Option<&Meta>) -> Result<Got, String> {
        move |at, held| {
            if at != URL {
                return Err(format!("{at} answered 404"));
            }
            if held.is_some_and(|h| h.etag.as_deref() == Some("\"v1\"")) {
                return Ok(Got::NotModified);
            }
            Ok(Got::Text(
                DOC.to_string(),
                Meta { etag: Some("\"v1\"".into()), last_modified: None, cache_control: (!cc.is_empty()).then(|| cc.to_string()) },
            ))
        }
    }

    #[test]
    fn life_comes_from_max_age_and_no_store_keeps_nothing() {
        assert_eq!(fresh_for(Some("max-age=60")), Some(60));
        assert_eq!(fresh_for(None), Some(0));
        assert_eq!(fresh_for(Some("no-cache")), Some(0));
        assert_eq!(fresh_for(Some("no-store")), None);
        let cache = DocCache::new(dir("nostore"));
        fetch_cached(URL, 1 << 20, Some(&cache), 1000, served("no-store")).unwrap();
        assert!(cache.read(URL).is_none());
    }

    #[test]
    fn a_fresh_copy_is_shown_without_asking_and_a_silent_one_is_asked_about() {
        let cache = DocCache::new(dir("fresh"));
        let asked = Cell::new(0);
        let counting = |cc: &'static str| {
            let mut inner = served(cc);
            let asked = &asked;
            move |at: &str, held: Option<&Meta>| {
                asked.set(asked.get() + 1);
                inner(at, held)
            }
        };
        fetch_cached(URL, 1 << 20, Some(&cache), 1000, counting("max-age=100")).unwrap();
        assert_eq!(asked.get(), 1);
        fetch_cached(URL, 1 << 20, Some(&cache), 1050, counting("max-age=100")).unwrap();
        assert_eq!(asked.get(), 1, "still fresh: nothing asked");
        // Past it, asked, and the 304 reuses the copy.
        let b = fetch_cached(URL, 1 << 20, Some(&cache), 1200, counting("max-age=100")).unwrap();
        assert_eq!(asked.get(), 2);
        assert_eq!(b.entry(), DOC);
        // A silent answer is asked about every time.
        let cache = DocCache::new(dir("silent"));
        asked.set(0);
        fetch_cached(URL, 1 << 20, Some(&cache), 1000, counting("")).unwrap();
        fetch_cached(URL, 1 << 20, Some(&cache), 1001, counting("")).unwrap();
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn offline_a_copy_not_too_old_stands_in_with_a_warning() {
        let cache = DocCache::new(dir("offline"));
        fetch_cached(URL, 1 << 20, Some(&cache), 1000, served("")).unwrap();
        let down = |_: &str, _: Option<&Meta>| -> Result<Got, String> { Err("could not fetch: down".into()) };
        let b = fetch_cached(URL, 1 << 20, Some(&cache), 1000 + 7200, down).unwrap();
        assert_eq!(b.entry(), DOC);
        assert!(b.warning.as_deref().is_some_and(|w| w.contains("2 hours ago")), "{:?}", b.warning);
        let too_old = 1000 + STALE_LIFE.as_secs() + 1;
        assert!(fetch_cached(URL, 1 << 20, Some(&cache), too_old, down).is_err());
    }

    #[test]
    fn a_damaged_entry_is_a_miss() {
        let cache = DocCache::new(dir("damaged"));
        fetch_cached(URL, 1 << 20, Some(&cache), 1000, served("max-age=1000")).unwrap();
        let path = cache.file_for(URL);
        let mut data = std::fs::read(&path).unwrap();
        let at = data.len() - 5;
        data[at] ^= 0x55;
        std::fs::write(&path, data).unwrap();
        assert!(cache.read(URL).is_none());
        assert!(!path.exists(), "and it is removed");
    }

    #[test]
    fn a_document_that_was_never_kept_and_cannot_be_reached_is_an_error() {
        let log = RefCell::new(0);
        let down = |_: &str, _: Option<&Meta>| -> Result<Got, String> {
            *log.borrow_mut() += 1;
            Err("down".into())
        };
        assert!(fetch_cached(URL, 1 << 20, None, 1000, down).is_err());
    }
}
