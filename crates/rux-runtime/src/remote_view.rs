//! `<view r-remote>`: a document from an address, shown inside a page.
//!
//! The page's `Document` owns one child `Document` per remote view. The build
//! marks the view's box ([`rux_layout::RemoteMark`]) and records what it asked
//! for ([`rux_style::RemoteSpec`]); [`Document::sync_remotes`] keeps the set of
//! children the same as the set of marked boxes in the tree. Fetching is the
//! shell's: it takes [`Document::take_remote_fetches`], fetches off the UI
//! thread, and hands the text back through [`Document::remote_fetched`].
//!
//! A failure while loading goes where any failure inside a `<boundary>` goes:
//! the boundary shows its `<fallback>`, with an `error` that has a `message`
//! and a `kind`. With no boundary around the view, its `@error` runs and its
//! own children, the loading state, stay.

use std::cell::Cell;
use std::collections::HashSet;

use rux_reactive::Value;

use crate::Document;

/// How many remote views may hold a running document at once, in this
/// process's UI thread. Each is an interpreter with its own budget; one over
/// the limit fails like any other that did not load, with kind `limit`.
pub const MAX_LIVE: usize = 4;

thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
}

/// One of the [`MAX_LIVE`] places, held for as long as a document runs in it.
pub(crate) struct Live;

impl Live {
    fn take() -> Option<Live> {
        LIVE.with(|n| {
            if n.get() >= MAX_LIVE {
                None
            } else {
                n.set(n.get() + 1);
                Some(Live)
            }
        })
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        LIVE.with(|n| n.set(n.get().saturating_sub(1)));
    }
}

/// A document the shell is to fetch for a remote view, and where it goes back.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteFetch {
    /// The view's key, to hand back to [`Document::remote_fetched`].
    pub key: String,
    /// Which asking this is: an answer to an older one is ignored.
    pub generation: u64,
    pub url: String,
    /// The most the document may be, bytes.
    pub max_bytes: usize,
}

pub(crate) enum State {
    /// Asked for, not here yet: the view's own children show.
    Waiting,
    /// Here and running.
    Shown(Box<Document>, Live),
    /// Did not come, and why.
    Failed(String),
}

pub(crate) struct RemoteView {
    pub spec: rux_style::RemoteSpec,
    pub generation: u64,
    pub state: State,
    /// Where the child's root sits in the page's tree, once grafted.
    pub base: Vec<usize>,
    /// The child's tree revision and the page's, as they were when the child
    /// was last grafted: neither moved since means the copy is current.
    pub grafted: Option<(u64, u64)>,
    /// How many of the child's warnings the page's list already holds.
    pub mirrored: usize,
}

/// What stands in front of everything a grafted node carries (its handlers and
/// its instance), so a call that reaches the page's own document and not the
/// remote one cannot run the remote's code as the page's: the control
/// character is not valid script, so it is a parse error, and an instance
/// with the tag is not one the page has.
pub(crate) fn tag(key: &str) -> String {
    format!("\u{1}r{key}\u{1}")
}

/// What the sounds of the document shown in view `key` are keyed with. Plain
/// letters and digits, since a key is written into a line of script, and a
/// start no page key has (those are hex).
pub(crate) fn media_prefix(key: &str) -> String {
    format!("remote-{}-", key.chars().filter(char::is_ascii_alphanumeric).collect::<String>())
}

/// The view a tagged string is for, and the string without its tag.
pub(crate) fn untag(s: &str) -> Option<(&str, &str)> {
    let rest = s.strip_prefix("\u{1}r")?;
    let end = rest.find('\u{1}')?;
    Some((&rest[..end], &rest[end + 1..]))
}

/// The most an event a remote document emits may weigh, as a value.
pub(crate) const MAX_EVENT_BYTES: usize = 64 * 1024;

/// Every marked box in `node`, by key.
fn marks(node: &rux_layout::Node, out: &mut HashSet<String>) {
    if let Some(mark) = node.style.rare.as_ref().and_then(|r| r.remote.as_ref()) {
        out.insert(mark.key.clone());
    }
    for child in &node.children {
        marks(child, out);
    }
}

/// How much a value takes, roughly: what a prop handed to a document is held to.
pub(crate) fn estimate(value: &Value) -> usize {
    match value {
        Value::Text(t) => t.len() + 16,
        Value::List(items) => 16 + items.iter().map(estimate).sum::<usize>(),
        Value::Map(entries) => 16 + entries.iter().map(|(k, v)| k.len() + estimate(v)).sum::<usize>(),
        _ => 16,
    }
}

fn error_value(kind: &str, message: &str) -> Value {
    Value::Map(vec![
        ("message".to_string(), Value::Text(message.to_string())),
        ("kind".to_string(), Value::Text(kind.to_string())),
    ])
}

impl Document {
    /// Make the remote views this document holds the ones its tree has boxes
    /// for. Called after every build, whole or partial: a view that is new, or
    /// whose address or grants changed, is asked for; one that is no longer in
    /// the tree is closed; one that is still there is left as it is.
    pub(crate) fn sync_remotes(&mut self) {
        let mut specs = rux_style::take_remote_specs();
        if specs.is_empty() && self.remotes.is_empty() {
            return;
        }
        let mut present = HashSet::new();
        marks(&self.root, &mut present);
        let mut keys: Vec<&String> = present.iter().collect();
        keys.sort();
        let keys: Vec<String> = keys.into_iter().cloned().collect();
        for key in &keys {
            let Some(spec) = specs.remove(key) else { continue };
            match self.remotes.get_mut(key) {
                Some(view) if view.spec.src == spec.src && view.spec.sandbox == spec.sandbox => {
                    let props_moved = view.spec.props != spec.props;
                    let props = spec.props.clone();
                    view.spec = spec;
                    if props_moved {
                        self.update_remote_props(key, props);
                    }
                }
                _ => {
                    self.close_remote(key);
                    self.start_remote(spec);
                }
            }
        }
        let gone: Vec<String> = self.remotes.keys().filter(|k| !present.contains(*k)).cloned().collect();
        for key in gone {
            self.close_remote(&key);
        }
        self.graft_remotes();
    }

    /// The page changed the props it hands a shown document: it takes the new
    /// values, under the checks its first ones had. One that fails them is
    /// reported and the document keeps what it had. A document still on its
    /// way gets them when it loads.
    fn update_remote_props(&mut self, key: &str, props: Vec<(String, Value)>) {
        let src = self.remotes.get(key).map(|v| v.spec.src.clone()).unwrap_or_default();
        let done = self.in_remote_with(key, |child| child.set_props(&props));
        if let Some((Err(why), _)) = done {
            rux_script::warn_script(format!("<view r-remote src=\"{src}\">: {why}"));
        }
    }

    /// Ask for a view's document: the terms it may run under and its address
    /// are checked now, and the fetch is queued for the shell.
    fn start_remote(&mut self, spec: rux_style::RemoteSpec) {
        self.remote_gen += 1;
        let generation = self.remote_gen;
        let key = spec.key.clone();
        let url = spec.src.clone();
        let sandbox = spec.sandbox.clone();
        self.remotes.insert(
            key.clone(),
            RemoteView { spec, generation, state: State::Waiting, base: Vec::new(), grafted: None, mirrored: 0 },
        );
        if let Err(why) = crate::window_open::remote_terms(self.terms.as_ref(), &sandbox, &url) {
            self.remote_failures.push((key, "grant", why.replace("window.openRemote", "`r-remote`")));
            return;
        }
        if let Err(why) = crate::fetch::check_url(&url) {
            self.remote_failures.push((key, "address", format!("`r-remote` cannot fetch from here: {why}")));
            return;
        }
        let max_bytes = self.terms.as_ref().map_or(1 << 20, |t| t.limits.max_source_bytes);
        self.remote_queue.push(RemoteFetch { key, generation, url, max_bytes });
    }

    /// Stop showing a view's document: its `unmounted` runs, and its place
    /// is free for another.
    fn close_remote(&mut self, key: &str) {
        let Some(view) = self.remotes.remove(key) else { return };
        self.remote_queue.retain(|f| f.key != key);
        self.remote_failures.retain(|(k, _, _)| k != key);
        if let State::Shown(mut child, live) = view.state {
            child.make_current();
            child.shut_down();
            drop(child);
            drop(live);
            self.make_current();
        }
    }

    /// Close every remote view: the document is ending.
    pub(crate) fn close_remotes(&mut self) {
        let keys: Vec<String> = self.remotes.keys().cloned().collect();
        for key in keys {
            self.close_remote(&key);
        }
    }

    /// What the shell is to fetch now, after the views that could not even be
    /// asked for have failed. Call it after each build and each event.
    pub fn take_remote_fetches(&mut self) -> Vec<RemoteFetch> {
        let failures = std::mem::take(&mut self.remote_failures);
        for (key, kind, message) in failures {
            self.fail_remote(&key, kind, message);
        }
        self.settle_boundaries();
        std::mem::take(&mut self.remote_queue)
    }

    /// A fetch the shell was asked for came back: the text of the document, or
    /// why it did not. An answer to a view that has gone, or to an older asking,
    /// is ignored.
    pub fn remote_fetched(&mut self, key: &str, generation: u64, result: Result<String, String>) {
        let url = self.remotes.get(key).map(|v| v.spec.src.clone()).unwrap_or_default();
        self.remote_fetched_bundle(key, generation, result.map(|text| crate::bundle::Bundle::single(&url, text)));
    }

    /// [`Document::remote_fetched`] for a document that may be several files.
    pub fn remote_fetched_bundle(&mut self, key: &str, generation: u64, result: Result<crate::bundle::Bundle, String>) {
        let current = self.remotes.get(key).is_some_and(|v| v.generation == generation && matches!(v.state, State::Waiting));
        if !current {
            return;
        }
        let loaded = match result {
            Ok(bundle) => {
                if let Some(warning) = &bundle.warning {
                    rux_script::warn_script(format!("`r-remote`: {warning}"));
                }
                self.load_remote(key, &bundle)
            }
            Err(why) => Err(("fetch", why)),
        };
        match loaded {
            Ok((mut child, live)) => {
                // What the document emits at its top is the view's to listen for.
                child.emitted_out = Some(Vec::new());
                if let Some(view) = self.remotes.get_mut(key) {
                    view.state = State::Shown(Box::new(child), live);
                    view.grafted = None;
                }
                self.graft_remotes();
            }
            Err((kind, message)) => self.fail_remote(key, kind, message),
        }
        self.settle_boundaries();
    }

    /// Build a view's document from the text that came, under the grants it
    /// asked for, with the props it was handed. `Err` names the kind and says why.
    fn load_remote(&mut self, key: &str, bundle: &crate::bundle::Bundle) -> Result<(Document, Live), (&'static str, String)> {
        let spec = self.remotes.get(key).map(|v| v.spec.clone()).ok_or(("fetch", String::new()))?;
        let terms = crate::window_open::remote_terms(self.terms.as_ref(), &spec.sandbox, &spec.src)
            .map_err(|why| ("grant", why.replace("window.openRemote", "`r-remote`")))?;
        let held = terms.limits.state_bytes;
        if spec.props.iter().map(|(k, v)| k.len() + estimate(v)).sum::<usize>() > held {
            return Err(("props", format!("`r-remote` was handed more than the {held} bytes of props the document may hold")));
        }
        let live = Live::take().ok_or((
            "limit",
            format!("`r-remote` cannot show another document: {MAX_LIVE} are already shown, which is all there is room for"),
        ))?;
        let loaded = crate::fetch::document_from_bundle_in_view(bundle, terms, &spec.props, &crate::remote_view::media_prefix(key));
        // The load made the child's terms the thread's; the page's are back.
        self.make_current();
        match loaded {
            Ok(child) => Ok((child, live)),
            Err(err) => Err(("load", format!("the document at `{}` did not load: {err}", spec.src))),
        }
    }

    /// A view's document did not come. The nearest `<boundary>` shows its
    /// fallback; with none, the view's `@error` runs and its children stay.
    fn fail_remote(&mut self, key: &str, kind: &str, message: String) {
        let Some(view) = self.remotes.get_mut(key) else { return };
        view.state = State::Failed(message.clone());
        let spec = view.spec.clone();
        rux_script::warn_script(format!("<view r-remote src=\"{}\">: {message}", spec.src));
        match &spec.boundary {
            Some(boundary) => {
                if self.engine.boundary_error(boundary).is_none() {
                    self.engine.fail_boundary(boundary, error_value(kind, &message));
                    self.boundary_dirty = true;
                }
            }
            None => {
                if let Some((_, handler)) = spec.listeners.iter().find(|(name, _)| name == "error") {
                    let event = error_value(kind, &message);
                    self.apply_handler_with_event(handler, spec.instance.as_deref(), &event);
                }
            }
        }
    }

    /// Give a document new values for the props it declares: each one is
    /// checked as the first were (declared, the type it declares, the size the
    /// document may hold), and all or none are taken.
    pub(crate) fn set_props(&mut self, given: &[(String, Value)]) -> Result<(), String> {
        let held = self.terms.as_ref().map_or(usize::MAX, |t| t.limits.state_bytes);
        if given.iter().map(|(k, v)| k.len() + estimate(v)).sum::<usize>() > held {
            return Err(format!("`r-remote` was handed more than the {held} bytes of props the document may hold"));
        }
        for (name, value) in given {
            let Some(prop) = self.sfc.props.iter().find(|p| p.name == *name) else {
                return Err(format!("`r-remote` passed the prop `{name}`, and the document does not declare it"));
            };
            if let Some(Ok(ty)) = prop.ty.as_deref().map(rux_script::types::parse_type) {
                if !crate::value_fits(&ty, value) {
                    return Err(format!("`r-remote` passed the prop `{name}` {}, and the document declares it `{ty}`", crate::value_kind(value)));
                }
            }
        }
        let mut changed = std::collections::HashSet::new();
        for (name, value) in given {
            changed.extend(self.engine.assign_value(name, value, &[]));
        }
        if !changed.is_empty() {
            self.apply_change(&changed);
        }
        Ok(())
    }

    /// Whether a view is waiting for its document, showing it, or failed.
    /// `None` for a key that is not in the tree.
    pub fn remote_state(&self, key: &str) -> Option<&'static str> {
        self.remotes.get(key).map(|v| match v.state {
            State::Waiting => "waiting",
            State::Shown(..) => "shown",
            State::Failed(_) => "failed",
        })
    }

    /// Why a view's document did not come, once it has failed.
    pub fn remote_error(&self, key: &str) -> Option<&str> {
        match &self.remotes.get(key)?.state {
            State::Failed(why) => Some(why),
            _ => None,
        }
    }

    /// The keys of the remote views the tree holds, sorted.
    pub fn remote_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.remotes.keys().cloned().collect();
        keys.sort();
        keys
    }

    /// The document a view shows, once it has come.
    pub fn remote_document(&self, key: &str) -> Option<&Document> {
        match &self.remotes.get(key)?.state {
            State::Shown(child, _) => Some(child),
            _ => None,
        }
    }
}
