//! Rux script tier.
//!
//! An [`Engine`] holds a document's live state (the script's top-level `let`s)
//! and evaluates `{{ }}` bindings, `r-if`/`r-for` expressions and `@tap`
//! handlers against it. A script is read by Rux's parser (`rux-syntax`),
//! checked ([`check`]), lowered to the typed IR ([`lower`], `rux-ir`) and run
//! by Rux's interpreter ([`interp`]). An app's Rust is reached through
//! `native` modules ([`native`], step 8 of `docs/archive/language-build-log.md`).
//!
//! Until step 5 of `docs/archive/language-build-log.md` (2026-09-26) the running was done by
//! `rux-rhai`, a fork of rhai; the checks on names and calls, the error
//! wording and several of the language's rules still say where they came
//! from.

pub mod aot;
pub mod check;
pub mod host;
pub mod interp;
pub mod link;
pub mod lower;
pub mod native;
pub mod profile;
pub mod sandbox;
pub mod shared;
pub use sandbox::{Limits, Sandbox};
pub use rux_ir::types;
pub mod validate;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rux_reactive::{Value, Warning};

thread_local! {
    /// While `Some`, every signal read during evaluation is recorded here. This is
    /// how a binding discovers which signals it depends on (fine-grained
    /// reactivity groundwork): we switch it on around one binding's evaluation,
    /// evaluate, then take the set. `None` means "not tracking", so ordinary
    /// evaluation (and the build-time script run) records nothing.
    static READS: RefCell<Option<HashSet<String>>> = const { RefCell::new(None) };
    /// Open read spans, innermost last. Unlike [`READS`], which one binding
    /// switches on around itself, a span collects every name read by
    /// everything evaluated while it is open, tracked or not, and spans nest:
    /// a read lands in every open one. See [`begin_reads`].
    static SPANS: RefCell<Vec<HashSet<String>>> = const { RefCell::new(Vec::new()) };
    /// While positive, nothing read is recorded: an `async fn` is running,
    /// and what it reads is nobody's dependency.
    static QUIET: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// While `Some`, the names read for their value, as against named by a
    /// write: what [`Engine::run_effect_tracked`] keeps an effect subscribed
    /// to even when it also writes them.
    static GENUINE: RefCell<Option<HashSet<String>>> = const { RefCell::new(None) };
}

/// Run `f` with nothing it reads recorded. See [`interp`]'s tasks.
pub(crate) fn quiet_reads<T>(f: impl FnOnce() -> T) -> T {
    QUIET.with(|q| q.set(q.get() + 1));
    let out = f();
    QUIET.with(|q| q.set(q.get() - 1));
    out
}

/// Start collecting every name any evaluation reads, until the matching
/// [`end_reads`]. What a build uses to learn everything one part of the tree
/// read, so that part can be reused while none of it has changed.
pub fn begin_reads() {
    SPANS.with(|s| s.borrow_mut().push(HashSet::new()));
}

/// Close the innermost span [`begin_reads`] opened and hand back what was read
/// inside it. Names, not signals: filter with [`Engine::declares`].
pub fn end_reads() -> HashSet<String> {
    SPANS.with(|s| s.borrow_mut().pop()).unwrap_or_default()
}

/// Record that `name` was read, for a binding's dependencies and every open
/// span: what the fork's `on_var` hook did for each variable it resolved.
pub(crate) fn note_read(name: &str) {
    if QUIET.with(|q| q.get()) > 0 {
        return;
    }
    GENUINE.with(|g| {
        if let Some(set) = g.borrow_mut().as_mut() {
            if !set.contains(name) {
                set.insert(name.to_string());
            }
        }
    });
    note_named(name);
}

/// Record that a write named `name`, which counts as a read everywhere but
/// in what an effect is subscribed to. See [`Engine::run_effect_tracked`].
pub(crate) fn note_written_read(name: &str) {
    if QUIET.with(|q| q.get()) > 0 {
        return;
    }
    note_named(name);
}

fn note_named(name: &str) {
    READS.with(|r| {
        if let Some(set) = r.borrow_mut().as_mut() {
            if !set.contains(name) {
                set.insert(name.to_string());
            }
        }
    });
    SPANS.with(|s| {
        for set in s.borrow_mut().iter_mut() {
            if !set.contains(name) {
                set.insert(name.to_string());
            }
        }
    });
}

/// Count `names` as read by every open span, for a caller that reused work
/// instead of evaluating it again: the reads happened once, and whatever
/// encloses the reuse depends on them all the same.
pub fn note_reads<'a>(names: impl Iterator<Item = &'a str>) {
    SPANS.with(|s| {
        let mut s = s.borrow_mut();
        if s.is_empty() {
            return;
        }
        for name in names {
            for set in s.iter_mut() {
                if !set.contains(name) {
                    set.insert(name.to_string());
                }
            }
        }
    })
}

/// What a query knows about one matched element.
///
/// Deliberately plain data. The selector engine that produced it lives in
/// `rux-style`, which depends on this crate and so cannot be depended on from
/// here; the runtime bridges the two by installing a resolver (see
/// [`with_elements`]) rather than by anything in this crate knowing what a
/// selector is.
#[derive(Clone, Debug, PartialEq)]
pub struct ElementFacts {
    /// The node's child-index path from the root, the identity the binding
    /// registry and the layout's regions both already use.
    pub path: Vec<usize>,
    pub tag: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    /// Where the last laid-out frame put this node, if it was in one.
    ///
    /// `None` has two honest causes and script cannot tell them apart, nor
    /// should it: nothing has been laid out yet (`rux check` has no window and
    /// no GPU, which is the point of it running in CI), or the node is hidden
    /// by `r-show="false"` and so is not on screen to have a box.
    pub bounds: Option<ElementBox>,
    /// A text field's selection, in characters of its value: `(start, end,
    /// caret)`, the caret at one end. Where it is while the field has focus,
    /// and where it was left after. `None` for anything else, and for a field
    /// that has not had focus.
    pub selection: Option<(usize, usize, usize)>,
    /// How far this box is scrolled, when it is a scroller. `None` for any
    /// other box, which reads as not scrolled.
    pub scroll: Option<ScrollFacts>,
    /// Where the characters of this text lie, when it is a text the last frame
    /// laid out: what `indexAt`, `rectsOf` and `caretAt` ask.
    pub text: Option<TextProbe>,
    /// What a text field is known by when the tree changes under a handler:
    /// its `r-model`, row and component instance. A path is the place in the
    /// tree as it was when `query()` answered, and a write earlier in the same
    /// handler may move the field (Mava's MS-033). `None` for anything that
    /// is not a text field.
    pub field: Option<FieldId>,
}

/// A text field by its model, row and component instance.
pub type FieldId = (String, Option<String>, Option<String>);

/// What a laid-out text answers about its own characters. Positions are in
/// pixels from the element's top-left corner, indexes in characters.
pub trait TextGeometry {
    /// The character boundary nearest a point.
    fn index_at(&self, x: f32, y: f32) -> usize;
    /// The rectangles `(x, y, width, height)` covering the characters
    /// `start..end`, one for each line they touch.
    fn rects_of(&self, start: usize, end: usize) -> Vec<(f32, f32, f32, f32)>;
    /// The caret before character `index`: `(x, y, height)`.
    fn caret_at(&self, index: usize) -> (f32, f32, f32);
}

/// A [`TextGeometry`] an [`ElementFacts`] carries. Equal only to itself.
#[derive(Clone)]
pub struct TextProbe(pub std::rc::Rc<dyn TextGeometry>);

impl std::fmt::Debug for TextProbe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TextProbe")
    }
}

impl PartialEq for TextProbe {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0)
    }
}

/// A scroller's state as the last frame left it: where it is scrolled to, how
/// big its content is, and how much of it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollFacts {
    pub left: f32,
    pub top: f32,
    /// The content's size: what `scrollWidth` and `scrollHeight` read.
    pub width: f32,
    pub height: f32,
    /// The visible part: `clientWidth` and `clientHeight`.
    pub client_width: f32,
    pub client_height: f32,
}

/// A laid-out box in absolute window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Resolves a selector against the tree the last build produced.
pub type ElementResolver = Arc<dyn Fn(&str) -> Option<Vec<ElementFacts>> + Send + Sync>;

thread_local! {
    /// The tree, as `query()` can see it, installed only for the duration of one
    /// handler.
    ///
    /// **Its absence is the handler-only rule**, not a separate check. A `{{ }}`
    /// binding, a `:style` or an `r-if` is evaluated with nothing installed, so
    /// `query()` there raises instead of quietly answering. That matters because
    /// the alternative has no fixed point: a binding that reads the tree would
    /// have to invalidate when layout changes, and invalidating it rebuilds and
    /// relayouts. Making the capability simply not exist outside a handler costs
    /// nothing, since every real use of it is handler-shaped.
    static ELEMENTS: RefCell<Option<ElementResolver>> = const { RefCell::new(None) };
}

/// Run `f` with `resolver` installed, so `query()` inside it can see the tree.
///
/// Restores whatever was installed before rather than clearing, so a handler
/// that runs another handler (a component listener fired by `emit`) does not
/// leave the outer one unable to query.
pub fn with_elements<R>(resolver: ElementResolver, f: impl FnOnce() -> R) -> R {
    let previous = ELEMENTS.with(|e| e.borrow_mut().replace(resolver));
    let out = f();
    ELEMENTS.with(|e| *e.borrow_mut() = previous);
    out
}

/// Drop the element resolver installed now, for the work a handler sets off
/// once its script is done. The resolver holds a share of the element index,
/// and a build that edits the index while that share is out copies all of it
/// first. Nothing is put back: the [`with_elements`] around the handler
/// restores what was there before it, and whatever runs script in that work
/// (a hook) installs a resolver of its own.
pub fn end_elements() {
    let resolver = ELEMENTS.with(|e| e.borrow_mut().take());
    drop(resolver);
}

/// One element matched by [`query`], as script sees it.
#[derive(Clone, Debug)]
pub struct ElementHandle {
    facts: ElementFacts,
}

impl ElementHandle {
    /// The node's path, for whoever has to act on it.
    pub fn path(&self) -> &[usize] {
        &self.facts.path
    }
}


/// Builds an [`Engine`]: hand in the modules and components the script
/// reaches, then `build` with the script. Native modules are found in
/// [`rux_native::registry`] by the names the script imports.
pub struct Builder {
    /// The script modules the document reaches, each after the ones it
    /// imports. See [`Builder::module`].
    modules: Vec<ModuleSource>,
    /// What the document's script imports from them.
    aliases: Vec<link::Alias>,
    /// Its components' functions, each in a scope of its own. See
    /// [`Builder::component`].
    components: Vec<ComponentSource>,
    /// Never use compiled functions, even where some are registered: the
    /// other engine of the step 9 proof.
    interpreted: bool,
    /// The types the document imports with `use type`. See [`Builder::types`].
    types: Vec<(String, String)>,
    /// What the document may spend and reach, when it is not the app's own.
    /// `None` is a trusted document. See [`Sandbox`].
    sandbox: Option<Sandbox>,
}

/// The name of the local an instance's state carries to say which component
/// it belongs to. [`Engine::init_component`] adds it, the runtime hands the
/// state back on every run in the instance, and the run is then in the
/// component's scope: its own functions and imports, and none of the
/// document's names (step 7.4 of `docs/archive/language-build-log.md`).
pub const SCOPE_LOCAL: &str = "__scope";

/// How many expressions' read names [`Engine`] keeps before starting over.
const READS_CAP: usize = 8192;

/// Every name `src` could read, or `None` when it calls a function by name.
///
/// Words in the code count, a field name after a dot included: a name kept
/// for nothing is only converted for nothing. The text of a string, and of a
/// template string outside its `${}`, is skipped, so `rotate(` in a style is
/// no call. A call is the one way an expression reaches a local it does not
/// name, since a function body finds a name it does not declare in the
/// running piece's locals, so an expression with one gets them all. A method
/// call (`list.map(...)`) is not such a call.
pub(crate) fn names_read(src: &str) -> Option<HashSet<String>> {
    let chars: Vec<char> = src.chars().collect();
    let word = |c: char| c == '_' || c.is_alphanumeric();
    let mut names = HashSet::new();
    // `None` is template text; `Some(depth)` is code, `depth` braces deep
    // in it. The bottom is code.
    let mut modes: Vec<Option<usize>> = vec![Some(0)];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match modes.last().copied().flatten() {
            None => {
                match c {
                    '\\' => i += 1,
                    '`' => {
                        modes.pop();
                    }
                    '$' if chars.get(i + 1) == Some(&'{') => {
                        modes.push(Some(0));
                        i += 1;
                    }
                    _ => {}
                }
                i += 1;
            }
            Some(depth) => {
                match c {
                    '"' | '\'' => {
                        i += 1;
                        while i < chars.len() && chars[i] != c {
                            if chars[i] == '\\' {
                                i += 1;
                            }
                            i += 1;
                        }
                        i += 1;
                    }
                    '`' => {
                        modes.push(None);
                        i += 1;
                    }
                    '{' => {
                        *modes.last_mut().expect("a mode") = Some(depth + 1);
                        i += 1;
                    }
                    '}' => {
                        if depth == 0 && modes.len() > 1 {
                            modes.pop();
                        } else {
                            *modes.last_mut().expect("a mode") = Some(depth.saturating_sub(1));
                        }
                        i += 1;
                    }
                    c if word(c) && !c.is_ascii_digit() => {
                        let start = i;
                        while i < chars.len() && word(chars[i]) {
                            i += 1;
                        }
                        let before = chars[..start].iter().rev().find(|c| !c.is_whitespace());
                        let after = chars[i..].iter().find(|c| !c.is_whitespace());
                        if after == Some(&'(') && before != Some(&'.') {
                            return None;
                        }
                        names.insert(chars[start..i].iter().collect());
                    }
                    c if c.is_ascii_digit() => {
                        // A number and what follows it in one word, `100px`.
                        while i < chars.len() && word(chars[i]) {
                            i += 1;
                        }
                    }
                    _ => i += 1,
                }
            }
        }
    }
    Some(names)
}

/// A component's functions, for [`Builder::component`].
#[derive(Clone, Debug)]
pub struct ComponentSource {
    /// What the runtime calls it: the key its instances are made with.
    pub key: String,
    /// `components/badge`: what its functions are linked under.
    pub name: String,
    /// Its `fn` declarations, as text.
    pub functions: String,
    /// Its whole script, for the names it declares: a built-in module
    /// (`network`, `location`) is linked into its functions only when none of
    /// its `let`s, `computed`s, props or functions has that name.
    pub script: String,
    /// What it imports from modules.
    pub aliases: Vec<link::Alias>,
}

/// A script module, for [`Builder::module`]: a `.rux` file with no
/// `<template>`. See `docs/07-script.md`, "Modules".
#[derive(Clone, Debug)]
pub struct ModuleSource {
    /// `stores/cart`: what its names are linked under.
    pub name: String,
    /// Its script, imports taken out.
    pub script: String,
    /// What it imports from other modules.
    pub aliases: Vec<link::Alias>,
    /// The types it imports with `use type`, as name and text.
    pub types: Vec<(String, String)>,
}

/// A module as the build checked it, kept for its findings.
struct ModuleChecked {
    name: String,
    script: rux_syntax::ast::Script,
    src: String,
    record: check::Record,
    findings: Vec<check::Finding>,
}

impl Default for Builder {
    fn default() -> Self {
        Self::new()
    }
}

/// A script that would not compile or would not run, with the position kept.
///
/// `line` and `column` are **relative to the script that was compiled**, which
/// is not the file: a `.rux` document's `<script>` starts part-way down, and
/// the runtime strips `use` and reactive declarations before compiling. Whoever
/// knows that offset is responsible for adding it, which is
/// `Document::load_checked`. Reporting a section-relative number as though it
/// were a file position is the bug this type exists to make hard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptError {
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

impl ScriptError {
    /// A failure at byte `at` of `src`.
    fn at(message: String, src: &str, at: usize) -> Self {
        let (line, column) = rux_syntax::LineIndex::new(src).line_col(src, at);
        Self { message, line: Some(line), column: Some(column) }
    }

    /// A failure with nothing to point at.
    pub fn plain(message: String) -> Self {
        Self { message, line: None, column: None }
    }
}

impl std::fmt::Display for ScriptError {
    /// The sentence alone, so anything that used to do `.to_string()` on the
    /// old `String` error reads exactly as it did.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ScriptError {}

impl From<ScriptError> for String {
    fn from(e: ScriptError) -> String {
        e.message
    }
}

/// The most steps one evaluation may take before it is stopped. See the
/// limits in [`Builder::new`].
pub const MAX_OPERATIONS: u64 = 5_000_000;

impl Builder {
    pub fn new() -> Self {
        Self {
            modules: Vec::new(),
            aliases: Vec::new(),
            components: Vec::new(),
            interpreted: false,
            types: Vec::new(),
            sandbox: None,
        }
    }

    /// Run the document under `sandbox`: its limits, and no native module it
    /// was not granted. Only whoever opens a document says so; a file cannot.
    /// A sandboxed document is always interpreted, since compiled code does not
    /// check what it spends.
    pub fn sandbox(&mut self, sandbox: Sandbox) -> &mut Self {
        self.sandbox = Some(sandbox);
        self
    }

    /// The types the document's script imports with `use type`, as name and
    /// text, so it is typed and lowered knowing them. Without them a
    /// `use type native::shop::Till;` was reported as not imported once the
    /// document ran, though `rux check` passed it.
    pub fn types(&mut self, types: Vec<(String, String)>) -> &mut Self {
        self.types = types;
        self
    }

    /// A component's functions, in a scope of the component's own: they call
    /// each other by name and see what the component imports, and the
    /// document's names are not theirs. Its state is its instances', handed
    /// in on each run.
    pub fn component(&mut self, component: ComponentSource) -> &mut Self {
        self.components.push(component);
        self
    }

    /// Link a script module in. Modules are handed in after the ones they
    /// import; each one's top level runs once, in that order, before the
    /// document's.
    pub fn module(&mut self, module: ModuleSource) -> &mut Self {
        self.modules.push(module);
        self
    }

    /// Interpret every function, even where compiled code is registered for
    /// this text (see [`aot`]).
    pub fn interpreted(&mut self) -> &mut Self {
        self.interpreted = true;
        self
    }

    /// What the document imports from its modules.
    pub fn aliases(&mut self, aliases: Vec<link::Alias>) -> &mut Self {
        self.aliases = aliases;
        self
    }

    /// Check, lower and run the script's top level, producing a ready
    /// [`Engine`].
    ///
    /// The error keeps its position, relative to `script`: the line and
    /// column a syntax error names, or the start of the statement that
    /// failed. See [`ScriptError`].
    pub fn build(mut self, script: &str) -> Result<Engine, ScriptError> {
        // Before anything reads the text: a sandboxed document's size and
        // nesting, so a hostile one cannot overflow a parser's stack.
        if let Some(sandbox) = &self.sandbox {
            if let Some((at, message)) = sandbox.refuse(script) {
                return Err(ScriptError::at(message, script, at));
            }
            let others = self.modules.iter().map(|m| (m.name.as_str(), m.script.as_str())).chain(
                self.components.iter().flat_map(|c| [(c.name.as_str(), c.script.as_str()), (c.name.as_str(), c.functions.as_str())]),
            );
            for (name, text) in others {
                if let Some((_, message)) = sandbox.refuse(text) {
                    return Err(ScriptError::plain(format!("{name}: {message}")));
                }
            }
        }
        // Rux's own native functions (the file dialogs) need no `use`: each
        // scope that calls one gets the import it would have written.
        // Declared for a check that runs without a shell, which installs the
        // code; `use native::rux::{pickFile}` written out works the same.
        native::ensure_builtins();
        let sandbox = self.sandbox.clone();
        let sandbox = sandbox.as_ref();
        WITHHELD.with(|w| {
            let mut w = w.borrow_mut();
            w.clear();
            let Some(sb) = sandbox else { return };
            for &(name, module) in native::BUILTIN_MODULES {
                if !sb.allows(module) {
                    w.push((name.to_string(), sandbox::grant_name(module)));
                }
            }
            if !sb.allows(native::BUILTIN_MODULE) {
                w.extend(native::BUILTIN_FNS.iter().map(|f| (f.to_string(), "files".to_string())));
            }
        });
        // What a sandboxed document imports from native code by name, and was
        // not granted, stops here, at the line of its import.
        if let Some(sb) = sandbox {
            let imports = self
                .aliases
                .iter()
                .chain(self.modules.iter().flat_map(|m| &m.aliases))
                .chain(self.components.iter().flat_map(|c| &c.aliases));
            for a in imports {
                let (link::Target::Module(m) | link::Target::Member(m, _)) = &a.target;
                if native::is_native(m) && !sb.allows(m) {
                    let message = sandbox::not_granted(&sandbox::grant_name(m));
                    return Err(ScriptError { message, line: Some(a.line), column: None });
                }
            }
        }
        let extra = native::builtin_aliases(script, &self.aliases, sandbox)
            .map_err(|(at, message)| ScriptError::at(message, script, at))?;
        self.aliases.extend(extra);
        for m in &mut self.modules {
            let extra = native::builtin_aliases(&m.script, &m.aliases, sandbox)
                .map_err(|(at, message)| ScriptError::at(format!("{}: {message}", m.name), &m.script, at))?;
            m.aliases.extend(extra);
        }
        for c in &mut self.components {
            // Its `let`s and `computed`s are not among its functions, and a
            // `network` of its own read in a `fn` was taken for the built-in
            // (Urbandrop's partner app).
            let text = format!("{}\n{}", c.script, c.functions);
            let extra = native::builtin_aliases(&text, &c.aliases, sandbox)
                .map_err(|(at, message)| ScriptError::at(format!("{}: {message}", c.name), &text, at))?;
            c.aliases.extend(extra);
        }
        // Each module on its own, in order: what it exports is what the next
        // one, and the document, are checked against.
        let mut linking = link::Linking { aliases: self.aliases.clone(), ..Default::default() };
        let mut modules = Vec::new();
        let mut module_types = Vec::new();
        // The native modules anything here imports: their exports and types
        // come from the registry, before anything that imports them is
        // checked.
        let every_alias = self
            .aliases
            .iter()
            .chain(self.modules.iter().flat_map(|m| &m.aliases))
            .chain(self.components.iter().flat_map(|c| &c.aliases));
        let mut natives: Vec<String> = every_alias
            .filter_map(|a| match &a.target {
                link::Target::Module(m) | link::Target::Member(m, _) if native::is_native(m) => Some(m.clone()),
                _ => None,
            })
            .collect();
        natives.sort();
        natives.dedup();
        for m in &natives {
            if let Some(exports) = native::exports(m) {
                linking.exports.insert(m.clone(), exports);
                module_types.extend(native::types(m));
            }
        }
        for m in &self.modules {
            let mut ast = rux_syntax::parse(&m.script, rux_syntax::Options { declarations: true })
                .map_err(|e| ScriptError::plain(format!("{}: {}", m.name, explain(&e.message))))?;
            let problems = link::resolve(&mut ast, &m.aliases, &linking.exports);
            let cx = check::Context {
                imported_types: m.types.clone(),
                support_types: module_types.clone(),
                linked: linking.linked(),
                ..check::Context::default()
            };
            let (mut findings, record) = check::check_typed(&ast, &m.script, &cx);
            findings.extend(link::findings(&problems, &m.script));
            linking.exports.insert(m.name.clone(), link::exports_of(&ast, &record));
            let path = m.name.replace('/', "::");
            for (name, text) in types_declared_in(&ast, &m.script) {
                module_types.push((name.clone(), text, format!("{path}::{name}")));
            }
            modules.push(ModuleChecked { name: m.name.clone(), script: ast, src: m.script.clone(), record, findings });
        }

        // Each component's functions, linked as a module's are, after them.
        // Their findings are the component's to report when it is checked.
        let mut components = Vec::new();
        for c in &self.components {
            let Ok(mut ast) = rux_syntax::parse(&c.functions, rux_syntax::Options { declarations: true }) else {
                continue; // its own load reports the syntax error
            };
            link::resolve(&mut ast, &c.aliases, &linking.exports);
            let cx = check::Context {
                support_types: module_types.clone(),
                linked: linking.linked(),
                ..check::Context::default()
            };
            let (_, record) = check::check_typed(&ast, &c.functions, &cx);
            linking.scopes.insert(c.key.clone(), link::Scope { name: c.name.clone(), aliases: c.aliases.clone() });
            components.push(ModuleChecked {
                name: c.name.clone(),
                script: ast,
                src: c.functions.clone(),
                record,
                findings: Vec::new(),
            });
        }

        let mut parsed = profile::time(profile::Phase::Parse, || {
            rux_syntax::parse(script, rux_syntax::Options { declarations: true })
        })
        .map_err(|e| ScriptError::at(explain(&e.message), script, e.span.start as usize))?;
        // What cannot be linked is the load-time check's to report
        // (`Engine::link`); here it is left for the interpreter to refuse,
        // unless the top level fails on it first, when the linker's words
        // are the error (`shop.catalog()` "does not export", not "`shop` is
        // not defined").
        let link_problems = link::resolve(&mut parsed, &linking.aliases, &linking.exports);
        // What `x is T` resolves a declared name against: this script's own
        // `type`s, and its modules', before the script's first statement can
        // ask. The runtime adds what it imports (`validate::know_types`).
        let mut known = types_declared_in(&parsed, script);
        known.extend(module_types.iter().map(|(n, t, _)| (n.clone(), t.clone())));
        validate::reset_types(known);

        let linking = std::rc::Rc::new(linking);
        let units: Vec<&ModuleChecked> = modules.iter().chain(&components).collect();
        let natives = native_signal_names(&linking);
        let mut ir = interpreter_linked(
            &parsed,
            script,
            &units,
            &module_types,
            &self.types,
            std::rc::Rc::clone(&linking),
            &natives,
        );
        // **Native signals are in scope before the top level runs** (Tracer's
        // AW-019): a `computed` gets its first value there, and one reading a
        // native signal stopped the document loading, "not defined", because
        // they were provided only once the build had finished. Each holds
        // what Rust has set, or `none`, as the docs promise. A channel starts
        // empty rather than being read here, which would take what has
        // arrived from the first frame.
        for name in &natives {
            let v = if native::is_channel(name) { interp::V::Array(Default::default()) } else { native::read_signal(name) };
            ir.set_global(name, v);
        }
        // Compiled functions, when a build registered some for this exact
        // text: step 9 of docs/archive/language-build-log.md.
        let hash = aot::source_hash(
            std::iter::once(script)
                .chain(self.modules.iter().flat_map(|m| [m.name.as_str(), m.script.as_str()]))
                // A component by its name from the project root, not its key,
                // which is a path on the machine that loaded it: a release
                // build hashes on one machine and runs on another.
                .chain(self.components.iter().flat_map(|c| [c.name.as_str(), c.functions.as_str()])),
        );
        let table = aot::lookup(hash).filter(|_| !self.interpreted && self.sandbox.is_none());
        if let Some(sandbox) = &self.sandbox {
            ir.set_max_operations(sandbox.limits.steps_per_run);
            ir.set_sandbox(sandbox.clone());
        }
        // `RUX_AOT_REPORT=1`: say whether this text runs compiled, which is
        // otherwise invisible by design.
        if std::env::var("RUX_AOT_REPORT").is_ok_and(|v| v == "1") {
            match &table {
                Some(t) => eprintln!(
                    "rux: script {hash:#018x}: {} functions and {} closure bodies compiled",
                    t.fns.len(),
                    t.closures.len()
                ),
                None => eprintln!("rux: script {hash:#018x}: interpreted (no compiled code for this text)"),
            }
        }
        if let Some(t) = table {
            ir.set_aot(t);
        }
        if let Err(f) = ir.init() {
            let failed = fault_at(f, script);
            if let Some(p) = link_problems.iter().find(|p| {
                let (line, _) = rux_syntax::LineIndex::new(script).line_col(script, p.span.start as usize);
                Some(line) == failed.line
            }) {
                return Err(ScriptError::at(p.message.clone(), script, p.span.start as usize));
            }
            return Err(failed);
        }
        let mut engine = Engine::new(ir, parsed, script);
        engine.source_hash = hash;
        engine.linking = linking;
        engine.module_types = module_types;
        engine.unit_sources =
            modules.iter().chain(&components).map(|m| (m.name.clone(), m.src.clone())).collect();
        engine.modules = modules;
        Ok(engine)
    }
}


/// A failure while running a script's top level, as a [`ScriptError`] at
/// the statement that failed.
fn fault_at(f: interp::Fault, script: &str) -> ScriptError {
    let message = explain(&f.message);
    match f.at {
        Some(at) => ScriptError::at(message, script, at.start as usize),
        None => ScriptError::plain(message),
    }
}

/// Rux's interpreter for `script`, checked and lowered, its top level not
/// yet run.
pub(crate) fn interpreter(
    parsed: &rux_syntax::ast::Script,
    script: &str,
) -> interp::Interp {
    interpreter_linked(parsed, script, &[], &[], &[], Default::default(), &[])
}

/// [`interpreter`], with script modules linked in: see
/// [`lower::lower_linked`]. `parsed` has been through [`link::resolve`].
fn interpreter_linked(
    parsed: &rux_syntax::ast::Script,
    script: &str,
    modules: &[&ModuleChecked],
    module_types: &[(String, String, String)],
    imported: &[(String, String)],
    linking: std::rc::Rc<link::Linking>,
    // The native signals the script can read, provided as the router's are.
    natives: &[String],
) -> interp::Interp {
    let cx = check::Context {
        provided: ROUTER_SIGNALS
            .iter()
            .map(|n| n.to_string())
            .chain(natives.iter().cloned())
            .map(|n| (n, types::Type::Any))
            .collect(),
        support_types: module_types.to_vec(),
        imported_types: imported.to_vec(),
        linked: linking.linked(),
        ..check::Context::default()
    };
    let (_, record) = check::check_typed(parsed, script, &cx);
    let linked: Vec<lower::Module> = modules
        .iter()
        .map(|m| lower::Module { name: &m.name, script: &m.script, src: &m.src, record: &m.record })
        .collect();
    let unit = lower::lower_linked(&linked, parsed, script, &record, &cx.provided);
    let mut ir = interp::Interp::new(unit);
    ir.set_linking(linking);
    ir
}

/// Every native signal the linked modules export, by its linked name.
fn native_signal_names(linking: &link::Linking) -> Vec<String> {
    let mut out: Vec<String> = linking
        .exports
        .iter()
        .filter(|(module, _)| native::is_native(module))
        .flat_map(|(module, exports)| {
            exports
                .iter()
                .filter(|e| matches!(e.kind, link::ExportKind::Signal(_)))
                .map(move |e| link::qualified(module, &e.name))
        })
        .collect();
    out.sort();
    out
}

/// The `type` declarations of a script Rux parsed from `src`, as name and the
/// text of the type, which [`types::parse_decl`] reads: a generic one's text
/// starts with its parameters, `<T> { items: T[] }`.
fn types_declared_in(script: &rux_syntax::ast::Script, src: &str) -> Vec<(String, String)> {
    script
        .stmts
        .iter()
        .filter_map(|s| match &s.kind {
            rux_syntax::ast::StmtKind::Type { name, params, ty } => {
                let body = ty.span.text(src);
                let text = if params.is_empty() {
                    body.to_string()
                } else {
                    let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
                    format!("<{}> {body}", names.join(", "))
                };
                Some((name.name.clone(), text))
            }
            _ => None,
        })
        .collect()
}


/// `now()`: milliseconds on a clock that only goes forward, counted from the
/// first time anything in the program asks. Only the difference between two
/// reads means anything, as with `performance.now()` (Tracer's AW-009).
pub fn now_ms() -> f64 {
    static START: std::sync::OnceLock<web_time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(web_time::Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// `Date.now()`: the wall clock, in milliseconds since 1970. `web_time`
/// reads the browser's on the web, where std's clock panics.
pub(crate) fn wall_clock_ms() -> i64 {
    let since = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH);
    match since {
        Ok(d) => d.as_millis() as i64,
        Err(before) => -(before.duration().as_millis() as i64),
    }
}

/// A time's parts in the local time zone, for `Date.time(ms)` and the rest.
pub(crate) struct LocalTime {
    pub year: i64,
    /// 1 to 12.
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    /// 0 for Sunday to 6 for Saturday, as JavaScript's `getDay()`.
    pub weekday: i64,
}

impl LocalTime {
    /// `ms` since 1970, in this device's time zone. `None` for a time out of
    /// the calendar's range (years -9999 to 9999).
    pub fn at(ms: i64) -> Option<LocalTime> {
        let at = jiff::Timestamp::from_millisecond(ms).ok()?.to_zoned_datetime(local_zone(ms));
        Some(LocalTime {
            year: at.year().into(),
            month: at.month().into(),
            day: at.day().into(),
            hour: at.hour().into(),
            minute: at.minute().into(),
            second: at.second().into(),
            weekday: at.weekday().to_sunday_zero_offset().into(),
        })
    }

    /// `Date.time`: `14:05`.
    pub fn clock(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    /// `Date.date`: `3 Nov 2026`.
    pub fn date(&self) -> String {
        const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        format!("{} {} {}", self.day, MONTHS[(self.month - 1) as usize], self.year)
    }
}

/// The device's time zone: the system's on native (jiff reads it on Windows,
/// macOS, Linux and Android).
#[cfg(not(target_arch = "wasm32"))]
fn local_zone(_ms: i64) -> jiff::tz::TimeZone {
    jiff::tz::TimeZone::system()
}

/// On the web, the browser's offset at that instant, from its `Date`. Asking
/// jiff for the zone's name would bundle the whole time zone database (about
/// 230 KB) into the page.
#[cfg(target_arch = "wasm32")]
fn local_zone(ms: i64) -> jiff::tz::TimeZone {
    // `getTimezoneOffset` is minutes *behind* UTC: -60 is UTC+1.
    let behind = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms as f64)).get_timezone_offset();
    let ahead = (-behind * 60.0) as i32;
    jiff::tz::Offset::from_seconds(ahead).map(jiff::tz::TimeZone::fixed).unwrap_or(jiff::tz::TimeZone::UTC)
}

/// JavaScript's `Number(text)`: the whole text, trimmed, as a number, 0 for
/// nothing, `NaN` for anything that is not one. `Infinity` is JS's word for
/// it; Rust's `inf` and `nan` are not, so they are `NaN` here as there.
fn js_number(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        return 0.0;
    }
    let (sign, body) = match t.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, t.strip_prefix('+').unwrap_or(t)),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(digits) = t.strip_prefix(prefix) {
            return i64::from_str_radix(digits, radix).map_or(f64::NAN, |n| n as f64);
        }
    }
    let numeric = body.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'));
    if !numeric || !body.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return f64::NAN;
    }
    body.parse::<f64>().map_or(f64::NAN, |n| sign * n)
}

/// JavaScript's `parseInt(text, radix)`: the digits that lead, after space
/// and a sign, in `radix` (a `0x` prefix means 16 when none is given).
fn js_parse_int(s: &str, radix: u32) -> f64 {
    let t = s.trim_start();
    let (sign, mut t) = match t.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, t.strip_prefix('+').unwrap_or(t)),
    };
    let mut radix = if radix == 0 { 10 } else { radix };
    if (radix == 16 || radix == 10) && (t.starts_with("0x") || t.starts_with("0X")) {
        radix = 16;
        t = &t[2..];
    }
    if !(2..=36).contains(&radix) {
        return f64::NAN;
    }
    let digits: String = t.chars().take_while(|c| c.is_digit(radix)).collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    let mut n = 0.0f64;
    for c in digits.chars() {
        n = n * radix as f64 + c.to_digit(radix).unwrap_or(0) as f64;
    }
    sign * n
}

/// JavaScript's `parseFloat(text)`: the longest number that leads, after
/// space. `parseFloat("12.5px")` is 12.5, `parseFloat("px")` is `NaN`.
fn js_parse_float(s: &str) -> f64 {
    let t = s.trim_start();
    let (sign, body) = match t.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, t.strip_prefix('+').unwrap_or(t)),
    };
    if body.starts_with("Infinity") {
        return sign * f64::INFINITY;
    }
    // Grow the candidate one character at a time and keep the longest that
    // parses, so `1e5x` is 1e5 and `1.2.3` is 1.2, as a browser reads them.
    if !body.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return f64::NAN;
    }
    let mut best = None;
    for (i, c) in body.char_indices() {
        if !(c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-')) {
            break;
        }
        if let Ok(n) = body[..i + c.len_utf8()].parse::<f64>() {
            best = Some(n);
        }
    }
    best.map_or(f64::NAN, |n| sign * n)
}


fn log_line(text: String) {
    LOGS.with(|l| l.borrow_mut().push(text.clone()));
    if ECHO.with(|e| e.get()) {
        eprintln!("rux print: {text}");
    }
}

thread_local! {
    /// What `print(…)` and `debug(…)` have said since the last drain.
    ///
    /// A sink of its own rather than a line in [`WARNINGS`], because the two are
    /// not the same kind of thing: a warning is something wrong with the
    /// document and a log is the author talking to themselves. Merging them
    /// would make the overlay's list of problems fill up with output that is
    /// working exactly as intended, and `rux check` would start failing on it.
    ///
    /// Not deduplicated, unlike warnings. A binding re-evaluated on every build
    /// repeats its warning and there is nothing to learn from the repetition,
    /// but a `print` inside a loop writing the same line ten times *is* the
    /// information.
    static LOGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Take what `print(…)` and `debug(…)` have said since the last call, emptying
/// the sink.
pub fn take_logs() -> Vec<String> {
    LOGS.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

/// The signal the router keeps the current path in. Reserved: a document that
/// declares it is warned rather than quietly overwritten.
pub const ROUTE_SIGNAL: &str = "route";

/// The signal holding what the matched route captured, as a map, so
/// `{{ params.id }}` works anywhere and not only inside the matched view.
pub const PARAMS_SIGNAL: &str = "params";

/// The signal holding the query string, parsed, as a map.
///
/// Separate from `route` rather than part of it, so `route == "/search"` keeps
/// meaning what it says once a query is present. Matching ignores it too: a
/// query is an argument to a page, not a different page.
pub const QUERY_SIGNAL: &str = "query";

/// Whether there is anywhere to go back to, and anywhere to go forward to.
/// Signals rather than functions, because what they are for is disabling a
/// button, and a button's `:class` reads signals.
pub const CAN_BACK_SIGNAL: &str = "can_go_back";
pub const CAN_FORWARD_SIGNAL: &str = "can_go_forward";

/// Every name the router provides. A script declaring one of these is warned.
pub const ROUTER_SIGNALS: [&str; 5] =
    [ROUTE_SIGNAL, PARAMS_SIGNAL, QUERY_SIGNAL, CAN_BACK_SIGNAL, CAN_FORWARD_SIGNAL];

/// Something a handler calls that cannot do what it was written to do.
///
/// Two shapes, because they are two different mistakes and collapsing them into
/// one message would repeat the defect this whole check exists to fix: a
/// message that says "`set` does not exist" about a function that plainly does
/// teaches an author to distrust the next one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallProblem {
    /// No function of this name is registered, defined by a `fn`, or built in.
    /// Nothing a row or a component instance brings into scope can add one, so
    /// this can never resolve under any state.
    NoSuchFunction(String),
    /// A signal used through the API `docs/02-spec.md` described before v0.3
    /// replaced it with ordinary assignment.
    ///
    /// Reported separately because `set` and `get` **do** exist, on arrays,
    /// maps, blobs and strings, so the name check cannot see this and a message
    /// about an unknown function would be false. What makes it safe to report
    /// is the arity: every registered `set` takes two arguments after its
    /// receiver and the map's `get` takes one, so a one-argument `set` or a
    /// no-argument `get` on a signal is the superseded API and nothing else.
    StaleSignalApi { signal: String, method: String },
    /// A `fn` this document declared, called with a number of arguments no
    /// version of it takes.
    ///
    /// Only for the document's own functions. A registered native can be
    /// overloaded on types this has no way to see, and a method call's receiver
    /// is an argument, so checking arity against the whole registry would flag
    /// working code. A `fn` in `<script>` has a parameter list that is right
    /// there in the file, and rhai dispatches it on count alone.
    WrongArgumentCount { name: String, given: usize, wanted: Vec<usize> },
}

impl CallProblem {
    /// The whole sentence, ready to follow "the `@tap` handler ".
    ///
    /// Rendered here rather than by the caller so the runtime, `rux check` and
    /// anything else that grows a use of this cannot word it three ways.
    pub fn describe(&self) -> String {
        match self {
            Self::NoSuchFunction(name) => match interp::stdlib::retired(name) {
                Some(hint) => format!("calls `{name}`, which is retired: {hint}"),
                None => format!(
                    "calls `{name}`, which does not exist, so it will do nothing at that \
                     point when it runs"
                ),
            },
            Self::WrongArgumentCount { name, given, wanted } => {
                let plural = |n: usize| if n == 1 { "argument" } else { "arguments" };
                let takes = match wanted.as_slice() {
                    [one] => format!("takes {one} {}", plural(*one)),
                    many => format!(
                        "takes {}",
                        many.iter()
                            .map(|n| format!("{n} {}", plural(*n)))
                            .collect::<Vec<_>>()
                            .join(" or ")
                    ),
                };
                format!(
                    "calls `{name}` with {given} {}, and `{name}` {takes}, so the call \
                     fails the moment it runs",
                    plural(*given)
                )
            }
            Self::StaleSignalApi { signal, method } => {
                let fix = match method.as_str() {
                    "set" => format!("assign to it instead: `{signal} = …`"),
                    _ => format!("read it by naming it instead: `{signal}`"),
                };
                format!(
                    "calls `{signal}.{method}()`, which was how signals worked before \
                     v0.3 and has not existed since. It does nothing now, in silence. \
                     {fix}"
                )
            }
        }
    }
}

/// A live script engine: Rux's interpreter holding a document's state.
pub struct Engine {
    ir: interp::Interp,
    /// The whole script as Rux's parser read it, and its text, for the type
    /// checker and the checks on names and calls. Its imported names are
    /// already linked ([`link::resolve`]).
    script: rux_syntax::ast::Script,
    source: String,
    /// What the document imports, and what its modules export.
    linking: std::rc::Rc<link::Linking>,
    /// The types its modules declare, as a type import's support types.
    module_types: Vec<(String, String, String)>,
    /// Its modules, as the build checked them.
    modules: Vec<ModuleChecked>,
    /// What compiled code for this engine is registered under: see
    /// [`aot::source_hash`].
    source_hash: u64,
    /// The text each module's and component's functions were lowered from,
    /// by linked name (`components/card`): where a task failure in one is.
    unit_sources: HashMap<String, String>,
    /// The component whose text the load-time checks are reading, by key:
    /// see [`Engine::in_scope`].
    check_scope: std::cell::RefCell<Option<String>>,
    /// Where the shared stores were when this engine last looked: see
    /// [`shared`].
    store_epoch: u64,
    /// The names each expression's text could read, by its text: `None`
    /// where it calls a function, which may read any of them. See
    /// [`names_read`].
    reads: HashMap<String, Option<std::rc::Rc<HashSet<String>>>>,
    /// The built-in names this document was not granted, with the grant each
    /// needs: what a sandboxed build found, kept so that it is this
    /// document's whichever was built last. See [`Engine::apply_terms`].
    withheld: Vec<(String, String)>,
    /// Each component's `computed`s as (name, expression), in declaration
    /// order, by the component's key. A new instance computes them as it is
    /// made: see [`Engine::init_component_with`].
    component_computeds: HashMap<String, Vec<(String, String)>>,
    /// The `<boundary>`s showing their fallback, by key, and the `Error` each
    /// caught. Here because every build is handed the engine, and the
    /// document's builds and its patches read and write the same map.
    boundaries: HashMap<String, Value>,
}

// ── Warning collection ──────────────────────────────────────────────────────

thread_local! {
    /// Expression failures raised since the last drain. Mirrors the sink in
    /// `rux-style`: the runtime drains both after a build so the dev overlay can
    /// list everything wrong with the document, not just what reached stderr.
    static WARNINGS: RefCell<Vec<Warning>> = const { RefCell::new(Vec::new()) };
}

thread_local! {
    /// The file line the expression being evaluated was written on, if the
    /// caller knew it.
    ///
    /// The same arrangement `rux-style` uses for stylesheet warnings, and
    /// deliberately the same shape, so that knowing how one works is knowing how
    /// both do. It is a thread-local rather than a parameter because the path
    /// from "build this element" to "this expression failed" runs through
    /// expression evaluation, dependency tracking and `r-for` expansion, none of
    /// which has any other reason to know what a file is.
    static AT_LINE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Run `f` with any warning it raises attributed to `line`.
///
/// Restores whatever was set before rather than clearing, so nesting unwinds
/// correctly: an `r-for` row's `{{ }}` is evaluated inside the element that
/// carries the loop, and the inner position must not outlive the inner call.
pub fn located<T>(line: Option<usize>, f: impl FnOnce() -> T) -> T {
    let previous = AT_LINE.with(|l| l.replace(line));
    let out = f();
    AT_LINE.with(|l| l.set(previous));
    out
}

thread_local! {
    /// The file the thing being built came from, when it is not the document.
    ///
    /// Set while an imported component's subtree is built, so a warning raised
    /// in there names the component's file. Coarser than [`AT_LINE`] on purpose:
    /// a line changes per attribute, a file changes only at a component
    /// boundary, so they are two scopes rather than one pair.
    static IN_FILE: RefCell<Option<std::path::PathBuf>> = const { RefCell::new(None) };
}

/// Run `f` with any warning it raises attributed to `file`.
///
/// Restores what was set before rather than clearing, so a component that uses
/// another component unwinds to the outer one rather than to the document.
pub fn in_file<T>(file: Option<std::path::PathBuf>, f: impl FnOnce() -> T) -> T {
    let previous = IN_FILE.with(|c| c.replace(file));
    let out = f();
    IN_FILE.with(|c| c.replace(previous));
    out
}

thread_local! {
    /// Whether this document is a **fragment**: a component, whose surroundings
    /// are supplied by whoever uses it, rather than a page that stands alone.
    ///
    /// Two things reach a component from outside, and neither is declared
    /// anywhere in its own file:
    ///
    /// - **Props.** A component reads `{{ label }}` with nothing saying `label`
    ///   is expected, so a checker reading that file alone cannot tell a prop
    ///   from a typo.
    /// - **Functions.** Only `fn` definitions are shared into the one engine,
    ///   so a component's `@tap="bump_it(2)"` legitimately calls a `fn` its
    ///   parent declared and it has never heard of.
    ///
    /// So a fragment read on its own is an incomplete program, and the things
    /// it appears to be missing are exactly the things a caller provides. A page
    /// (`<screen>` root) has no caller, so what is missing there is missing.
    /// Severity follows that, and only severity: both are still reported.
    ///
    /// This is inference standing in for a declaration. `rux new` scaffolds a
    /// component that reads two props, so escalating everywhere made the tool
    /// ship a project failing its own `rux check`, which is how the rule was
    /// found. A way to declare a prop would make the question answerable
    /// instead; it is scheduled, not built.
    static IS_FRAGMENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// The built-in names the document built last was not granted, as the
    /// name it would read and the grant that gives it. Markup reads `window`
    /// and `app` where the script's scan cannot see, so a read of one is
    /// found only when it runs; this lets it say who grants it instead of
    /// "not defined". The document built last sets it, and
    /// [`Engine::apply_terms`] sets it again for another.
    static WITHHELD: std::cell::RefCell<Vec<(String, String)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The grant `name` needs, if the document built last was not given it.
fn withheld(name: &str) -> Option<String> {
    WITHHELD.with(|w| w.borrow().iter().find(|(n, _)| n == name).map(|(_, g)| g.clone()))
}

/// Say whether this document is a fragment. See [`IS_FRAGMENT`].
///
/// Set once per load, from the document's root element. `rux-runtime` owns the
/// page/fragment distinction because it is the layer that has the template.
pub fn set_is_fragment(yes: bool) {
    IS_FRAGMENT.with(|c| c.set(yes));
}

/// Whether what this document is missing might be supplied by a caller.
///
/// Read by the runtime to decide whether an unresolvable call is an error or a
/// warning, the same question [`level_for`] answers for an undefined name.
pub fn is_fragment() -> bool {
    IS_FRAGMENT.with(std::cell::Cell::get)
}

thread_local! {
    /// The props the file being loaded declares with `prop` and gives no
    /// default. Read on its own, a component has no caller to pass them, so
    /// reading one fails, and that failure is the caller's to owe rather than
    /// this file's mistake. Only consulted in a fragment.
    static DECLARED_PROPS: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

/// What a file with no `<template>` declares besides types: the first thing in
/// its script that is not a `type`, as a short description, or `None` when
/// there is nothing else. Such a file exists for other files to `use` its
/// types, so a function or a statement in it would never run.
///
/// A script that does not compile answers `None`: the load reports that error
/// in its own words, and a second one here would only repeat it.
pub fn declares_besides_types(script: &str) -> Option<&'static str> {
    use rux_syntax::ast::StmtKind as S;
    let parsed = rux_syntax::parse(script, rux_syntax::Options::default()).ok()?;
    let stmts = || parsed.stmts.iter().filter(|s| !matches!(s.kind, S::Type { .. } | S::Import(_) | S::Empty));
    if stmts().any(|s| matches!(s.kind, S::Fn(_))) {
        Some("a function")
    } else if stmts().next().is_some() {
        Some("a statement")
    } else {
        None
    }
}

/// Record the props this document declares. See [`DECLARED_PROPS`].
pub fn set_declared_props(names: impl IntoIterator<Item = String>) {
    DECLARED_PROPS.with(|p| *p.borrow_mut() = names.into_iter().collect());
}

/// Whether a failure is only a declared prop that nobody passed, which a
/// fragment read on its own always has.
fn is_owed_prop(rhai_message: &str) -> bool {
    let Some(rest) = rhai_message.strip_prefix("Variable not found:") else { return false };
    let name: String =
        rest.trim_start().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    is_fragment() && DECLARED_PROPS.with(|p| p.borrow().contains(&name))
}

/// Whether a failed expression is definitely wrong or only probably.
///
/// Always an error. A component read on its own owes its *declared* props to
/// its caller ([`is_owed_prop`] filters those out before this is asked), and a
/// caller can pass nothing else, so any other undefined name is a mistake in a
/// component as much as in a page. A call to nothing, a syntax error and a bad
/// index are wrong wherever they are written too.
fn level_for(_rhai_message: &str) -> rux_reactive::Level {
    rux_reactive::Level::Error
}

fn warn(message: String) {
    raise(message, rux_reactive::Level::Warning);
}

/// Raise something that is definitely wrong rather than merely dead.
///
/// An expression that cannot compile, or that fails with every local in scope,
/// is not "ignored" the way an unhonored CSS property is: it is a binding that
/// can never show anything. `rux check` exits non-zero for these, and it used
/// to call such a document clean.
fn error(message: String) {
    raise(message, rux_reactive::Level::Error);
}

thread_local! {
    /// How many times anything was raised, whether or not the sink kept it.
    /// Part of [`effects`].
    static RAISED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A number that moves whenever evaluation does anything besides produce a
/// value: raises a warning, prints, emits, navigates, starts or stops a timer,
/// or acts on an element. Equal before and after an evaluation means it had
/// no effect beyond its result, so reusing that result instead of evaluating
/// again loses nothing.
pub fn effects() -> u64 {
    let len = |n: usize| n as u64;
    RAISED.with(std::cell::Cell::get)
        + LOGS.with(|l| len(l.borrow().len()))
        + EMISSIONS.with(|e| len(e.borrow().len()))
        + NAVIGATIONS.with(|n| len(n.borrow().len()))
        + TIMER_REQUESTS.with(|t| len(t.borrow().len()))
        + ELEMENT_ACTIONS.with(|a| len(a.borrow().len()))
        + CLOSES.with(|c| len(c.get()))
}

/// Run `f` and then drop whatever it added to the queues [`effects`] counts,
/// for evaluating something a second time purely to check the first.
pub fn without_effects<T>(f: impl FnOnce() -> T) -> T {
    let lens = (
        WARNINGS.with(|w| w.borrow().len()),
        LOGS.with(|l| l.borrow().len()),
        EMISSIONS.with(|e| e.borrow().len()),
        NAVIGATIONS.with(|n| n.borrow().len()),
        TIMER_REQUESTS.with(|t| t.borrow().len()),
        ELEMENT_ACTIONS.with(|a| a.borrow().len()),
        CLOSES.with(std::cell::Cell::get),
    );
    let out = f();
    CLOSES.with(|c| c.set(lens.6));
    WARNINGS.with(|w| w.borrow_mut().truncate(lens.0));
    LOGS.with(|l| l.borrow_mut().truncate(lens.1));
    EMISSIONS.with(|e| e.borrow_mut().truncate(lens.2));
    NAVIGATIONS.with(|n| n.borrow_mut().truncate(lens.3));
    TIMER_REQUESTS.with(|t| t.borrow_mut().truncate(lens.4));
    ELEMENT_ACTIONS.with(|a| a.borrow_mut().truncate(lens.5));
    out
}

thread_local! {
    /// How many failures there have been, for a caller with no frame of its
    /// own (a patch, a handler's dispatch) to tell "this run failed" by a
    /// number that moved.
    static FAULTS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The latest failure, as the `Error` a `catch e` would bind.
    static LAST_FAULT: RefCell<Option<Value>> = const { RefCell::new(None) };
    /// One slot per `<boundary>` being built, innermost last: the first failure
    /// inside it.
    static BOUNDARY_FRAMES: RefCell<Vec<Option<Value>>> = const { RefCell::new(Vec::new()) };
    /// `retry()` calls since they were last taken.
    static RETRIES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Start a frame for the failures of what is built next: a `<boundary>`'s
/// children. Paired with [`pop_boundary`].
pub fn push_boundary() {
    BOUNDARY_FRAMES.with(|f| f.borrow_mut().push(None));
}

/// End the innermost frame and hand back the first failure inside it, as the
/// `Error` a `catch e` would bind: `{ message, kind, ...fields }`.
pub fn pop_boundary() -> Option<Value> {
    BOUNDARY_FRAMES.with(|f| f.borrow_mut().pop()).flatten()
}

/// How many failures there have been. Equal before and after a run means it
/// did not fail.
pub fn faults() -> u64 {
    FAULTS.with(std::cell::Cell::get)
}

/// The latest failure, as the `Error` a `catch e` would bind.
pub fn last_fault() -> Option<Value> {
    LAST_FAULT.with(|l| l.borrow().clone())
}

/// How many times `retry()` ran since the last call; the runtime reads it
/// after a handler and rebuilds the boundary the handler sat in.
pub fn take_retries() -> u64 {
    RETRIES.with(|r| r.replace(0))
}

/// What a failure is to a boundary: the `Error` `catch e` would bind for it.
fn fault_value(f: &interp::Fault) -> Value {
    interp::Interp::caught_pub(f).to_value()
}

/// Keep a failure for the boundary being built (the innermost only: one
/// inside another's fallback belongs to the next out) and count it.
fn note_fault(error: Value) {
    FAULTS.with(|c| c.set(c.get() + 1));
    BOUNDARY_FRAMES.with(|f| {
        if let Some(top) = f.borrow_mut().last_mut() {
            top.get_or_insert_with(|| error.clone());
        }
    });
    LAST_FAULT.with(|l| *l.borrow_mut() = Some(error));
}

fn raise(message: String, level: rux_reactive::Level) {
    RAISED.with(|r| r.set(r.get() + 1));
    let at = AT_LINE.with(|l| l.get());
    let file = IN_FILE.with(|c| c.borrow().clone());
    WARNINGS.with(|w| {
        let mut w = w.borrow_mut();
        // A binding is re-evaluated on every build, and an `r-for` evaluates the
        // same expression once per row, so the same failure arrives many times.
        // Deduped by message *and* line, as the cascade's sink is: the same
        // mistake on two lines is two places to go and fix, and an editor wants
        // a squiggle on each.
        if !w.iter().any(|existing: &Warning| {
            existing.message == message && existing.line == at && existing.file == file
        }) {
            if ECHO.with(|e| e.get()) {
                eprintln!("rux: {message}");
            }
            let warning = Warning::maybe_at(message, at).in_file(file);
            w.push(if level == rux_reactive::Level::Error { warning.as_error() } else { warning });
        }
    });
}

thread_local! {
    /// Whether to mirror each warning to stderr as it happens.
    ///
    /// On for anyone running the window, where stderr is the only place a
    /// warning could go before the overlay existed. Off for a tool that drains
    /// the sink and formats it itself: printing each warning twice, once as
    /// prose and once as a diagnostic, is what makes machine-readable output
    /// unpipeable.
    static ECHO: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Stop (or resume) mirroring warnings to stderr.
///
/// On by default, which suits anyone running the window, where stderr was the
/// only place a warning could go before the overlay existed. A tool that drains
/// the sink and formats the warnings itself turns it off: printing each one
/// twice, once as prose and once as a diagnostic, is what makes machine-readable
/// output unpipeable.
pub fn set_stderr_echo(on: bool) {
    ECHO.with(|e| e.set(on));
}

/// How many failures the sink holds, to ask about what came after.
pub fn warning_count() -> usize {
    WARNINGS.with(|w| w.borrow().len())
}

/// Drop, from what was raised since the sink held `since`, the failures that
/// say a field is missing from a value: for a value whose fields only the
/// running program knows.
pub fn drop_missing_fields_since(since: usize) {
    WARNINGS.with(|w| {
        let mut w = w.borrow_mut();
        let since = since.min(w.len());
        let tail = w.split_off(since);
        w.extend(
            tail.into_iter()
                .filter(|x| !(x.message.contains(": there is no `") && x.message.contains("` on that value"))),
        );
    });
}

/// Take the expression failures raised since the last call, emptying the sink.
pub fn take_warnings() -> Vec<Warning> {
    WARNINGS.with(|w| std::mem::take(&mut *w.borrow_mut()))
}

/// Raise a script warning from outside the engine.
///
/// The runtime, not the engine, decides who receives an emitted event and how
/// far a chain of them may run, so it is the only layer that can notice an
/// event with nowhere to go. The warning belongs in this sink anyway: to the
/// overlay and to `rux check` it is one more thing wrong with the script, and
/// a second sink would let those two disagree about what was said.
pub fn warn_script(message: impl Into<String>) {
    warn(message.into());
}

/// Raise a script *error* from outside the engine: something definitely wrong
/// rather than merely dead. See [`rux_reactive::Level`].
pub fn error_script(message: impl Into<String>) {
    error(message.into());
}

thread_local! {
    /// Events raised by `emit` since the last drain, in the order they were
    /// raised. A sink rather than a return value because an emission can happen
    /// anywhere inside a handler, including several levels down a script
    /// function, and the handler's own result is already spoken for.
    static EMISSIONS: RefCell<Vec<(String, Option<Value>)>> = const { RefCell::new(Vec::new()) };
}

/// Take the events emitted since the last call, emptying the sink.
pub fn take_emissions() -> Vec<(String, Option<Value>)> {
    EMISSIONS.with(|e| std::mem::take(&mut *e.borrow_mut()))
}

/// What a script asked of the timers.
///
/// The body travels as **text**, like every other piece of Rux that runs later:
/// an `@tap`, a lifecycle hook, a component listener. A callable would read
/// better and would not work, because a closure called after the fact writes to
/// its own captured copies and cannot move a signal, which for an interval is
/// the entire point of having one.
#[derive(Clone, Debug, PartialEq)]
pub enum TimerRequest {
    Start { id: f64, ms: f64, body: String },
    /// `clearInterval(id)`. An id that names nothing is ignored: clearing a
    /// timer twice, or clearing one whose instance has already taken it away,
    /// is ordinary rather than a mistake.
    Cancel(f64),
}

thread_local! {
    static TIMER_REQUESTS: RefCell<Vec<TimerRequest>> = const { RefCell::new(Vec::new()) };
    /// Handed out in order. Never reused, so a stale handle held by a script
    /// cannot come to name somebody else's timer later.
    static NEXT_TIMER_ID: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
}

/// Ask for a timer running `body` every `ms`, and hand back its id at once.
pub(crate) fn start_interval(ms: f64, body: String) -> f64 {
    let id = NEXT_TIMER_ID.with(|n| {
        let id = n.get();
        n.set(id + 1.0);
        id
    });
    TIMER_REQUESTS.with(|t| t.borrow_mut().push(TimerRequest::Start { id, ms, body }));
    id
}

/// Take the timer starts and cancels asked for since the last call.
pub fn take_timer_requests() -> Vec<TimerRequest> {
    TIMER_REQUESTS.with(|t| std::mem::take(&mut *t.borrow_mut()))
}

/// One navigation asked for by a script: where to go, or which way along the
/// history that has already been walked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Nav {
    To(String),
    /// Go there *instead of* here: the current entry is overwritten rather than
    /// added to, so Back skips the page that redirected.
    Replace(String),
    Back,
    Forward,
}

thread_local! {
    /// Navigations asked for since the last drain, in order. A sink for the same
    /// reason as [`EMISSIONS`]: `navigate` can be called from anywhere inside a
    /// handler, and what it means (move the route, push history) belongs to the
    /// runtime rather than to the script tier.
    static NAVIGATIONS: RefCell<Vec<Nav>> = const { RefCell::new(Vec::new()) };
}

/// Take the navigations asked for since the last call, emptying the sink.
pub fn take_navigations() -> Vec<Nav> {
    NAVIGATIONS.with(|n| std::mem::take(&mut *n.borrow_mut()))
}

thread_local! {
    /// How many times `close()` was called since the last drain. A sink for
    /// the reason [`NAVIGATIONS`] is one: closing the app belongs to the shell,
    /// which no script can reach. A count rather than a flag only so that
    /// [`effects`] sees it move.
    static CLOSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The function a `@key` body is wrapped in, so the runtime can see what it
/// answered without a second way to run a handler. Not for authors.
pub const ANSWER_FN: &str = "__rux_answer";

thread_local! {
    /// Whether the last [`ANSWER_FN`] call was handed `false`.
    static ANSWERED_FALSE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the handler just run answered `false`, emptying the answer.
pub fn take_answered_false() -> bool {
    ANSWERED_FALSE.with(|a| a.replace(false))
}

/// Whether `close()` was called since the last call, emptying the sink.
pub fn take_close_request() -> bool {
    CLOSES.with(|c| c.replace(0)) > 0
}

/// Something a handler asked to happen to an element.
///
/// None of these edits the tree, which is why they can exist at all: they move
/// host state (what has focus, where a scroller is scrolled to) and the next
/// build reproduces the tree exactly as before.
#[derive(Clone, Debug, PartialEq)]
pub enum ElementAction {
    /// Put the caret in this element, if it is an input. The path is where the
    /// element stood when it was found; the field, when it is one, is how to
    /// find it again if the handler moved it.
    Focus(Vec<usize>, Option<FieldId>),
    /// Drop focus entirely. Takes no element: there is only one focused thing,
    /// and asking a *particular* element to blur when it is not the focused one
    /// would either do nothing or steal focus from elsewhere, both surprising.
    Blur,
    /// Scroll whatever scroller contains this element until it is visible.
    ScrollIntoView(Vec<usize>),
    /// Scroll this element, which is the scroller, by `(dx, dy)` logical px.
    /// An element that does not scroll scrolls the one it is in.
    ScrollBy(Vec<usize>, f32, f32),
    /// Scroll this element, which is the scroller, to `(x, y)` logical px from
    /// its start; `true` glides there instead of jumping.
    ScrollTo(Vec<usize>, f32, f32, bool),
    /// Press this element as a finger would.
    ///
    /// Deliberately the *whole* gesture rather than "run its `@tap` body": a
    /// real press also follows a link, toggles a checkbox, opens a select,
    /// moves keyboard focus and puts the caret in a text input, and a script
    /// that has to remember which of those to do separately is a script that
    /// will get it wrong. The shell resolves it against the element's box and
    /// runs the same dispatch a pointer does.
    Tap(Vec<usize>),
    /// Submit the `role="form"` at this tree path: check its fields, then run
    /// its `@submit` or its `@invalid`. Asked for by a `<button type="submit">`,
    /// whose tap the build ends with a call to [`SUBMIT_FN`].
    Submit(Vec<usize>),
    /// Play the `<audio>` at this tree path, as its own play button would.
    /// The shell holds the sound, so it is the shell that plays it.
    Play(Vec<usize>),
    /// Pause the `<audio>` at this tree path.
    Pause(Vec<usize>),
    /// What an `<audio>`'s own play button asks, by the element's key
    /// ([`MEDIA_ASK_FN`]): asked rather than done, since a sound not loaded
    /// yet (`preload="none"`) has nothing to call.
    Media(String, MediaAsk),
    /// Select characters `start..end` of this text field, the caret at `end`,
    /// and give it focus (`setSelectionRange`).
    Select(Vec<usize>, usize, usize),
    /// Replace this text field's selection with the text, as typing it would
    /// (`insertText`): the field's undo takes it as a step, `@input` runs, and
    /// the caret ends after it.
    Insert(Vec<usize>, String),
    /// Forget this text field's undo and redo (`clearHistory`), so an app
    /// keeping its own undo can drop the field's steps (Tracer's AW-050).
    ClearHistory(Vec<usize>),
}

/// What is asked of an `<audio>`'s sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaAsk {
    Play,
    Pause,
    /// Play it if it is paused, else pause it: its play button.
    Toggle,
    /// A `<video>` into fullscreen, or out of it: its fullscreen button.
    Fullscreen,
}

/// The function an `<audio>`'s drawn controls read its sound through, by the
/// element's key: its `Sound`, or `none` while it loads or when it could not
/// be. Not for authors.
pub const MEDIA_FN: &str = "__rux_media";

/// The function an `<audio>`'s play button calls, with the element's key and
/// `"toggle"` (or `"play"`, `"pause"`). Not for authors.
pub const MEDIA_ASK_FN: &str = "__rux_media_ask";

/// The function a submit button's tap calls, with its form's tree path
/// written as `"0.2.1"`. Not for authors: a form is submitted by a
/// `type="submit"` button or by Enter in its last field.
pub const SUBMIT_FN: &str = "__rux_submit";

thread_local! {
    /// Element actions asked for since the last drain, in order.
    ///
    /// A sink for exactly the reason [`EMISSIONS`] and [`NAVIGATIONS`] are: what
    /// focusing something *means* (which input, which row, where the caret
    /// lands) belongs to the runtime and the shell, and a script function
    /// cannot reach either. This is the fourth use of that idiom rather than a
    /// new mechanism.
    static ELEMENT_ACTIONS: RefCell<Vec<ElementAction>> = const { RefCell::new(Vec::new()) };
}

/// Take the element actions asked for since the last call, emptying the sink.
pub fn take_element_actions() -> Vec<ElementAction> {
    ELEMENT_ACTIONS.with(|a| std::mem::take(&mut *a.borrow_mut()))
}

thread_local! {
    /// Named routes, as `(name, pattern)` in the order written, so `path_for`
    /// can build a path from a name and some parameters.
    ///
    /// A sink like the others, and for the same reason: `path_for` is a plain
    /// rhai function registered once on the engine, and it has no way to reach
    /// the document's template from inside a call.
    static ROUTES: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

/// Tell the script tier what the document's named routes are. Replaces the
/// previous set, since a reload may have changed them.
pub fn set_routes(routes: Vec<(String, String)>) {
    ROUTES.with(|r| *r.borrow_mut() = routes);
}

/// Build a path from a named route and a map of values.
///
/// Values matching a `:name` segment fill it. Anything left over becomes a
/// query string, which is what makes this usable for a route that takes no path
/// parameters at all (`path_for("search", #{ q: "rust" })`).
///
/// Every failure is warned about and then produces a path that visibly does not
/// work, rather than one that quietly goes somewhere plausible: landing on the
/// fallback page is a bug you can see, and landing on the wrong record is not.
fn build_named_path(name: &str, values: &[(String, Value)]) -> String {
    let pattern = ROUTES.with(|r| {
        r.borrow().iter().find(|(n, _)| n == name).map(|(_, p)| p.clone())
    });
    let Some(pattern) = pattern else {
        warn(format!(
            "`path_for(\"{name}\", …)` names a route that does not exist; add `name=\"{name}\"` \
             to the <route> it means"
        ));
        return name.to_string();
    };

    let mut used: Vec<&str> = Vec::new();
    let mut path = String::new();
    for segment in pattern.split('/').filter(|s| !s.is_empty()) {
        path.push('/');
        match segment.strip_prefix(':') {
            Some(param) => match values.iter().find(|(k, _)| k == param) {
                Some((key, value)) => {
                    used.push(key.as_str());
                    path.push_str(&encode(&value.to_display()));
                }
                None => {
                    warn(format!(
                        "`path_for(\"{name}\", …)` was not given `{param}`, which the route \
                         `{pattern}` needs"
                    ));
                    path.push_str(segment);
                }
            },
            None => path.push_str(segment),
        }
    }
    if path.is_empty() {
        path.push('/');
    }

    // Whatever the pattern did not take is a query. Order is the caller's, so
    // the same call always produces the same URL.
    let query: Vec<String> = values
        .iter()
        .filter(|(k, _)| !used.contains(&k.as_str()))
        .map(|(k, v)| format!("{}={}", encode(k), encode(&v.to_display())))
        .collect();
    if query.is_empty() {
        path
    } else {
        format!("{path}?{}", query.join("&"))
    }
}

/// Split a location into its path and its query string.
pub fn split_query(location: &str) -> (&str, &str) {
    match location.split_once('?') {
        Some((path, query)) => (path, query),
        None => (location, ""),
    }
}

/// Parse `a=1&b=two` into pairs, undoing percent-encoding.
///
/// A key with no `=` is present with an empty value, which is how a flag in a
/// URL (`?debug`) reads, and a repeated key keeps the first: a map has one slot
/// per name, and the alternative (a list, sometimes) would make every read of
/// every query parameter check which it got.
pub fn parse_query(query: &str) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = Vec::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        let key = decode(key);
        if key.is_empty() || out.iter().any(|(k, _)| *k == key) {
            continue;
        }
        out.push((key, Value::Text(decode(value))));
    }
    out
}

/// Percent-decode, treating `+` as a space the way a query string does.
///
/// Public because a path parameter has to come back out of a URL as whatever
/// went in: `path_for` escapes a `/` in an id, and the route that captures it
/// has to undo that, or the view is handed `a%2Fb` and shows it to somebody.
pub fn percent_decode(s: &str) -> String {
    decode(s)
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                match u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    Ok(byte) => {
                        out.push(byte);
                        i += 2;
                    }
                    // Not an escape after all, so it is a literal `%`.
                    Err(_) => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        i += 1;
    }
    // A URL can carry any bytes; only valid UTF-8 can come back out as text.
    String::from_utf8_lossy(&out).into_owned()
}

/// Percent-encode everything that is not unreserved, so a value carrying a `/`,
/// an `&` or a space survives being put in a URL and read back.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// `src` without the `let __name = "...";` locals the runtime writes in front of
/// a handler (which boundary it was written in, which one a `retry()` is for):
/// they are plumbing, and an author reading "handler failed" wants the call.
fn without_plumbing(src: &str) -> &str {
    let mut src = src.trim_start();
    while let Some(rest) = src.strip_prefix("let __") {
        let Some(quote) = rest.find("= \"") else { break };
        let mut chars = rest[quote + 3..].char_indices();
        let mut end = None;
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => {
                    end = Some(quote + 3 + i + 1);
                    break;
                }
                _ => {}
            }
        }
        let Some(end) = end else { break };
        let Some(after) = rest[end..].trim_start().strip_prefix(';') else { break };
        src = after.trim_start();
    }
    src
}

/// Collapse an expression to one short line for a message, a handler can be a
/// multi-line block, and the overlay has one line to spend on it.
fn trim_expr(src: &str) -> String {
    let flat: String = without_plumbing(src).split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 60 {
        format!("{}…", flat.chars().take(60).collect::<String>())
    } else {
        flat
    }
}

/// Turn a rhai error into the sentence a Rux author should read: drop the
/// position that would point at the wrong place, then say it in Rux's terms.
///
/// One function so the two steps cannot be applied in only one of the six places
/// an expression can fail.
fn explain(message: &str) -> String {
    rux_phrasing(&strip_rhai_position(message))
}

/// Say what went wrong in Rux's vocabulary rather than rhai's.
///
/// The script tier is an implementation detail. Someone writing a `.rux` file
/// has been told they are writing Rux, and every message they see should be
/// about the thing they wrote: a binding, a signal, a handler. "Property not
/// found: nmae" is rhai talking to a rhai user about a rhai object map, and it
/// answers none of the questions the person reading it actually has, which are
/// what to change and where.
///
/// Only the failures people actually hit are translated. Anything unrecognised
/// passes through unchanged, because a slightly foreign message is much better
/// than a confidently wrong one, and this list will always be incomplete.
///
/// The advice matters as much as the wording. Each rewrite says what to do next,
/// since these are all failures with exactly one sensible fix.
fn rux_phrasing(message: &str) -> String {
    if let Some(budget) = message.strip_prefix("Too many operations: more than ") {
        // The budget the run had: the default's, or a sandbox's own.
        let steps = budget.trim().parse::<u64>().unwrap_or(MAX_OPERATIONS);
        return format!(
            "stopped after {steps} steps without finishing; a loop that \
             never ends, or work too big for one handler"
        );
    }
    // `user.nmae` where the map has no `nmae`. The most common failure in the
    // language now that strict bindings raise instead of yielding `()`, so it
    // gets the fullest advice, including the escape hatch, which is not
    // guessable: rhai's `?.` does not guard a missing property.
    if let Some(name) = message.strip_prefix("Property not found: ") {
        let name = name.trim();
        return format!(
            "there is no `{name}` on that value; check the spelling, or write \
             `\"{name}\" in …` if it is legitimately sometimes absent"
        );
    }
    // A name that was never declared. Almost always a signal the author meant to
    // create, or a loop variable used outside its `r-for`.
    if let Some(name) = message.strip_prefix("Variable not found: ") {
        let name = name.trim();
        if let Some(grant) = withheld(name) {
            return sandbox::not_granted(&grant);
        }
        // In a component the likelier miss is a prop nobody declared.
        if is_fragment() {
            return format!(
                "`{name}` is not defined; if the caller passes it, declare it in <script> \
                 as `prop {name};`, otherwise as `let {name} = signal(…)`, or check the spelling"
            );
        }
        return format!(
            "`{name}` is not defined; declare it in <script> as \
             `let {name} = signal(…)`, or check the spelling"
        );
    }
    // rhai reports the argument *types* it looked for, which name rhai's types
    // (`i64`, `ImmutableString`) rather than anything a Rux author has heard of.
    // The count is the useful part of that, so it is the part kept.
    if let Some(rest) = message.strip_prefix("Function not found: ") {
        let rest = rest.trim();
        let (name, args) = match rest.split_once(" (") {
            Some((name, args)) => {
                let args = args.trim_end_matches(')');
                let count = if args.trim().is_empty() {
                    0
                } else {
                    args.split(',').count()
                };
                (name, Some(count))
            }
            None => (rest, None),
        };
        if let Some(hint) = interp::stdlib::retired_free(name) {
            return format!("`{name}` is retired: {hint}");
        }
        if let Some(grant) = withheld(name) {
            return sandbox::not_granted(&grant);
        }
        return match args {
            Some(1) => format!("there is no function `{name}` taking 1 argument"),
            Some(n) => format!("there is no function `{name}` taking {n} arguments"),
            None => format!("there is no function `{name}`"),
        };
    }
    // Reserved words are a real trap, because the good ones are exactly the
    // names someone would pick: `null`, `this`, `new`.
    if let Some(rest) = message.strip_suffix(" is a reserved keyword") {
        let name = rest.trim().trim_matches('\'');
        return format!("`{name}` is a reserved word, so it cannot be used as a name here");
    }
    message.to_string()
}

/// Strip rhai's own `(line N, position M)` suffix from an error message.
///
/// Every `{{ }}` and `@tap` is compiled as its own small script, so rhai's line
/// is **always 1** and its position counts characters inside the expression, not
/// inside the file. Printed beside a file name in the overlay or in `rux check`,
/// it reads as a location in the document and is not one: the reader is sent
/// confidently to line 1. That is the same failure this project removed from CSS
/// warnings, so it does not belong here either.
///
/// Nothing is lost by dropping it. The expression is already quoted in the
/// message, and a position within a string the reader can see is not worth the
/// cost of looking like a file position.
fn strip_rhai_position(message: &str) -> String {
    let trimmed = message.trim_end();
    // Only the exact trailing shape is removed, so a message that merely ends
    // in a parenthesis keeps it.
    let Some(open) = trimmed.rfind(" (line ") else {
        return trimmed.to_string();
    };
    let Some(inner) = trimmed[open + 1..].strip_prefix('(') else {
        return trimmed.to_string();
    };
    let Some(inner) = inner.strip_suffix(')') else {
        return trimmed.to_string();
    };
    let Some(rest) = inner.strip_prefix("line ") else {
        return trimmed.to_string();
    };
    let Some((line, position)) = rest.split_once(", position ") else {
        return trimmed.to_string();
    };
    let numeric = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if numeric(line) && numeric(position) {
        trimmed[..open].trim_end().to_string()
    } else {
        trimmed.to_string()
    }
}

/// An `async fn` that failed after its caller had gone on, with nothing to
/// catch the error. See [`Engine::take_task_failures`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskFailure {
    pub message: String,
    /// Where, 1-based: the statement that failed, in the engine's script, or
    /// in `unit`'s when it is set.
    pub line: Option<usize>,
    /// The module or component (`components/card`) whose function failed,
    /// when it was not the document's own. `line` is in its text, which the
    /// runtime keeps line for line with its file.
    pub unit: Option<String>,
}

/// How a failure is worded: what the thing that failed is called.
#[derive(Clone, Copy)]
enum Said {
    /// A binding or anything run for its value: "expression `…` failed".
    Expression,
    /// A component's handler: "handler `…` failed", as a warning.
    Handler,
}

impl Engine {
    fn new(
        ir: interp::Interp,
        script: rux_syntax::ast::Script,
        source: &str,
    ) -> Engine {
        Engine {
            ir,
            script,
            source: source.to_string(),
            linking: Default::default(),
            module_types: Vec::new(),
            modules: Vec::new(),
            unit_sources: HashMap::new(),
            source_hash: 0,
            check_scope: std::cell::RefCell::new(None),
            store_epoch: 0,
            reads: HashMap::new(),
            withheld: WITHHELD.with(|w| w.borrow().clone()),
            component_computeds: HashMap::new(),
            boundaries: HashMap::new(),
        }
    }

    /// Make this document's withheld built-ins the ones a "not defined" is
    /// phrased against, as the build of it did. A process that holds more than
    /// one document calls this before it runs one.
    pub fn apply_terms(&self) {
        WITHHELD.with(|w| *w.borrow_mut() = self.withheld.clone());
    }

    /// The error a `<boundary>` caught, when it is showing its fallback.
    pub fn boundary_error(&self, key: &str) -> Option<&Value> {
        self.boundaries.get(key)
    }

    /// Open a frame for the failures of a binding written inside `boundary`,
    /// when it is one that has not failed. Whether one was opened, which
    /// [`pop_boundary`] closes.
    pub fn boundary_open(&self, boundary: Option<&str>) -> bool {
        let open = boundary.is_some_and(|k| self.boundary_error(k).is_none());
        if open {
            push_boundary();
        }
        open
    }

    /// A `<boundary>` caught `error`: it shows its fallback from the next
    /// build on. The first failure stands until a retry.
    pub fn fail_boundary(&mut self, key: &str, error: Value) {
        self.boundaries.entry(key.to_string()).or_insert(error);
    }

    /// A `<boundary>` is to try its children again. Whether it was showing its
    /// fallback.
    pub fn retry_boundary(&mut self, key: &str) -> bool {
        self.boundaries.remove(key).is_some()
    }

    /// The keys of the boundaries showing a fallback.
    pub fn failed_boundaries(&self) -> Vec<String> {
        self.boundaries.keys().cloned().collect()
    }

    /// Record a component's `computed`s, as (name, expression) in declaration
    /// order, for [`Engine::init_component_with`].
    pub fn set_component_computeds(&mut self, key: &str, computeds: Vec<(String, String)>) {
        self.component_computeds.insert(key.to_string(), computeds);
    }

    /// [`Engine::init_component`], then each of the component's `computed`s
    /// worked out from the new state and the `props` the caller handed in.
    ///
    /// The script starts a computed as a placeholder, since it runs without the
    /// document's signals. Left as one until the mount refresh, a child built
    /// from it in the same pass is handed the placeholder: a typed prop
    /// rejects it, and the child reads a prop that is not there.
    pub fn init_component_with(&mut self, key: &str, script: &str, props: &[(String, Value)]) -> Vec<(String, Value)> {
        let mut state = self.init_component(key, script);
        let Some(list) = self.component_computeds.get(key).cloned() else { return state };
        let mut locals = state.clone();
        locals.extend(props.iter().cloned());
        for (name, expr) in list {
            let Some(value) = self.eval_value(&expr, &locals) else { continue };
            if let Some(slot) = state.iter_mut().find(|(n, _)| *n == name) {
                slot.1 = value.clone();
            }
            if let Some(local) = locals.iter_mut().find(|(n, _)| *n == name) {
                local.1 = value;
            }
        }
        state
    }

    /// The component `key`'s `computed`s, as [`Engine::set_component_computeds`]
    /// recorded them.
    pub fn component_computeds(&self, key: &str) -> &[(String, String)] {
        self.component_computeds.get(key).map_or(&[], Vec::as_slice)
    }

    /// Run `f` with the load-time checks ([`Engine::check_syntax`],
    /// [`Engine::unknown_calls`]) reading text as the component `key`'s: its
    /// functions by their own names, its imports.
    pub fn in_scope<T>(&self, key: Option<&str>, f: impl FnOnce() -> T) -> T {
        let saved = self.check_scope.replace(key.map(str::to_string));
        let out = f();
        *self.check_scope.borrow_mut() = saved;
        out
    }

    /// A component instance's first state: its script's top level run in the
    /// component's scope, and [`SCOPE_LOCAL`], which keeps every later run
    /// with this state in it.
    pub fn init_component(&mut self, key: &str, script: &str) -> Vec<(String, Value)> {
        match self.ir.run_instance_init(script, key) {
            Err(e) => {
                note_fault(fault_value(&interp::Fault::new(explain(&e.message))));
                warn(format!("a component's script failed to compile: {}", explain(&e.message)));
                vec![(SCOPE_LOCAL.to_string(), Value::Text(key.to_string()))]
            }
            Ok((result, top)) => {
                if let Err(f) = result {
                    note_fault(fault_value(&f));
                    warn(format!("a component's script failed to run: {}", explain(&f.message)));
                }
                top.into_iter().map(|(n, v)| (n, v.to_value())).collect()
            }
        }
    }

    /// Link `script`, text of the document or one of its pieces, against
    /// what the document imports: see [`link::resolve`]. What cannot be
    /// linked comes back.
    pub fn link(&self, script: &mut rux_syntax::ast::Script) -> Vec<link::Problem> {
        let scope = self.check_scope.borrow();
        link::resolve(script, self.linking.aliases_in(scope.as_deref()), &self.linking.exports)
    }

    /// `cx` with what the document's modules add: their exports under their
    /// linked names, and their types, which an export's signature may name.
    pub fn linked_context(&self, cx: &check::Context) -> check::Context {
        let mut cx = cx.clone();
        cx.linked = self.linking.linked();
        cx.link = (*self.linking).clone();
        cx.sandbox = self.ir.sandbox().cloned();
        cx.support_types.extend(self.module_types.iter().cloned());
        cx
    }

    /// What the check of each module found, by module name: its types, and
    /// what it imports that cannot be linked. Lines are of its script.
    pub fn module_findings(&self) -> Vec<(String, Vec<check::Finding>)> {
        self.modules.iter().map(|m| (m.name.clone(), m.findings.clone())).collect()
    }

    /// Check the script against its type annotations. See [`check`] and
    /// `docs/07-script.md`.
    pub fn check_types(&self, cx: &check::Context) -> Vec<check::Finding> {
        self.check_types_recording(cx, false).0
    }

    /// [`Engine::check_types`], and with `record` set, the types it worked
    /// out, for an editor. See [`check::check_recording`].
    pub fn check_types_recording(&self, cx: &check::Context, record: bool) -> (Vec<check::Finding>, check::Table) {
        check::check_recording(&self.script, &self.source, cx, record)
    }

    /// [`Engine::check_types`], also keeping what the checker settled about
    /// every expression, for the typed IR. See [`check::check_typed`].
    ///
    /// `script`, with its text, is what is checked: the engine's own when
    /// `None`. The runtime hands in the file's whole script, with the
    /// `computed`, `effect`, `prop` and lifecycle declarations it takes out of
    /// the engine's.
    pub fn check_types_typed(
        &self,
        script: Option<(&rux_syntax::ast::Script, &str)>,
        cx: &check::Context,
    ) -> (Vec<check::Finding>, check::Record) {
        let (findings, _, record) = self.check_types_full(script, cx, false, true);
        (findings, record)
    }

    /// Everything the checker can keep, in one run: see [`check::check_full`].
    pub fn check_types_full(
        &self,
        script: Option<(&rux_syntax::ast::Script, &str)>,
        cx: &check::Context,
        record: bool,
        typed: bool,
    ) -> (Vec<check::Finding>, check::Table, check::Record) {
        let (script, src) = script.unwrap_or((&self.script, &self.source));
        check::check_full(script, src, cx, record, typed)
    }

    /// The script as Rux's parser read it, and its text.
    pub fn parsed(&self) -> (&rux_syntax::ast::Script, &str) {
        (&self.script, &self.source)
    }

    /// The `type` declarations in `script`, as name and text, for another file
    /// that imports them with `use`. A script that does not compile declares
    /// nothing here; its own load says why.
    pub fn declared_types(script: &str) -> Vec<(String, String)> {
        match rux_syntax::parse(script, rux_syntax::Options { declarations: true }) {
            Ok(parsed) => types_declared_in(&parsed, script),
            Err(_) => Vec::new(),
        }
    }

    // ----- Running -----------------------------------------------------------

    /// Run `src` with `locals` handed in: its value, or `None` when it
    /// failed, which has been reported. The locals as they stand afterwards
    /// come back too, since a handler may write them.
    fn run(&mut self, src: &str, locals: &[(String, Value)], said: Said) -> (Option<interp::V>, Vec<Value>) {
        // An expression is handed only the locals its text names (see
        // `Interp::run_reading`); a handler gets them all, since it writes
        // them back.
        let reads = match said {
            Said::Expression if locals.len() > 1 => {
                if self.reads.len() >= READS_CAP {
                    self.reads.clear();
                }
                self.reads.entry(src.to_string()).or_insert_with(|| names_read(src).map(std::rc::Rc::new)).clone()
            }
            _ => None,
        };
        let (out, after) = match self.ir.run_reading(src, locals, reads.as_deref(), true) {
            Err(e) => {
                let message = format!("failed to compile: {}", explain(&e.message));
                note_fault(fault_value(&interp::Fault::new(message.clone())));
                self.report(src, &message, &message, said);
                (None, locals.iter().map(|(_, v)| v.clone()).collect())
            }
            Ok((result, after, _)) => {
                // Only a handler writes what it was handed; an expression's
                // locals are not read back, and converting a component's whole
                // state for every binding was half of Tracer's AW-012.
                let after: Vec<Value> = match said {
                    Said::Handler => after.iter().map(interp::V::to_value).collect(),
                    Said::Expression => Vec::new(),
                };
                match result {
                    Ok(v) => (Some(v), after),
                    Err(f) => {
                        if !is_owed_prop(&f.message) {
                            note_fault(fault_value(&f));
                            self.report(src, &format!("failed: {}", explain(&f.message)), &f.message, said);
                        }
                        (None, after)
                    }
                }
            }
        };
        (out, after)
    }

    /// Report a failure, worded for what failed. `raw` is what the level is
    /// decided by.
    fn report(&self, src: &str, what: &str, raw: &str, said: Said) {
        match said {
            Said::Expression => {
                let message = format!("expression `{}` {what}", trim_expr(src));
                if what.starts_with("failed to compile") {
                    error(message);
                } else {
                    raise(message, level_for(raw));
                }
            }
            Said::Handler => warn(format!("handler `{}` {what}", trim_expr(src))),
        }
    }

    fn eval(&mut self, src: &str, locals: &[(String, Value)]) -> Option<interp::V> {
        self.run(src, locals, Said::Expression).0
    }

    /// Evaluate an expression to a [`Value`].
    pub fn eval_value(&mut self, src: &str, locals: &[(String, Value)]) -> Option<Value> {
        self.eval(src, locals).map(|v| v.to_value())
    }

    /// Evaluate a `{{ }}` binding to its display string (empty on error).
    pub fn eval_display(&mut self, src: &str, locals: &[(String, Value)]) -> String {
        self.eval_value(src, locals).map(|v| v.to_display()).unwrap_or_default()
    }

    /// Evaluate a condition (`r-if` / `r-elif` / `r-show`).
    pub fn eval_bool(&mut self, src: &str, locals: &[(String, Value)]) -> bool {
        self.eval(src, locals).is_some_and(|v| v.truthy())
    }

    /// Run an `@tap` handler (statements or a function call). Returns whether it
    /// ran without error (assumed to have changed state).
    pub fn run_handler(&mut self, src: &str) -> bool {
        self.eval(src, &[]).is_some()
    }

    /// [`run_handler`](Self::run_handler) with `locals` in scope, such as the
    /// `event` a gesture or an `emit` hands its handler.
    pub fn run_handler_in(&mut self, src: &str, locals: &[(String, Value)]) -> bool {
        self.eval(src, locals).is_some()
    }

    /// Run `f` with the reads tracked, and hand back the state it read.
    fn reading<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> (T, HashSet<String>) {
        READS.with(|r| *r.borrow_mut() = Some(HashSet::new()));
        let out = f(self);
        let mut reads = READS.with(|r| r.borrow_mut().take()).unwrap_or_default();
        // A native property is no global, but what read one depends on it.
        reads.retain(|n| self.ir.has_global(n) || n == native::PROPERTIES_READ);
        (out, reads)
    }

    /// Run `f` and report which of the state it changed.
    fn tracking<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> (T, HashSet<String>) {
        self.ir.begin_track();
        let out = f(self);
        let changed = self.ir.end_track();
        if let Some(why) = self.ir.take_state_refusal() {
            warn(why);
        }
        self.publish_stores(&changed);
        (out, changed)
    }

    // ----- Stores shared with other documents --------------------------------

    /// Whether `name` is state of a script module: a store's signal, or a
    /// plain `let` a store's functions write.
    fn is_store(&self, name: &str) -> bool {
        let Some((module, _)) = link::split(name) else { return false };
        self.linking.exports.contains_key(module)
            && !native::is_native(module)
            && matches!(
                self.ir.global_kind(name),
                Some(rux_ir::ir::GlobalKind::Signal | rux_ir::ir::GlobalKind::Let)
            )
    }

    /// Hand the stores in `changed` to the other documents.
    fn publish_stores(&mut self, changed: &HashSet<String>) {
        for name in changed {
            if !self.is_store(name) {
                continue;
            }
            let Some(v) = self.ir.global(name).filter(|v| shared::shareable(v)).cloned() else { continue };
            if let Some((was, now)) = shared::put(name, v) {
                // Still up to date, since the only change is this one.
                if was == self.store_epoch {
                    self.store_epoch = now;
                }
            }
        }
    }

    /// A document has just been built: take the stores another document
    /// already holds, and give it the ones nobody does.
    pub fn join_stores(&mut self) {
        let names: Vec<String> = self
            .ir
            .unit()
            .globals
            .iter()
            .filter(|g| self.is_store(&g.name))
            .map(|g| g.name.clone())
            .collect();
        for name in names {
            match shared::get(&name) {
                Some(v) => self.ir.set_global(&name, v),
                None => {
                    if let Some(v) = self.ir.global(&name).filter(|v| shared::shareable(v)).cloned() {
                        shared::put(&name, v);
                    }
                }
            }
        }
        self.store_epoch = shared::epoch();
    }

    /// Whether another document has changed a store since this one looked.
    pub fn stores_moved(&self) -> bool {
        shared::epoch() != self.store_epoch
    }

    /// Read what other documents changed in the stores, and say which of this
    /// document's names moved.
    pub fn adopt_stores(&mut self) -> HashSet<String> {
        let epoch = shared::epoch();
        if epoch == self.store_epoch {
            return HashSet::new();
        }
        self.store_epoch = epoch;
        let mut moved = HashSet::new();
        for (name, v) in shared::all() {
            if self.ir.has_global(&name) && self.is_store(&name) && self.ir.global(&name) != Some(&v) {
                self.ir.set_global(&name, v);
                moved.insert(name);
            }
        }
        moved
    }

    /// Evaluate an expression *and* report which signals it read, the binding's
    /// dependency set. Only top-level signal names are returned; loop-locals and
    /// function parameters are filtered out. This is the read half of fine-grained
    /// reactivity: a binding subscribes to exactly the signals it touches.
    pub fn eval_value_tracked(&mut self, src: &str, locals: &[(String, Value)]) -> (Option<Value>, HashSet<String>) {
        // In a component, its own state is handed in as locals, and a change
        // to it is patched by name like a signal's: those names are kept.
        if !locals.iter().any(|(n, _)| n == SCOPE_LOCAL) {
            return self.reading(|e| e.eval_value(src, locals));
        }
        READS.with(|r| *r.borrow_mut() = Some(HashSet::new()));
        let noting = std::mem::replace(&mut self.ir.noting_given, true);
        let out = self.eval_value(src, locals);
        self.ir.noting_given = noting;
        let mut reads = READS.with(|r| r.borrow_mut().take()).unwrap_or_default();
        reads.retain(|n| {
            self.ir.has_global(n) || n == native::PROPERTIES_READ || locals.iter().any(|(l, _)| l == n)
        });
        (out, reads)
    }

    /// Evaluate a `{{ }}` binding to its display string *and* report its signal
    /// deps (the tracked twin of `eval_display`).
    pub fn eval_display_tracked(&mut self, src: &str, locals: &[(String, Value)]) -> (String, HashSet<String>) {
        let (value, deps) = self.eval_value_tracked(src, locals);
        (value.map(|v| v.to_display()).unwrap_or_default(), deps)
    }

    /// Evaluate a condition *and* report its signal deps (the tracked twin of
    /// `eval_bool`).
    pub fn eval_bool_tracked(&mut self, src: &str, locals: &[(String, Value)]) -> (bool, HashSet<String>) {
        let (value, deps) = self.eval_value_tracked(src, locals);
        (value.is_some_and(|v| v.is_truthy()), deps)
    }

    /// Run an `@tap` handler and report which signals it *changed*, the write
    /// half. Empty if the handler failed or changed nothing.
    pub fn run_handler_tracked(&mut self, src: &str) -> HashSet<String> {
        self.run_handler_tracked_in(src, &[])
    }

    /// [`run_handler_tracked`](Self::run_handler_tracked) with `locals` in
    /// scope, such as the `event` a gesture hands its handler. Passed as a
    /// local rather than written into the source, so the source stays the
    /// same from one tap to the next and is compiled once.
    pub fn run_handler_tracked_in(&mut self, src: &str, locals: &[(String, Value)]) -> HashSet<String> {
        let (ran, changed) = self.tracking(|e| e.run_handler_in(src, locals));
        if ran { changed } else { HashSet::new() }
    }

    /// [`run_handler_tracked_in`](Self::run_handler_tracked_in) for a handler
    /// whose value is an answer, as `@close`'s `false` is: the value, `None`
    /// if it failed, and what it changed.
    pub fn run_handler_answer_in(&mut self, src: &str, locals: &[(String, Value)]) -> (Option<Value>, HashSet<String>) {
        let (answer, changed) = self.tracking(|e| e.eval_value(src, locals));
        if answer.is_some() { (answer, changed) } else { (None, HashSet::new()) }
    }

    // ----- Checking what a piece calls and names ---------------------------

    /// Whether `src` is syntactically a script at all, without running it.
    ///
    /// Syntax only, deliberately. A handler names things that do not exist
    /// until it runs (an `r-for` local, a component's own state), and those are
    /// runtime lookups rather than compile errors, so compiling cannot produce
    /// a false alarm about them. What it does catch is a handler that could
    /// never run under any state, which until now reached the window and did
    /// nothing at all, silently, because nothing compiles a handler until the
    /// moment it is tapped. Syntax the language no longer has (a `do` loop,
    /// a bitwise operator) is caught here too.
    pub fn check_syntax(&self, src: &str) -> Result<(), String> {
        let mut script = rux_syntax::parse(src, rux_syntax::Options::default()).map_err(|e| rux_phrasing(&e.message))?;
        if let Some(p) = self.link(&mut script).into_iter().next() {
            return Err(p.message);
        }
        match lower::removed_syntax(&script) {
            Some(what) => Err(format!("{what} is not part of Rux")),
            None => Ok(()),
        }
    }

    /// The functions and methods `src` calls that nothing could ever resolve.
    ///
    /// **This is the other half of [`Self::check_syntax`], and the half that was
    /// missing.** A function *name* is resolved when the call runs, not when it
    /// compiles, so `@tap="alert(…)"` compiles perfectly and does nothing when
    /// tapped. A handler that does nothing is indistinguishable from a handler
    /// that never fired, which makes it the worse place to be silent.
    ///
    /// **Names only, and the arity of the document's own functions.** A name
    /// that no `fn` declares and the language does not have can never resolve
    /// under any state, so saying so cannot be a false alarm. Variables are
    /// left alone for the reason [`Self::check_syntax`] gives.
    pub fn unknown_calls(&self, src: &str) -> Vec<CallProblem> {
        let Ok(mut script) = rux_syntax::parse(src, rux_syntax::Options::default()) else {
            return Vec::new(); // a syntax error is `check_syntax`'s to report
        };
        // What does not link is `check_syntax`'s to report too.
        self.link(&mut script);
        self.unresolvable_calls(&script.stmts).into_iter().map(|(p, _)| p).collect()
    }

    /// The same check, over the `fn` bodies the document declared.
    ///
    /// A handler is not the only place a call hides. `fn refresh() { alert(…) }`
    /// is never run until something calls it, and a `fn` nothing calls yet is
    /// exactly where a typo waits quietest.
    ///
    /// Each comes with the **script-relative** line of its first call, and
    /// only those within `own_script_lines` are this document's own, as for
    /// [`unknown_names_in_functions`](Self::unknown_names_in_functions): the
    /// rest belong to whichever file appended them.
    pub fn unknown_calls_in_functions(&self, own_script_lines: usize) -> Vec<(CallProblem, usize)> {
        let fns: Vec<rux_syntax::ast::Stmt> =
            self.script.stmts.iter().filter(|s| matches!(s.kind, rux_syntax::ast::StmtKind::Fn(_))).cloned().collect();
        let lines = rux_syntax::LineIndex::new(&self.source);
        self.unresolvable_calls(&fns)
            .into_iter()
            .map(|(p, at)| (p, lines.line_col(&self.source, at as usize).0))
            .filter(|(_, line)| *line <= own_script_lines)
            .collect()
    }

    /// The walk both of the above share.
    /// Each problem comes with where its first call starts in the text.
    fn unresolvable_calls(&self, stmts: &[rux_syntax::ast::Stmt]) -> Vec<(CallProblem, u32)> {
        use rux_syntax::ast::ExprKind as E;
        use rux_syntax::visit::{walk_stmts, Node};
        let known = self.callable_names();
        // A plain call to a name declared as a variable may be an arrow held in
        // it (`let add = (a, b) => a + b; add(2, 3)`), which only running it
        // can tell. Left to run time, where it is an error if it is not one.
        let mut variables: HashSet<String> = self.ir.global_names().map(str::to_string).collect();
        variables.extend(declared_in(stmts));
        let own = self.own_fn_arities();
        let mut unknown: Vec<(CallProblem, u32)> = Vec::new();
        // Where the expression being looked at starts.
        let here = std::cell::Cell::new(0u32);
        let mut note = |problem: CallProblem| {
            if !unknown.iter().any(|(p, _)| *p == problem) {
                unknown.push((problem, here.get()));
            }
        };
        let check_arity = |name: &str, given: usize, note: &mut dyn FnMut(CallProblem)| {
            if let Some(wanted) = own.get(name) {
                if !wanted.contains(&given) {
                    let mut wanted: Vec<usize> = wanted.iter().copied().collect();
                    wanted.sort_unstable();
                    note(CallProblem::WrongArgumentCount { name: name.to_string(), given, wanted });
                }
            }
        };
        walk_stmts(stmts, &mut |node| {
            let Node::Expr(e) = node else { return true };
            here.set(e.span.start);
            match &e.kind {
                E::Call { callee, args, .. } if callee.len() == 1 => {
                    let name = callee[0].name.as_str();
                    // A native module's function, linked: the type checker
                    // holds it to its signature, and says when there is no
                    // such export.
                    let native_call = link::split(name).is_some_and(|(m, _)| native::is_native(m));
                    if !known.contains(name) && !variables.contains(name) && !native_call {
                        note(CallProblem::NoSuchFunction(name.to_string()));
                    } else {
                        check_arity(name, args.len(), &mut note);
                    }
                }
                E::Method { recv, name, args, .. } => {
                    // `signal.set(x)` and `signal.get()`: the API before v0.3.
                    if let E::Var(signal) = &recv.kind {
                        let stale = matches!((name.name.as_str(), args.len()), ("set", 1) | ("get", 0));
                        if stale && self.ir.has_global(signal) {
                            note(CallProblem::StaleSignalApi { signal: signal.clone(), method: name.name.clone() });
                            return true;
                        }
                    }
                    // A native type's method is its Rust's, which the type
                    // checker holds to its signature.
                    if !known.contains(name.name.as_str()) && !native::has_method_named(&name.name) {
                        note(CallProblem::NoSuchFunction(name.name.clone()));
                    } else if !self.may_be_native(recv, &name.name) {
                        // A method call carries its receiver as the first
                        // argument, which is how `x.f(y)` reaches `fn f(a, b)`.
                        check_arity(&name.name, args.len() + 1, &mut note);
                    }
                }
                _ => {}
            }
            true
        });
        unknown
    }

    /// Whether `recv.name(…)` may be a native value's method, which wins over a
    /// script `fn name` (Mava's MS-008: `studio.save()` beside `fn save()`), so
    /// the script function's arity says nothing about it. The type checker
    /// holds a native method to its Rust signature.
    ///
    /// A global is known by its value. Anything else (a parameter, a local, a
    /// field) has no value until it runs, so a method some native type has is
    /// given the benefit of the doubt.
    fn may_be_native(&self, recv: &rux_syntax::ast::Expr, name: &str) -> bool {
        if let rux_syntax::ast::ExprKind::Var(v) = &recv.kind {
            if let Some(value) = self.ir.global(v) {
                return matches!(value, interp::V::Native(_));
            }
        }
        native::has_method_named(name)
    }

    /// Names read inside a `fn` body that **nothing anywhere could supply**.
    ///
    /// The question is deliberately weak: **is this name declared anywhere at
    /// all?** A name that is no signal, no parameter, no `let` and no loop
    /// variable in this document cannot be in scope under any caller, because
    /// scope is made of declarations and there is no declaration of it to be
    /// in. `fn addUser() { Have }` is the shape this catches, and it is the
    /// shape a typo takes. `also` is what the runtime knows and this crate
    /// does not: the names an `r-for` row brings in, and the locals of every
    /// handler in the template.
    ///
    /// `own_script_lines` is how much of the script is **this document's own**
    /// `<script>`: every component's `fn`s are appended to it, and a report
    /// about a line past that mark belongs to another file. Each report
    /// carries the **script-relative** line it was read on.
    pub fn unknown_names_in_functions(
        &self,
        also: &HashSet<String>,
        own_script_lines: usize,
    ) -> Vec<(String, Option<usize>)> {
        use rux_syntax::ast::{ExprKind as E, StmtKind as S};
        use rux_syntax::visit::{walk_stmts, Node};
        let fns: Vec<rux_syntax::ast::Stmt> =
            self.script.stmts.iter().filter(|s| matches!(s.kind, S::Fn(_))).cloned().collect();
        let mut in_scope = declared_in(&fns);
        in_scope.extend(self.ir.global_names().map(str::to_string));
        in_scope.extend(also.iter().cloned());
        let callable = self.callable_names();
        let lines = rux_syntax::LineIndex::new(&self.source);
        let mut unknown: Vec<(String, Option<usize>)> = Vec::new();
        walk_stmts(&fns, &mut |node| {
            let Node::Expr(e) = node else { return true };
            let E::Var(name) = &e.kind else { return true };
            let line = lines.line_col(&self.source, e.span.start as usize).0;
            // Past the mark is a component's function, riding in the same script.
            if line > own_script_lines || in_scope.contains(name) || callable.contains(name.as_str()) {
                return true;
            }
            // One report per name, at the first place it is read.
            if !unknown.iter().any(|(n, _)| n == name) {
                unknown.push((name.clone(), Some(line)));
            }
            true
        });
        unknown
    }

    /// Every name `src` declares, for handing back as part of `also` above.
    pub fn declared_names(&self, src: &str) -> HashSet<String> {
        match rux_syntax::parse(src, rux_syntax::Options::default()) {
            Ok(script) => declared_in(&script.stmts),
            // A syntax error is `check_syntax`'s to report, and a script that
            // does not parse declares nothing.
            Err(_) => HashSet::new(),
        }
    }

    /// The parameter counts of the `fn`s this document declared, leaving out
    /// a name the language also has, which a call may mean instead.
    fn own_fn_arities(&self) -> HashMap<String, HashSet<usize>> {
        use interp::stdlib::{FUNCTIONS, METHODS};
        let mut arities: HashMap<String, HashSet<usize>> = HashMap::new();
        let in_component = self.check_scope.borrow().is_some();
        for f in self.ir.unit().fns.iter().filter(|f| !in_component || link::split(&f.name).is_some()) {
            let name = self.own_name(&f.name).unwrap_or(&f.name);
            if FUNCTIONS.contains(&name) || METHODS.contains(&name) {
                continue;
            }
            arities.entry(name.to_string()).or_default().insert(f.params as usize);
        }
        arities
    }

    /// Every function name a call could resolve to: the language's
    /// functions and methods, and the document's own `fn`s.
    fn callable_names(&self) -> HashSet<&str> {
        use interp::stdlib::{FUNCTIONS, METHODS};
        let mut names: HashSet<&str> = FUNCTIONS.iter().chain(METHODS).copied().collect();
        // In a component's text, only its own functions: the document's are
        // not in its scope.
        let in_component = self.check_scope.borrow().is_some();
        names.extend(
            self.ir
                .unit()
                .fns
                .iter()
                .filter(|f| !in_component || link::split(&f.name).is_some())
                .map(|f| self.own_name(&f.name).unwrap_or(&f.name)),
        );
        names
    }

    /// `inc` for `components/badge::inc`, while the checks read that
    /// component's text.
    fn own_name<'a>(&self, linked: &'a str) -> Option<&'a str> {
        let scope = self.check_scope.borrow();
        let prefix = self.linking.own_prefix(scope.as_deref())?;
        linked.strip_prefix(prefix)?.strip_prefix("::")
    }

    // ----- State -------------------------------------------------------------

    /// A lower ceiling on steps than [`MAX_OPERATIONS`], for a test that runs
    /// a loop that never ends.
    #[cfg(test)]
    fn set_max_operations(&mut self, n: u64) {
        self.ir.set_max_operations(n);
    }

    /// Put the current path in scope as the `route` signal.
    ///
    /// A signal rather than anything router-shaped, so `{{ route }}`, `r-if`,
    /// `:class` and the change diff all understand navigation with no knowledge
    /// of the router at all. Returns whether the value actually moved, which
    /// is what tells the runtime there is anything to repaint.
    pub fn set_route(&mut self, path: &str) -> bool {
        self.set_provided(ROUTE_SIGNAL, Value::Text(path.to_string()))
    }

    /// Put one of the router's other provided values in scope, the same way
    /// [`Self::set_route`] does with the path. Returns whether it moved.
    pub fn set_provided(&mut self, name: &str, value: Value) -> bool {
        let changed = self.signal_value(name).as_ref() != Some(&value);
        self.ir.set_global(name, interp::V::from_value(&value));
        changed
    }

    /// The native signals this document's imports reach, by linked name:
    /// `native/sim::frame`.
    pub fn native_signals(&self) -> Vec<String> {
        native_signal_names(&self.linking)
    }

    /// Give every native signal what Rust holds now, as the router gives
    /// `route`, and say which moved. The value goes in as the interpreter's
    /// own, so an `int` from Rust stays an `int`. One that cannot be read
    /// holds `none`.
    ///
    /// Also what a native call in the middle of a run reads again
    /// ([`interp::Interp::refresh_native_signals`]): what that found moved is
    /// reported here too, since the state already holds it.
    pub fn provide_native_signals(&mut self) -> HashSet<String> {
        let epoch = rux_native::signal_epoch();
        let names = self.native_signals();
        let mut moved = self.ir.take_native_moved();
        // A resource's properties are read through their getters, never
        // held, so any change Rust reported may be theirs.
        if self.ir.reads_properties() {
            moved.insert(native::PROPERTIES_READ.to_string());
        }
        for name in &names {
            // Read already, by the call that moved it: its change is in
            // `moved`. Reading it again was a second walk of a whole view.
            if !native::is_channel(name) && self.ir.has_native_at(name, epoch) {
                continue;
            }
            let v = native::read_signal(name);
            // A channel's list is what arrived since the last look: news when
            // it holds anything, however like the last it is, and nothing to
            // say when it is empty, so the last stays readable.
            if native::is_channel(name) {
                let arrived = matches!(&v, interp::V::Array(a) if !a.is_empty());
                if arrived || !self.ir.has_global(name) {
                    moved.insert(name.clone());
                    self.ir.set_global(name, v);
                }
                continue;
            }
            let v = self.ir.adopted(name, v);
            if self.ir.global(name) != Some(&v) || !self.ir.has_global(name) {
                moved.insert(name.clone());
            }
            self.ir.set_global(name, v);
        }
        self.ir.watch_native_signals(names, epoch);
        moved
    }

    /// Whether the script declared one of the router's names itself, so the
    /// runtime can say so rather than silently overwriting it. Asked *before*
    /// the setters, which would otherwise make the answer always yes.
    pub fn declares(&self, name: &str) -> bool {
        self.ir.has_global(name)
    }

    // ----- Tasks: `async fn`s that are waiting ------------------------------

    /// The tasks started since the last call and still waiting, for the
    /// runtime to give to whoever ran the code that started them. See
    /// [`interp`]'s `task` module.
    pub fn take_started_tasks(&mut self) -> Vec<u64> {
        self.ir.take_started()
    }

    /// Put back tasks [`Engine::take_started_tasks`] gave, so that code run
    /// in between (an `effect`, which is its own instance's) can be given its
    /// own tasks and these still go to whoever started them.
    pub fn put_back_started_tasks(&mut self, ids: Vec<u64>) {
        self.ir.put_back_started(ids);
    }

    /// Whether task `id` runs a script module's function. A module's state
    /// outlives any component, so such a task belongs to the document, not
    /// to the instance whose handler started it (`docs/07-script.md`,
    /// "Stores").
    pub fn task_is_a_modules(&self, id: u64) -> bool {
        // A component's functions have linked names too; only a module's
        // count here.
        self.ir.task_name(id).and_then(link::split).is_some_and(|(m, _)| self.linking.exports.contains_key(m))
    }

    /// Take the host answers that have come for this document's tasks, and
    /// say which tasks can go on.
    pub fn collect_answers(&mut self) -> Vec<u64> {
        self.ir.collect_answers()
    }

    // ----- Callbacks: script `fn`s that native code holds -------------------

    /// Take the closures the native calls just run were given, and let go of
    /// the ones whose handle Rust has dropped. The runtime calls it with the
    /// tasks, after everything a handler ran.
    pub fn claim_callbacks(&mut self) {
        for (id, f) in native::take_parked() {
            self.ir.callbacks.insert(id, f);
        }
        native::release_dropped(&mut self.ir.callbacks);
    }

    /// Run callback `id` with no arguments, in this engine, and say which
    /// signals it changed. `None` when it is not held here (released, or
    /// another document's) or when it failed, which is reported as a handler's
    /// failure is.
    pub fn run_callback(&mut self, id: u64) -> Option<HashSet<String>> {
        let f = self.ir.callbacks.get(&id)?.clone();
        let (ran, changed) = self.tracking(|e| match e.ir.call_value_pub(f, Vec::new()) {
            Ok(_) => true,
            Err(interp::Flow::Fault(f)) => {
                note_fault(fault_value(&f));
                warn(format!("a callback failed: {}", explain(&f.message)));
                false
            }
            Err(_) => false,
        });
        ran.then_some(changed)
    }

    /// How many callbacks this engine holds: for tests of their release.
    #[doc(hidden)]
    pub fn callbacks_held(&self) -> usize {
        self.ir.callbacks.len()
    }

    /// Whether task `id` is still waiting.
    pub fn has_task(&self, id: u64) -> bool {
        self.ir.has_task(id)
    }

    /// Go on with task `id` at document level, reporting which signals it
    /// changed.
    pub fn resume_task(&mut self, id: u64) -> HashSet<String> {
        let (_, changed) = self.tracking(|e| e.ir.resume(id, &[], true));
        changed
    }

    /// Go on with task `id` inside a component instance whose state is
    /// `locals`, as [`Engine::run_scoped_handler`] runs a handler: the
    /// instance's variables afterwards, and which document signals changed.
    pub fn resume_scoped_task(&mut self, id: u64, locals: &[(String, Value)]) -> (Vec<(String, Value)>, HashSet<String>) {
        let (after, changed) = self.tracking(|e| e.ir.resume(id, locals, true));
        let after = match after {
            Some(after) => locals.iter().map(|(n, _)| n.clone()).zip(after.iter().map(interp::V::to_value)).collect(),
            None => locals.to_vec(),
        };
        (after, changed)
    }

    /// Stop tasks for good, their owner gone.
    pub fn drop_tasks(&mut self, ids: &[u64]) {
        self.ir.drop_tasks(ids);
    }

    /// The tasks that failed with nothing to catch the error since the last
    /// call. `line` is 1-based in this engine's script, as
    /// [`ScriptError`]'s is.
    /// The unit this engine runs, as lowered: what `rux-codegen` compiles.
    pub fn ir_unit(&self) -> &rux_ir::ir::Unit {
        self.ir.unit()
    }

    /// The hash compiled code for this engine is registered under.
    pub fn source_hash(&self) -> u64 {
        self.source_hash
    }

    /// How many of its functions run compiled.
    pub fn compiled_functions(&self) -> usize {
        self.ir.compiled_functions()
    }

    /// How many of its closure bodies run compiled.
    pub fn compiled_closures(&self) -> usize {
        self.ir.compiled_closures()
    }

    pub fn take_task_failures(&mut self) -> Vec<TaskFailure> {
        self.ir
            .take_failed()
            .into_iter()
            .map(|(name, f)| {
                let unit = link::split(&name).map(|(u, _)| u.to_string()).filter(|u| self.unit_sources.contains_key(u));
                let own = link::split(&name).map_or(name.as_str(), |(_, n)| n);
                let src = unit.as_ref().and_then(|u| self.unit_sources.get(u)).unwrap_or(&self.source);
                let lines = rux_syntax::LineIndex::new(src);
                TaskFailure {
                    message: format!("`async fn {own}` failed: {}", explain(&f.message)),
                    line: f.at.map(|at| lines.line_col(src, at.start as usize).0),
                    unit,
                }
            })
            .collect()
    }

    /// A signal's current value, read straight from the state (no evaluation).
    /// `None` for a name that is not a signal.
    pub fn signal_value(&self, name: &str) -> Option<Value> {
        self.ir.global(name).map(interp::V::to_value)
    }

    /// Read a signal's current value as a display string (for input `r-model`).
    pub fn get_string(&mut self, name: &str) -> String {
        self.get_string_in(name, &[])
    }

    /// The same, with a row's loop variables in scope.
    pub fn get_string_in(&mut self, expr: &str, locals: &[(String, Value)]) -> String {
        self.eval_value(expr, locals).map(|v| v.to_display()).unwrap_or_default()
    }

    /// Set a signal to a string value (from input editing).
    pub fn set_string(&mut self, name: &str, value: &str) {
        self.ir.set_global(name, interp::V::str(value));
    }

    /// Run a component's own top-level script in a scope of its own, and hand
    /// back the variables it declared: one instance's private state.
    ///
    /// The document's state is not visible, which is the point. A component
    /// that could read the app's signals by name would be coupled to the app it
    /// was first written for, and could not be used twice.
    pub fn init_scope(&mut self, script: &str) -> Vec<(String, Value)> {
        match self.ir.run(script, &[], false) {
            Err(e) => {
                note_fault(fault_value(&interp::Fault::new(explain(&e.message))));
                warn(format!("a component's script failed to compile: {}", explain(&e.message)));
                Vec::new()
            }
            Ok((result, _, top)) => {
                if let Err(f) = result {
                    note_fault(fault_value(&f));
                    warn(format!("a component's script failed to run: {}", explain(&f.message)));
                }
                top.into_iter().map(|(n, v)| (n, v.to_value())).collect()
            }
        }
    }

    /// Run a handler inside a component instance, whose state is `locals`.
    ///
    /// Returns the instance's variables as they stand afterwards, and which of
    /// the *document's* signals changed. Both matter: a handler in a component
    /// may touch its own state, a prop's underlying signal, or both.
    pub fn run_scoped_handler(
        &mut self,
        src: &str,
        locals: &[(String, Value)],
    ) -> (Vec<(String, Value)>, HashSet<String>) {
        let ((ran, after), changed) = self.tracking(|e| e.run(src, locals, Said::Handler));
        let after: Vec<(String, Value)> = locals.iter().map(|(n, _)| n.clone()).zip(after).collect();
        if ran.is_none() {
            return (after, HashSet::new());
        }
        (after, changed)
    }

    /// [`run_scoped_handler`](Self::run_scoped_handler), also reporting what the
    /// body **read**: an effect inside a component is subscribed to it.
    pub fn run_scoped_effect(
        &mut self,
        src: &str,
        locals: &[(String, Value)],
    ) -> (Vec<(String, Value)>, HashSet<String>, HashSet<String>) {
        // What it read of the names it was handed counts too: an instance's
        // own state is handed in this way, and an effect that reads it has to
        // re-run when it moves (watchlist #34). The caller knows which of them
        // can move.
        READS.with(|r| *r.borrow_mut() = Some(HashSet::new()));
        GENUINE.with(|g| *g.borrow_mut() = Some(HashSet::new()));
        self.ir.noting_given = true;
        let (after, changed) = self.run_scoped_handler(src, locals);
        self.ir.noting_given = false;
        let mut reads = READS.with(|r| r.borrow_mut().take()).unwrap_or_default();
        let genuine = GENUINE.with(|g| g.borrow_mut().take()).unwrap_or_default();
        reads.retain(|n| self.ir.has_global(n) || locals.iter().any(|(l, _)| l == n));
        // What it only wrote is no reason to run again, as for a document's
        // effect: see `run_effect_tracked`.
        reads.retain(|n| genuine.contains(n));
        (after, changed, reads)
    }

    /// Re-evaluate a computed's expression and store the result under its name.
    ///
    /// Returns whether the value actually changed, and what it read. Only a real
    /// change is reported, so a computed that lands on the same answer does not
    /// invalidate the bindings that read it: recomputing is cheap, rebuilding a
    /// subtree is not.
    pub fn recompute(&mut self, name: &str, expr: &str) -> (bool, HashSet<String>) {
        let (value, deps) = self.reading(|e| e.eval(expr, &[]));
        let Some(value) = value else { return (false, deps) };
        let changed = self.ir.global(name) != Some(&value);
        if changed {
            self.ir.set_global(name, value);
        }
        // From now on a write to what it read leaves it stale, and a read of
        // it before the runtime comes round works it out again.
        self.ir.computed_ran(name, expr, &deps);
        (changed, deps)
    }

    /// Note that a component's computed `name` was worked out from `expr`
    /// against an instance's `locals`, reading `deps`: a write to any of them
    /// in a later run of that component's code leaves it stale for the rest
    /// of the run, and a read works it out again (Tracer's AW-038).
    pub fn component_computed_ran(&mut self, locals: &[(String, Value)], name: &str, expr: &str, deps: &HashSet<String>) {
        if let Some(scope) = interp::scope_of(locals) {
            self.ir.scoped_computed_ran(&scope, name, expr, deps);
        }
    }

    /// Run an effect body, reporting what it read and what it wrote.
    ///
    /// It is subscribed to what it read for its value, written or not, and to
    /// nothing it only named by writing it. An effect that drains a list it
    /// reads (`let batch = inbox; inbox = [];`) heard the first push and none
    /// after (Tracer's AW-027); one that writes `pick = 0` was woken by a key
    /// handler's `pick += 1` whenever its last run had left `pick` as it was,
    /// and undid the key (AW-024).
    pub fn run_effect_tracked(&mut self, src: &str) -> (HashSet<String>, HashSet<String>) {
        GENUINE.with(|g| *g.borrow_mut() = Some(HashSet::new()));
        let ((ran, writes), mut reads) = self.reading(|e| e.tracking(|e| e.eval(src, &[]).is_some()));
        let genuine = GENUINE.with(|g| g.borrow_mut().take()).unwrap_or_default();
        if !ran {
            // It still subscribes to whatever it managed to read, so a fixed
            // signal re-runs it rather than leaving it dead until a reload.
            return (reads, HashSet::new());
        }
        reads.retain(|n| genuine.contains(n));
        (reads, writes)
    }

    /// Write a string into whatever an `r-model` names, and report which signals
    /// that changed. An assignment, so `user.name` and `items[0].note` work,
    /// with a row's loop variable in scope.
    pub fn assign_string(&mut self, target: &str, value: &str, locals: &[(String, Value)]) -> HashSet<String> {
        self.assign_value(target, &Value::Text(value.to_string()), locals)
    }

    /// [`assign_string`](Self::assign_string) for a value that is not text: a
    /// `type="number"` writes a number, and a slider does too. Handed over as
    /// a local rather than spelled as a literal, so no value has to survive a
    /// round trip through script syntax (`1e21`, `-0`, a quote in the text).
    ///
    /// A number written into something declared an `int` is cut toward zero
    /// first: a number field bound to an `int` writes a whole number
    /// (`docs/07-script.md`, "Templates").
    pub fn assign_value(&mut self, target: &str, value: &Value, locals: &[(String, Value)]) -> HashSet<String> {
        let value = match value {
            Value::Number(n) if n.is_finite() && self.ir.declared_int(target) => Value::Number(n.trunc()),
            other => other.clone(),
        };
        let mut locals = locals.to_vec();
        locals.push((ASSIGNED.to_string(), value));
        let src = format!("{target} = {ASSIGNED}");
        let (ran, changed) = self.tracking(|e| e.eval(&src, &locals).is_some());
        if ran { changed } else { HashSet::new() }
    }
}

/// The local [`Engine::assign_value`] hands its value over in. Spelled so no
/// author's name can shadow it.
pub const ASSIGNED: &str = "__rux_assigned";

/// Every name `stmts` declares: `fn` parameters, `let` bindings, the
/// variables a `for` loop brings in, closures' parameters and a `catch`'s.
///
/// Deliberately flat rather than per-scope. A `let` inside one block does not
/// really reach a sibling block, but pretending it might is the safe direction
/// of wrong: it can only make a name check quieter, never louder.
pub(crate) fn declared_in(stmts: &[rux_syntax::ast::Stmt]) -> HashSet<String> {
    use rux_syntax::ast::{ExprKind as E, StmtKind as S};
    use rux_syntax::visit::{walk_stmts, Node};
    let mut names: HashSet<String> = HashSet::new();
    walk_stmts(stmts, &mut |node| {
        match node {
            Node::Stmt(s) => match &s.kind {
                S::Fn(def) => names.extend(def.params.iter().map(|p| p.name.name.clone())),
                S::Let { name, .. } => {
                    names.insert(name.name.clone());
                }
                S::For { var, counter, .. } => {
                    names.insert(var.name.clone());
                    if let Some(c) = counter {
                        names.insert(c.name.clone());
                    }
                }
                S::Try { var: Some(v), .. } => {
                    names.insert(v.name.clone());
                }
                _ => {}
            },
            Node::Expr(e) => {
                if let E::Closure { params, .. } = &e.kind {
                    names.extend(params.iter().map(|p| p.name.name.clone()));
                }
            }
        }
        true
    });
    names
}

#[cfg(test)]
mod names_read_tests {
    use super::names_read;

    fn names(src: &str) -> Vec<String> {
        let mut v: Vec<String> = names_read(src).expect("no call").into_iter().collect();
        v.sort();
        v
    }

    /// Words in code count; a template string's text and a string's do not,
    /// so a style's `rotate(` is no call.
    #[test]
    fn the_names_an_expression_reads() {
        assert_eq!(names("it.x + view.count"), ["count", "it", "view", "x"]);
        assert_eq!(names("`left: ${it.x}px; transform: rotate(${it.r}deg)`"), ["it", "r", "x"]);
        assert_eq!(names("\"call(me)\" + a"), ["a"]);
        assert_eq!(names("rows.map(r => r.id)"), ["id", "map", "r", "rows"]);
        assert_eq!(names("`${ {a: b}.a }`"), ["a", "b"]);
    }

    /// A call by name may reach any local, so it names none.
    #[test]
    fn a_call_names_every_local() {
        assert!(names_read("orNone(s.fill)").is_none());
        assert!(names_read("`${pick (x)}`").is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A failing expression is *reported*, not just swallowed, it used to
    /// evaluate to an empty string with nothing said anywhere.
    #[test]
    fn a_failing_expression_is_reported() {
        let mut e = engine();
        let _ = take_warnings(); // start from a clean sink

        assert_eq!(e.eval_display("nope(1)", &[]), "", "still degrades to empty");
        let warnings = take_warnings();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].message.contains("nope(1)"), "names the expression: {warnings:?}");

        assert!(take_warnings().is_empty(), "draining empties the sink");
    }

    /// rhai appends its own `(line 1, position N)` to every error. Each binding
    /// is compiled alone, so that line is always 1 and the position counts
    /// inside the expression, never inside the file. Beside a file name it reads
    /// as a document location, which is the one thing a diagnostic must not do.
    ///
    /// Asserted against a real rhai error rather than a hand-written string, so
    /// it still fails if rhai changes the wording.
    #[test]
    fn a_failing_expression_does_not_quote_a_line_that_is_not_in_the_file() {
        let mut e = engine();
        let _ = take_warnings();

        let _ = e.eval_display("names", &[]); // an undefined variable
        let warnings = take_warnings();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let message = &warnings[0].message;

        // The cause survives, in Rux's wording rather than rhai's: this test is
        // about the position suffix, not about who phrases the message.
        assert!(message.contains("is not defined"), "keeps the cause: {message}");
        assert!(message.contains("names"), "keeps the expression: {message}");
        assert!(
            !message.contains("line 1"),
            "must not report a line that is not a line of the file: {message}"
        );
        assert!(!message.contains("position"), "nor a position: {message}");
    }

    /// The stripping is narrow: only rhai's exact trailing shape goes, so a
    /// message that merely ends in a parenthesis is left alone.
    #[test]
    fn stripping_the_position_leaves_other_parentheses_alone() {
        assert_eq!(
            strip_rhai_position("Variable not found: names (line 1, position 1)"),
            "Variable not found: names"
        );
        // Not the shape: no position, so nothing is removed.
        assert_eq!(strip_rhai_position("something (line 4)"), "something (line 4)");
        assert_eq!(
            strip_rhai_position("call to fn(a, b) failed"),
            "call to fn(a, b) failed"
        );
        assert_eq!(strip_rhai_position("plain message"), "plain message");
        // Non-numeric where digits belong, so it is not rhai's suffix.
        assert_eq!(
            strip_rhai_position("x (line one, position two)"),
            "x (line one, position two)"
        );
    }

    /// Strict bindings, v0.7 item 1. A typo in a property name has to be a
    /// reported failure, not an empty render.
    ///
    /// This is the behaviour two milestones of notes said required forking rhai.
    /// It did not: `set_fail_on_invalid_map_property` is a stock engine option.
    /// The test is here to pin that down, because the belief that it was
    /// impossible survived a long time on nobody checking.
    #[test]
    fn a_missing_map_property_is_reported_not_silent() {
        let mut e = engine();
        let user = Value::map(vec![("name".into(), Value::Text("Grace".into()))]);
        let locals = [("user".to_string(), user)];

        let _ = take_warnings();
        assert_eq!(e.eval_display("user.name", &locals), "Grace");
        assert!(take_warnings().is_empty(), "a property that exists says nothing");

        // The typo. Before strict bindings this rendered "" and reported
        // nothing, which reads exactly like a value that is legitimately absent.
        assert_eq!(e.eval_display("user.nmae", &locals), "");
        let warnings = take_warnings();
        assert_eq!(warnings.len(), 1, "the typo is reported");
        assert!(
            warnings[0].message.contains("nmae"),
            "the report names the property: {}",
            warnings[0].message
        );
    }

    /// `?.` and `??`, which strict bindings creates the need for: once a missing
    /// property raises, there has to be a way to say "absent is fine".
    ///
    /// Both are stock rhai tokens. Verified here rather than assumed, because
    /// the tokenizer having a symbol is not the same as the runtime honouring
    /// it, and item 1 is unusable if they do not work.
    #[test]
    fn optional_chaining_opts_out_of_strictness() {
        let mut e = engine();
        let user = Value::map(vec![("name".into(), Value::Text("Grace".into()))]);
        let locals = [("user".to_string(), user)];

        let _ = take_warnings();

        // `??` works, and on a property that exists it is the whole story.
        assert_eq!(e.eval_display("user.name ?? \"none\"", &locals), "Grace");
        assert!(take_warnings().is_empty());

        // `?.` guards an absent *property*, which is the fork's first
        // divergence. Upstream raises here, because its `?.` only guards an
        // absent base, and under strict bindings that left the strictness with
        // no opt-out at all. See crates/rux-rhai/DIVERGENCE.md.
        assert_eq!(e.eval_display("user?.nickname", &locals), "");
        assert!(
            take_warnings().is_empty(),
            "`?.` says the author expected this to be absent"
        );

        // The two compose into the shape someone actually writes.
        assert_eq!(e.eval_display("user?.nickname ?? \"none\"", &locals), "none");
        assert_eq!(e.eval_display("user?.name ?? \"none\"", &locals), "Grace");
        assert!(take_warnings().is_empty());

        // What `?.` guarded before, and still does: a base that is absent.
        assert_eq!(e.eval_display("missing?.anything", &[]), "");

        // And a plain `.` is still strict. The divergence widens `?.`; it does
        // not weaken `.`, which is the whole point of having both.
        let _ = take_warnings();
        let _ = e.eval_display("user.nickname", &locals);
        assert_eq!(take_warnings().len(), 1, "`.` still raises on a missing property");
    }

    /// `===` and `!==` are the strict comparison under a JS spelling. No loose
    /// equality comes with them: `"5" === 5` is false, as in JS.
    #[test]
    fn js_equality_spellings_are_strict() {
        let mut e = engine();
        assert!(e.eval_bool("level === 82", &[]));
        assert!(!e.eval_bool("level !== 82", &[]));
        assert!(e.eval_bool("\"a\" === \"a\"", &[]));
        assert!(!e.eval_bool("\"5\" === 5", &[]), "no coercion, unlike JS `==`");
        assert!(e.eval_bool("\"5\" !== 5", &[]));
    }

    /// `n++` and `n--`, the counter idiom, which is Rux's own hello-world.
    ///
    /// Desugared in the fork to `n += 1` / `n -= 1`, so what is being checked
    /// here is that the spelling reaches the same place the long form does,
    /// including through a signal (an f64) rather than only an integer.
    #[test]
    fn increment_and_decrement() {
        let mut e = engine();
        let _ = take_warnings();

        e.run_handler("level++");
        assert_eq!(e.eval_display("level", &[]), "83");
        e.run_handler("level--");
        e.run_handler("level--");
        assert_eq!(e.eval_display("level", &[]), "81");
        assert!(take_warnings().is_empty(), "no warning: {:?}", take_warnings());

        // It is an assignment, so it tracks as a write like any other, which is
        // what makes a binding on `level` update.
        let written = e.run_handler_tracked("level++");
        assert!(written.contains("level"), "the write is tracked: {written:?}");
    }

    /// `++` works on a map property too, since it desugars to `+=` and inherits
    /// everything `+=` already handles.
    #[test]
    fn increment_reaches_a_property() {
        let mut e = engine();
        let _ = take_warnings();
        assert_eq!(
            e.eval_display("let c = #{ taps: 0 }; c.taps++; c.taps++; c.taps", &[]),
            "2"
        );
        assert!(take_warnings().is_empty(), "{:?}", take_warnings());
    }

    /// Arrow functions, in all four shapes a JS developer writes.
    ///
    /// Each is exactly the matching `|…|` form; the fork adds the spelling and
    /// nothing else.
    #[test]
    fn arrow_functions() {
        let mut e = engine();
        let _ = take_warnings();
        let nums = Value::list(vec![Value::Number(1.0), Value::Number(2.0), Value::Number(3.0)]);
        let locals = [("nums".to_string(), nums)];

        // `x => …`, the form nearly every callback is written in.
        assert_eq!(e.eval_display("nums.map(x => x * 2).join(\",\")", &locals), "2,4,6");
        // `(x) => …`, the same thing with parentheses, which is where the
        // ambiguity with an ordinary parenthesised expression begins.
        assert_eq!(e.eval_display("nums.map((x) => x + 1).join(\",\")", &locals), "2,3,4");
        // `(a, b) => …`, the shape that needs more than one token of lookahead
        // and the reason the token stream had to grow a buffer at all.
        assert_eq!(e.eval_display("nums.reduce(|sum, x| sum + x, 0)", &locals), "6");
        assert_eq!(e.eval_display("nums.filter((x, i) => i > 0).join(\",\")", &locals), "2,3");
        // `() => …`, no parameters.
        assert_eq!(e.eval_display("let f = () => 7; f.call()", &[]), "7");

        assert!(take_warnings().is_empty(), "{:?}", take_warnings());
    }

    /// The lookahead must not change what a parenthesised expression means.
    ///
    /// This is the whole risk of the change: `(a, b) => …` and `(a + b)` start
    /// identically, so a lookahead that guesses wrong would quietly break
    /// ordinary arithmetic rather than failing loudly.
    #[test]
    fn parentheses_still_mean_what_they_meant() {
        let mut e = engine();
        let _ = take_warnings();

        assert_eq!(e.eval_display("(2 + 3) * 4", &[]), "20");
        assert_eq!(e.eval_display("(level)", &[]), "82");
        assert_eq!(e.eval_display("(level) + 1", &[]), "83");
        // A parenthesised name followed by something that is *not* `=>`.
        assert_eq!(e.eval_display("(level) > 50", &[]), "true");
        // And the unit value, which shares its token with `() =>`.
        assert_eq!(e.eval_display("()", &[]), "");
        assert!(take_warnings().is_empty(), "{:?}", take_warnings());
    }

    /// `{ a: 1 }` is a map, as in JS, and `#{ a: 1 }` still is.
    #[test]
    fn bare_brace_maps() {
        let mut e = engine();
        let _ = take_warnings();
        let nums = Value::list(vec![Value::Number(1.0), Value::Number(2.0)]);
        let locals = [("nums".to_string(), nums)];

        assert_eq!(e.eval_display("let m = { a: 1, b: \"two\" }; m.b", &[]), "two");
        assert_eq!(e.eval_display("{ a: 1 }.a + 1", &[]), "2");
        assert_eq!(e.eval_display("let m = { \"x-y\": 3 }; m[\"x-y\"]", &[]), "3");
        assert_eq!(e.eval_display("let m = {}; keys(m).length", &[]), "0");
        assert_eq!(e.eval_display("{ a: { b: 5 } }.a.b", &[]), "5");
        assert_eq!(e.eval_display("[{ a: 1 }, { a: 2 }][1].a", &[]), "2");
        assert_eq!(e.eval_display("#{ a: 7 }.a", &[]), "7");
        // An arrow's body: JS needs `({ … })` here, this does not.
        assert_eq!(
            e.eval_display("nums.map(n => { id: n * 10 })[1].id", &locals),
            "20"
        );
        // `() => {}` is still an empty body, the no-op handler.
        assert_eq!(e.eval_display("let f = () => {}; f.call()", &[]), "");
        assert!(take_warnings().is_empty(), "{:?}", take_warnings());
    }

    /// A `{` that does not start with `name:` or `"string":` is a block, as
    /// before. `host::x` must not read as a key, since `::` is its own token.
    #[test]
    fn braces_that_are_not_maps_are_still_blocks() {
        let mut e = engine();
        let _ = take_warnings();

        assert_eq!(e.eval_display("let x = { let y = 2; y * 3 }; x", &[]), "6");
        assert_eq!(e.eval_display("let x = { level + 1 }; x", &[]), "83");
        assert_eq!(e.eval_display("let f = n => { n + 1 }; f.call(1)", &[]), "2");
        assert_eq!(e.eval_display("let f = n => { let d = n * 2; d }; f.call(4)", &[]), "8");
        assert_eq!(e.eval_display("if true { 1 } else { 2 }", &[]), "1");
        assert!(take_warnings().is_empty(), "{:?}", take_warnings());
    }

    /// **Annotations are erased.** Every form the type system adds parses and
    /// runs exactly as the same script would with its annotations deleted.
    #[test]
    fn annotations_are_erased() {
        let mut e = engine();
        let _ = take_warnings();
        let nums = Value::list(vec![Value::Number(1.0), Value::Number(2.0)]);
        let locals = [("nums".to_string(), nums)];

        assert_eq!(e.eval_display("let n: int = 2; n + 1", &[]), "3");
        assert_eq!(e.eval_display("const LIMIT: float = 4; LIMIT", &[]), "4");
        assert_eq!(e.eval_display("let s: string? = null; s ?? \"none\"", &[]), "none");
        assert_eq!(e.eval_display("let s: string? = none; s ?? \"empty\"", &[]), "empty");
        assert!(!e.eval_bool("none", &[]));
        assert!(e.eval_bool("let u = { a: none }; u.a == none", &[]));
        assert_eq!(
            e.eval_display("let t: { id: int, note?: string } = { id: 7 }; t.id", &[]),
            "7"
        );
        assert_eq!(
            e.eval_display("type Filter = \"all\" | \"open\"; let f: Filter = \"all\"; f", &[]),
            "all"
        );
        assert_eq!(e.eval_display("nums.map((n: float) => n * 10)[1]", &locals), "20");
        assert_eq!(e.eval_display("let add = (a: float, b: float) => a + b; add(2, 3)", &[]), "5");
        assert_eq!(e.eval_display("nums.map(n => { id: n })[0].id", &locals), "1");
        // `type` is a word only where a declaration can start.
        assert_eq!(e.eval_display("let type = 1; type + 1", &[]), "2");
        assert_eq!(e.eval_display("\"x\" is string", &[]), "true");
        assert!(take_warnings().is_empty(), "{:?}", take_warnings());
    }

    /// **`?[` guards a missing key**, as `?.` guards a missing property
    /// (DIVERGENCE.md, item 9), and a past-the-end index too. Plain `[` still
    /// raises on both. Also the upstream bug item 9 fixed on the way: a `?[`
    /// followed by more chain lost its guard.
    #[test]
    fn question_bracket_guards_a_missing_key() {
        let mut e = engine();
        let _ = take_warnings();
        assert_eq!(e.eval_display("let m = { x: 1 }; let k = \"nope\"; m?[k] ?? \"safe\"", &[]), "safe");
        assert_eq!(e.eval_display("let m = { x: 1 }; m?[\"x\"]", &[]), "1");
        assert_eq!(e.eval_display("let xs = [1]; xs?[5] ?? \"past\"", &[]), "past");
        assert_eq!(e.eval_display("let m = { x: 1 }; let k = \"no\"; m?[k].y ?? \"chain\"", &[]), "chain");
        assert_eq!(e.eval_display("let a = null; a?[0].x ?? \"null base\"", &[]), "null base");
        assert!(take_warnings().is_empty(), "{:?}", take_warnings());
        // Plain `[` is as strict as ever.
        let _ = e.eval_display("let m = { x: 1 }; m[\"nope\"]", &[]);
        assert_eq!(take_warnings().len(), 1, "a missing key under `[` still raises");
    }

    /// Functions with annotated parameters and results, called both ways.
    #[test]
    fn annotated_functions_run() {
        let mut e = Builder::new()
            .build(
                "fn dbl(x: float): float { x * 2 }\n\
                 fn label(t: { title: string }, i: int): string { `${i}. ${t.title}` }\n\
                 fn shape(): { a: float } { { a: 1 } }\n\
                 fn nothing() { 5 }",
            )
            .expect("compiles");
        assert_eq!(e.eval_display("dbl(4)", &[]), "8");
        assert_eq!(e.eval_display("label({ title: \"x\" }, 2)", &[]), "2. x");
        assert_eq!(e.eval_display("shape().a", &[]), "1");
        assert_eq!(e.eval_display("nothing()", &[]), "5");
    }

    /// A malformed annotation is a syntax error at the place it goes wrong,
    /// not a silently different program.
    #[test]
    fn a_malformed_annotation_is_a_syntax_error() {
        let fails = |src: &str| Builder::new().build(src).err().map(|e| e.message);
        assert!(fails("let x: = 1;").unwrap().contains("expecting a type after `:`"));
        assert!(fails("fn f(x: ) { x }").unwrap().contains("expecting a type"));
        assert!(fails("type T = ;").unwrap().contains("expecting a type after `=`"));
        assert!(fails("let x: { a int } = 1;").is_some());
        assert!(fails("fn f() { type T = int; 1 }").unwrap().contains("top level"));
        assert_eq!(fails("let x: { a: int, } = 1;"), None, "a trailing comma is allowed");
    }

    /// `forEach` with the JS-shaped callback, which is the case that motivated
    /// arrow functions in the first place.
    #[test]
    fn for_each_with_an_arrow() {
        let mut e = engine();
        let items = Value::list(vec![Value::Text("a".into()), Value::Text("b".into())]);
        let locals = [("items".to_string(), items)];
        let _ = take_logs();

        e.eval("items.forEach((item, i) => print(`${i}:${item}`))", &locals);
        assert_eq!(take_logs(), vec!["0:a", "1:b"]);
    }

    /// **A named `fn` can read and write the state around it.**
    ///
    /// This retires the single biggest trap in the language. Until the fork,
    /// rhai functions were scopeless: a `fn` could not see a top-level `let` at
    /// all, which is why every handler in every example and every doc had to be
    /// written inline, and why `/learn` spent a callout on it.
    #[test]
    fn a_function_sees_and_writes_the_scope_around_it() {
        let mut e = engine(); // has `level = 82`
        let _ = take_warnings();

        // Reading. Upstream this raised: `level` was not in the function's
        // scope, and no argument was passed.
        assert_eq!(e.eval_display("read_level()", &[]), "82");

        // Writing, which is the half that makes a reusable handler possible.
        e.run_handler("bump()");
        assert_eq!(e.eval_display("level", &[]), "83");
        e.run_handler("bump(); bump()");
        assert_eq!(e.eval_display("level", &[]), "85");

        // A function calling another function, both reaching the same state.
        // The narrower "signals are shared cells" design would not have covered
        // this: it is a plain read of a top-level name from two frames down.
        assert_eq!(e.eval_display("describe()", &[]), "level is 85");

        assert!(take_warnings().is_empty(), "{:?}", take_warnings());
    }

    /// The write a function makes is tracked like any other, so a binding that
    /// reads the signal actually updates.
    ///
    /// Without this the feature would look like it worked and the screen would
    /// not move, which is the failure mode this project keeps finding.
    #[test]
    fn a_write_from_inside_a_function_is_tracked() {
        let mut e = engine();
        let written = e.run_handler_tracked("bump()");
        assert!(written.contains("level"), "the write is seen: {written:?}");
    }

    /// A function's own locals stay its own: seeing the outer scope must not
    /// mean leaking into it.
    #[test]
    fn function_locals_do_not_escape() {
        let mut e = engine();
        let _ = take_warnings();
        assert_eq!(e.eval_display("with_local()", &[]), "5");
        // `temp` was declared inside the function and is gone.
        let _ = e.eval_display("temp", &[]);
        assert_eq!(take_warnings().len(), 1, "the local did not leak out");
        // And a parameter shadows an outer name for the call only.
        assert_eq!(e.eval_display("shadow(1)", &[]), "1");
        assert_eq!(e.eval_display("level", &[]), "82", "the outer name is unharmed");
    }

    /// JavaScript truthiness, in a condition and behind `!`.
    ///
    /// Upstream a condition had to already be a `bool`; anything else was a type
    /// error. Someone arriving from JS writes `if user { … }` and
    /// `r-if="items.length"`, and in binding position they are not thinking
    /// about a scripting language's type rules at all.
    #[test]
    fn js_truthiness() {
        let mut e = engine();
        let _ = take_warnings();

        // Numbers, strings and the empty value.
        assert!(e.eval_bool("1", &[]));
        assert!(!e.eval_bool("0", &[]));
        assert!(e.eval_bool("\"a\"", &[]));
        assert!(!e.eval_bool("\"\"", &[]));
        assert!(!e.eval_bool("null", &[]));
        // A non-empty string is truthy whatever it says, as in JS.
        assert!(e.eval_bool("\"0\"", &[]));
        assert!(e.eval_bool("\"false\"", &[]));

        // Inside the script, not only in a binding: this is the half that was
        // a type error before.
        assert_eq!(e.eval_display("if level { \"yes\" } else { \"no\" }", &[]), "yes");
        assert_eq!(e.eval_display("if 0 { \"yes\" } else { \"no\" }", &[]), "no");
        assert_eq!(e.eval_display("if \"\" { \"yes\" } else { \"no\" }", &[]), "no");

        // `!` on anything.
        assert!(e.eval_bool("!\"\"", &[]));
        assert!(!e.eval_bool("!\"a\"", &[]));
        assert!(e.eval_bool("!0", &[]));

        // `&&` and `||` short-circuit over any value.
        assert_eq!(e.eval_display("\"\" || \"fallback\"", &[]), "true");
        assert!(e.eval_bool("level && true", &[]));

        assert!(take_warnings().is_empty(), "{:?}", take_warnings());
    }

    /// An empty list and an empty map are **truthy**, which is the one place
    /// this departs from what most people would guess.
    ///
    /// Pinned deliberately. `r-if="items"` used to mean "there are items"; it
    /// now means "items exists", and `r-if="items.length"` is how to ask the
    /// other question. Any change here is a silent behaviour change in every
    /// document that ever wrote the short form.
    #[test]
    fn an_empty_collection_is_truthy() {
        let mut e = engine();
        let empty = [("rows".to_string(), Value::list(Vec::new()))];
        assert!(e.eval_bool("rows", &empty), "JS: every object is truthy");
        assert!(!e.eval_bool("rows.length", &empty), "and this is how to ask");

        let full = [("rows".to_string(), Value::list(vec![Value::Number(1.0)]))];
        assert!(e.eval_bool("rows", &full));
        assert!(e.eval_bool("rows.length", &full));
    }

    /// Division reads the way it reads in JS, and the special values are
    /// spelled the way JS spells them.
    #[test]
    fn division_is_not_integer_division() {
        let mut e = engine();
        let _ = take_warnings();
        assert_eq!(e.eval_display("10 / 3", &[]), "3.3333333333333335");
        assert_eq!(e.eval_display("10 / 2", &[]), "5", "a whole result stays whole");
        assert_eq!(e.eval_display("7 / 2", &[]), "3.5");
        // A signal was always an f64, so this half already worked; it is here so
        // the two spellings are pinned as agreeing.
        assert_eq!(e.eval_display("level / 4", &[]), "20.5");
        // As in JS, rather than raising.
        assert_eq!(e.eval_display("1 / 0", &[]), "Infinity");
        assert_eq!(e.eval_display("-1 / 0", &[]), "-Infinity");
        assert_eq!(e.eval_display("0 / 0", &[]), "NaN");
        // And NaN is falsy, which is what makes that survivable in a binding.
        assert!(!e.eval_bool("0 / 0", &[]));
        assert!(take_warnings().is_empty(), "{:?}", take_warnings());
    }

    /// Indexing with a number that arrived as an f64, which is what every signal
    /// is. If this fails, `items[i]` is broken for any `i` a document computed.
    #[test]
    fn indexing_with_a_signal_number() {
        let mut e = engine();
        let _ = take_warnings();
        let locals = [
            ("rows".to_string(), Value::list(vec![
                Value::Text("a".into()),
                Value::Text("b".into()),
                Value::Text("c".into()),
            ])),
            ("i".to_string(), Value::Number(1.0)),
        ];
        assert_eq!(e.eval_display("rows[i]", &locals), "b");
        assert_eq!(e.eval_display("rows[i + 1]", &locals), "c");
        assert!(take_warnings().is_empty(), "{:?}", take_warnings());
    }

    /// `null` is the empty value under the name someone arriving from JS uses.
    #[test]
    fn null_is_the_empty_value() {
        let mut e = engine();
        assert_eq!(e.eval_display("null", &[]), "");
        assert_eq!(e.eval_display("null ?? \"fallback\"", &[]), "fallback");
        // It is a literal, not state: it never reaches the signal set, so
        // nothing can subscribe to it.
        assert!(!e.declares("null"));
    }

    /// `now()` is milliseconds that only go forward, and a name of its own
    /// still shadows it (Tracer's AW-009).
    #[test]
    fn now_is_a_clock_that_goes_forward() {
        let mut e = engine();
        let Some(Value::Number(a)) = e.eval_value("now()", &[]) else { panic!("not a float") };
        std::thread::sleep(std::time::Duration::from_millis(5));
        let Some(Value::Number(b)) = e.eval_value("now()", &[]) else { panic!("not a float") };
        assert!(b - a >= 4.0, "{a} then {b}");
        assert_eq!(e.eval_display("{ let now = 5; now + 1 }", &[]), "6");
    }

    /// `null` leaves script as `Value::Null`, not the empty text, and comes
    /// back as `null`: in scope, and baked into a handler as a literal.
    #[test]
    fn null_survives_the_trip_out_of_script_and_back() {
        let mut e = engine();
        assert_eq!(e.eval_value("null", &[]), Some(Value::Null));
        let row = e.eval_value("{ title: \"a\", note: null }", &[]).unwrap();
        // A record nothing declared keeps its fields in the order written.
        assert_eq!(row, Value::map(vec![("title".into(), Value::Text("a".into())), ("note".into(), Value::Null)]));
        let locals = [("row".to_string(), row.clone())];
        assert_eq!(e.eval_value("row?.note ?? \"none\"", &locals), Some(Value::Text("none".into())));
        let baked = format!("let row = {}; row.note == null", row.to_rhai_literal());
        assert_eq!(e.eval_value(&baked, &[]), Some(Value::Bool(true)));
    }

    /// The JS names for operations rhai already had under other names, plus the
    /// two it did not have at all (`join`, `forEach`).
    #[test]
    fn js_collection_and_string_names_work() {
        let mut e = engine();
        let items = Value::list(vec![
            Value::Text("a".into()),
            Value::Text("b".into()),
            Value::Text("c".into()),
        ]);
        let locals = [("items".to_string(), items)];

        assert_eq!(e.eval_display("items.length", &locals), "3");
        assert_eq!(e.eval_display("\"hello\".length", &[]), "5");
        // A length is used to index and to build a range far more often than it
        // is displayed, and both need an integer. `.length` returning an f64
        // read correctly here and broke `keyed-list.rux`, so both uses are
        // pinned.
        assert_eq!(e.eval_display("items[items.length - 1]", &locals), "c");
        assert_eq!(
            e.eval_display("let n = 0; for i in 0..items.length { n += 1 } n", &locals),
            "3"
        );
        assert!(e.eval_bool("items.includes(\"b\")", &locals));
        assert!(!e.eval_bool("items.includes(\"z\")", &locals));
        assert_eq!(e.eval_display("items.indexOf(\"c\")", &locals), "2");
        assert_eq!(e.eval_display("items.indexOf(\"z\")", &locals), "-1");
        assert_eq!(e.eval_display("items.join(\"-\")", &locals), "a-b-c");
        assert_eq!(e.eval_display("items.slice(1).join(\"\")", &locals), "bc");
        assert_eq!(e.eval_display("items.slice(0, 2).join(\"\")", &locals), "ab");
        // JS's negative index, counting from the end.
        assert_eq!(e.eval_display("items.slice(-1).join(\"\")", &locals), "c");
        // Out of range clamps rather than raising, which is the reason to use
        // `slice` instead of indexing in the first place.
        assert_eq!(e.eval_display("items.slice(9).length", &locals), "0");

        assert_eq!(e.eval_display("\"Rux\".toUpperCase()", &[]), "RUX");
        assert_eq!(e.eval_display("\"Rux\".toLowerCase()", &[]), "rux");
        assert!(e.eval_bool("\"hello\".startsWith(\"he\")", &[]));
        assert!(e.eval_bool("\"hello\".endsWith(\"lo\")", &[]));
        assert!(e.eval_bool("\"hello\".includes(\"ell\")", &[]));
        assert_eq!(e.eval_display("\"hello\".indexOf(\"l\")", &[]), "2");
        assert_eq!(e.eval_display("\"hello\".slice(1, 3)", &[]), "el");
        assert_eq!(e.eval_display("\"ab\".repeat(3)", &[]), "ababab");
        assert_eq!(e.eval_display("\"hello\".charAt(1)", &[]), "e");
        assert_eq!(e.eval_display("\"hello\".charAt(99)", &[]), "");
    }

    /// `forEach` is the one array method with no rhai equivalent under any name.
    #[test]
    fn for_each_runs_a_callback_per_item() {
        let mut e = engine();
        let items = Value::list(vec![Value::Number(1.0), Value::Number(2.0)]);
        let locals = [("items".to_string(), items)];
        let _ = take_logs();

        e.eval("items.forEach(|x| print(x))", &locals);
        // "1", not rhai's "1.0": a printed number reads the way the same number
        // reads in a `{{ }}` binding.
        assert_eq!(take_logs(), vec!["1", "2"]);

        // JS hands the index as a second argument, and a one-parameter callback
        // still works, which is the form nearly everyone writes.
        e.eval("items.forEach(|x, i| print(`${i} ${x}`))", &locals);
        assert_eq!(take_logs(), vec!["0 1", "1 2"]);
    }

    /// Text becomes a number under JavaScript's names, with JavaScript's
    /// answers, which is what matching a route parameter against numeric ids
    /// needs (watchlist #11).
    #[test]
    fn text_becomes_a_number_as_in_javascript() {
        let mut e = engine();
        let n = |e: &mut Engine, src: &str| match e.eval_value(src, &[]) {
            Some(Value::Number(n)) => n,
            other => panic!("{src} gave {other:?}"),
        };
        assert_eq!(n(&mut e, "Number(\"2\") + 1"), 3.0);
        assert_eq!(n(&mut e, "Number(\" 2.5 \")"), 2.5);
        assert_eq!(n(&mut e, "Number(\"\")"), 0.0);
        assert!(n(&mut e, "Number(\"12px\")").is_nan());
        assert_eq!(n(&mut e, "Number(\"0x1F\")"), 31.0);
        assert_eq!(n(&mut e, "Number(true)"), 1.0);
        assert_eq!(n(&mut e, "parseInt(\"42px\")"), 42.0);
        assert_eq!(n(&mut e, "parseInt(\"-7.9\")"), -7.0);
        assert_eq!(n(&mut e, "parseInt(\"ff\", 16)"), 255.0);
        // Not a number is `none`, where JavaScript says `NaN`.
        assert_eq!(e.eval_value("parseInt(\"px\")", &[]), Some(Value::Null));
        assert_eq!(e.eval_display("parseInt(\"px\") ?? 5", &[]), "5");
        assert_eq!(n(&mut e, "parseFloat(\"12.5px\")"), 12.5);
        assert_eq!(n(&mut e, "parseFloat(\"1e3\")"), 1000.0);
        assert_eq!(n(&mut e, "parseFloat(\".5\")"), 0.5);
        assert_eq!(e.eval_value("parseFloat(\"abc\")", &[]), Some(Value::Null));
        assert_eq!(n(&mut e, "intDiv(7, 2)"), 3.0);
        assert_eq!(n(&mut e, "intDiv(-7, 2)"), -3.0, "toward zero");
        assert_eq!(n(&mut e, "2.7.trunc() + (-2.5).trunc() + 2.1.ceil() + 3.toFloat()"), 2.0 - 2.0 + 3.0 + 3.0);
        assert!(e.eval_bool("isNaN(Number(\"x\"))", &[]));
        assert_eq!(e.eval_display("String(2.5) + \"!\"", &[]), "2.5!");
        // The case that found it: an id from a route matched to a number.
        assert!(e.eval_bool("Number(\"2\") == 2", &[]));
    }

    /// `Ok`, `Err` and `unwrap` at run time.
    #[test]
    fn a_result_is_a_map_with_its_ok() {
        let mut e = engine();
        assert!(e.eval_bool("Ok(3).ok && Ok(3).value == 3", &[]));
        assert!(e.eval_bool("!Err(\"bad\").ok && Err(\"bad\").error == \"bad\"", &[]));
        assert_eq!(e.eval_display("Ok(4).unwrap() + 1", &[]), "5");
        assert!(e.eval_value("Err(\"bad\").unwrap()", &[]).is_none(), "unwrap on an error throws");
        assert!(e.eval_bool("Ok(1) is Result<int, string>", &[]));
        assert!(!e.eval_bool("Ok(\"x\") is Result<int, string>", &[]));
        assert!(e.eval_bool("Err(\"x\") is Result<int, string>", &[]));
        // `is` binds as `<` does on both sides.
        assert!(e.eval_bool("true == 2 is int", &[]));
    }

    /// An arrow held in a variable is called like a function, as in
    /// JavaScript, and `rux check` does not call that a typo. A real `fn` of
    /// the same name still wins, and a real typo is still reported.
    #[test]
    fn an_arrow_in_a_variable_is_called_like_a_function() {
        let mut e = Builder::new()
            .build("let out = signal(0); let twice = x => x * 2; fn add(a, b) { a + b + 100 }")
            .expect("build");
        let run = |e: &mut Engine, src: &str| {
            e.run_handler(src);
            e.eval_display("out", &[])
        };
        assert_eq!(run(&mut e, "let sum = (a, b) => a + b; out = sum(2, 3)"), "5");
        assert_eq!(run(&mut e, "let seven = () => 7; out = seven()"), "7");
        assert_eq!(run(&mut e, "let k = 10; let plus = x => x + k; out = plus(1)"), "11", "captures");
        assert_eq!(run(&mut e, "out = twice(21)"), "42", "declared in the script");
        assert_eq!(run(&mut e, "let bump = () => out += 1; out = 0; bump(); bump()"), "2");
        assert_eq!(run(&mut e, "let add = (a, b) => a * b; out = add(2, 3)"), "105", "a fn wins");

        assert!(e.unknown_calls("let sum = (a, b) => a + b; out = sum(2, 3)").is_empty());
        assert!(
            e.unknown_calls("let t = 2; out = [1, 2, 3].filter(x => x >= t).length").is_empty(),
            "a closure capturing a local compiles to `curry`, which is rhai's own"
        );
        assert_eq!(e.unknown_calls("out = nothing_here(1)").len(), 1, "a typo is still a typo");
    }

    /// Compiled code does not check what it spends, so a sandboxed document
    /// never runs it, even for text it was generated from.
    #[test]
    fn a_sandboxed_document_runs_interpreted_even_where_compiled_code_is_registered() {
        const TEXT: &str = "fn sandbox_probe_one(): int { return 1; }\n";
        fn body(_: &mut aot::Cx, _: Vec<aot::V>) -> aot::R<aot::V> {
            Ok(aot::V::Int(1))
        }
        static FNS: &[aot::Entry] = &[(0, 0, false, body)];
        aot::register(aot::source_hash([TEXT]), FNS, &[]);

        let trusted = Builder::new().build(TEXT).expect("builds");
        assert_eq!(trusted.compiled_functions(), 1, "registered code runs for a trusted document");

        let mut b = Builder::new();
        b.sandbox(Sandbox::new());
        let sandboxed = b.build(TEXT).expect("builds");
        assert_eq!(sandboxed.compiled_functions(), 0);
    }

    /// What a binding or handler builds at run time never passed the load
    /// check, so every native call asks again, whatever name reached it.
    #[test]
    fn a_native_call_is_refused_at_run_time_unless_its_module_was_granted() {
        let key = "native/rux/clipboard::writeText";
        let refused = |sandbox: Option<Sandbox>| {
            let mut b = Builder::new();
            b.interpreted();
            if let Some(s) = sandbox {
                b.sandbox(s);
            }
            let mut e = b.build("let level = signal(0);\n").expect("builds");
            let said = match e.ir.native_pub(key, vec![interp::V::str("x")]) {
                Ok(_) => String::new(),
                Err(interp::Flow::Fault(f)) => f.message,
                Err(_) => String::new(),
            };
            said.contains("not available")
        };
        assert!(!refused(None), "a trusted document is never refused");
        assert!(refused(Some(Sandbox::new())));
        assert!(!refused(Some(Sandbox::new().grant("clipboard"))));
        assert!(refused(Some(Sandbox::new().grant("settings"))));
    }

    /// A handler that never finishes is stopped and says so, instead of
    /// holding the UI thread for good (watchlist #31).
    #[test]
    fn an_endless_loop_is_stopped_and_reported() {
        let mut e = engine();
        // A small ceiling, so the test is quick in a debug build; the real one
        // is [`MAX_OPERATIONS`].
        e.set_max_operations(100_000);
        let _ = take_warnings();
        assert!(!e.run_handler("let n = 0; while true { n += 1; }"));
        let said: Vec<String> = take_warnings().into_iter().map(|w| w.message).collect();
        assert!(said.iter().any(|m| m.contains("without finishing")), "{said:?}");
        // And the engine is still usable afterwards.
        e.run_handler("level = 5");
        assert_eq!(e.eval_display("level", &[]), "5");
    }

    /// Upstream rhai #1126 (fixed in 1.26.0, after this fork's 1.25.1 base):
    /// the optimizer could delete a block's `let` while its reads kept their
    /// scope slot, so `b` below answered with `a`'s value, 1, and said nothing.
    /// Reproduced in the fork on 2026-09-24. Rux is clear of it only because
    /// it runs with the optimizer off, for its own reason (see `Builder::new`);
    /// this fails first if that is ever turned back on before the fix is in.
    #[test]
    fn a_block_local_read_by_a_switch_keeps_its_own_value() {
        let mut e = engine();
        assert!(e.run_handler("let a = 1; level = { let b = 99; switch b { _ => b } };"));
        assert_eq!(e.eval_display("level", &[]), "99");
    }

    /// Upstream rhai #1123 and #1117, backported into the fork 2026-09-24: a
    /// variable an arrow had captured never matched its `switch` case, and an
    /// exact case whose guard failed skipped the ranges. Both answered with
    /// the default branch and said nothing, and Rux arrows capture all the time.
    #[test]
    fn a_captured_variable_still_matches_its_switch_case() {
        let mut e = engine();
        assert!(e.run_handler(
            "let x = 5; let f = || x; level = switch x { 5 => 1, _ => 0 };"
        ));
        assert_eq!(e.eval_display("level", &[]), "1");
        assert!(e.run_handler(
            "let x = 5; level = switch x { 5 if false => 1, 0..10 => 2, _ => 0 };"
        ));
        assert_eq!(e.eval_display("level", &[]), "2");
    }

    /// The same loop, inside a closure a native method calls back. Upstream
    /// rhai found (after 1.26.1, unreleased at the fork's base) that
    /// operations counted inside such a callback were discarded, so this is
    /// the shape that could walk past the limit.
    #[test]
    fn an_endless_loop_inside_a_callback_is_stopped_too() {
        let mut e = engine();
        e.set_max_operations(100_000);
        let _ = take_warnings();
        let started = std::time::Instant::now();
        assert!(!e.run_handler("[1, 2].map(|x| { let n = 0; while true { n += 1; } })"));
        assert!(started.elapsed().as_secs() < 30, "stopped, not left running");
        let said: Vec<String> = take_warnings().into_iter().map(|w| w.message).collect();
        assert!(said.iter().any(|m| m.contains("without finishing")), "{said:?}");
    }

    /// The callback methods JavaScript has that rhai lacked or answered
    /// differently.
    #[test]
    fn every_find_index_and_sort_answer_as_javascript_does() {
        let mut e = engine();
        assert!(e.eval_bool("[1, 2, 3].every(x => x > 0)", &[]));
        assert!(!e.eval_bool("[1, 2, 3].every(x => x > 1)", &[]));
        assert_eq!(e.eval_display("[5, 6, 7].findIndex(x => x == 7)", &[]), "2");
        assert_eq!(e.eval_display("[5, 6, 7].findIndex(x => x == 9)", &[]), "-1");
        assert_eq!(e.eval_display("[3, 1, 2].sort((a, b) => a - b)[0]", &[]), "1");
        assert_eq!(e.eval_display("[3, 1, 2].sort((a, b) => b - a).join(\",\")", &[]), "3,2,1");
    }

    /// `log` is the printf-debugging the script tier had no way to do at all.
    /// Its sink is separate from the warning sink on purpose: output that is
    /// working as intended must not show up in the overlay's list of problems.
    #[test]
    fn log_collects_separately_from_warnings() {
        let mut e = engine();
        let _ = take_logs();
        let _ = take_warnings();

        e.eval("print(\"level is \" + level)", &[]);
        assert_eq!(take_logs(), vec!["level is 82"]);
        assert!(take_warnings().is_empty(), "a log is not a problem");

        // Repetition is kept, unlike warnings: a log printed ten times in a loop
        // is telling you it ran ten times.
        e.eval("print(1); print(1)", &[]);
        assert_eq!(take_logs().len(), 2);
    }

    /// Failures are reported in Rux's vocabulary, not rhai's, and each one says
    /// what to do about it.
    #[test]
    fn messages_are_phrased_for_a_rux_author() {
        // The commonest failure now that bindings are strict. The advice
        // includes the escape hatch, which is not guessable: `?.` does not
        // guard a missing property.
        let m = rux_phrasing("Property not found: nmae");
        assert!(m.contains("`nmae`"), "{m}");
        assert!(m.contains("spelling"), "{m}");
        assert!(m.contains("\"nmae\" in"), "the escape hatch is offered: {m}");

        let m = rux_phrasing("Variable not found: counter");
        assert!(m.contains("`counter` is not defined"), "{m}");
        assert!(m.contains("signal("), "it says how to declare one: {m}");

        // rhai names its own types in the argument list; the count is the part
        // worth keeping, and it is spelled for a human.
        assert_eq!(
            rux_phrasing("Function not found: greet (i64, ImmutableString)"),
            "there is no function `greet` taking 2 arguments"
        );
        assert_eq!(
            rux_phrasing("Function not found: greet (i64)"),
            "there is no function `greet` taking 1 argument"
        );
        assert_eq!(
            rux_phrasing("Function not found: greet ()"),
            "there is no function `greet` taking 0 arguments"
        );

        let m = rux_phrasing("'this' is a reserved keyword");
        assert!(m.contains("`this` is a reserved word"), "{m}");

        // Anything unrecognised passes through untouched. A slightly foreign
        // message beats a confidently wrong one, and this list is never
        // complete.
        assert_eq!(rux_phrasing("Runtime error: something odd"), "Runtime error: something odd");
    }

    /// End to end: a real typo in a real binding produces the rewritten message,
    /// so the six failure sites are actually routed through it.
    #[test]
    fn a_typo_in_a_binding_reads_as_rux() {
        let mut e = engine();
        let user = Value::map(vec![("name".into(), Value::Text("Grace".into()))]);
        let _ = take_warnings();
        let _ = e.eval_display("user.nmae", &[("user".to_string(), user)]);
        let warnings = take_warnings();
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].message.contains("there is no `nmae` on that value"),
            "rhai's wording did not survive: {}",
            warnings[0].message
        );
        assert!(
            !warnings[0].message.contains("Property not found"),
            "rhai's wording leaked: {}",
            warnings[0].message
        );
    }

    /// The same failing binding is re-evaluated on every build (and once per row
    /// in an `r-for`), so the sink must not grow a duplicate each time.
    #[test]
    fn repeated_failures_are_reported_once() {
        let mut e = engine();
        let _ = take_warnings();
        for _ in 0..5 {
            let _ = e.eval_display("nope(1)", &[]);
        }
        assert_eq!(take_warnings().len(), 1);
    }

    /// A working expression reports nothing.
    #[test]
    fn a_good_expression_is_silent() {
        let mut e = engine();
        let _ = take_warnings();
        assert_eq!(e.eval_display("double(4)", &[]), "8");
        assert!(take_warnings().is_empty());
    }

    fn engine() -> Engine {
        Builder::new().build(
            "let level = signal(82); \
             let items = signal([1, 2, 3]); \
             fn double(x) { x * 2 } \
             fn read_level() { level } \
             fn bump() { level++ } \
             fn describe() { \"level is \" + read_level() } \
             fn with_local() { let temp = 5; temp } \
             fn shadow(level) { level }",
        )
        .expect("build engine")
    }

    #[test]
    fn reads_and_evaluates_state() {
        let mut e = engine();
        assert_eq!(e.eval_display("level", &[]), "82");
        assert_eq!(e.eval_display("level - 2", &[]), "80");
        assert!(e.eval_bool("level > 50", &[]));
        assert!(!e.eval_bool("level < 20", &[]));
    }

    #[test]
    fn runs_inline_handlers_and_pure_fns() {
        let mut e = engine();
        e.run_handler("level = level - 5"); // inline statement mutates scope state
        assert_eq!(e.eval_display("level", &[]), "77");
        e.run_handler("level = level + 3");
        assert_eq!(e.eval_display("level", &[]), "80");
        // A pure script function is usable inside a binding.
        assert_eq!(e.eval_display("double(level)", &[]), "160");
    }

    /// rhai backtick template literals interpolate `${…}`, this is what makes
    /// `:style="`background: ${c}`"` work (no template-layer code in Rux).
    #[test]
    fn evaluates_backtick_string_interpolation() {
        let mut e = engine(); // has `level = 82`
        // Strings interpolate exactly, the common `:style`/`:class` case.
        assert_eq!(
            e.eval_display("`background: ${c}`", &[("c".into(), Value::Text("teal".into()))]),
            "background: teal"
        );
        // A whole-number signal renders as `82`, not rhai's float default
        // `82.0`, because `to_string` is overridden to Rux's own rule. It used
        // to differ, so `${level}px` in a `:style` and `{{ level }}` in text
        // showed the same value two ways in one window.
        assert_eq!(e.eval_display("`level is ${level}`", &[]), "level is 82");
        // A fraction keeps its fraction; only the empty tail goes.
        assert_eq!(
            e.eval_display("`half is ${h}`", &[("h".into(), Value::Number(2.5))]),
            "half is 2.5"
        );
        // The read is tracked, so a `:style` reading a signal reconciles on change.
        let (_, deps) = e.eval_value_tracked("`level: ${level}`", &[]);
        assert!(deps.contains("level"));
    }

    #[test]
    fn lists_and_locals() {
        let mut e = engine();
        let items = e.eval_value("items", &[]).unwrap();
        assert_eq!(items.as_list().unwrap().len(), 3);
        // A loop-local shadows for one evaluation.
        assert_eq!(e.eval_display("x + 1", &[("x".into(), Value::Number(4.0))]), "5");
    }

    fn deps(e: &mut Engine, src: &str, locals: &[(String, Value)]) -> Vec<String> {
        let (_, set) = e.eval_value_tracked(src, locals);
        let mut v: Vec<String> = set.into_iter().collect();
        v.sort();
        v
    }

    /// A binding reports exactly the signals it read, the subscription set.
    #[test]
    fn tracks_binding_dependencies() {
        let mut e = engine();
        assert_eq!(deps(&mut e, "level", &[]), ["level"]);
        assert_eq!(deps(&mut e, "level > 20", &[]), ["level"]);
        // A pure function reads its argument, not a phantom signal: `double`'s
        // parameter `x` is a local and must be filtered out, leaving just `level`.
        assert_eq!(deps(&mut e, "double(level)", &[]), ["level"]);
        // A loop-local is not a signal, so it contributes no dependency.
        assert_eq!(deps(&mut e, "x + 1", &[("x".into(), Value::Number(4.0))]), Vec::<String>::new());
        assert_eq!(deps(&mut e, "x + level", &[("x".into(), Value::Number(4.0))]), ["level"]);
        // Reading two signals subscribes to both.
        assert_eq!(deps(&mut e, "level + items[0]", &[]), ["items", "level"]);
    }

    /// A handler reports exactly the signals it changed, and nothing it left
    /// alone. This is what lets a write dirty only the affected bindings.
    #[test]
    fn tracks_handler_writes() {
        let mut e = engine();
        let changed = |e: &mut Engine, src: &str| {
            let mut v: Vec<String> = e.run_handler_tracked(src).into_iter().collect();
            v.sort();
            v
        };
        assert_eq!(changed(&mut e, "level = level - 5"), ["level"]);
        assert_eq!(e.eval_display("level", &[]), "77");
        // Writing a signal back to its own value is not a change.
        assert_eq!(changed(&mut e, "level = level"), Vec::<String>::new());
        // Touching one signal does not report the others.
        assert_eq!(changed(&mut e, "items = [9]"), ["items"]);
        assert_eq!(changed(&mut e, "level"), Vec::<String>::new()); // a bare read changes nothing
    }

    /// Every way a handler can change a signal is seen by the fork's write
    /// hook, which is all the handler's changes are found from now. Each case
    /// here is a path into the engine that reaches a variable differently.
    #[test]
    fn tracks_every_kind_of_write() {
        let changed = |src: &str| {
            let mut e = Builder::new()
                .build(
                    "let n = signal(1); let items = signal([1, 2]); \
                     let user = signal(#{ name: \"a\" }); let total = signal(0); \
                     fn bump() { n += 1; } fn push_one(list) { list.push(1); }",
                )
                .unwrap();
            let mut v: Vec<String> = e.run_handler_tracked(src).into_iter().collect();
            v.sort();
            v
        };
        // A method that changes its receiver.
        assert_eq!(changed("items.push(3)"), ["items"]);
        // An index and a property, written through a chain.
        assert_eq!(changed("items[0] = 9"), ["items"]);
        assert_eq!(changed("user.name = \"b\""), ["user"]);
        // A function writing a signal it reaches through the caller's scope.
        assert_eq!(changed("bump()"), ["n"]);
        // A closure writing what it captured.
        assert_eq!(changed("[1, 2].forEach(x => total += x)"), ["total"]);
        // A local that shadows a signal takes the write; the signal is untouched.
        assert_eq!(changed("let n = 5; n = 6;"), Vec::<String>::new());
        // A method that only reads is reported to the hook, and then compared
        // equal, so nothing is claimed.
        assert_eq!(changed("let k = items.len();"), Vec::<String>::new());
        // A script function handed the list gets a copy; the signal stays put.
        assert_eq!(changed("push_one(items)"), Vec::<String>::new());
    }

    // ── query() ─────────────────────────────────────────────────────────────

    /// A resolver standing in for the one the runtime installs, answering with
    /// two cards for `.card` and nothing for anything else.
    fn cards() -> ElementResolver {
        Arc::new(|selector: &str| match selector {
            ".card" => Some(vec![
                ElementFacts {
                    path: vec![0, 0],
                    tag: "view".into(),
                    id: Some("first".into()),
                    classes: vec!["card".into()],
                    bounds: Some(ElementBox { x: 4.0, y: 8.0, width: 120.0, height: 40.0 }),
                    selection: None,
                    scroll: None,
                    text: None,
                    field: None,
                },
                ElementFacts {
                    path: vec![0, 1],
                    tag: "view".into(),
                    id: None,
                    classes: vec!["card".into(), "wide".into()],
                    // Stands for a node with no box: hidden, or never laid out.
                    bounds: None,
                    selection: None,
                    scroll: None,
                    text: None,
                    field: None,
                },
            ]),
            "!" => None, // stands for a selector that does not parse
            _ => Some(Vec::new()),
        })
    }

    /// A number field bound to an `int` writes a whole number; into a
    /// `float`, or anything whose type is not known, the number as it is.
    #[test]
    fn a_number_written_into_an_int_is_cut_toward_zero() {
        let mut e = Builder::new()
            .build("type Row = { qty: int, price: float };
                    let count: int = signal(0);
                    let total: float = signal(0.0);
                    let rows: Row[] = signal([{ qty: 1, price: 1.0 }]);")
            .unwrap();
        e.assign_value("count", &Value::Number(2.7), &[]);
        e.assign_value("total", &Value::Number(2.7), &[]);
        e.assign_value("rows[0].qty", &Value::Number(-3.9), &[]);
        e.assign_value("rows[0].price", &Value::Number(-3.9), &[]);
        assert_eq!(e.eval_display("count", &[]), "2");
        assert_eq!(e.eval_display("total", &[]), "2.7");
        assert_eq!(e.eval_display("rows[0].qty", &[]), "-3");
        assert_eq!(e.eval_display("rows[0].price", &[]), "-3.9");
    }

    #[test]
    fn query_returns_handles_inside_a_handler() {
        let mut e = engine();
        with_elements(cards(), || {
            assert_eq!(e.eval_display("query(\".card\").length", &[]), "2");
            assert_eq!(e.eval_display("query(\".card\")[0].tag", &[]), "view");
            assert_eq!(e.eval_display("query(\".card\")[0].id", &[]), "first");
            assert_eq!(e.eval_display("query(\".card\")[1].classes.join(\" \")", &[]), "card wide");
            // A selector that matches nothing is an empty list, not an error.
            assert_eq!(e.eval_display("query(\".nope\").length", &[]), "0");
        });
    }

    /// `trim` hands back the trimmed string rather than emptying its receiver.
    ///
    /// rhai's trims in place and returns `()`, so `{{ name.trim() }}` rendered
    /// blank: the call returned nothing and the nothing was displayed. Every
    /// other string method here returns a value, and so does JavaScript's.
    #[test]
    fn trim_returns_the_trimmed_string() {
        let mut e = engine();
        assert_eq!(e.eval_display("\"  hi  \".trim()", &[]), "hi");
        // Chains, which the in-place version could not do at all.
        assert_eq!(e.eval_display("\"  a,b \".trim().split(\",\").length", &[]), "2");
        // And the receiver is untouched, so a signal is not silently emptied.
        assert_eq!(e.eval_display("let s = \" x \"; s.trim(); s", &[]), " x ");
    }

    /// Geometry reads back as plain numbers, so it does arithmetic like any
    /// other number in the language.
    #[test]
    fn geometry_reads_back_as_numbers() {
        let mut e = engine();
        with_elements(cards(), || {
            assert_eq!(e.eval_display("query(\".card\")[0].width", &[]), "120");
            assert_eq!(e.eval_display("query(\".card\")[0].height", &[]), "40");
            assert_eq!(e.eval_display("query(\".card\")[0].x", &[]), "4");
            assert_eq!(e.eval_display("query(\".card\")[0].y", &[]), "8");
            // And it is a number, not a string that happens to look like one.
            assert_eq!(e.eval_display("query(\".card\")[0].width / 2", &[]), "60");
        });
    }

    /// A node with no box reads as absent, never as zero. "Not laid out" and
    /// "laid out, and genuinely zero wide" are different answers and a script
    /// has to be able to tell them apart.
    #[test]
    fn geometry_of_an_unlaid_node_is_absent_not_zero() {
        let mut e = engine();
        with_elements(cards(), || {
            assert_eq!(e.eval_display("query(\".card\")[1].width ?? \"none\"", &[]), "none");
        });
    }

    /// The actions record an intent and nothing more. What focusing *means*
    /// belongs to the runtime, which is why this is a queue and not a call.
    #[test]
    fn the_actions_queue_rather_than_act() {
        let mut e = engine();
        let _ = take_element_actions();
        with_elements(cards(), || {
            e.eval_display("query(\".card\")[0].focus()", &[]);
            e.eval_display("query(\".card\")[1].scrollIntoView()", &[]);
            e.eval_display("blur()", &[]);
        });

        assert_eq!(
            take_element_actions(),
            vec![
                ElementAction::Focus(vec![0, 0], None),
                ElementAction::ScrollIntoView(vec![0, 1]),
                ElementAction::Blur,
            ],
            "in the order they were asked for"
        );
        assert!(take_element_actions().is_empty(), "draining empties the sink");
    }

    /// An absent id reads as absent, so `??` works on it like anything else.
    #[test]
    fn a_missing_id_is_absent_rather_than_empty() {
        let mut e = engine();
        with_elements(cards(), || {
            assert_eq!(e.eval_display("query(\".card\")[1].id ?? \"none\"", &[]), "none");
        });
    }

    /// The handler-only rule, which is enforced by the resolver simply not
    /// being installed rather than by a check anyone has to remember.
    #[test]
    fn query_outside_a_handler_is_an_error_not_an_empty_list() {
        let mut e = engine();
        let _ = take_warnings();

        assert_eq!(e.eval_display("query(\".card\").length", &[]), "");
        let warnings = take_warnings();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].message.contains("only available inside a handler"),
            "says why: {warnings:?}"
        );
    }

    /// A selector that cannot be parsed is reported. Answering "nothing
    /// matched" would make a typo indistinguishable from an empty result.
    #[test]
    fn an_unparseable_selector_is_reported() {
        let mut e = engine();
        with_elements(cards(), || {
            let _ = take_warnings();
            assert_eq!(e.eval_display("query(\"!\").length", &[]), "");
            let warnings = take_warnings();
            assert_eq!(warnings.len(), 1, "{warnings:?}");
            assert!(warnings[0].message.contains("not a selector"), "{warnings:?}");
        });
    }

    /// The install is scoped and restores what it replaced, so a handler that
    /// triggers another handler does not come back unable to query.
    #[test]
    fn nesting_restores_the_outer_resolver() {
        let mut e = engine();
        with_elements(cards(), || {
            with_elements(Arc::new(|_: &str| Some(Vec::new())), || {
                assert_eq!(e.eval_display("query(\".card\").length", &[]), "0");
            });
            assert_eq!(e.eval_display("query(\".card\").length", &[]), "2", "outer is back");
        });
        // And once outside every scope, the capability is gone again.
        let _ = take_warnings();
        assert_eq!(e.eval_display("query(\".card\").length", &[]), "");
        assert_eq!(take_warnings().len(), 1);
    }

    #[test]
    fn a_report_leaves_out_the_locals_the_runtime_wrote_in_front_of_a_handler() {
        assert_eq!(trim_expr("let __caught_by = \"|0.1.\"; go()"), "go()");
        assert_eq!(trim_expr("let __boundary = \"a\\\"b\"; let __caught_by = \"k\"; save(item)"), "save(item)");
        // A row's own local is the author's, and stays.
        assert_eq!(trim_expr("let item = 3; pick(item)"), "let item = 3; pick(item)");
        assert_eq!(trim_expr("go()"), "go()");
    }
}



