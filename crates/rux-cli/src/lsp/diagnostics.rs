//! Live diagnostics: what `rux check` would say, about the buffers as typed.
//!
//! The rule `check.rs` set holds here too: a checker that disagrees with the
//! runtime is worse than none. So this does not check anything itself. It runs
//! [`crate::checker::findings`], the whole of `rux check` short of the printing,
//! with the runtime's [`Source`] swapped for one that answers from the editor's
//! open buffers and falls through to the disk for everything else. A page is
//! then checked through its app, a component with its callers in view, and an
//! unsaved edit to any open file is seen by every other one, exactly as it will
//! be once saved.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use lsp_types::{
    Diagnostic, DiagnosticRelatedInformation, DiagnosticSeverity, Location, Position, Range, Url,
};
use rux_runtime::{FsSource, Source};

use super::context;
use super::text::LineIndex;
use crate::check as checker;

/// The open buffers, in front of the filesystem.
pub struct Overlay {
    open: HashMap<PathBuf, String>,
}

impl Overlay {
    /// `docs` is every open document: its path and its current text.
    pub fn new<'a>(docs: impl IntoIterator<Item = (PathBuf, &'a str)>) -> Self {
        Self { open: docs.into_iter().map(|(p, t)| (key(&p), t.to_string())).collect() }
    }

    fn get(&self, path: &Path) -> Option<&String> {
        self.open.get(&key(path))
    }
}

/// One name for a path, whatever it is spelled like. A buffer for a file that
/// has never been saved has nothing to canonicalise, and keeps its own name.
fn key(path: &Path) -> PathBuf {
    FsSource.canonical(path)
}

impl Source for Overlay {
    fn read_text(&self, path: &Path) -> io::Result<String> {
        match self.get(path) {
            Some(text) => Ok(text.clone()),
            None => FsSource.read_text(path),
        }
    }

    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        match self.get(path) {
            Some(text) => Ok(text.clone().into_bytes()),
            None => FsSource.read_bytes(path),
        }
    }

    fn exists(&self, path: &Path) -> bool {
        self.get(path).is_some() || FsSource.exists(path)
    }

    fn canonical(&self, path: &Path) -> PathBuf {
        key(path)
    }
}

/// Run `f` with `overlay` as the runtime's source, and put the old one back
/// whatever happens inside.
pub fn with_overlay<R>(overlay: Overlay, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Rc<dyn Source>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some(previous) = self.0.take() {
                rux_runtime::set_source(previous);
            }
        }
    }
    let _restore = Restore(Some(rux_runtime::set_source(Rc::new(overlay))));
    f()
}

/// Everything wrong with `text`, the buffer of the file at `path`, with
/// `overlay` serving every open buffer.
pub fn check(text: &str, path: &Path, overlay: Overlay) -> Vec<Diagnostic> {
    let options = checker::Options {
        paths: vec![path.to_path_buf()],
        json: false,
        types: false,
        deny_warnings: false,
        // `cargo check` on native/ takes minutes, which is a command's job and
        // not a keystroke's.
        native: false,
    };
    // The checker is the runtime's, and an editor sends it half-typed text it
    // was never written against. A panic there must cost one round of
    // diagnostics, not the editor's whole language server.
    let outcome = with_overlay(overlay, || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| checker::findings(&options)))
    });
    // The sinks are per thread, and a run that failed partway leaves them full.
    let _ = rux_runtime::take_warnings();
    let _ = rux_runtime::take_prints();

    let found = match outcome {
        Ok(Ok(findings)) => findings.found,
        // A request `rux check` could not carry out, such as a path that is not
        // there yet. Its reason went to stderr, which the editor logs.
        Ok(Err(_)) => Vec::new(),
        Err(_) => vec![checker::Diagnostic {
            file: path.to_path_buf(),
            line: None,
            column: None,
            severity: checker::Severity::Error,
            message: "the Rux checker crashed on this file; `rux check` on the saved file may say more"
                .to_string(),
        }],
    };

    let index = LineIndex::new(text);
    let imports = context::imports(text);
    let here = key(path);
    found
        .into_iter()
        .filter_map(|d| place(d, text, &index, &here, &imports))
        .collect()
}

/// Where to draw one finding in this file, or nowhere.
///
/// Its own findings go where they say. One in another file is drawn here only
/// when it is an error, since an error there can stop this file loading at all:
/// on the `use` line that brings the file in if this file imports it, otherwise
/// at the top. Another file's warnings are that file's business, and show when
/// it is open.
fn place(
    d: checker::Diagnostic,
    text: &str,
    index: &LineIndex,
    here: &Path,
    imports: &[(String, String, (usize, usize))],
) -> Option<Diagnostic> {
    let severity = match d.severity {
        checker::Severity::Error => DiagnosticSeverity::ERROR,
        checker::Severity::Warning => DiagnosticSeverity::WARNING,
    };
    if key(&d.file) == here {
        return Some(Diagnostic {
            range: locate(text, index, d.line, d.column),
            severity: Some(severity),
            source: Some("rux".into()),
            message: d.message,
            ..Diagnostic::default()
        });
    }
    if d.severity != checker::Severity::Error {
        return None;
    }
    let stem = d.file.file_stem().and_then(|s| s.to_str()).unwrap_or("").replace('_', "-");
    let range = imports
        .iter()
        .find(|(tag, _, _)| *tag == stem)
        .map(|(_, _, (s, e))| index.range(text, *s, *e))
        .unwrap_or_else(|| locate(text, index, None, None));
    let shown = match d.line {
        Some(l) => format!("{}:{l}", d.file.display()),
        None => d.file.display().to_string(),
    };
    let related = Url::from_file_path(key(&d.file)).ok().map(|uri| {
        let line = d.line.unwrap_or(1).saturating_sub(1) as u32;
        vec![DiagnosticRelatedInformation {
            location: Location::new(uri, Range::new(Position::new(line, 0), Position::new(line, 0))),
            message: "here".into(),
        }]
    });
    Some(Diagnostic {
        range,
        severity: Some(severity),
        source: Some("rux".into()),
        message: format!("in {shown}: {}", d.message),
        related_information: related,
        ..Diagnostic::default()
    })
}

/// The range to draw for a 1-based `line` and `column`.
///
/// With a column, the word starting there (or one character, at a gap). With
/// only a line, the line's text without its indentation, since the CSS parser
/// locates a rule and the script a statement, not a token. With neither, the
/// first line, which is where `rux check`'s unplaced findings have always gone.
fn locate(text: &str, index: &LineIndex, line: Option<usize>, column: Option<usize>) -> Range {
    let line0 = line.unwrap_or(1).saturating_sub(1).min(index.line_count().saturating_sub(1));
    let start = index.line_start(line0).unwrap_or(0);
    let content = index.line(text, line0);
    match column {
        Some(col) => {
            // The parser counts characters, from 1.
            let skip: usize = content.chars().take(col.saturating_sub(1)).map(char::len_utf8).sum();
            let from = start + skip;
            let rest = &content[skip..];
            let len = rest
                .char_indices()
                .find(|(_, c)| c.is_whitespace() || matches!(c, '>' | '<' | '"' | '=' | ';'))
                .map_or(rest.len(), |(i, _)| i);
            let len = if len == 0 { rest.chars().next().map_or(0, char::len_utf8) } else { len };
            index.range(text, from, from + len)
        }
        None => {
            let lead = content.len() - content.trim_start().len();
            index.range(text, start + lead, start + content.len())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn examples() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
    }

    /// Check `path` with `text` as its buffer and nothing else open.
    fn check_buffer(text: &str, path: &Path) -> Vec<Diagnostic> {
        check(text, path, Overlay::new([(path.to_path_buf(), text)]))
    }

    /// The same answer `rux check` gives for the saved file, when nothing is
    /// edited: the server adds and drops nothing of the file's own.
    #[test]
    fn an_unedited_file_says_what_rux_check_says() {
        for rel in EXAMPLES {
            let path = examples().join(rel);
            let text = std::fs::read_to_string(&path).unwrap();
            let ours = check_buffer(&text, &path);
            let theirs = checker::findings(&checker::Options {
                paths: vec![path.clone()],
                json: false,
                types: false,
                deny_warnings: false,
                native: false,
            })
            .unwrap()
            .found;
            let theirs_here = theirs.iter().filter(|d| key(&d.file) == key(&path)).count();
            let ours_here = ours.iter().filter(|d| !d.message.starts_with("in ")).count();
            assert_eq!(ours_here, theirs_here, "{rel}: {ours:#?} vs {theirs:#?}");
        }
    }

    /// Examples used across these tests, each of which `rux check` passes.
    const EXAMPLES: &[&str] = &["counter.rux", "slots.rux", "router.rux"];

    /// The point of the language server: an unsaved edit is checked, and
    /// imports still resolve against the file's real directory.
    #[test]
    fn the_buffer_is_checked_not_the_disk() {
        // `slots.rux` imports components, so this also proves `use` resolved
        // against the file's directory rather than the server's.
        let path = examples().join("slots.rux");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(check_buffer(&saved, &path).is_empty(), "{:#?}", check_buffer(&saved, &path));
        let edited = saved.replacen("</template>", "<view>\n</template>", 1);
        let found = check_buffer(&edited, &path);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].severity, Some(DiagnosticSeverity::ERROR));
        // And the disk was not touched.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
    }

    /// A component's unsaved edit is seen by the file that uses it.
    #[test]
    fn an_open_component_is_read_from_its_buffer() {
        let page = examples().join("slots.rux");
        let page_text = std::fs::read_to_string(&page).unwrap();
        let (_, use_path, _) = context::imports(&page_text).into_iter().next().unwrap();
        let rel = format!("{}.rux", use_path.replace("::", "/"));
        let component = examples().join(&rel);
        let broken = std::fs::read_to_string(&component)
            .unwrap()
            .replacen("</template>", "<view>\n</template>", 1);
        let overlay = Overlay::new([(page.clone(), page_text.as_str()), (component, broken.as_str())]);
        let found = check(&page_text, &page, overlay);
        assert!(
            found.iter().any(|d| d.message.starts_with("in ") && d.severity == Some(DiagnosticSeverity::ERROR)),
            "the component's unsaved error should reach its user: {found:#?}"
        );
    }

    #[test]
    fn a_missing_component_is_reported_on_its_use_line() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/lsp-fixtures/missing");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.rux");
        let saved = "<template>\n  <view></view>\n</template>\n";
        std::fs::write(&path, saved).unwrap();
        let text = "<template>\n  <view></view>\n</template>\n<script>\n  use components::nope;\n</script>\n";
        let found = check_buffer(text, &path);
        assert!(found.iter().any(|d| d.range.start.line == 4 && d.message.contains("nope")), "{found:#?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved, "the buffer is never written to disk");
    }

    #[test]
    fn the_previous_source_comes_back() {
        let path = examples().join("counter.rux");
        let fake = "not what is on disk";
        with_overlay(Overlay::new([(path.clone(), fake)]), || {
            assert_eq!(rux_runtime::read_source(&path).unwrap(), fake);
        });
        assert_ne!(rux_runtime::read_source(&path).unwrap(), fake);
    }

    #[test]
    fn locate_draws_the_word_at_a_column() {
        let text = "ab\n  hello world\n";
        let index = LineIndex::new(text);
        let r = locate(text, &index, Some(2), Some(3));
        assert_eq!((r.start.character, r.end.character), (2, 7));
        let r = locate(text, &index, Some(2), None);
        assert_eq!((r.start.character, r.end.character), (2, 13));
        let r = locate(text, &index, None, None);
        assert_eq!(r.start.line, 0);
    }
}
