//! `<view r-remote>`, the part that puts a remote document on the page and
//! carries the page's calls to it.
//!
//! The page owns the tree the shell draws and hit-tests, and the remote
//! document owns its script. So its tree is *copied* into the view's box
//! after every change ([`Document::graft_remotes`]), rewritten so that
//! nothing in the copy can run as the page's code, and every call the shell
//! makes for a node in the copy is routed back to the document it came from
//! ([`Document::in_remote`]).
//!
//! The rewrite is what makes a missed route harmless. A handler is the
//! document's own text behind a [`tag`], which is not valid script; an
//! instance is the document's own behind the same tag, which the page does
//! not have. A call for either that reaches the page's document is a parse
//! error or a no-op, never the remote's code running with the page's names.

use rux_layout::Node;

use crate::remote_view::{estimate, tag, untag, State, MAX_EVENT_BYTES};
use crate::Document;

/// Every remote view's box in `node`, with its path.
fn placeholders(node: &Node, at: &mut Vec<usize>, out: &mut Vec<(String, Vec<usize>)>) {
    if let Some(mark) = node.style.rare.as_ref().and_then(|r| r.remote.as_ref()) {
        out.push((mark.key.clone(), at.clone()));
    }
    for (i, child) in node.children.iter().enumerate() {
        at.push(i);
        placeholders(child, at, out);
        at.pop();
    }
}

/// Make a copy of a remote document's tree safe to sit in the page's: nothing
/// it carries can run as the page's code (every handler and instance is
/// tagged, see [`tag`]), and it cannot reach what the page did not give it.
///
/// `at` is the node's place in the page's tree, `base` the child root's.
pub(crate) fn rewrite(
    node: &mut Node,
    tag: &str,
    at: &mut Vec<usize>,
    base: &[usize],
    terms: Option<&rux_script::Sandbox>,
) {
    let own = |h: &mut Option<String>| {
        if let Some(h) = h {
            *h = format!("{tag}{h}");
        }
    };
    own(&mut node.on_tap);
    own(&mut node.on_key);
    for (_, h) in &mut node.gestures {
        *h = format!("{tag}{h}");
    }
    if let Some(form) = node.form.as_mut() {
        own(&mut form.on_submit);
        own(&mut form.on_invalid);
    }
    if let Some(field) = node.field.as_mut() {
        own(&mut field.on_input);
        own(&mut field.on_change);
        own(&mut field.on_focus);
        own(&mut field.on_blur);
        own(&mut field.on_select);
        if let Some(file) = field.file.as_mut() {
            own(&mut file.on_cancel);
        }
        // A sound or a video is fetched under the page's terms, not the
        // document's: none are shown from a remote document yet.
        field.media = None;
        field.form = field.form.take().map(|p| base.iter().copied().chain(p).collect());
    }
    if let Some(image) = node.image.as_mut() {
        if let Some(events) = image.events.as_mut() {
            for h in &mut events.on {
                own(h);
            }
        }
    }
    // The painter fetches an image under the page's terms, so one the
    // document's own do not allow is not left in the tree.
    if node.image.as_ref().is_some_and(|i| !rux_layout::is_remote(&i.src) || terms.is_some_and(|t| !t.allows_image(&i.src))) {
        node.image = None;
    }
    if let Some(rare) = node.style.rare.as_mut() {
        // Dragging across the edge is not delivered, and a box in the
        // document is not a remote view of the page's.
        rare.dnd = None;
        rare.remote = None;
        if let Some(events) = rare.scroll_events.as_mut() {
            own(&mut events.scroll);
            own(&mut events.end);
        }
    }
    // A document cannot pin a box to the page's window.
    if node.style.position == rux_layout::Position::Fixed {
        node.style.position = rux_layout::Position::Absolute;
    }
    if node.state_path.is_some() {
        node.state_path = Some(at.clone());
    }
    if node.focus_path.is_some() {
        node.focus_path = Some(at.clone());
    }
    node.instance = Some(format!("{tag}{}", node.instance.as_deref().unwrap_or("")));
    for (i, child) in node.children.iter_mut().enumerate() {
        at.push(i);
        rewrite(child, tag, at, base, terms);
        at.pop();
    }
}

impl Document {
    /// Copy each shown document's tree into its view's box, as the box's only
    /// child. Called after every build and every call that reaches a child; a
    /// copy that is still current is left.
    pub(crate) fn graft_remotes(&mut self) {
        if !self.remotes.values().any(|v| matches!(v.state, State::Shown(..))) {
            return;
        }
        let mut found = Vec::new();
        placeholders(&self.root, &mut Vec::new(), &mut found);
        let host_rev = self.root.revision();
        let mut work: Vec<(Vec<usize>, Node)> = Vec::new();
        let mut seen: Vec<(String, u64)> = Vec::new();
        for (key, path) in found {
            let Some(view) = self.remotes.get_mut(&key) else { continue };
            let State::Shown(child, _) = &view.state else { continue };
            let child_rev = child.root.revision();
            seen.push((key.clone(), child_rev));
            let mut base = path.clone();
            base.push(0);
            if view.grafted == Some((child_rev, host_rev)) && view.base == base {
                continue;
            }
            let mut copy: Node = (*child.root).clone();
            rewrite(&mut copy, &tag(&key), &mut base.clone(), &base, child.terms());
            view.base = base;
            work.push((path, copy));
        }
        if !work.is_empty() {
            let root = self.root.get_mut();
            for (path, copy) in work {
                if let Some(place) = crate::node_at_mut(root, &path) {
                    place.children = vec![copy];
                    // The box is the document's whole room.
                    if place.style.overflow == rux_layout::Overflow::Visible {
                        place.style.overflow = rux_layout::Overflow::Clip;
                    }
                }
            }
        }
        let rev = self.root.revision();
        for (key, child_rev) in seen {
            if let Some(view) = self.remotes.get_mut(&key) {
                view.grafted = Some((child_rev, rev));
            }
        }
    }

    /// The paths of the boxes whose documents are shown: what is under one is
    /// the document's, not the view's own children, which patches must leave.
    pub(crate) fn shown_remote_boxes(&self) -> Vec<Vec<usize>> {
        self.remotes
            .values()
            .filter(|v| matches!(v.state, State::Shown(..)) && !v.base.is_empty())
            .map(|v| v.base[..v.base.len() - 1].to_vec())
            .collect()
    }

    /// Run `f` in the document a view shows, as that document: its terms are
    /// the thread's meanwhile, and what it did is put on the page after. `None`
    /// when the view is not showing one. With it, whether the page's own
    /// handlers for what the document emitted changed anything.
    pub(crate) fn in_remote_with<R>(&mut self, key: &str, f: impl FnOnce(&mut Document) -> R) -> Option<(R, bool)> {
        let view = self.remotes.get_mut(key)?;
        if !matches!(view.state, State::Shown(..)) {
            return None;
        }
        let State::Shown(mut child, live) = std::mem::replace(&mut view.state, State::Failed(String::new())) else {
            return None;
        };
        child.make_current();
        let scrolls_before = crate::PENDING_SCROLLS.with(|p| p.borrow().len());
        let out = f(&mut child);
        // What it asked a scroller to do is named by its own tree's paths.
        let base = self.remotes.get(key).map(|v| v.base.clone()).unwrap_or_default();
        crate::PENDING_SCROLLS.with(|p| {
            for request in p.borrow_mut().iter_mut().skip(scrolls_before) {
                request.path = base.iter().copied().chain(request.path.iter().copied()).collect();
            }
        });
        self.make_current();
        if let Some(view) = self.remotes.get_mut(key) {
            view.state = State::Shown(child, live);
        }
        let host = self.after_remote(key);
        Some((out, host))
    }

    /// [`Document::in_remote_with`] for a call that says whether it changed
    /// anything: it did, or the page's handlers it set off did.
    pub(crate) fn in_remote(&mut self, key: &str, f: impl FnOnce(&mut Document) -> bool) -> bool {
        self.in_remote_with(key, f).is_some_and(|(ran, host)| ran || host)
    }

    /// [`Document::in_remote`] on every shown document, for what the shell
    /// asks of the page once a frame. `true` from `f` means it did something.
    pub(crate) fn each_remote(&mut self, mut f: impl FnMut(&mut Document) -> bool) -> bool {
        if self.remotes.is_empty() {
            return false;
        }
        let mut keys: Vec<String> =
            self.remotes.iter().filter(|(_, v)| matches!(v.state, State::Shown(..))).map(|(k, _)| k.clone()).collect();
        keys.sort();
        let mut ran = false;
        for key in keys {
            ran |= self.in_remote(&key, &mut f);
        }
        ran
    }

    /// What a call into a shown document leaves to the page: its warnings,
    /// what it emitted, and its tree. Says whether the page's own handlers
    /// that the emissions ran changed anything.
    fn after_remote(&mut self, key: &str) -> bool {
        // A `close()` there closes nothing here.
        let _ = rux_script::take_close_request();
        let Some(view) = self.remotes.get_mut(key) else { return false };
        let State::Shown(child, _) = &mut view.state else { return false };
        let out = child.emitted_out.as_mut().map(std::mem::take).unwrap_or_default();
        let mut news: Vec<rux_reactive::Warning> =
            child.diagnostics().warnings.iter().skip(view.mirrored).cloned().collect();
        view.mirrored = child.diagnostics().warnings.len();
        let spec = view.spec.clone();
        for w in &mut news {
            w.message = format!("{}: {}", spec.src, w.message);
        }
        self.diagnostics.warnings.extend(news);
        self.graft_remotes();
        let mut changed = false;
        for (event, payload) in out {
            let Some((_, body)) = spec.listeners.iter().find(|(name, _)| *name == event) else {
                rux_script::warn_script(format!(
                    "<view r-remote src=\"{}\"> emitted `{event}`, and the page does not listen with `@{event}`",
                    spec.src
                ));
                continue;
            };
            if payload.as_ref().is_some_and(|p| estimate(p) > MAX_EVENT_BYTES) {
                rux_script::warn_script(format!(
                    "<view r-remote src=\"{}\"> emitted `{event}` with more than {MAX_EVENT_BYTES} bytes, which is dropped",
                    spec.src
                ));
                continue;
            }
            changed |= self.dispatch_handler(body, spec.instance.as_deref(), 0, payload.as_ref());
            self.apply_timer_requests(spec.instance.as_deref());
        }
        changed
    }

    /// Where a call for a tagged handler or instance goes: the view, the
    /// handler without its tag and the instance without it. `None` when
    /// neither carries one, which is every call for the page's own nodes.
    pub(crate) fn remote_route<'a>(src: &'a str, instance: Option<&'a str>) -> Option<(&'a str, &'a str, Option<&'a str>)> {
        if let Some((key, rest)) = instance.and_then(untag) {
            let inner = src.strip_prefix(&tag(key)).unwrap_or(src);
            return Some((key, inner, (!rest.is_empty()).then_some(rest)));
        }
        let (key, inner) = untag(src)?;
        Some((key, inner, None))
    }

    /// The part of an instance after the tag of the view it is in, and which
    /// view that is. `None` for the page's own.
    pub(crate) fn remote_instance(instance: Option<&str>) -> Option<(&str, Option<&str>)> {
        let (key, rest) = untag(instance?)?;
        Some((key, (!rest.is_empty()).then_some(rest)))
    }
}

/// What the page's interaction state says about one remote document: the
/// part of it that is under its box, in its own paths and instances.
fn state_for(next: &rux_style::InteractionState, key: &str, base: &[usize]) -> rux_style::InteractionState {
    let rel = |p: &Vec<usize>| p.strip_prefix(base).map(<[usize]>::to_vec);
    // `Some(inner)` when the instance is this document's.
    let mine = |i: &Option<String>| -> Option<Option<String>> {
        match i.as_deref().and_then(untag) {
            Some((k, rest)) if k == key => Some((!rest.is_empty()).then(|| rest.to_string())),
            _ => None,
        }
    };
    let focused = mine(&next.focused_instance);
    rux_style::InteractionState {
        hovered: next.hovered.as_ref().and_then(rel),
        active: next.active.as_ref().and_then(rel),
        focused_model: focused.is_some().then(|| next.focused_model.clone()).flatten(),
        focused_row: focused.is_some().then(|| next.focused_row.clone()).flatten(),
        focused_instance: focused.flatten(),
        focused_path: next.focused_path.as_ref().and_then(rel),
        focus_visible: next.focus_visible,
        touched: next
            .touched
            .iter()
            .filter_map(|(m, r, i)| mine(i).map(|inner| (m.clone(), r.clone(), inner)))
            .collect(),
        attempted: next.attempted.iter().filter_map(rel).collect(),
        dragging: None,
        drag_over: None,
    }
}

/// A focus that is in `key`'s document, as that document knows it.
fn focus_for(focus: Option<&crate::Focus>, key: &str) -> Option<crate::Focus> {
    let focus = focus?;
    let (k, rest) = untag(focus.instance.as_deref()?)?;
    (k == key).then(|| crate::Focus { instance: (!rest.is_empty()).then(|| rest.to_string()), ..focus.clone() })
}

/// A focus of a shown document's, as the page holds it.
fn tagged(mut focus: crate::Focus, key: &str) -> crate::Focus {
    focus.instance = Some(format!("{}{}", tag(key), focus.instance.as_deref().unwrap_or("")));
    focus
}

impl Document {
    /// The shown documents, with where each one's root sits in the page.
    fn shown_remotes(&self) -> Vec<(String, Vec<usize>)> {
        let mut out: Vec<(String, Vec<usize>)> = self
            .remotes
            .iter()
            .filter(|(_, v)| matches!(v.state, State::Shown(..)) && !v.base.is_empty())
            .map(|(k, v)| (k.clone(), v.base.clone()))
            .collect();
        out.sort();
        out
    }

    /// Hand each shown document the focus the page was given, or none.
    pub(crate) fn forward_focus(&mut self, focus: Option<&crate::Focus>) {
        for (key, _) in self.shown_remotes() {
            let theirs = focus_for(focus, &key);
            let has = self.remote_document(&key).is_some_and(|c| c.focus().is_some());
            if theirs.is_some() || has {
                self.in_remote_with(&key, |child| child.set_focus(theirs));
            }
        }
    }

    /// Hand a shown document a draft, when it holds the focus.
    pub(crate) fn forward_draft(&mut self, draft: &Option<String>) {
        let Some(focus) = self.focus().cloned() else { return };
        for (key, _) in self.shown_remotes() {
            if focus_for(Some(&focus), &key).is_some() {
                self.in_remote_with(&key, |child| child.set_draft(draft.clone()));
            }
        }
    }

    /// Hand each shown document the part of the interaction state that is
    /// its own. Says whether any restyled.
    pub(crate) fn forward_interaction(&mut self, next: &rux_style::InteractionState) -> bool {
        let mut restyled = false;
        for (key, base) in self.shown_remotes() {
            let theirs = state_for(next, &key, &base);
            if theirs != *self.remote_document(&key).map(|c| c.interaction()).unwrap_or(&theirs) {
                restyled |= self.in_remote(&key, |child| child.set_interaction(theirs));
            }
        }
        restyled
    }

    /// Hand each shown document the geometry of its own boxes.
    pub(crate) fn forward_metrics(&mut self, metrics: &[rux_layout::NodeMetrics]) {
        for (key, base) in self.shown_remotes() {
            let theirs: Vec<rux_layout::NodeMetrics> = metrics
                .iter()
                .filter(|m| m.path.starts_with(&base))
                .map(|m| rux_layout::NodeMetrics { path: m.path[base.len()..].into(), ..m.clone() })
                .collect();
            self.in_remote_with(&key, |child| child.set_metrics(theirs));
        }
    }

    /// What each shown document's last handler asked of the shell by tree
    /// path, in the page's paths.
    pub(crate) fn remote_paths(&mut self, mut take: impl FnMut(&mut Document) -> Vec<Vec<usize>>) -> Vec<Vec<usize>> {
        let mut out = Vec::new();
        for (key, base) in self.shown_remotes() {
            if let Some((paths, _)) = self.in_remote_with(&key, &mut take) {
                out.extend(paths.into_iter().map(|p| base.iter().copied().chain(p).collect::<Vec<usize>>()));
            }
        }
        out
    }

    /// The `focus()` or `blur()` a shown document's last handler asked for.
    pub(crate) fn remote_focus_request(&mut self) -> Option<Option<crate::Focus>> {
        for (key, _) in self.shown_remotes() {
            if let Some((Some(asked), _)) = self.in_remote_with(&key, |child| child.take_focus_request()) {
                return Some(asked.map(|f| tagged(f, &key)));
            }
        }
        None
    }

    /// The `insertText` calls a shown document's last handler made.
    pub(crate) fn remote_inserts(&mut self) -> Vec<(crate::Focus, Option<String>)> {
        let mut out = Vec::new();
        for (key, _) in self.shown_remotes() {
            if let Some((made, _)) = self.in_remote_with(&key, |child| child.take_inserts()) {
                out.extend(made.into_iter().map(|(f, t)| (tagged(f, &key), t)));
            }
        }
        out
    }
}
