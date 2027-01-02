//! Rux runtime, milestones M2–M9.
//!
//! The document model: loads a `.rux` file, resolves its `use` component imports
//! (loading each imported `.rux`), builds the script [`Engine`] (merging the main
//! and component scripts, registering host functions), and builds the renderable
//! tree with bindings, directives, and component expansions resolved. Running an
//! `@tap` handler mutates engine state; `rebuild` refreshes the tree.
//!
//! [`Document`] is the unit everything else works in terms of. `rux-shell` owns
//! one and asks it for a tree each frame; `rux check` builds one and throws the
//! tree away, which is why checking a file needs no window and no GPU and runs
//! in CI.
//!
//! Handling an event does not rebuild the document. `rux-script` records which
//! signals each binding reads and which ones a handler writes, so a state change
//! patches the nodes that the written signals actually reach and reconciles the
//! lists that changed shape. A full rebuild is the fallback, not the path.
//!
//! Two things are collected rather than printed, because the same document is
//! loaded by a CLI, a window and a browser, and only the caller knows where
//! output belongs. [`Diagnostics`] carries the errors and warnings a load
//! produced; [`take_warnings`] drains the ones raised out of band. Loading a
//! document that cannot be parsed is not a panic: it is a [`LoadError`], so the
//! window can keep the last good tree on screen and show the overlay instead of
//! dying on a half-typed edit.

mod modules;
mod data_url;
pub mod remote;
pub mod bundle;
#[cfg(not(target_arch = "wasm32"))]
pub mod doc_cache;
pub mod fetch;
pub mod disk_cache;
mod source;
pub mod tailwind;
pub mod window_open;
mod remote_graft;
mod text_probe;
pub use text_probe::{install_text_shaper, TextShaper};
mod remote_view;
pub use remote_view::{RemoteFetch, MAX_LIVE as MAX_REMOTE_VIEWS};
pub use source::{reset_source, set_source, FsSource, MemorySource, Source};
/// Read a text file through whichever [`Source`] is in force, so a tool that
/// reads beside the loader (`rux check`'s own passes, a language server's
/// buffers) sees the same bytes the loader does.
pub use source::read_text as read_source;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rux_layout::{Handler, Node as LayoutNode, Offset};
use rux_parser::{Sfc, StyleInclude};
use rux_reactive::Value;
use rux_script::{Builder, Engine};
use rux_style::{BindingRegistry, Instances, Namespace, Swaps, DOCUMENT_NAMESPACE};
/// Re-exported so the shell can hand pointer/focus state and the window size in
/// without depending on `rux-style` directly.
pub use rux_reactive::json_string;
pub use rux_style::{
    Area, ColorScheme, Environment, Insets, InteractionState, Pointer, RoutePattern, Viewport, Warning,
};
/// Re-exported for the same reason: the shell owns the animator, because the
/// clock and the previous frame are its business and not the document's.
pub use rux_style::{Animator, FRAME_MS};
/// Re-exported so a built app can install the icons `rux build` chose for it.
///
/// The generated crate depends on this one and never on the icon data, by
/// design: a cargo dependency is resolved long before anyone knows which icons
/// a document names, so a full table behind this edge could not be shaken out.
/// What the generated crate receives instead is the handful it draws.
pub use rux_style::{set_icons, IconPath, MemoryIcons};
/// Re-exported so the shell can report a script-facing problem it is the only
/// one able to see, such as `tap()` naming an element with no box on screen.
pub use rux_script::warn_script;

/// Forget the state of every store shared between documents, as a hot reload
/// does so that the stores start again.
pub use rux_script::shared::reset as reset_shared_stores;
/// The same for a styling problem only a laid-out frame shows, such as an
/// `anchor()` naming nothing on screen.
pub use rux_style::warn_stylesheet;
/// Where a waiting native call's answer comes back: `set_waker`.
pub use rux_script::host;
/// Native modules: what an app's Rust registers, and what the generated
/// registration calls. Step 8 of docs/archive/language-build-log.md.
pub use rux_native as native;
/// Rux's own native functions, the file dialogs among them: their
/// interface, which a shell installs with code behind it.
pub mod builtins {
    pub use rux_script::native::{
        app_interface, background_interface, builtin_interface, clipboard_interface, links_interface, location_interface, network_interface, notifications_interface, permissions_interface, secrets_interface, set_media, settings_interface,
        window_interface, APP_MODULE, BACKGROUND_MODULE, LINKS_MODULE, LOCATION_MODULE, NETWORK_MODULE, BUILTIN_FNS, BUILTIN_MODULE, NOTIFICATIONS_MODULE, CLIPBOARD_MODULE, PERMISSIONS_MODULE, SECRETS_MODULE, SETTINGS_MODULE,
        WINDOW_MODULE,
    };
}
/// What is asked of an `<audio>`'s sound. See [`Document::take_media_requests`].
pub use rux_script::MediaAsk;
/// Compiled script functions, for the code a release build generates: step 9
/// of docs/archive/language-build-log.md.
pub use rux_script::aot;
/// Where a frame's time goes, when `RUX_PROFILE` is set.
pub use rux_script::profile;

/// Which component effects a change wakes. See `Document::run_instance_effects`.
#[derive(Clone, Copy)]
enum Wake<'a> {
    /// Those that read one of these document signals, or one of their own
    /// instance's computeds that moved with them (by instance).
    Signals(&'a HashSet<String>, &'a HashMap<String, HashSet<String>>),
    /// Every effect of one instance, just mounted.
    Mounted(&'a str),
    /// Those of one instance that read one of these names of its own state.
    Own(&'a str, &'a HashSet<String>),
}

/// How many rounds a chain of effects gets before it is stopped.
const MAX_EFFECT_ROUNDS: u32 = 8;

/// What a document opened from somewhere that is not the app's own is run
/// under: see [`Sandbox`].
pub use rux_script::sandbox::BUILTIN_GRANTS;
pub use rux_script::check::near_miss;
pub use rux_script::{Limits, Sandbox};

/// What a load is run on when its opener says nothing: set once by whoever
/// starts the process on untrusted documents (`rux run --sandbox`, the
/// playground), `None` for an app's own.
static DEFAULT_SANDBOX: std::sync::Mutex<Option<Sandbox>> = std::sync::Mutex::new(None);

/// Open every document of this process under `sandbox`, or none: what
/// [`Document::load_checked`], [`Document::load_window`] and
/// [`Document::from_source_checked`] use. A hot reload and a window an app
/// opens are loads too, so they are under it as well.
pub fn set_default_sandbox(sandbox: Option<Sandbox>) {
    *DEFAULT_SANDBOX.lock().unwrap_or_else(|e| e.into_inner()) = sandbox;
}

fn default_sandbox() -> Option<Sandbox> {
    DEFAULT_SANDBOX.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

thread_local! {
    /// The terms the document loaded last runs on, `None` for a trusted one.
    /// Every load sets it, so it is the latest document's: a process that
    /// holds a sandboxed document beside a trusted one is not what this is
    /// for (the playground and `rux run --sandbox` hold one).
    static CURRENT_SANDBOX: std::cell::RefCell<Option<Sandbox>> = const { std::cell::RefCell::new(None) };
}

/// A document is about to load, under `sandbox` or with none: what the rest of
/// the load and the builds after it consult.
fn enter_trust(sandbox: Option<Sandbox>) {
    rux_style::set_row_limit(sandbox.as_ref().map(|s| s.limits.max_nodes));
    CURRENT_SANDBOX.with(|s| *s.borrow_mut() = sandbox);
}

/// The terms the document running now is under, `None` for an app's own. What
/// a call that opens another document reads to hand on no more than it holds.
pub fn current_sandbox() -> Option<Sandbox> {
    CURRENT_SANDBOX.with(|s| s.borrow().clone())
}

/// Whether the current document may fetch an `<image>` from the network: a
/// trusted one always may, a sandboxed one when it was granted `images`. The
/// current one is the one loaded last until [`Document::make_current`] says
/// another.
pub fn remote_images_allowed() -> bool {
    CURRENT_SANDBOX.with(|s| s.borrow().as_ref().is_none_or(|s| s.names("images")))
}

/// Whether the current document may fetch the `<image>` at `url`: a trusted
/// one always may, a sandboxed one when it was granted `images`, or `images`
/// on the host `url` is on.
pub fn remote_image_allowed(url: &str) -> bool {
    CURRENT_SANDBOX.with(|s| s.borrow().as_ref().is_none_or(|s| s.allows_image(url)))
}

/// Why `src`, one file of a sandboxed document, may not be parsed: too big, or
/// its elements nest too deep. Read before the parser sees it, since parsing
/// recurses on nesting. `None` when the document is trusted or `src` is fine.
fn refuse_markup(src: &str) -> Option<String> {
    CURRENT_SANDBOX.with(|s| {
        let s = s.borrow();
        let s = s.as_ref()?;
        let limits = &s.limits;
        if src.len() > limits.max_source_bytes {
            return Some(format!(
                "this file is {} bytes; a sandboxed document may be at most {}",
                src.len(),
                limits.max_source_bytes
            ));
        }
        rux_parser::element_nesting_exceeds(src, limits.max_nesting).map(|_| {
            format!("elements are nested more than {} deep, the most a sandboxed document may have", limits.max_nesting)
        })
    })
}

/// A loaded `.rux` document: parsed source, imported components (by tag), the
/// script engine, and the current tree.
pub struct Document {
    sfc: Sfc,
    /// What the load found that no later build can find again: the import,
    /// prop and attribute checks, which read the whole template once. A
    /// rebuild replaces the overlay's list with what it raised, so these are
    /// put back each time, or a document whose `mounted` or `computed` ran
    /// dropped every one of them before `rux check` or the overlay saw it.
    load_checks: Vec<Warning>,
    /// What the last tap that raised anything raised: a failure, a stopped
    /// loop, a sandbox limit. Put back after every build like the load checks,
    /// since the press's own restyle replaces the list the moment the tap ends;
    /// replaced by the next tap that raises something, as prints are.
    tap_warnings: Vec<Warning>,
    /// What the runs of the tap now running raised, held by
    /// `hold_tap_warnings`; `None` outside a tap.
    tapping: Option<Vec<Warning>>,
    /// Whether the navigation now being guarded came from outside the app.
    /// True only for the length of an [`open_link`](Self::open_link) call.
    linked: bool,
    /// Every component file this document reached, by the key
    /// [`component_key`] gives it. Flat, because it is a registry and not a
    /// scope.
    components: HashMap<String, Sfc>,
    /// The scope: which tags each file may write, and what each one means.
    /// Keyed the same way, with the document itself under
    /// [`DOCUMENT_NAMESPACE`].
    namespaces: HashMap<String, Namespace>,
    engine: Engine,
    /// Directory the document was loaded from, `<image src>` resolves against it.
    base: PathBuf,
    /// The focused input, with its caret and selection, if any. Re-applied on
    /// every rebuild so both survive a state change.
    focus: Option<Focus>,
    /// Text the focused field shows in place of its value. See
    /// [`Document::set_draft`].
    draft: Option<String>,
    /// Where each patchable text binding lives and which signals force a rebuild,
    /// refreshed on every full build. Lets [`Document::patch`] update value
    /// bindings in place instead of throwing the tree away.
    registry: BindingRegistry,
    /// What the pointer is over / pressing, and which input has focus, the state
    /// `:hover`, `:active` and `:focus` match against. Owned here so every build
    /// (rebuild, reconcile, hot-reload) reproduces the same styling.
    state: InteractionState,
    /// Everything the operating system knows that `@media` can ask about:
    /// the window size, and the preferences and device metrics beside it.
    environment: Environment,
    /// What is currently wrong with this document, for the dev overlay.
    diagnostics: Diagnostics,
    /// Every component instance's private state, kept here because the tree it
    /// belongs to is rebuilt constantly and the state must not be.
    instances: Instances,
    /// Enter/leave swaps in flight, and what the last build showed. Beside
    /// `instances` and for the same reason: a swap has to outlive the tree.
    swaps: Swaps,
    /// The keyed list rows the last reconcile built, for the next to reuse.
    /// See [`rux_style::RowCache`].
    rows: rux_style::RowCache,
    /// How many reconciles built only their lists. See [`Document::reconcile_lists`].
    lists_alone: usize,
    /// How many whole-document builds so far. See [`Document::whole_builds`].
    whole: usize,
    /// How many reconciles built the whole document to splice part of it.
    /// See [`Document::splice_builds`].
    spliced: usize,
    /// How many reconciles looked at component instances on their own.
    /// See [`Document::components_built_alone`].
    components_alone: usize,
    /// How many reconciles built a `:class` or `:style` element on its own.
    /// See [`Document::styled_built_alone`].
    styled_alone: usize,
    /// Bindings read again in place. See [`Document::take_work`].
    values_run: usize,
    /// How many hover and press changes built only the boxes they reached.
    /// See [`Document::restyled_alone`].
    restyled_alone: usize,
    /// `computed` declarations, in declaration order, so one may read another
    /// declared above it and a single pass refreshes them all.
    computeds: Vec<Computed>,
    /// `effect` blocks, with what each read when it last ran.
    effects: Vec<Effect>,
    /// Which effects, by index, wrote each signal in the last round of
    /// effects: a change only an effect's own write made does not wake it.
    effect_writers: HashMap<String, Vec<usize>>,
    /// The same for components' effects, by instance key and index.
    instance_effect_writers: HashMap<String, Vec<(String, usize)>>,
    /// Whether what changes now waits to be put in the tree. See
    /// [`Document::hold_updates`].
    holding: bool,
    /// What has changed since the tree was last brought up to date, when
    /// something was held.
    held: Option<Held>,
    /// By component, the names in its script that stand for its props. See
    /// [`rux_style::names_of_props`].
    prop_names: HashMap<String, Vec<String>>,
    /// Props a rebuild found changed on a kept instance, and the computeds
    /// they moved, by instance: what wakes that instance's effects.
    prop_wake: HashMap<String, HashSet<String>>,
    /// A `<boundary>` was failed since the tree was built, so the next
    /// settling rebuilds it into its fallback: see [`Document::attribute_fault`].
    boundary_dirty: bool,
    /// The failure count a boundary was last asked about, so a failure
    /// belongs to the innermost call that saw it and not to the ones around.
    fault_attributed: u64,
    /// The `<boundary>` a handler was written in, by the `async fn` it started,
    /// so a failure after an `await` reaches the same boundary the handler's
    /// own would have.
    task_catchers: HashMap<u64, String>,
    /// The loop variables of the handler that started each waiting task, as
    /// they were then: it goes on with them.
    task_rows: HashMap<u64, Vec<(String, rux_reactive::Value)>>,
    /// What this document runs under, `None` for an app's own: the terms it was
    /// loaded with, kept so that a process holding more than one can say which
    /// is current. See [`Document::make_current`].
    terms: Option<Sandbox>,
    /// The files of a fetched document that was more than one, which its
    /// reads go through while it is the current one. `None` reads as the
    /// thread's provider does.
    bundle_source: Option<std::rc::Rc<dyn source::Source>>,
    /// The address the entry of a fetched document came from: what its
    /// relative `<image src>` is beside.
    base_url: Option<String>,
    /// What this document's sounds' keys start with (see
    /// `rux_style::set_media_prefix`): empty unless it is shown in a view.
    media_prefix: String,
    /// The catcher of the run that was dispatched last, for the tasks it
    /// started: they are registered when the caller finishes up.
    last_catcher: Option<String>,
    /// The loop variables of the same run.
    last_rows: Vec<(String, rux_reactive::Value)>,
    /// The document's own `mounted` / `unmounted` bodies.
    hooks: Hooks,
    /// Each component's `mounted` / `unmounted` bodies, by tag. Shared by every
    /// instance of that component, the same way its functions are: the code is
    /// one thing, the scope it runs in is per instance.
    component_hooks: HashMap<String, Hooks>,
    /// Each component's `computed` and `effect` declarations, by tag. Shared
    /// like its functions are; the scope each runs in is per instance.
    component_computeds: HashMap<String, Vec<Computed>>,
    component_effects: HashMap<String, Vec<Effect>>,
    /// The live copies, by instance key, each carrying its own dependency set.
    /// Created when an instance mounts and dropped when it is pruned, so an
    /// instance that is gone cannot be woken by a signal.
    instance_computeds: HashMap<String, Vec<Computed>>,
    instance_effects: HashMap<String, Vec<Effect>>,
    /// Live intervals, in the order they were started. See [`Timer`].
    timers: Vec<Timer>,
    /// `async fn`s that are waiting, by task id, with the instance that
    /// started each (`None` for the document). Owned the way an interval
    /// is: an instance that goes takes its tasks with it.
    tasks: Vec<(u64, Option<String>)>,
    /// The file line the `<script>` starts on, and how many lines of the
    /// engine's script are this document's own: what a task's failure line
    /// is mapped through.
    script_lines: (usize, usize),
    /// Each component's and module's file and the file line its `<script>`
    /// starts on, by linked name (`components/card`): where a failure in one
    /// of its `async fn`s is reported.
    unit_lines: HashMap<String, (PathBuf, usize)>,
    /// Instance keys whose mount has been drained.
    ///
    /// The pairing rule, and it is not bookkeeping for its own sake: a build can
    /// create an instance that the *next* build prunes before either hook has
    /// run, and firing `unmounted` for something that was never announced as
    /// mounted would run a save for a thing that was never on screen. An
    /// instance is in here from its mount being drained until its unmount is.
    mounted_instances: HashSet<String>,
    /// A script called `close()` and the shell has not taken it yet. See
    /// [`Document::take_close`].
    close_asked: bool,
    /// The [`rux_native::signal_epoch`] the native signals were last read at.
    native_epoch: u64,
    /// Whether a lifecycle drain is already running.
    ///
    /// A `mounted` body that writes a signal rebuilds, and a rebuild can mount
    /// something else. That is a loop worth running, but only once: the drain is
    /// a loop already, so a nested call would run the same bodies twice.
    settling: bool,
    /// Whether the document's `mounted` bodies have run.
    ///
    /// A flag rather than "run it during construction", because a hook that
    /// writes a signal must do so *after* the first tree exists, or it writes
    /// into a build that has already been laid out and the screen shows the
    /// value from before the hook ran.
    mounted_ran: bool,
    /// Where navigation has been, and where it is in that. See [`History`].
    history: History,
    /// The scroll offsets the next frame should adopt, set by a navigation and
    /// taken by the shell.
    ///
    /// An empty vector means the top, which is what a *new* navigation gets: a
    /// fresh page opens at its beginning. Back and forward carry the offsets
    /// recorded on the entry being returned to. `None` means no navigation has
    /// happened since the shell last looked, so whatever the user has scrolled
    /// to stands.
    pending_scroll: Option<Vec<Offset>>,
    /// Where the last laid-out frame put each node, handed in by the shell.
    ///
    /// Owned here because a handler runs against the document, not the window,
    /// and it is what `query()` reads geometry from. Empty until a frame has
    /// been laid out, which is the permanent state under `rux check`: it has no
    /// window and no GPU on purpose, so geometry there is absent rather than
    /// wrong.
    metrics: Vec<rux_layout::NodeMetrics>,
    /// `scrollIntoView` requests the shell has not taken yet.
    pending_reveals: Vec<Vec<usize>>,
    /// `tap()` requests the shell has not taken yet, in the order asked.
    pending_taps: Vec<Vec<usize>>,
    /// Forms a submit button asked to submit, by tree path, that the shell has
    /// not taken yet. The shell's, because a refused submission moves focus.
    pending_submits: Vec<Vec<usize>>,
    /// What was asked of `<audio>` elements' sounds, by key, that the shell,
    /// which holds the sounds, has not taken yet.
    pending_media: Vec<(String, rux_script::MediaAsk)>,
    /// `insertText` calls the shell has not taken yet: the field, with the
    /// selection the text replaces, and the text. The shell's, because the
    /// edit joins the field's undo, which the shell keeps.
    /// `clearHistory` calls go in the same queue, as `None`, so they keep
    /// their order with the inserts around them.
    pending_inserts: Vec<(Focus, Option<String>)>,
    /// Where each text field's selection was last, by `(model, row,
    /// instance)`, as `(anchor, caret)` in bytes: the focused one's as it
    /// moves, and a field left keeps where it was, as `el.selection` reports
    /// and `focus()` puts back.
    selections: HashMap<(String, Option<String>, Option<String>), (usize, usize)>,
    /// A `focus()` or `blur()` the shell has not taken yet. `Some(None)` is a
    /// blur, `Some(Some(f))` a focus, `None` nothing asked.
    ///
    /// A *request* rather than something applied here, which is the whole point.
    /// Focus is not one fact: this document owns the caret, and the shell
    /// separately owns which input keystrokes go to, plus the IME state, the
    /// blink timer and the text scroll. Calling `set_focus` here moves the caret
    /// and nothing else, so the input looks focused and swallows every key.
    /// Everything else in the shell goes through its one `set_focus_range`
    /// funnel, and so must this.
    pending_focus: Option<Option<Focus>>,
    /// The documents the tree's remote views show, by key. See `remote_view`.
    remotes: HashMap<String, remote_view::RemoteView>,
    /// How many times a remote view has been asked for, so an answer to an
    /// older asking is told from the current one.
    remote_gen: u64,
    /// Views that could not even be asked for (a grant, an address), failed
    /// the next time the shell asks what to fetch.
    remote_failures: Vec<(String, &'static str, String)>,
    /// Fetches the shell has not taken yet.
    remote_queue: Vec<remote_view::RemoteFetch>,
    /// What this document emits at its top level, when it is shown in a
    /// remote view: the view's page listens for it. `None` for any other.
    emitted_out: Option<Vec<(String, Option<Value>)>>,
    /// The tree as it stands. Read it as a `Node`; write it through
    /// [`Root::get_mut`], which is what tells the layout it changed.
    pub root: Root,
}

/// What moved while updates were held, for the one update that shows it. See
/// [`Document::hold_updates`].
#[derive(Default)]
struct Held {
    /// The document signals that moved, computeds among them.
    changed: HashSet<String>,
    /// Each instance whose state moved, with its state as the tree shows it.
    before: Vec<(String, Vec<(String, Value)>)>,
    /// The instance computeds a document signal moved, by instance.
    computeds: HashMap<String, HashSet<String>>,
    /// How many changes went into this.
    changes: usize,
}

/// The document's tree, with a number that moves whenever it is written.
///
/// A frame that only scrolls hands the layout the same tree it laid out
/// last frame, and the layout keeps what it found rather than walking a
/// tree of a thousand rows to learn that nothing moved (AW-018). The number
/// says so without the walk. Reading goes through `Deref`, so only a write
/// has to say what it is, and the compiler finds every one.
///
/// Numbers come from one counter for the whole process, so a document
/// loaded afresh, as a hot reload does, never repeats the number of the
/// one it replaced.
pub struct Root {
    node: LayoutNode,
    revision: u64,
    /// The boxes written through [`Root::get_mut_at`] and
    /// [`Root::get_mut_touching`], each with the revision that wrote it, for
    /// every revision after `log_from`. A write through [`Root::get_mut`] or
    /// [`Root::set`] could have been anywhere, so it starts the log again.
    /// See [`Root::touched_since`].
    log: Vec<(u64, Vec<usize>)>,
    log_from: u64,
}

/// How many writes the log keeps before it gives up and starts again: a
/// frame writes a handful, and a layout that missed more than this many lays
/// out everything, as it would have anyway.
const LOG_LIMIT: usize = 512;

fn next_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Root {
    pub fn new(node: LayoutNode) -> Self {
        let revision = next_revision();
        Self { node, revision, log: Vec::new(), log_from: revision }
    }

    /// The tree, to change. Counts as a change whether or not anything is,
    /// and as one that could be anywhere.
    pub fn get_mut(&mut self) -> &mut LayoutNode {
        self.revision = next_revision();
        self.log.clear();
        self.log_from = self.revision;
        &mut self.node
    }

    /// The box at `path`, to change it or anything inside it, and nothing
    /// else. Counts as a change there, so the layout can keep the rest.
    pub fn get_mut_at(&mut self, path: &[usize]) -> Option<&mut LayoutNode> {
        self.note(std::slice::from_ref(&path));
        node_at_mut(&mut self.node, path)
    }

    /// The whole tree, to change the boxes at `paths` and the boxes on the
    /// way to them, as [`rux_style::refresh_names`] does. Counts as a change
    /// at each of `paths`: what is on the way is laid out again anyway.
    pub fn get_mut_touching(&mut self, paths: &[Vec<usize>]) -> &mut LayoutNode {
        self.note(paths);
        &mut self.node
    }

    fn note<P: AsRef<[usize]>>(&mut self, paths: &[P]) {
        self.revision = next_revision();
        if self.log.len() + paths.len() > LOG_LIMIT {
            self.log.clear();
            self.log_from = self.revision;
            return;
        }
        for p in paths {
            self.log.push((self.revision, p.as_ref().to_vec()));
        }
    }

    /// Put a whole new tree in place.
    pub fn set(&mut self, node: LayoutNode) {
        self.revision = next_revision();
        self.log.clear();
        self.log_from = self.revision;
        self.node = node;
    }

    /// The boxes written since `revision`, by path, each with everything
    /// inside it: what a layout of `revision` has to look at again, the rest
    /// being as it was. `None` when that is not known, because a write could
    /// have been anywhere since then.
    pub fn touched_since(&self, revision: u64) -> Option<Vec<Vec<usize>>> {
        if revision < self.log_from || revision > self.revision {
            return None;
        }
        Some(self.log.iter().filter(|(r, _)| *r > revision).map(|(_, p)| p.clone()).collect())
    }

    /// A number that is the same only while the tree has not been written.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

/// The tree alone: two documents that show the same are equal in a dump,
/// whatever their numbers.
impl std::fmt::Debug for Root {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.node.fmt(f)
    }
}

impl std::ops::Deref for Root {
    type Target = LayoutNode;
    fn deref(&self) -> &LayoutNode {
        &self.node
    }
}

/// Compile every event handler and route guard in a template once, at load, and
/// warn about any that could not be compiled at all.
///
/// Nothing compiles a handler until the moment it is tapped, so a handler with a
/// syntax error used to reach the window, sit there looking like a button, and
/// do nothing when pressed, with the failure arriving only if somebody happened
/// to tap it while watching stderr. `rux check` did not catch it either, because
/// checking reuses the loader and the loader never looked.
///
/// Syntax, and the names of the functions called. A handler legitimately names
/// *variables* that do not exist until it runs, an `r-for` local or a
/// component's own state, and those are runtime lookups rather than compile
/// errors, so this cannot cry wolf about them. Functions are not like that:
/// nothing a row or an instance brings into scope can add a function name, so a
/// call that resolves nowhere resolves nowhere under every state.
///
/// That second half was missing until v0.7.1, and it was the expensive half.
/// rhai looks a function name up when the call runs, so `@tap="alert(…)"`
/// compiled clean and did nothing when tapped, while the same mistake inside
/// `{{ }}` was reported during the build. The two halves of the language
/// disagreed about whether a typo was worth mentioning.
///
/// Every handler in the template is checked, not only the ones currently on
/// screen, so a branch behind a false `r-if` is covered too.
fn check_handlers(
    template: &rux_parser::Element,
    engine: &rux_script::Engine,
    // Tags that name an imported component. A component takes any `@name` as a
    // listener for an event it emits, so the fixed gesture vocabulary does not
    // apply to one and checking against it would flag every custom event in
    // every app that uses them.
    component_tags: &TagProps,
) {
    check_attribute_shapes(template, component_tags);
    check_attribute_names(template, component_tags);
    for rux_parser::Attr { name, value, line, .. } in &template.attrs {
        if !name.starts_with('@') || value.trim().is_empty() {
            continue;
        }
        // Placed on the attribute's own line, not the element's. An element here
        // is routinely written across several lines and the handler is rarely on
        // the first of them.
        rux_script::located(Some(*line), || {
            if let Err(why) = engine.check_syntax(value) {
                rux_script::warn_script(format!("`{name}` handler will never run: {why}"));
                return; // it did not compile, so its calls are not worth reading
            }
            warn_unknown_calls(engine, value, &format!("the `{name}` handler"));
        });
    }
    // A `guard` is author code on the same terms, and it hides longer than a
    // handler does: nobody taps a guard, so a broken one is found by whoever
    // navigates, and what they see is a link that does nothing.
    if let Some(guard) = template.attr("guard").filter(|g| !g.trim().is_empty()) {
        let at = template.attr_line("guard");
        rux_script::located(at, || {
            if let Err(why) = engine.check_syntax(guard) {
                rux_script::warn_script(format!(
                    "the `guard` on <{}> will never run, so it can refuse nothing: {why}",
                    template.tag
                ));
            } else {
                warn_unknown_calls(
                    engine,
                    guard,
                    &format!("the `guard` on <{}>", template.tag),
                );
            }
        });
    }
    for child in &template.children {
        if let rux_parser::Node::Element(el) = child {
            check_handlers(el, engine, component_tags);
        }
    }
}

thread_local! {
    /// `scrollBy` requests the shell has not taken yet. Not a field of
    /// [`Document`]: it is held by value on `rux check`'s recursion, whose
    /// debug-build stack is spent (watchlist #41), and a request is made and
    /// taken within one frame.
    static PENDING_SCROLLS: std::cell::RefCell<Vec<ScrollRequest>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Where each scroller stood in the last frame, with the box it is, for
    /// `el.scrollLeft` and the rest. The shell's offsets, handed over each
    /// frame; not a field of [`Document`], for the reason above.
    static SCROLL_REGIONS: std::cell::RefCell<Vec<(rux_script::ElementBox, rux_script::ScrollFacts)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// One scroller as the shell saw it: its box, how far it is scrolled, and how
/// big its content is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollSnapshot {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub left: f32,
    pub top: f32,
    pub content_width: f32,
    pub content_height: f32,
}

/// A `scrollBy` or `scrollTo` a handler asked for, for the shell to apply.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollRequest {
    /// The element, which is the scroller (or sits in one).
    pub path: Vec<usize>,
    /// `by` is how far to move; otherwise where to go.
    pub x: f32,
    pub y: f32,
    pub by: bool,
    /// Glide there rather than jump (`scrollTo` with `smooth: true`).
    pub smooth: bool,
}

/// The events the runtime actually dispatches, without the `@`.
///
/// `tap` plus the seven in [`rux_layout::Gesture`]. Kept beside the check rather
/// than derived, because `tap` is not a `Gesture` (it is the finished gesture,
/// and is also what a keyboard activation produces) and a list of five that
/// silently means six is worse than a list of six.
const EVENT_NAMES: &[&str] = &[
    "tap", "press", "release", "longpress", "swipe", "drag", "contextmenu", "doubletap", "wheel",
    "dragstart", "dragmove", "dragenter", "dragover", "dragleave", "drop", "dragend",
    "gesturestart", "gesturechange", "gestureend", "pointermove",
    "scroll", "scrollend",
];

/// The events only an `<input>` has, on top of [`EVENT_NAMES`]: what happens to
/// its value and its focus, which no other element has.
const FIELD_EVENT_NAMES: &[&str] = &["input", "change", "focus", "blur", "select"];

/// The event only a file input has: its picker closed with nothing chosen.
const FILE_EVENT_NAMES: &[&str] = &["cancel"];

/// The events only an `<audio>` has: what its sound does.
const MEDIA_EVENT_NAMES: &[&str] = &rux_layout::Media::EVENTS;

/// The events only an `<image>` has: its picture came, or could not.
const IMAGE_EVENT_NAMES: &[&str] = &rux_layout::ImageEvents::EVENTS;

/// The events only a `role="form"` has: a submission that passed its checks,
/// and one that did not.
const FORM_EVENT_NAMES: &[&str] = &["submit", "invalid"];

/// The events every element has besides the pointer's: a key pressed while
/// focus is on it or inside it.
const KEY_EVENT_NAMES: &[&str] = &["key"];

/// The events only a `<screen>` has: the person asking to close the app.
const SCREEN_EVENT_NAMES: &[&str] = &["close"];

/// Attributes that mean something only by being present.
///
/// Writing `r-else=""` is not the same mistake as writing `r-else`: it reads as
/// though a condition were being supplied, and there is nowhere for one to go.
const VALUELESS_ATTRS: &[&str] = &["r-else", "fallback", "r-remote"];

/// Report attributes that are shaped wrong, as opposed to ones whose expression
/// is wrong.
///
/// Both of these were accepted in silence. `@class="big"` checked clean and did
/// nothing, which is the same silent-failure class the unhonored-CSS message
/// exists to close, and it is worse here because the gesture vocabulary is
/// fixed and known: there is no "not yet honored" to hide behind.
fn check_attribute_shapes(el: &rux_parser::Element, component_tags: &TagProps) {
    // Dragging and dropping. Only an element that carries something
    // (`drag-data`) can be picked up, so what belongs to a source says so.
    if rux_parser::is_element(&el.tag) {
        let has = |n: &str| el.attr(n).is_some() || el.attr(&format!(":{n}")).is_some();
        if !has("drag-data") {
            for name in ["drag-group", "@dragstart", "@dragmove", "@dragend"] {
                let bound = format!(":{name}");
                if let Some(attr) = el.attrs.iter().find(|a| a.name == name || a.name == bound) {
                    rux_script::located(Some(attr.line), || {
                        rux_script::error_script(format!(
                            "`{}` on <{}> does nothing without `drag-data`: only an element \
                             that carries something can be picked up. Add `drag-data=\"\u{2026}\"` \
                             (or `:drag-data`) to it",
                            attr.name, el.tag
                        ));
                    });
                }
            }
        } else if let Some(attr) = el.attrs.iter().find(|a| a.name == "@drag") {
            rux_script::located(Some(attr.line), || {
                rux_script::error_script(format!(
                    "`@drag` on <{}> will never run: it has `drag-data`, so a press that \
                     moves picks it up, and `@dragstart`, `@dragmove` and `@dragend` say so. \
                     Put `@drag` on another element, or drop `drag-data`",
                    el.tag
                ));
            });
        }
    }
    for (line, message) in window_open::remote_view_findings(el) {
        rux_script::located(Some(line), || rux_script::error_script(message));
    }
    let is_component = props_of(component_tags, &el.tag).is_some();
    for attr in &el.attrs {
        if let Some(event) = attr.name.strip_prefix('@') {
            // A component's `@name` is a listener for whatever it emits, so any
            // name is legitimate there.
            let field = el.tag == "input";
            let form = el.role().is_some_and(|r| r.eq_ignore_ascii_case("form"));
            let screen = el.tag == "screen";
            let file = field && el.attr("type") == Some("file");
            let media = matches!(el.tag.as_str(), "audio" | "video");
            let image = el.tag == "image";
            // A remote view hears whatever the document it shows emits, as a
            // component's tag does, and `@error` for a document that did not come.
            let remote = el.tag == "view" && el.attr("r-remote").is_some();
            if is_component
                || remote
                || (image && IMAGE_EVENT_NAMES.contains(&event))
                || EVENT_NAMES.contains(&event)
                || KEY_EVENT_NAMES.contains(&event)
                || (field && FIELD_EVENT_NAMES.contains(&event))
                || (file && FILE_EVENT_NAMES.contains(&event))
                || (form && FORM_EVENT_NAMES.contains(&event))
                || (screen && SCREEN_EVENT_NAMES.contains(&event))
                || (media && MEDIA_EVENT_NAMES.contains(&event))
            {
                continue;
            }
            let names = EVENT_NAMES
                .iter()
                .chain(KEY_EVENT_NAMES.iter())
                .chain(FIELD_EVENT_NAMES.iter().filter(|_| field))
                .chain(FILE_EVENT_NAMES.iter().filter(|_| file))
                .chain(FORM_EVENT_NAMES.iter().filter(|_| form))
                .chain(SCREEN_EVENT_NAMES.iter().filter(|_| screen))
                .chain(MEDIA_EVENT_NAMES.iter().filter(|_| media))
                .chain(IMAGE_EVENT_NAMES.iter().filter(|_| image))
                .map(|n| format!("`@{n}`"))
                .collect::<Vec<_>>()
                .join(", ");
            // Off an input or a form, its events are the likely mistake, so
            // say where they do belong.
            let only_input = if !field && FIELD_EVENT_NAMES.contains(&event) {
                format!(" `@{event}` belongs on an `<input>`.")
            } else if !file && FILE_EVENT_NAMES.contains(&event) {
                format!(" `@{event}` belongs on an `<input type=\"file\">`.")
            } else if !form && FORM_EVENT_NAMES.contains(&event) {
                format!(" `@{event}` belongs on the `<view role=\"form\">` around the fields.")
            } else if !screen && SCREEN_EVENT_NAMES.contains(&event) {
                format!(" `@{event}` belongs on the app's `<screen>`.")
            } else if !media && MEDIA_EVENT_NAMES.contains(&event) {
                format!(" `@{event}` belongs on an `<audio>` or a `<video>`.")
            } else {
                String::new()
            };
            rux_script::located(Some(attr.line), || {
                rux_script::error_script(format!(
                    "`@{event}` on <{}> is not an event Rux dispatches, so nothing \
                     will ever run it. The events are {names}.{only_input}",
                    el.tag,
                ));
            });
        }
        if VALUELESS_ATTRS.contains(&attr.name.as_str()) && attr.has_value {
            rux_script::located(Some(attr.line), || {
                rux_script::error_script(format!(
                    "`{}` takes no value, so `{}=\"{}\"` says something that cannot be \
                     read. Write `{}` on its own",
                    attr.name, attr.name, attr.value, attr.name
                ));
            });
        }
    }
}

/// The tags one file may write as components, each with the props its file
/// declares.
type TagProps = HashMap<String, Vec<rux_parser::PropDecl>>;

/// The declared props of the component `tag` names, written either way round,
/// as a tag may be: `<crew-detail>` and `<crew_detail>` are one component.
fn props_of<'a>(tags: &'a TagProps, tag: &str) -> Option<&'a [rux_parser::PropDecl]> {
    tags.get(tag)
        .or_else(|| tags.get(&tag.replace('_', "-")))
        .or_else(|| tags.get(&tag.replace('-', "_")))
        .map(Vec::as_slice)
}

/// The directives a component tag takes. It is not an element, so it has no
/// class, style, id or link of its own: those would land on nothing.
const COMPONENT_TAG_DIRECTIVES: &[&str] =
    &["r-for", "r-key", "r-if", "r-elif", "r-else", "r-keep", "r-transition", ":r-transition"];

/// The closest of `candidates` to `written`, if one is close enough to mean.
fn nearest<'a>(written: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let budget = match written.chars().count() {
        0..=3 => 1,
        4..=7 => 2,
        _ => 3,
    };
    candidates
        .into_iter()
        .map(|c| (rux_style::edit_distance(written, c), c))
        .filter(|(d, _)| *d <= budget)
        .min_by_key(|(d, _)| *d)
        .map(|(_, c)| c)
}

fn backticked(names: &[String]) -> String {
    names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
}

/// Refuse an attribute that means nothing where it is written.
///
/// An invented attribute used to be accepted in silence, and so did a near
/// miss: `:clas`, `:frobnicate`, a `:id` that looked like the bound form of
/// `id`. The rule is short: on one of Rux's elements, an attribute is one Rux
/// reads there; on a component tag, it is a prop that component declares with
/// `prop`, a listener, or a directive. Everything else is an error, since
/// nothing will ever read it.
///
/// A component tag also has to be given every prop it declared without a
/// default, since the component cannot show one it was never handed.
fn check_attribute_names(el: &rux_parser::Element, component_tags: &TagProps) {
    let report = |line: usize, message: String| {
        rux_script::located(Some(line), || rux_script::error_script(message));
    };
    if let Some(declared) = props_of(component_tags, &el.tag) {
        let names: Vec<String> = declared.iter().map(|p| p.name.clone()).collect();
        let mut passed: Vec<String> = Vec::new();
        for attr in &el.attrs {
            if attr.name.starts_with('@') || COMPONENT_TAG_DIRECTIVES.contains(&attr.name.as_str()) {
                continue;
            }
            let bare = attr.name.strip_prefix(':').unwrap_or(&attr.name);
            let snake = bare.replace('-', "_");
            if names.contains(&snake) {
                passed.push(snake);
                continue;
            }
            let declare = format!("Declare it in the component's <script> as `prop {snake};`");
            let theirs = if names.is_empty() {
                "it declares no props".to_string()
            } else {
                format!("its props are {}", backticked(&names))
            };
            let hint = if let Some(near) = nearest(&snake, names.iter().map(String::as_str)) {
                format!(" Did you mean `{near}`?")
            } else if ["class", "style", "id", "to", "role", "r-show"].contains(&bare) {
                format!(
                    " A component tag is not an element, so `{}` has nothing to land on: put it \
                     on an element inside the component, or wrap the tag in a `<view>`.",
                    attr.name
                )
            } else {
                String::new()
            };
            report(
                attr.line,
                format!(
                    "`{}` on <{}> is not a prop, so nothing reads it: {theirs}.{hint} {declare} \
                     if it should be one",
                    attr.name, el.tag
                ),
            );
        }
        for prop in declared.iter().filter(|p| p.default.is_none()) {
            if !passed.contains(&prop.name) {
                report(
                    el.line,
                    format!(
                        "<{}> needs `{}`: it is declared `prop {};` with no default, so the \
                         component has nothing to show for it. Pass `:{}=\"\u{2026}\"`, or give \
                         the declaration a default",
                        el.tag, prop.name, prop.name, prop.name.replace('_', "-")
                    ),
                );
            }
        }
    } else if rux_parser::is_element(&el.tag) {
        // A `<route>` stands in for its view's tag, so its bound attributes are
        // the view's props, checked as a tag's would be.
        let view = (el.tag == "route")
            .then(|| el.attr("view").and_then(|v| props_of(component_tags, v)))
            .flatten();
        for attr in &el.attrs {
            let name = attr.name.as_str();
            // A slider's range may be data (Mava's MS-020). Another kind of
            // input reads `min`, `max` and `step` once, as written.
            if el.tag == "input" && matches!(name, ":min" | ":max" | ":step") && el.attr("type") != Some("slider") {
                report(
                    attr.line,
                    format!(
                        "`{name}` on this <input> is thrown away: only `type=\"slider\"` reads a bound \
                         range. `{0}` is read once, as written. Write `{0}=\"\u{2026}\"`",
                        &name[1..]
                    ),
                );
                continue;
            }
            if name.starts_with('@') || rux_parser::is_known_attribute(&el.tag, name) {
                continue;
            }
            if let (Some(declared), Some(bare)) = (view, name.strip_prefix(':')) {
                let snake = bare.replace('-', "_");
                if declared.iter().any(|p| p.name == snake) {
                    continue;
                }
                let names: Vec<String> = declared.iter().map(|p| p.name.clone()).collect();
                let theirs = if names.is_empty() {
                    "it declares no props".to_string()
                } else {
                    format!("its props are {}", backticked(&names))
                };
                report(
                    attr.line,
                    format!(
                        "`{name}` on this <route> is handed to its view `{}` as a prop, and \
                         the view does not declare one: {theirs}. Declare it in the view's \
                         <script> as `prop {snake};`",
                        el.attr("view").unwrap_or_default()
                    ),
                );
                continue;
            }
            let known = rux_parser::attributes_of(&el.tag);
            let message = match name.strip_prefix(':') {
                Some(bare) if rux_parser::is_known_attribute(&el.tag, bare) => format!(
                    "`{name}` on <{}> is thrown away: `{bare}` has no bound form and is read \
                     once, as written. Write `{bare}=\"\u{2026}\"`, or bind something that \
                     has one, like `:class`",
                    el.tag
                ),
                _ => {
                    let bare = name.strip_prefix(':').unwrap_or(name);
                    // Two habits from Vue, worth naming outright: its `key` is
                    // `r-key` here, and its `v-` directives are `r-`.
                    let habit = match bare {
                        "key" => Some("r-key".to_string()),
                        _ => bare.strip_prefix("v-").map(|d| format!("r-{d}")),
                    };
                    let hint = habit
                        .as_deref()
                        .filter(|h| known.contains(h))
                        .or_else(|| nearest(bare, known.iter().copied()))
                        .map(|n| {
                            let n = if name.starts_with(':') && rux_parser::has_bound_form(&el.tag, n) {
                                format!(":{n}")
                            } else {
                                n.to_string()
                            };
                            format!(" Did you mean `{n}`?")
                        })
                        .unwrap_or_default();
                    format!(
                        "`{name}` is not an attribute of <{}>, so nothing reads it.{hint} \
                         <{}> takes {}",
                        el.tag,
                        el.tag,
                        known.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ")
                    )
                }
            };
            report(attr.line, message);
        }
    }
}

/// Check every `<route view>` against what its view declares: a prop it needs
/// and the path does not capture is one nothing will ever pass. `captured` is
/// what the enclosing routes' paths captured, which a nested view is handed
/// too.
fn check_route_views(el: &rux_parser::Element, component_tags: &TagProps, captured: &[String]) {
    let mut captured = captured.to_vec();
    if el.tag == "route" {
        if let Some(path) = el.attr("path") {
            captured.extend(
                path.split('/').filter_map(|seg| seg.strip_prefix(':')).map(str::to_string),
            );
        }
        let view = el.attr("view").and_then(|v| props_of(component_tags, v));
        let bound: Vec<String> = el
            .attrs
            .iter()
            .filter_map(|a| a.name.strip_prefix(':'))
            .map(|n| n.replace('-', "_"))
            .collect();
        for prop in view.into_iter().flatten().filter(|p| p.default.is_none()) {
            if !captured.contains(&prop.name) && !bound.contains(&prop.name) {
                rux_script::located(Some(el.line), || {
                    rux_script::error_script(format!(
                        "the view of this <route> needs `{0}`, declared `prop {0};` with no \
                         default, and neither the path captures `:{0}` nor the route passes \
                         `:{0}=\"\u{2026}\"`. Pass it, or give the declaration a default",
                        prop.name
                    ))
                });
            }
        }
    }
    for child in &el.children {
        if let rux_parser::Node::Element(child) = child {
            check_route_views(child, component_tags, &captured);
        }
    }
}

/// Report each call in `src` that could never resolve, named by where it is.
///
/// One warning per name rather than one per handler, because a handler with two
/// mistakes in it has two things to fix and a reader who sees one of them will
/// fix that one and re-run.
fn warn_unknown_calls(engine: &rux_script::Engine, src: &str, whose: &str) {
    for problem in engine.unknown_calls(src) {
        let message = format!("{whose} {}", problem.describe());
        // A call that resolves nowhere is definitely wrong in a page, which has
        // no caller. In a fragment it is only probably wrong: **only `fn`
        // definitions are shared into the one engine**, so a component's
        // handler legitimately calls a function its parent declared and it has
        // never heard of. Read on its own, that component is an incomplete
        // program, and the same is true of its props.
        if rux_script::is_fragment() {
            rux_script::warn_script(message);
        } else {
            rux_script::error_script(message);
        }
    }
}

/// The same report for the `fn` bodies in `<script>`.
///
/// Separate from [`check_handlers`] because it is per document rather than per
/// element, and because a `fn` nobody has called yet is the quietest place in
/// the language for a typo to sit: a handler at least fails the moment someone
/// taps it.
fn check_script_functions(
    engine: &rux_script::Engine,
    callers: &HashSet<String>,
    own_script_lines: usize,
    script_line: usize,
) {
    // At the line of the call, made file-relative as the names below are, so
    // the report points into the `<script>` rather than at no line at all.
    for (problem, at) in engine.unknown_calls_in_functions(own_script_lines) {
        // A retired name is the type checker's to report, which reaches the
        // hooks and `setInterval` blocks this does not: said once, not twice.
        if let rux_script::CallProblem::NoSuchFunction(name) = &problem {
            if rux_script::interp::stdlib::retired_free(name).is_some() {
                continue;
            }
        }
        let message = format!("a <script> function {}", problem.describe());
        rux_script::located(Some(at + script_line - 1), || {
            if rux_script::is_fragment() {
                rux_script::warn_script(message);
            } else {
                rux_script::error_script(message);
            }
        });
    }
    // Names, on weaker terms than calls. A call resolves through a registry
    // nothing in scope can add to; a name resolves through scope, and in Rux a
    // function runs in its **caller's** scope, so what is reported is only a
    // name declared nowhere at all, which no caller can be holding, because
    // there is no declaration of it to hold.
    for (name, at) in engine.unknown_names_in_functions(callers, own_script_lines) {
        // Script-relative to file-relative, the same arithmetic
        // `LoadError::in_script` does: the `<script>` body starts partway down
        // the file, and a line drawn without that offset lands in the template.
        // Reported at line 1 it pointed at `<template>` for a mistake in
        // `<script>`, which is the shape of wrong this project has already paid
        // for once.
        let line = at.map(|l| l + script_line - 1);
        rux_script::located(line, || {
            rux_script::error_script(format!(
                "a <script> function reads `{name}`, which is declared nowhere: \
                 no caller can have it in scope. Declare it with \
                 `let {name} = signal(\u{2026})`, or check the spelling"
            ));
        });
    }
}

/// The `type` declarations in a `.rux` file, as name and text. A file that
/// cannot be read or parsed declares none here; loading it says why.
fn declared_types_in(path: &Path) -> Vec<(String, String)> {
    let Some(sfc) = source::read_text(path).ok().and_then(|s| rux_parser::parse_sfc(&s).ok()) else {
        return Vec::new();
    };
    let (script, _) = extract_imports(&sfc.script);
    rux_script::Engine::declared_types(&script)
}

/// What checking each module found, reported against the module's own file.
fn report_module_findings(engine: &Engine, modules: &[modules::ModuleFile]) {
    for (name, findings) in engine.module_findings() {
        let Some(m) = modules.iter().find(|m| m.name == name) else { continue };
        for finding in findings {
            let line = finding.line.map(|l| l + m.script_line - 1);
            rux_script::in_file(Some(m.path.clone()), || {
                rux_script::located(line, || {
                    if finding.is_error {
                        rux_script::error_script(finding.message);
                    } else {
                        rux_script::warn_script(finding.message);
                    }
                })
            });
        }
    }
}

/// What the file at `path` exports, by name and whether each is a type,
/// when it is a module; `None` for a component or a file that does not read.
fn exports_in(path: &Path) -> Option<Vec<(String, bool)>> {
    let sfc = source::read_text(path).ok().and_then(|s| rux_parser::parse_sfc(&s).ok())?;
    if !sfc.module {
        return None;
    }
    let (script, _) = extract_imports(&sfc.script);
    modules::load(String::new(), path.to_path_buf(), script, sfc.script_line).ok().map(|m| m.exports)
}

/// Run the type checker over the document's own script and report what it
/// finds on the file's lines. See `docs/07-script.md`.
///
/// Only the document's own lines are reported: a component's functions ride
/// in the same script, and are the component's to answer for when it is the
/// file being checked, the rule [`check_script_functions`] follows too.
fn check_script_types(
    engine: &rux_script::Engine,
    sfc: &rux_parser::Sfc,
    own_lines: usize,
    imported_types: Vec<(String, String)>,
    support_types: Vec<(String, String, String)>,
    computeds: &[Computed],
    callers: &HashSet<String>,
    tags: &TagProps,
) {
    use rux_script::types::{parse_type, Type};
    let typed = |ty: &Option<String>| ty.as_deref().and_then(|t| parse_type(t).ok());
    let mut cx = rux_script::check::Context {
        imported_types,
        support_types,
        own_lines: Some(own_lines),
        caller_names: callers.clone(),
        template: template_for_types(&sfc.template, tags),
        ..Default::default()
    };
    // The router's names are in scope in every document. `params` and `query`
    // are `any` rather than a dictionary: under the dictionary rule every
    // `params.id` would need a `"id" in params` first.
    cx.provided.extend([
        (rux_script::ROUTE_SIGNAL.to_string(), Type::String),
        (rux_script::PARAMS_SIGNAL.to_string(), Type::Any),
        (rux_script::QUERY_SIGNAL.to_string(), Type::Any),
        (rux_script::CAN_BACK_SIGNAL.to_string(), Type::Bool),
        (rux_script::CAN_FORWARD_SIGNAL.to_string(), Type::Bool),
    ]);
    // A prop with no default is not in the script at all: the caller passes
    // it. Its type is what it was declared with. One with a default is a typed
    // `let` of that default, so the checker sees it declared.
    for prop in &sfc.props {
        if prop.default.is_none() {
            cx.provided.push((prop.name.clone(), typed(&prop.ty).unwrap_or(Type::Any)));
            if prop.ty.is_none() {
                rux_script::located(Some(prop.line + sfc.script_line - 1), || {
                    rux_script::warn_script(format!(
                        "`prop {0}` has no type, so nothing a tag passes as `{0}` is checked. \
                         Say what it takes: `prop {0}: T;`",
                        prop.name
                    ))
                });
            }
        }
    }
    // Opened on its own, a component's computeds are placeholders until a
    // caller's props exist (`defer_computeds`), so they are taken at their word.
    if !sfc.props.is_empty() {
        cx.placeholders = computeds.iter().map(|c| (c.name.clone(), typed(&c.ty))).collect();
    }
    let recording = TYPE_TABLE.with(|t| t.borrow().is_some());
    // What is checked is the file's own script, whole: its `computed`,
    // `effect`, `prop` and lifecycle declarations are statements the checker
    // reads, where the engine's script has them taken out (and, in a
    // document, has its components' functions added). So its props come from
    // their declarations, not from `cx`, and nothing is a placeholder. A
    // script Rux cannot parse whole is checked as the engine has it.
    let mut whole = rux_syntax::parse(&sfc.script, rux_syntax::Options { declarations: true }).ok();
    // Its imported names, linked as the engine's were, and what does not link
    // said where it is written.
    let mut cx = engine.linked_context(&cx);
    if let Some(script) = &mut whole {
        for problem in engine.link(script) {
            let line = rux_syntax::LineIndex::new(&sfc.script).line_col(&sfc.script, problem.span.start as usize).0;
            rux_script::located(Some(line + sfc.script_line - 1), || rux_script::error_script(problem.message));
        }
    }
    let coverage = std::env::var_os("RUX_IR_COVERAGE").is_some();
    let lowering = whole.is_some() && (cfg!(debug_assertions) || coverage);
    let (findings, mut table, record) = match &whole {
        Some(script) => {
            cx.provided.retain(|(name, _)| !sfc.props.iter().any(|p| p.name == *name));
            cx.placeholders.clear();
            cx.own_lines = None;
            engine.check_types_full(Some((script, &sfc.script)), &cx, recording, lowering)
        }
        None => engine.check_types_full(None, &cx, recording, false),
    };
    if let (true, Some(script)) = (lowering, &whole) {
        let had_errors = findings.iter().any(|f| f.is_error);
        lower_and_verify(script, &record, &cx, sfc, had_errors, coverage);
    }
    if recording {
        // The same arithmetic as the findings below.
        for seen in &mut table.seen {
            if !seen.template {
                seen.line += sfc.script_line - 1;
            }
        }
        for guess in &mut table.guesses {
            guess.line += sfc.script_line - 1;
        }
        TYPE_TABLE.with(|t| {
            if let Some(kept) = t.borrow_mut().as_mut() {
                kept.seen.extend(table.seen);
                kept.guesses.extend(table.guesses);
            }
        });
    }
    for finding in findings {
        // A template's finding is on a line of the file already.
        let line = if finding.template { finding.line } else { finding.line.map(|l| l + sfc.script_line - 1) };
        rux_script::located(line, || {
            if finding.is_error {
                rux_script::error_script(finding.message);
            } else {
                rux_script::warn_script(finding.message);
            }
        });
    }
}

/// The file's script lowered to the typed IR and held to the IR's rules:
/// step 4 of `docs/archive/language-build-log.md`. Debug builds do this on every load, and a
/// broken rule is a bug in the lowering, so it panics. A program with a type
/// error is not held to them: the checker has already said what is wrong.
///
/// With `RUX_IR_COVERAGE` set it also says, on stderr, one line each, what
/// the IR could not be built from: `untyped: <line>: <text>` for an
/// expression the checker gave no type, `unsupported: <what>: <text>` for
/// syntax the IR has no node for, `ir problem: …` for a broken rule, and a
/// total, so a survey over many files can count them. `RUX_IR_PRINT` prints
/// the IR too.
fn lower_and_verify(
    script: &rux_syntax::ast::Script,
    record: &rux_script::check::Record,
    cx: &rux_script::check::Context,
    sfc: &rux_parser::Sfc,
    had_errors: bool,
    coverage: bool,
) {
    use rux_script::check::untyped;
    use rux_script::profile::{time, Phase};
    // Only for the report: `Instant` does not exist on the web, where a
    // debug build lowers too.
    let started = coverage.then(std::time::Instant::now);
    let (unit, problems) = time(Phase::Lower, || {
        let unit = rux_script::lower::lower(script, &sfc.script, record, &cx.provided);
        let problems = if had_errors { Vec::new() } else { rux_ir::verify::unit(&unit) };
        (unit, problems)
    });
    let lowered = started.map_or(0, |s| s.elapsed().as_micros());
    if coverage {
        let mut n = 0;
        for (line, text) in untyped(script, &sfc.script, &record.script) {
            eprintln!("untyped: {}: {text}", line + sfc.script_line - 1);
            n += 1;
        }
        for piece in &record.pieces {
            for (_, text) in untyped(&piece.script, &piece.src, &piece.types) {
                eprintln!("untyped: {} ({}): {text}", piece.line, piece.what);
                n += 1;
            }
        }
        for x in &unit.unsupported {
            let text = match x.piece {
                None => sfc.script.get(x.at.start as usize..x.at.end as usize).unwrap_or_default(),
                Some(i) => record.pieces[i].src.get(x.at.start as usize..x.at.end as usize).unwrap_or_default(),
            };
            let text: String = text.chars().take(60).collect();
            eprintln!("unsupported: {}: {text}", x.what);
        }
        for problem in &problems {
            eprintln!("ir problem: {problem}");
        }
        if std::env::var_os("RUX_IR_PRINT").is_some() {
            eprint!("{}", rux_ir::print::unit(&unit));
        }
        let pieces: usize = record.pieces.iter().map(|p| p.types.of.len()).sum();
        eprintln!(
            "untyped total: {n}, typed: {} in the script and {pieces} in {} template pieces,              lowered and verified in {} us{}",
            record.script.of.len(),
            record.pieces.len(),
            lowered,
            if had_errors { ", not verified: it has type errors" } else { "" }
        );
    } else if cfg!(debug_assertions) && !problems.is_empty() {
        panic!(
            "the typed IR broke its own rules:
{}

{}
{}",
            problems.join("
"),
            sfc.script,
            rux_ir::print::unit(&unit)
        );
    }
}

/// The template as the type checker reads it: what every expression in it has
/// to be, which only the runtime knows, since it is what an attribute of an
/// element takes and what an event hands over. See `docs/07-script.md`,
/// "Templates".
fn template_for_types(root: &rux_parser::Element, tags: &TagProps) -> Vec<rux_script::check::Tpl> {
    let mut out = Vec::new();
    element_for_types(root, tags, &mut out);
    out
}

/// A type written as text here, where it is a constant of the runtime's.
fn runtime_type(text: &str) -> rux_script::types::Type {
    rux_script::types::parse_type(text).unwrap_or_else(|e| panic!("`{text}`: {}", e.message))
}

/// What a text field's `@input` says its edit was, as `event.kind`: typed
/// (keys and the keyboard's own input), or the field's undo or redo, a
/// paste, a cut, a script's `insertText`, a dragged text, or autofill.
const INPUT_KINDS: &str =
    r#""type" | "paste" | "cut" | "undo" | "redo" | "insert" | "drop" | "autofill""#;

/// What `event` is in `@name` on `el`. `any` where nothing is known. The
/// gestures' and keys' are named, in `rux_script::native::event_types`.
fn event_type(el: &rux_parser::Element, name: &str, tags: &TagProps) -> rux_script::types::Type {
    use rux_script::types::Type;
    let text = match name {
        "tap" | "press" | "release" | "longpress" | "contextmenu" | "doubletap" | "pointermove" => "TapEvent".to_string(),
        "key" => "KeyEvent".to_string(),
        "wheel" => "WheelEvent".to_string(),
        "drag" => "DragEvent".to_string(),
        "dragstart" | "dragmove" | "dragenter" | "dragover" | "dragleave" | "drop" | "dragend" => {
            "DropEvent".to_string()
        }
        "scroll" | "scrollend" => "ScrollEvent".to_string(),
        "gesturestart" | "gesturechange" | "gestureend" => "GestureEvent".to_string(),
        "swipe" => "SwipeEvent".to_string(),
        // Where the caret and the selection are, in characters of the value.
        "select" if el.tag == "input" => "SelectEvent".to_string(),
        "input" | "change" | "focus" | "blur" if el.tag == "input" => {
            // A number field bound to a signal hands over the number the signal
            // holds; everything else hands over text, or has not been measured.
            let value = match el.attr("type") {
                Some("number") if el.attr("r-model").is_some() => "float",
                Some("checkbox" | "switch" | "slider") => "any",
                // The value picked: a number when the options' values are.
                Some("select") => "any",
                // What was chosen: a file input's `@change` comes only after a pick.
                Some("file") if el.attr("multiple").is_some() => "File[]",
                Some("file") => "File",
                _ => "string",
            };
            // A typed-in field's `@input` says what kind of edit it was
            // (Tracer's AW-050).
            let typed = !matches!(
                el.attr("type"),
                Some("checkbox" | "switch" | "slider" | "file" | "select" | "radio")
            );
            if name == "input" && typed && value == "string" {
                "InputEvent".to_string()
            } else if name == "input" && typed {
                format!("{{ value: {value}, kind: {INPUT_KINDS}, data: string }}")
            } else {
                format!("{{ value: {value} }}")
            }
        }
        // Where the sound is, as it is now.
        "play" | "pause" | "ended" | "timeupdate" if matches!(el.tag.as_str(), "audio" | "video") => {
            "{ currentTime: float, duration: float? }".to_string()
        }
        // Why it could not be played: `kind` as a `Sound`'s errors have it.
        "error" if matches!(el.tag.as_str(), "audio" | "video") => "{ kind: string, message: string }".to_string(),
        // Loaded: its length, and a video's picture size as `videoWidth` and
        // `videoHeight` (0 for a sound, as a browser has it).
        "loadedmetadata" if matches!(el.tag.as_str(), "audio" | "video") => {
            "{ duration: float?, videoWidth: int, videoHeight: int }".to_string()
        }
        // The picture's own size, as `naturalWidth` and `naturalHeight`.
        "load" if el.tag == "image" => "{ width: int, height: int }".to_string(),
        "error" if el.tag == "image" => "{ message: string }".to_string(),
        // A remote view whose document did not come: `kind` as the boundary's
        // `error` has it.
        "error" if el.tag == "view" => "{ message: string, kind: string }".to_string(),
        // Every failure, by field; one that passed is not there at all.
        "submit" | "invalid" => {
            let mut fields = vec![rux_script::types::Field {
                name: "values".to_string(),
                optional: false,
                ty: form_values_type(el, tags),
            }];
            if name == "invalid" {
                fields.push(rux_script::types::Field {
                    name: "errors".to_string(),
                    optional: false,
                    ty: runtime_type("{ [string]: string }"),
                });
            }
            return Type::Record(fields);
        }
        _ => return Type::Any,
    };
    runtime_type(&text)
}

/// What a form's `event.values` holds: an entry for every bound field in it,
/// under its `name`, or the name of what it binds when it has none. The fields
/// are in the markup, so it is a record of them. One under an `r-if` or an
/// `r-for` may not be there, or may be several, so it is optional and `any`.
/// A component inside the form can hold fields the markup here does not show,
/// and then all that is known is that it is a dictionary.
fn form_values_type(form: &rux_parser::Element, tags: &TagProps) -> rux_script::types::Type {
    use rux_script::types::{Field, Type};
    fn walk(el: &rux_parser::Element, tags: &TagProps, maybe: bool, out: &mut Vec<Field>) -> bool {
        for child in &el.children {
            let rux_parser::Node::Element(c) = child else { continue };
            if props_of(tags, &c.tag).is_some() || c.tag == "slot" {
                return false;
            }
            let maybe = maybe || ["r-if", "r-elif", "r-else", "r-for"].iter().any(|d| c.attrs.iter().any(|a| a.name == *d));
            if let (true, Some(bind)) = (c.tag == "input", c.attr("r-model")) {
                let name = c.attr("name").unwrap_or(bind).trim().to_string();
                let ty = match c.attr("type") {
                    _ if maybe => Type::Any,
                    Some("number" | "slider") => Type::Float,
                    Some("checkbox" | "switch") => Type::Bool,
                    Some("file") => file_model_type(c),
                    _ => Type::String,
                };
                match out.iter_mut().find(|f| f.name == name) {
                    // Twice, as a radio group is: one value. A name used by
                    // fields of different kinds is left unchecked.
                    Some(f) if f.ty != ty => f.ty = Type::Any,
                    Some(_) => {}
                    None => out.push(Field { name, optional: maybe, ty }),
                }
            }
            if !walk(c, tags, maybe, out) {
                return false;
            }
        }
        true
    }
    let mut fields = Vec::new();
    if walk(form, tags, false, &mut fields) {
        Type::Record(fields)
    } else {
        runtime_type("{ [string]: any }")
    }
}

/// What a bound `:name` on a built-in `<tag>` takes. `None` for one that is
/// not a bound form at all, which is reported elsewhere.
fn bound_type(tag: &str, name: &str) -> Option<rux_script::types::Type> {
    let text = match (tag, name) {
        (_, "class") => "string | string[] | { [string]: bool }",
        (_, "style") => "string | { [string]: any }",
        (_, "to") => "string",
        // Progress, 0 to 1, or nothing while no swap is being driven.
        (_, "r-transition") => "float?",
        ("image" | "audio" | "video" | "view", "src") | ("video", "poster") | ("path", "d") => "string",
        // What a remote view is granted, and the values it is handed.
        ("view", "sandbox") => "string[]",
        ("view", "props") => "{ [string]: any }",
        ("audio" | "video", "controls" | "autoplay" | "loop" | "muted") => "bool",
        // What a native export drew for the element (Mava's MS-035).
        ("canvas", "surface") => "Surface",
        // Text, or `{ value, label, disabled }` for a value that is not what it shows.
        ("input", "options") => "any[]",
        ("input", "marks") => "TextMark[]",
        ("input" | "button", "disabled") | ("input", "readonly" | "required") => "bool",
        _ => return None,
    };
    Some(runtime_type(text))
}

/// What an `r-model` input writes into its target and shows from it.
fn model_types(el: &rux_parser::Element) -> (rux_script::types::Type, rux_script::types::Type) {
    use rux_script::types::Type;
    match el.attr("type") {
        Some("number" | "slider") => (Type::Float, Type::Float),
        Some("checkbox" | "switch") => (Type::Bool, Type::Bool),
        // A radio writes its own `value`, and shows whether the target is it.
        Some("radio") => (el.attr("value").map_or(Type::String, |v| Type::Literal(v.to_string())), Type::Any),
        // A select writes one of its options, which may be a narrower type
        // than `string`: only what it shows is held to text.
        // A select shows an option's label, and holds its value, whatever
        // type that is: only its list is held to being a list.
        Some("select") => (Type::Any, Type::Any),
        // A file input writes what was picked and shows its name itself.
        Some("file") => (file_model_type(el), Type::Any),
        _ => (Type::String, Type::String),
    }
}

/// What a file input's model holds: `File?`, or `File[]` with `multiple`.
fn file_model_type(el: &rux_parser::Element) -> rux_script::types::Type {
    runtime_type(if el.attr("multiple").is_some() { "File[]" } else { "File?" })
}

/// `el` itself: an `r-for` makes its whole element the loop's body.
fn element_for_types(el: &rux_parser::Element, tags: &TagProps, out: &mut Vec<rux_script::check::Tpl>) {
    use rux_script::check::Tpl;
    if let Some(f) = el.attr("r-for").and_then(rux_style::parse_for) {
        let line = el.attr_line("r-for").unwrap_or(el.line);
        let mut body = element_body(el, tags);
        // An `r-if` beside it filters the rows, so it is read in the loop.
        if let Some(cond) = el.attr("r-if") {
            let at = el.attr_line("r-if").unwrap_or(line);
            body = vec![Tpl::If { branches: vec![(Some(cond.to_string()), at, body)] }];
        }
        out.push(Tpl::For {
            var: f.item.to_string(),
            index: f.index.map(str::to_string),
            src: f.coll.to_string(),
            line,
            body,
        });
    } else {
        out.extend(element_body(el, tags));
    }
}

/// An element's attributes and children, without its `r-for` or `r-if`.
fn element_body(el: &rux_parser::Element, tags: &TagProps) -> Vec<rux_script::check::Tpl> {
    use rux_script::check::Tpl;
    use rux_script::types::{parse_type, Type};
    let mut out = Vec::new();
    let component = props_of(tags, &el.tag);
    let prop = |name: &str| -> Option<Type> {
        let snake = name.replace('-', "_");
        let decl = component?.iter().find(|p| p.name == snake)?;
        decl.ty.as_deref().and_then(|t| parse_type(t).ok())
    };
    for a in &el.attrs {
        let (name, src, line) = (a.name.as_str(), a.value.clone(), a.line);
        if let Some(event) = name.strip_prefix('@') {
            // A component's `@name` hears what it emits, with whatever payload.
            let event_ty = if component.is_some() { Type::Any } else { event_type(el, event, tags) };
            let what = format!("`@{event}` on <{}>", el.tag);
            out.push(Tpl::Handler { src, event: event_ty, line, what });
        } else if let Some(bound) = name.strip_prefix(':') {
            let want = match component {
                Some(_) if bound == "r-transition" => bound_type(&el.tag, bound),
                Some(_) => prop(bound),
                None => bound_type(&el.tag, bound),
            };
            out.push(Tpl::Expr { src, want, line, what: format!("`:{bound}` on <{}>", el.tag) });
        } else if name == "r-model" && el.tag == "input" {
            let (writes, shows) = model_types(el);
            out.push(Tpl::Model { src, writes, shows, line, what: "`r-model`".to_string() });
        } else if matches!(name, "r-show" | "r-key") {
            out.push(Tpl::Expr { src, want: None, line, what: format!("`{name}`") });
        } else if let Some(want) = prop(name) {
            // Written plainly, a prop is handed its text.
            let what = format!("`{name}` on <{}>", el.tag);
            out.push(Tpl::Given { given: Type::Literal(src), want, line, what });
        }
    }
    children_for_types(&el.children, tags, &mut out);
    out
}

/// A run of siblings, where an `r-if` and the `r-elif`s and `r-else` after it
/// are one chain.
fn children_for_types(children: &[rux_parser::Node], tags: &TagProps, out: &mut Vec<rux_script::check::Tpl>) {
    use rux_parser::Node;
    use rux_script::check::Tpl;
    // The next sibling that is not blank text, from `i`.
    let next = |mut i: usize| {
        while let Some(Node::Text(t, _)) = children.get(i) {
            if !t.trim().is_empty() {
                break;
            }
            i += 1;
        }
        i
    };
    let mut i = 0;
    while i < children.len() {
        match &children[i] {
            Node::Text(text, line) => {
                for src in rux_style::interpolations(text) {
                    out.push(Tpl::Expr { src: src.to_string(), want: None, line: *line, what: "`{{ }}`".into() });
                }
                i += 1;
            }
            // An `r-if` beside an `r-for` filters its rows and starts no chain,
            // as when the tree is built: `element_for_types` reads it.
            Node::Element(el) if el.attr("r-if").is_some() && el.attr("r-for").is_none() => {
                let branch = |el: &rux_parser::Element, name: &str| {
                    let cond = el.attr(name).map(str::to_string).filter(|_| name != "r-else");
                    (cond, el.attr_line(name).unwrap_or(el.line), element_body(el, tags))
                };
                let mut branches = vec![branch(el, "r-if")];
                i += 1;
                loop {
                    let j = next(i);
                    match children.get(j) {
                        Some(Node::Element(e)) if e.attr("r-elif").is_some() => {
                            branches.push(branch(e, "r-elif"));
                            i = j + 1;
                        }
                        Some(Node::Element(e)) if e.attr("r-else").is_some() => {
                            branches.push(branch(e, "r-else"));
                            i = j + 1;
                            break;
                        }
                        _ => break,
                    }
                }
                out.push(Tpl::If { branches });
            }
            Node::Element(el) => {
                element_for_types(el, tags, out);
                i += 1;
            }
        }
    }
}

/// `callers`, plus the file's own props. A prop with no default is not in the
/// script at all, since whoever uses the tag passes it, so without this a
/// component's function reading one was "declared nowhere" whenever the
/// component was the file being checked.
fn with_props(callers: &HashSet<String>, sfc: &rux_parser::Sfc) -> HashSet<String> {
    let mut names = callers.clone();
    names.extend(sfc.props.iter().map(|p| p.name.clone()));
    names
}

/// Every name the template puts in scope for something a handler calls.
///
/// Two sources, and both are callers: an `r-for` binds a name for the whole
/// row, and a handler's own `let`s are in scope inside whatever that handler
/// goes on to call. Collected from the components too, since a component's
/// handler calling a shared `fn` is a caller like any other.
fn names_callers_bring(template: &rux_parser::Element, engine: &rux_script::Engine) -> HashSet<String> {
    let mut names = HashSet::new();
    collect_caller_names(template, engine, &mut names);
    names
}

fn collect_caller_names(
    el: &rux_parser::Element,
    engine: &rux_script::Engine,
    out: &mut HashSet<String>,
) {
    if let Some(expr) = el.attr("r-for") {
        if let Some(f) = rux_style::parse_for(expr) {
            out.insert(f.item.to_string());
            out.extend(f.index.map(str::to_string));
        }
    }
    for rux_parser::Attr { name, value, .. } in &el.attrs {
        if name.starts_with('@') || name == "guard" {
            out.extend(engine.declared_names(value));
        }
    }
    for child in &el.children {
        if let rux_parser::Node::Element(child) = child {
            collect_caller_names(child, engine, out);
        }
    }
}

/// The paths visited, and where along them we are.
///
/// A cursor into one list rather than two stacks, because that is the model a
/// user already has: going back then somewhere new drops the forward entries,
/// and going back and forward again returns to exactly where it was. Two stacks
/// express the same thing and make the truncation easy to get wrong.
#[derive(Clone, Debug)]
struct History {
    entries: Vec<Entry>,
    at: usize,
}

/// What a route guard said about a navigation.
#[derive(Clone, Debug, PartialEq)]
enum Verdict {
    Allow,
    Block,
    Redirect(String),
}

/// One place the user has been: where it was, and how far down it they were.
///
/// The scroll offsets belong to the *entry* rather than to the route, which is
/// what makes restoring them simple. A scroll region is identified by its index
/// among the scrollable boxes in tree order, so the ids only line up when the
/// tree has the same shape; an entry is always one route, so by the time these
/// are read back the shape is the one they were recorded against.
#[derive(Clone, Debug)]
struct Entry {
    location: String,
    scroll: Vec<Offset>,
}

impl Entry {
    fn new(location: impl Into<String>) -> Self {
        Self { location: location.into(), scroll: Vec::new() }
    }
}

/// Where the app was, kept by the platform while the process is gone.
///
/// **Android kills a backgrounded app whenever it wants the memory**, and on a
/// phone of ordinary size it wants it within a second of Home: driven on the
/// Spark 20, the low-memory killer took a Rux app from the cached bucket before
/// the launcher had finished animating. Coming back then started the app from
/// its first page, which a person reads as the app having quit. Every Android
/// app is expected to come back where it was, so the activity hands this to
/// `onSaveInstanceState` and gets it back in `onCreate`.
///
/// **Where, not what.** The history with each entry's scroll, the focused
/// field with its caret, and the text in every field on the page, as native
/// Android keeps every `EditText`'s. Other signals are not here: an app's data
/// is the author's to keep, and a persistence library's to help with. The
/// route alone is most of the answer, because a page is built from its route.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedState {
    /// Each history entry as `(location, scroll offsets)`, oldest first.
    pub entries: Vec<(String, Vec<Offset>)>,
    /// Which entry was on screen.
    pub at: usize,
    /// The field that had focus, if one did.
    pub focus: Option<SavedFocus>,
    /// The text in every other field on the page on screen. Half a form
    /// filled in and then left for a minute is exactly what the low-memory
    /// killer interrupts, and only the focused field coming back loses the
    /// rest of it.
    pub fields: Vec<SavedField>,
    /// The file input whose picker or camera was open, as `(model, row,
    /// instance)`. A camera is exactly what Android makes room for by killing
    /// the app, and its answer comes back to the new one.
    pub picking: Option<(String, Option<String>, Option<String>)>,
}

/// A field in a [`SavedState`] that did not have focus: who it is and what
/// was in it. Never a password.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedField {
    pub model: String,
    pub row: Option<String>,
    pub instance: Option<String>,
    pub text: String,
}

/// The focused field in a [`SavedState`]: its identity, its caret, and the
/// text in it, which lives in a signal and would otherwise be lost.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedFocus {
    pub model: String,
    pub row: Option<String>,
    pub instance: Option<String>,
    pub caret: usize,
    pub anchor: usize,
    /// `None` for a field whose text is not kept, a password above all: the
    /// platform writes this to disk, and a password has no business there.
    pub text: Option<String>,
}

impl SavedState {
    /// The version written first, so a state saved by one build and read by
    /// another that changed the format is refused rather than misread. An
    /// app update keeps the task, so this does happen.
    const HEADER: &'static str = "rux-state 2";

    /// The version before the other fields were kept. Everything it says still
    /// means the same, so it is read rather than thrown away.
    const HEADER_1: &'static str = "rux-state 1";

    /// As text, one fact a line, with the strings escaped.
    pub fn encode(&self) -> String {
        let mut out = format!("{}\nat {}\n", Self::HEADER, self.at);
        for (location, scroll) in &self.entries {
            let offsets: Vec<String> = scroll.iter().map(|o| format!("{},{}", o.x, o.y)).collect();
            out += &format!("entry {} {}\n", offsets.join(";"), escape_line(location));
        }
        if let Some(f) = &self.focus {
            out += &format!("focus {} {} {}\n", f.caret, f.anchor, escape_line(&f.model));
            if let Some(row) = &f.row {
                out += &format!("row {}\n", escape_line(row));
            }
            if let Some(instance) = &f.instance {
                out += &format!("instance {}\n", escape_line(instance));
            }
            if let Some(text) = &f.text {
                out += &format!("text {}\n", escape_line(text));
            }
        }
        for f in &self.fields {
            out += &format!("field {}\n", escape_line(&f.model));
            if let Some(row) = &f.row {
                out += &format!("field-row {}\n", escape_line(row));
            }
            if let Some(instance) = &f.instance {
                out += &format!("field-instance {}\n", escape_line(instance));
            }
            out += &format!("field-text {}\n", escape_line(&f.text));
        }
        if let Some((model, row, instance)) = &self.picking {
            out += &format!("picking {}\n", escape_line(model));
            if let Some(row) = row {
                out += &format!("picking-row {}\n", escape_line(row));
            }
            if let Some(instance) = instance {
                out += &format!("picking-instance {}\n", escape_line(instance));
            }
        }
        out
    }

    /// Read back what [`SavedState::encode`] wrote. `None` for anything else,
    /// including another version: starting fresh is always safe, and
    /// restoring a misread history is not.
    pub fn decode(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if !matches!(lines.next()?, Self::HEADER | Self::HEADER_1) {
            return None;
        }
        let mut state = SavedState::default();
        for line in lines {
            let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "at" => state.at = rest.parse().ok()?,
                "entry" => {
                    // Split once: the location is last and may hold a space.
                    let (scroll, location) = rest.split_once(' ')?;
                    let mut offsets = Vec::new();
                    for pair in scroll.split(';').filter(|p| !p.is_empty()) {
                        let (x, y) = pair.split_once(',')?;
                        offsets.push(Offset { x: x.parse().ok()?, y: y.parse().ok()? });
                    }
                    state.entries.push((unescape_line(location), offsets));
                }
                "focus" => {
                    let mut parts = rest.splitn(3, ' ');
                    let caret = parts.next()?.parse().ok()?;
                    let anchor = parts.next()?.parse().ok()?;
                    let model = unescape_line(parts.next()?);
                    state.focus = Some(SavedFocus { model, caret, anchor, ..SavedFocus::default() });
                }
                "row" => state.focus.as_mut()?.row = Some(unescape_line(rest)),
                "instance" => state.focus.as_mut()?.instance = Some(unescape_line(rest)),
                "text" => state.focus.as_mut()?.text = Some(unescape_line(rest)),
                "field" => state.fields.push(SavedField { model: unescape_line(rest), ..SavedField::default() }),
                "field-row" => state.fields.last_mut()?.row = Some(unescape_line(rest)),
                "field-instance" => state.fields.last_mut()?.instance = Some(unescape_line(rest)),
                "field-text" => state.fields.last_mut()?.text = unescape_line(rest),
                "picking" => state.picking = Some((unescape_line(rest), None, None)),
                "picking-row" => state.picking.as_mut()?.1 = Some(unescape_line(rest)),
                "picking-instance" => state.picking.as_mut()?.2 = Some(unescape_line(rest)),
                _ => return None,
            }
        }
        (state.at < state.entries.len()).then_some(state)
    }
}

/// A string on one line: the backslash and the line break escaped, and
/// nothing else, so an ordinary route reads as itself.
fn escape_line(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r")
}

fn unescape_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

impl Default for History {
    fn default() -> Self {
        Self { entries: vec![Entry::new(ROOT_PATH)], at: 0 }
    }
}

impl History {
    /// A history that begins somewhere other than `/`.
    ///
    /// One entry, not two: arriving straight at `/user/7` from a link or a
    /// command line means there is nowhere to go *back* to. Seeding `/` beneath
    /// it would invent a page the user never visited and make Back leave the
    /// app's opening screen showing without them ever having asked for it.
    /// An empty path is not a path: a page served from a `file://` URL or an
    /// odd host can report one, and it would match no route at all.
    fn starting_at(path: &str) -> Self {
        let path = if path.is_empty() { ROOT_PATH } else { path };
        Self { entries: vec![Entry::new(path)], at: 0 }
    }

    /// Where we are now. Never empty, so this always answers.
    fn current(&self) -> &str {
        &self.entries[self.at].location
    }

    /// Jump straight to an entry by index, the browser's model of Back and
    /// Forward. A browser hands back *where it landed*, not which way it went,
    /// and a long-press on Back can move several entries at once, so stepping
    /// one at a time cannot express it. Out of range is refused rather than
    /// clamped: it means the two histories have drifted, and quietly landing
    /// somewhere near would hide that.
    fn go_to(&mut self, index: usize) -> bool {
        if index >= self.entries.len() || index == self.at {
            return false;
        }
        self.at = index;
        true
    }

    /// Go somewhere new, dropping anything that was ahead. Navigating to where
    /// we already are is not a visit: it would otherwise fill the history with
    /// repeats of whatever link a user tapped twice, and make Back do nothing
    /// visible the first time it was pressed.
    fn push(&mut self, path: &str) -> bool {
        if self.current() == path {
            return false;
        }
        self.entries.truncate(self.at + 1);
        self.entries.push(Entry::new(path));
        self.at = self.entries.len() - 1;
        true
    }

    /// Go somewhere *instead of* where we are: overwrite the current entry.
    ///
    /// Anything ahead is dropped, as it is for a push. This is still a
    /// navigation, and what is ahead was reached from the page being replaced,
    /// which is no longer on the way there.
    fn replace(&mut self, path: &str) -> bool {
        if self.current() == path && self.at + 1 == self.entries.len() {
            return false;
        }
        self.entries.truncate(self.at + 1);
        self.entries[self.at] = Entry::new(path);
        true
    }

    /// Where the entry at `index` goes, without moving there.
    ///
    /// A guard has to be asked *before* the history moves, and Back and Forward
    /// know their destination only as an index, so this is how the question gets
    /// a path to ask about.
    fn peek(&self, index: usize) -> Option<&str> {
        self.entries.get(index).map(|e| e.location.as_str())
    }

    /// Step back, if there is anywhere to step back to.
    fn back(&mut self) -> bool {
        if self.at == 0 {
            return false;
        }
        self.at -= 1;
        true
    }

    /// Step forward into somewhere already visited and stepped back from.
    fn forward(&mut self) -> bool {
        if self.at + 1 >= self.entries.len() {
            return false;
        }
        self.at += 1;
        true
    }
}

/// Where a document starts before anything navigates.
pub const ROOT_PATH: &str = "/";

/// What is wrong with the document right now, the model behind the dev overlay.
///
/// An **error** means the file could not be loaded at all: there is no tree to
/// show, so the window would otherwise be blank (or, on hot-reload, silently
/// stale). A **warning** means the document built, but something in it does
/// nothing, an unhonored property, an unknown pseudo-class, an undefined
/// `var()`, an unsupported `@media`.
///
/// Both used to go only to stderr, which nobody running a GUI app is watching.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diagnostics {
    /// The load/parse failure, if the document is currently broken.
    pub error: Option<String>,
    /// Whether the tree on screen predates that error (a failed hot-reload keeps
    /// the last good UI rather than blanking the window).
    pub stale: bool,
    pub warnings: Vec<Warning>,
    /// What the script asked to show with `print(…)` / `debug(…)` during this
    /// build.
    ///
    /// Kept apart from `warnings` rather than folded in, because the two are not
    /// the same kind of thing: a warning is something wrong with the document and
    /// a print is the author deliberately asking a question. Merging them would
    /// fill the list of problems with output that is working exactly as intended,
    /// and `rux check` would start failing on a document whose only sin is a
    /// leftover `print`.
    ///
    /// It reaches the overlay for the same reason the warnings do: nobody running
    /// a GUI app is watching stderr, so printf-debugging that only went there
    /// would not be debugging at all.
    pub prints: Vec<String>,
}

impl Diagnostics {
    /// Whether there is anything to show at all, prints included.
    ///
    /// Deliberately not "is anything wrong": the overlay uses this to decide
    /// whether to appear, and a print with nowhere to appear is useless.
    pub fn is_empty(&self) -> bool {
        self.error.is_none() && self.warnings.is_empty() && self.prints.is_empty()
    }

    /// Whether something is actually *wrong*, as opposed to merely worth showing.
    ///
    /// This is the question `rux check` and CI ask, and the reason it is separate
    /// from [`is_empty`](Self::is_empty): a `print` must not fail a build.
    pub fn has_problems(&self) -> bool {
        self.error.is_some() || !self.warnings.is_empty()
    }
}

/// Which input has keyboard focus, and where its caret and selection are.
///
/// The selection is the range between `anchor` (where it started) and `caret`
/// (where it has been dragged/extended to); `anchor == caret` means no selection,
/// just a caret. Either may be the smaller, dragging leftwards puts the caret
/// before the anchor, so consumers normalize with [`Focus::range`].
#[derive(Clone, Debug, PartialEq)]
pub struct Focus {
    pub model: String,
    /// The `r-key` of the `r-for` row holding this input, when it is in one.
    ///
    /// `model` is the `r-model` expression as written, so every row of a list
    /// shares it and cannot identify which row the caret is in. The row's key
    /// is the other half. It also makes the caret follow its row when the list
    /// reorders: the identity is the row, not the position, so nothing has to
    /// be remapped afterwards.
    pub row: Option<String>,
    /// The component instance the focused input was written in, when it is
    /// inside one, and the scope its model is read and written in.
    ///
    /// The third part of an input's identity. `model` and `row` say *which*
    /// input; this says where its name means anything. A component's state is
    /// private to the instance, so the same `r-model` text in two instances of
    /// one component is two different values, and neither of them is a document
    /// signal.
    pub instance: Option<String>,
    pub caret: usize,
    pub anchor: usize,
    /// The byte range of an in-progress IME composition, if one is running. The
    /// composed text is already in the bound value; this only marks which part
    /// of it is provisional, so the painter can underline it.
    pub preedit: Option<(usize, usize)>,
}

impl Focus {
    /// A plain caret with nothing selected, in an input that is not in a list.
    pub fn at(model: impl Into<String>, caret: usize) -> Self {
        Self::at_row(model, None, caret)
    }

    /// The same, in a known `r-for` row.
    pub fn at_row(model: impl Into<String>, row: Option<String>, caret: usize) -> Self {
        Self { model: model.into(), row, instance: None, caret, anchor: caret, preedit: None }
    }

    /// The same, in a known component instance.
    pub fn at_row_in(
        model: impl Into<String>,
        row: Option<String>,
        instance: Option<String>,
        caret: usize,
    ) -> Self {
        Self { instance, ..Self::at_row(model, row, caret) }
    }

    /// Whether this focus is the input bound to `model` in row `row` of
    /// `instance`. All three matter: a list's rows all share one model, and so
    /// do two instances of one component.
    pub fn is(&self, model: &str, row: Option<&str>, instance: Option<&str>) -> bool {
        self.model == model
            && self.row.as_deref() == row
            && self.instance.as_deref() == instance
    }

    /// The selected range, low to high.
    pub fn range(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    pub fn is_collapsed(&self) -> bool {
        self.caret == self.anchor
    }
}

/// Mark the focused input's text child with the caret position and selection, so
/// it paints them, and clear every other input's.
///
/// Clearing matters: this runs against the *existing* tree when focus moves, not
/// only against a freshly built one. Setting without clearing left the caret
/// showing in the input you just left, until some unrelated rebuild wiped it.
/// The selection is one more thing that can be left behind the same way.
///
/// `value` is the focused field's **real** text, which a masked field needs and
/// nothing else uses. See the offset mapping in [`apply_focus_in`].
fn apply_focus(node: &mut LayoutNode, focus: Option<&Focus>, value: Option<&Shown>) {
    apply_focus_in(node, focus, None, value);
}

/// What the focused field holds, beside where its caret is.
///
/// `real` is its true text, which a masked field needs for the offset
/// mapping and nothing else uses. `draft` is text the field shows *instead*
/// of its value, with the colour to show it in: a number field part way
/// through being typed (`-`, `1.`) holds a number the text cannot be yet.
struct Shown {
    real: String,
    draft: Option<(String, rux_layout::Rgba)>,
}

/// [`apply_focus`], carrying the `r-key` of the row being walked.
///
/// A splice starts partway down the tree, so the row a subtree sits in cannot be
/// recovered from the subtree itself; `row` is what the caller already knew. It
/// is `None` at the root and everywhere outside a keyed list.
fn apply_focus_in(
    node: &mut LayoutNode,
    focus: Option<&Focus>,
    row: Option<&str>,
    value: Option<&Shown>,
) {
    let row = node.key.as_deref().or(row);
    if node.model.is_some() {
        if let Some(text) = node.children.first_mut().and_then(|c| c.text.as_mut()) {
            let mine = focus.filter(|f| {
                node.model.as_deref().is_some_and(|m| f.is(m, row, node.instance.as_deref()))
            });
            // A draft replaces the shown text before any offset is measured
            // against it, since the caret indexes the draft.
            if let Some((draft, color)) = mine.and(value).and_then(|v| v.draft.as_ref()) {
                text.text = draft.clone();
                text.color = *color;
            }
            // **Every offset here indexes the text as painted, and a masked
            // field is not painted as it is stored.** A caret is a byte offset
            // into the real value; the bullets are three bytes each, so
            // clamping rather than converting put the caret a third of the way
            // along. Driven on a phone: six characters typed, caret after two
            // bullets, and it could never reach the end.
            let at = |i: usize| match (node.kind.secret(), value) {
                (true, Some(shown)) => rux_layout::masked_offset(&shown.real, i),
                // Not masked, or nothing to measure against: clamping is right,
                // and is what every ordinary field has always done.
                _ => i.min(text.text.len()),
            };
            // An empty input shows its placeholder; the caret still sits at 0.
            text.caret = mine.map(|f| at(f.caret));
            text.selection = mine.filter(|f| !f.is_collapsed()).map(|f| {
                let (start, end) = f.range();
                (at(start), at(end))
            });
            text.preedit =
                mine.and_then(|f| f.preedit).map(|(start, end)| (at(start), at(end)));
        }
    }
    for child in &mut node.children {
        apply_focus_in(child, focus, row, value);
    }
}

/// The deepest node whose subtree covers both paths, where the old and new
/// pointer targets diverge. Re-cascading from here restyles every element that
/// gained or lost the state and nothing else, because `:hover`/`:active` hold for
/// the whole chain from the root down to the pointer, and the two chains are
/// identical above the divergence.
///
/// When one side is `None` the pointer entered from (or left to) nothing, and the
/// entire chain changed state, including ancestors, so the splice starts at the
/// root. That is a full re-cascade, but only on entering/leaving all interactive
/// boxes, and only in documents that use pointer-state rules at all.
fn divergence(a: Option<&[usize]>, b: Option<&[usize]>) -> Vec<usize> {
    match (a, b) {
        (Some(a), Some(b)) => a.iter().zip(b).take_while(|(x, y)| x == y).map(|(x, _)| *x).collect(),
        _ => Vec::new(),
    }
}

/// Drain both warning sinks, the cascade's (unhonored properties, unknown
/// pseudo-classes, undefined `var()`s, unsupported `@media`) and the script's
/// (expressions that failed to compile or evaluate).
impl Document {
    /// The load's checks, then whatever the build just raised.
    fn fresh_warnings(&self) -> Vec<Warning> {
        let mut warnings = self.load_checks.clone();
        warnings.extend(self.tap_warnings.iter().cloned());
        let tapped = |w: &Warning| self.tap_warnings.iter().any(|t| t.message == w.message);
        warnings.extend(collect_warnings().into_iter().filter(|w| !tapped(w)));
        warnings
    }
}

fn collect_warnings() -> Vec<Warning> {
    let mut warnings = rux_style::take_warnings();
    warnings.extend(rux_script::take_warnings());
    warnings
}

/// Drain the warning sinks without building anything.
///
/// The sinks are global and are only emptied by a *successful* build, so a load
/// that fails partway leaves whatever it managed to warn about sitting there,
/// ready to be misattributed to the next file. Anything checking more than one
/// document in a row needs to be able to clear them between files.
pub fn take_warnings() -> Vec<Warning> {
    collect_warnings()
}

/// Drain the `print(…)` sink without building anything.
///
/// Same hazard as [`take_warnings`], and it needs the same escape: the sink is
/// global and is only emptied by a *successful* build, so a load that fails
/// partway leaves whatever the script printed sitting there, ready to be
/// attributed to the next document checked.
pub fn take_prints() -> Vec<String> {
    rux_script::take_logs()
}

/// Stop mirroring warnings to stderr as they are raised. Covers both sinks, so a
/// tool that formats them itself does not have to know there are two.
pub fn set_stderr_echo(on: bool) {
    rux_script::set_stderr_echo(on);
    rux_style::set_stderr_echo(on);
}

thread_local! {
    /// What the type checker worked out on the loads since the last drain,
    /// with every line a line of the file. `None` when nobody asked: an
    /// ordinary load pays nothing for an editor's hover.
    static TYPE_TABLE: std::cell::RefCell<Option<rux_script::check::Table>> =
        const { std::cell::RefCell::new(None) };
}

/// What `rux check --types` prints. See [`record_types`].
pub type TypeTable = rux_script::check::Table;

/// Have each `<boundary>` build its `<fallback>` once and throw it away, so
/// that `rux check` reads what a fallback says before it shows.
pub fn check_hidden_fallbacks(on: bool) {
    rux_style::check_hidden_fallbacks(on);
}

/// Keep (or stop keeping) the types the checker works out, for `rux check
/// --types`. See `docs/07-script.md`, "Editor".
pub fn record_types(on: bool) {
    TYPE_TABLE.with(|t| *t.borrow_mut() = on.then(rux_script::check::Table::default));
}

/// The types kept since the last call, emptying the sink. Empty when
/// [`record_types`] is off.
pub fn take_type_table() -> rux_script::check::Table {
    TYPE_TABLE.with(|t| t.borrow_mut().as_mut().map(std::mem::take).unwrap_or_default())
}

thread_local! {
    /// Where `use a::b;` resolves from for a file in a folder with no `app.rux`
    /// to mark a project, when the file is not the document being run. See
    /// [`set_loose_root`].
    static LOOSE_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };

    /// Whether the file about to be loaded might have a caller: a component
    /// somebody else writes as a tag, whose `{{ prop }}` values arrive from
    /// outside it.
    ///
    /// It decides severity, and only severity: an undefined name is an error in
    /// something nothing else uses and a warning in something that may be
    /// handed its values. Both are reported either way.
    ///
    /// It used to be read off the template's root tag, `<screen>` meaning "no
    /// caller". That was the same conflation `imports_of` exists to end, and it
    /// got the common case backwards: a page under a router has a `<view>` root
    /// and no caller at all. The question belongs to whoever opened the file,
    /// because only they know why. `rux run` is running the app, so nothing is
    /// supplying it anything; `rux check` asks the project.
    ///
    /// Not knowing is spelled as the document case rather than guessed, so a
    /// caller that says nothing gets errors for names that are wrong.
    static MAY_HAVE_CALLER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Name the folder a file's `use` paths resolve from when nothing above it
/// marks a project: a folder of standalone documents, where `use stores::shop;`
/// in `components/cart_row.rux` means the `stores/` beside the page that was
/// run. `rux check` reads components and stores on their own, with no page run
/// above them, so it says which folder it was walking. `None` clears it; a file
/// inside a project never consults it.
pub fn set_loose_root(root: Option<PathBuf>) {
    LOOSE_ROOT.with(|r| *r.borrow_mut() = root);
}

/// The folder `use` paths resolve from for the file in `base`.
fn import_root(base: &Path) -> PathBuf {
    workspace_root(base)
        .or_else(|| LOOSE_ROOT.with(|r| r.borrow().clone()))
        .unwrap_or_else(|| base.to_path_buf())
}

/// Say whether the next load's file might be used by another one.
///
/// Sticky, like the source provider, because the shell reloads the same
/// document on every edit and a hot reload must not quietly change what the
/// overlay calls an error.
pub fn set_may_have_caller(yes: bool) {
    MAY_HAVE_CALLER.with(|c| c.set(yes));
}

/// Every `.rux` file this one imports, resolved the way a load resolves them.
/// `None` means the question could not be answered, because the file would not
/// read or parse.
///
/// This replaces `is_entry_point`, which asked whether the template's root was
/// `<screen>`. That test made a *layout* choice decide whether a checker opened
/// a file at all: a page written with a `<view>` root, which is what a page
/// under a router is, was filed as a component and skipped, so a whole
/// project's pages went unlooked-at while the summary said "no problems found".
/// `<screen>` now means the display and nothing else.
///
/// Who imports what is the question that was actually being asked. A
/// component's `{{ prop }}` values come from whoever uses it, so reading one on
/// its own reports every prop as undefined: findings that say nothing about
/// whether the file is correct. A file nothing imports has no such caller, and
/// there is nobody else to check it.
///
/// The cost of the change: a component that nothing currently uses is now
/// checked like a document, where the root tag used to file it as a fragment
/// whatever else was true. That is the honest reading of a file nothing uses,
/// and it is information rather than noise.
pub fn imports_of(path: impl AsRef<Path>) -> Option<Vec<(String, PathBuf)>> {
    let path = path.as_ref();
    let src = source::read_text(path).ok()?;
    let sfc = rux_parser::parse_sfc(&src).ok()?;
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    let (_, imports) = extract_imports(&sfc.script);
    Some(
        imports
            .iter()
            // A type import names a file too, but not one used as a component.
            .filter(|i| i.type_name.is_none())
            // An import that resolves to nothing is a load error, reported when
            // the file is actually checked. Here it simply names no file.
            .filter_map(|i| {
                resolve_import(base, &i.file, base).ok().map(|p| (i.tag.clone(), source::canonical(&p)))
            })
            .collect(),
    )
}

/// Whether the file at `path` is a script module: a `.rux` file with no
/// `<template>` (step 7 of `docs/archive/language-build-log.md`). One that some other file
/// imports is checked through that file, with its own lines.
pub fn is_module_file(path: impl AsRef<Path>) -> bool {
    source::read_text(path.as_ref()).ok().and_then(|s| rux_parser::parse_sfc(&s).ok()).is_some_and(|sfc| sfc.module)
}

/// Every file this document's `<route>`s render, resolved to paths.
///
/// Answered from the file rather than from a loaded [`Document`], because the
/// caller that needs it most has not loaded anything yet: it is deciding *what*
/// to load. A file that will not parse routes nowhere.
pub fn route_views_of(document: impl AsRef<Path>) -> Vec<PathBuf> {
    let document = document.as_ref();
    let Some(sfc) = source::read_text(document).ok().and_then(|s| rux_parser::parse_sfc(&s).ok())
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for route in rux_style::route_patterns(&sfc.template) {
        let Some(view) = route.view else { continue };
        if let Some(path) = route_view_file(document, &view) {
            if !out.contains(&path) {
                out.push(path);
            }
        }
    }
    out
}

/// This project's entry document: the `app.rux` or `index.rux` at the top of
/// the tree `from` sits in.
///
/// It is the document a page has to be checked *through*. A page reads the
/// app's signals and calls its functions, which are shared into the engine by
/// the document that declares them, so a page read on its own reports every one
/// of them as missing: false findings about code that works.
pub fn project_entry(from: impl AsRef<Path>) -> Option<PathBuf> {
    let root = workspace_root(from.as_ref())?;
    WORKSPACE_ENTRIES
        .iter()
        .map(|name| root.join(name))
        .find(|candidate| source::exists(candidate))
}

/// The file a `<route view="…">` renders, for a document that imported it.
///
/// The view name is script (`new_task`), the tag is markup (`new-task`), and
/// the file may be spelled either way. One place answers it so a checker and
/// the loader cannot disagree about whose page this is.
pub fn route_view_file(document: impl AsRef<Path>, view: &str) -> Option<PathBuf> {
    let wanted = view.replace('_', "-");
    imports_of(document)?.into_iter().find(|(tag, _)| *tag == wanted).map(|(_, file)| file)
}

/// The directory holding this project's entry point (`app.rux` or `index.rux`),
/// found by walking up from `from`, or `None` outside a project.
///
/// Public because a checker has to ask it: which files can import this one is a
/// question about the project, not about the directory that happens to have
/// been named on the command line. `rux check pages/` must still know that
/// `app.rux` one level up uses everything in it.
pub fn project_root(from: impl AsRef<Path>) -> Option<PathBuf> {
    workspace_root(from.as_ref())
}

/// The same normalisation `imports_of` puts its results through, so a walked
/// path and an imported one can be compared at all.
///
/// Two spellings of one file are one file: `./pages/home.rux` and
/// `pages\home.rux` are the same import, and a classifier that thinks
/// otherwise checks a page twice or not at all.
pub fn same_file_key(path: impl AsRef<Path>) -> PathBuf {
    source::canonical(path.as_ref())
}

/// Whether an image's `src` is a URL, `file:///…` or `blob:…`, rather than a
/// path: a scheme of two letters or more and a colon. One letter is a
/// Windows drive, `C:\a.png`, which is a path.
fn is_url(src: &str) -> bool {
    match src.split_once(':') {
        Some((scheme, _)) => {
            scheme.len() > 1
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        }
        None => false,
    }
}

/// The file a `file:` URL names: `file:///C:/a%20b.png#3` is `C:/a b.png`.
/// The fragment is the shell's, which numbers each pick so a file picked
/// again after it changed is not the cached image of the old one.
fn file_url_path(src: &str) -> Option<PathBuf> {
    let rest = src.strip_prefix("file://")?;
    let rest = rest.split(['#', '?']).next().unwrap_or(rest);
    // `/C:/x` is a Windows path once the slash before its drive goes.
    let rest = match rest.as_bytes() {
        [b'/', d, b':', ..] if d.is_ascii_alphabetic() => &rest[1..],
        _ => rest,
    };
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push((hi * 16 + lo) as u8);
                i += 3;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}

thread_local! {
    /// The bytes behind URLs no reader can open by itself: a picked file's
    /// `blob:` URL in a browser, its `content://` one on Android. The shell
    /// puts them here when the file is picked, since the painter reads an
    /// image at once and neither is a file on a disk.
    static URL_BYTES: std::cell::RefCell<HashMap<String, std::rc::Rc<[u8]>>> = std::cell::RefCell::new(HashMap::new());
}

/// Hold `bytes` as what `url` names, for `<image :src="file.url">`.
pub fn remember_url_bytes(url: &str, bytes: Vec<u8>) {
    URL_BYTES.with(|m| m.borrow_mut().insert(url.to_string(), bytes.into()));
}

/// An image's bytes by its resolved `src`: what the shell holds for a
/// picked file's URL, a `file:` URL from the disk, as it names a file
/// outside the project, and anything else through the source, as a
/// component or a stylesheet is read.
fn image_bytes(src: &str) -> std::io::Result<Vec<u8>> {
    if let Some(bytes) = URL_BYTES.with(|m| m.borrow().get(src).cloned()) {
        return Ok(bytes.to_vec());
    }
    // Written into the document itself.
    if let Some(bytes) = data_url::bytes(src) {
        return bytes.map_err(std::io::Error::other);
    }
    // From the network: the first ask starts it, and until it comes this is
    // `WouldBlock`, which the callers take as "not yet" rather than missing.
    if remote::is_remote(src) {
        if !remote_image_allowed(src) {
            return Err(std::io::Error::other(if remote_images_allowed() {
                "images from this address are not available in this document: it was granted `images` for other hosts only"
            } else {
                "images from the network are not available in this document: whoever opens it has to grant `images`"
            }));
        }
        return match remote::bytes(src) {
            Some(Ok(bytes)) => Ok(bytes.to_vec()),
            Some(Err(why)) => Err(std::io::Error::other(why)),
            None => Err(std::io::ErrorKind::WouldBlock.into()),
        };
    }
    match file_url_path(src) {
        Some(path) => std::fs::read(path),
        None => source::read_bytes(Path::new(src)),
    }
}

thread_local! {
    /// The document being loaded or run was fetched as a bundle.
    static IN_BUNDLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// The directory of the document last loaded, which a sound's path is
    /// read from, as an `<image src>` is.
    static MEDIA_BASE: std::cell::RefCell<PathBuf> = std::cell::RefCell::new(PathBuf::new());
}

/// A media file's bytes by the `src` a script gave (`loadSound`): a picked
/// file's URL, a `file:` URL, or a path beside the document, read through
/// the source, so a release build plays the sounds it embeds.
/// `src` as a message names it: a `data:` URL is the file itself, and one of a
/// few megabytes printed at every build filled a disk's worth of log (Mava's
/// MS-101), so it is given by its type and length.
fn named_source(src: &str) -> std::borrow::Cow<'_, str> {
    if !src.starts_with("data:") || src.len() <= 100 {
        return src.into();
    }
    let kind: String = src.chars().take_while(|c| !matches!(c, ';' | ',')).take(60).collect();
    format!("{kind},... ({} characters)", src.len()).into()
}

pub fn read_media(src: &str) -> std::io::Result<Vec<u8>> {
    if is_url(src) {
        return image_bytes(src);
    }
    let base = MEDIA_BASE.with(|b| b.borrow().clone());
    source::read_bytes(&base.join(src))
}

/// The size of the network picture at `src` when it is already here; asking
/// for it when it is not, so it comes.
pub(crate) fn picture_size_of(src: &str) -> Option<(f32, f32)> {
    image_bytes(src).ok().and_then(|bytes| picture_size(&bytes).ok())
}

/// Where an image is: what `@load` and `@error` are fired from.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageState {
    /// On its way from the network.
    Loading,
    /// There, this many pixels across and down.
    Ready(u32, u32),
    /// Not there, or not a picture, and why.
    Failed(String),
}

/// The state of the image at `src`, resolved as the tree holds it: from the
/// network store, a picked file's bytes, or the source. Reads only the header.
///
/// A `lazy` one from the network that nobody has asked for yet is `Loading`,
/// and stays so until its box is painted.
pub fn image_state(src: &str, lazy: bool) -> ImageState {
    if src.is_empty() {
        return ImageState::Failed("it has no `src`".to_string());
    }
    if lazy && remote::is_remote(src) && remote::peek(src).is_none() {
        return ImageState::Loading;
    }
    let bytes = match image_bytes(src) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return ImageState::Loading,
        Err(e) => return ImageState::Failed(e.to_string()),
    };
    match picture_size(&bytes) {
        Ok((w, h)) => match rux_layout::image_too_large(w.ceil() as u32, h.ceil() as u32) {
            Some(why) => ImageState::Failed(why),
            None => ImageState::Ready(w.round() as u32, h.round() as u32),
        },
        Err(why) => ImageState::Failed(format!("it is not a picture Rux can read: {why}")),
    }
}

/// A picture's size as drawn, from its bytes: a bitmap's header, which is all that
/// is read of it, or an SVG's `width` and `height` (or `viewBox`), which
/// takes parsing the whole of it, as the painter will again.
fn picture_size(bytes: &[u8]) -> Result<(f32, f32), String> {
    if rux_layout::is_svg(bytes) {
        let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).map_err(|e| e.to_string())?;
        return Ok((tree.size().width(), tree.size().height()));
    }
    use image::metadata::Orientation;
    use image::ImageDecoder as _;

    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions();
    // The painter turns a photo by its EXIF orientation, so a quarter turn
    // swaps the sides here too.
    let on_its_side = matches!(
        decoder.orientation(),
        Ok(Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH)
    );
    let (w, h) = if on_its_side { (h, w) } else { (w, h) };
    Ok((w as f32, h as f32))
}

thread_local! {
    /// The size of each local picture read, by its resolved path. A patch
    /// resolves the images of a whole fresh tree, so 64 map tiles under a box
    /// that moves were each read from disk and parsed every frame (4 ms of a
    /// 6 ms patch). Emptied when a document loads, so a hot reload reads the
    /// files again; the painter's decoded pictures are kept as long.
    ///
    /// Bounded, because a `src` can be new every frame: a picture streamed in
    /// as a `data:` URL is a fresh 300 KB string each time, and a map pans
    /// through thousands of tile URLs. Keeping each source whole grew a
    /// streamed picture's process by the size of every string it ever showed
    /// (10 MB a second at 640 x 400, 30 a second), so a long source is kept
    /// as its length and two hashes, and past [`IMAGE_SIZES_MAX`] entries the
    /// table starts again, as `rux_style::interpreted`'s does.
    static IMAGE_SIZES: std::cell::RefCell<HashMap<SizeKey, (f32, f32)>> =
        std::cell::RefCell::new(HashMap::new());
}

/// Sources longer than this are not kept whole as a key of [`IMAGE_SIZES`].
const SIZE_KEY_WHOLE_MAX: usize = 512;

/// The most pictures whose size [`IMAGE_SIZES`] remembers between documents'
/// loads: a few MB at most, far more than a screen of tiles needs.
const IMAGE_SIZES_MAX: usize = 16_384;

/// What names a picture in [`IMAGE_SIZES`]: a short source as it is, a long one
/// (a `data:` URL) as its length and two hashes made differently, so that two
/// sources a table could mistake for each other differ in length or in both.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum SizeKey {
    Whole(String),
    Long { len: usize, a: u64, b: u64 },
}

impl SizeKey {
    fn of(src: &str) -> Self {
        use std::hash::{Hash, Hasher};
        if src.len() <= SIZE_KEY_WHOLE_MAX {
            return SizeKey::Whole(src.to_owned());
        }
        let mut first = std::collections::hash_map::DefaultHasher::new();
        src.hash(&mut first);
        let mut second = std::collections::hash_map::DefaultHasher::new();
        0x9e37_79b9_7f4a_7c15_u64.hash(&mut second);
        src.hash(&mut second);
        SizeKey::Long { len: src.len(), a: first.finish(), b: second.finish() }
    }
}

fn remembered_size(src: &str) -> Option<(f32, f32)> {
    IMAGE_SIZES.with(|s| s.borrow().get(&SizeKey::of(src)).copied())
}

fn remember_size(src: &str, size: (f32, f32)) {
    IMAGE_SIZES.with(|s| {
        let mut s = s.borrow_mut();
        if s.len() >= IMAGE_SIZES_MAX {
            s.clear();
        }
        s.insert(SizeKey::of(src), size);
    });
}

/// Forget the sizes [`resolve_images`] has read: a document is loading.
fn forget_image_sizes() {
    IMAGE_SIZES.with(|s| s.borrow_mut().clear());
}

/// The size of the local picture at `path`, read once.
fn local_picture_size(path: &Path) -> Option<(f32, f32)> {
    let key = path.to_string_lossy();
    if let Some(size) = remembered_size(&key) {
        return Some(size);
    }
    let size = source::read_bytes(path).ok().and_then(|bytes| picture_size(&bytes).ok())?;
    remember_size(&key, size);
    Some(size)
}

/// Resolve every `<image src>` in the tree against `base` and read its intrinsic
/// size, so a sizeless `<image>` lays out at its natural pixel dimensions. Only
/// the file header is read, not the pixels; the painter decodes and caches those.
fn resolve_images(node: &mut LayoutNode, base: &Path) {
    // A `<video>`'s or a `<canvas>`'s picture is the shell's to give, and its
    // size the element's to say.
    if let Some(img) = node.image.as_mut().filter(|i| !rux_layout::is_frame(&i.src)) {
        // A URL (a picked `File`'s `url`) is where it says, not beside the
        // .rux file, and stays a URL: the reader below and the painter's
        // both take it as it is. A lazy one from the network nobody has
        // asked for is left alone: the painter asks, once its box comes
        // near the window, and until then it has no size.
        let unasked = img.lazy && remote::is_remote(&img.src) && remote::peek(&img.src).is_none();
        let known = remembered_size(&img.src);
        if let Some(size) = known.filter(|_| is_url(&img.src)) {
            img.intrinsic = size;
        } else if is_url(&img.src) && !unasked {
            let read = image_bytes(&img.src);
            let waiting = read.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock);
            match read.ok().and_then(|bytes| picture_size(&bytes).ok()) {
                Some((w, h)) => {
                    img.intrinsic = (w, h);
                    // Kept as a file's is: the bytes were copied and parsed
                    // on every patch, and may have left the remote store.
                    remember_size(&img.src, (w, h));
                    if let Some(why) = rux_layout::image_too_large(w.ceil() as u32, h.ceil() as u32) {
                        rux_style::warn_stylesheet(format!("`<image src=\"{}\">` will not be drawn: {why}", img.src));
                    }
                }
                // Laid out with no size until it comes, as a browser does.
                None if waiting => {}
                // A failed fetch has said why where it failed.
                None if remote::is_remote(&img.src) => {}
                None => eprintln!("rux: cannot read image {}", named_source(&img.src)),
            }
        } else if !img.src.is_empty() && !is_url(&img.src) {
            let path = base.join(&img.src);
            // Read through the provider rather than by path, because `path` is
            // a key and not necessarily a file. See `picture_size`.
            match local_picture_size(&path) {
                Some((w, h)) => {
                    img.intrinsic = (w, h);
                    // Said here, where it can be a diagnostic with the image's
                    // name, rather than only by the painter, which can print.
                    if let Some(why) = rux_layout::image_too_large(w.ceil() as u32, h.ceil() as u32) {
                        rux_style::warn_stylesheet(format!(
                            "`<image src=\"{}\">` will not be drawn: {why}",
                            img.src
                        ));
                    }
                }
                // A fetched document's pictures are at its address, not in
                // its files: the page that shows it reads them from there.
                None if IN_BUNDLE.with(std::cell::Cell::get) => {}
                None => eprintln!("rux: cannot read image {}", path.display()),
            }
            img.src = path.to_string_lossy().into_owned();
        }
    }
    // `background-image: url(…)` resolves against the .rux file too. The painter
    // reads its natural size when it decodes it.
    if let Some(rux_layout::Background::Layers(layers)) = &mut node.style.background {
        let urls = |l: &rux_layout::BgLayer| matches!(&l.image, rux_layout::Background::Image(s) if !s.is_empty());
        if layers.layers.iter().any(urls) {
            for layer in &mut std::sync::Arc::make_mut(layers).layers {
                if let rux_layout::Background::Image(src) = &mut layer.image {
                    if !src.is_empty() && !is_url(src) {
                        *src = base.join(&*src).to_string_lossy().into_owned();
                    }
                }
            }
        }
    }
    // So does a `mask-image: url(…)`.
    if let Some(rux_layout::Background::Image(src)) = node.style.mask.as_mut().map(|m| &mut m.image) {
        if !src.is_empty() && !is_url(src) {
            *src = base.join(&*src).to_string_lossy().into_owned();
        }
    }
    for child in &mut node.children {
        resolve_images(child, base);
    }
}

/// What went wrong loading a document, with the position kept when there is one.
///
/// [`Document::load`] flattens this to a string, which is what the dev overlay
/// wants: prose in a panel. A checker wants the parts separately, because an
/// editor cannot put a squiggle under a sentence. Same failure, two audiences,
/// so the structure is preserved here and thrown away at the last moment.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadError {
    pub message: String,
    /// The file the error is actually in, which is not always the file that was
    /// asked for: a component is reached through its parent's `use`.
    pub file: Option<PathBuf>,
    pub line: Option<usize>,
    pub column: Option<usize>,
    /// Whether this came from the parser, which is the only stage that knows a
    /// position. Kept so the flattened form reads the way it always has.
    parse: bool,
}

impl LoadError {
    fn plain(message: String) -> Self {
        Self { message, file: None, line: None, column: None, parse: false }
    }

    /// A failure that belongs to one line of a known file.
    ///
    /// `parse: false`, because this is not the parser talking and the flattened
    /// sentence must not grow a "parse error at" prefix it has never had. The
    /// position travels in the fields, which is what a checker draws the
    /// squiggle from; an unplaced error is drawn at line 1, pointing at
    /// `<template>` for a mistake in `<script>`.
    fn at_line(message: String, line: usize, file: &Path) -> Self {
        Self {
            message,
            file: Some(file.to_path_buf()),
            line: Some(line),
            column: None,
            parse: false,
        }
    }

    /// A script failure, moved from section coordinates into file ones.
    ///
    /// `script_line` is the 1-based file line the `<script>` body starts on, so
    /// a rhai line of 1 is that line, not line 1 of the file. Getting this
    /// wrong is worse than having no position at all: the reader trusts the
    /// squiggle and looks in the wrong place, which is exactly what happened
    /// while every script error was reported as `line: null` and drawn at the
    /// top of the file.
    ///
    /// The message carries no position of its own: `explain` strips rhai's
    /// trailing "(line L, position C)" and the numbers travel in the fields
    /// instead, so the sentence and the squiggle cannot disagree. They did
    /// before, and the sentence was the one people believed.
    fn in_script(
        e: rux_script::ScriptError,
        script_line: usize,
        main_script_lines: usize,
        file: Option<&Path>,
    ) -> Self {
        // Only this document's own script can be pointed at. Past that the
        // compiled text is appended component functions, whose lines belong to
        // another file entirely; mapping them here would produce a confident
        // number for a place that does not exist. No position, as before.
        let line = e
            .line
            .filter(|l| *l <= main_script_lines)
            .map(|l| l + script_line - 1);
        Self {
            message: e.message.clone(),
            file: file.map(Path::to_path_buf),
            line,
            // A column with no line is drawn against the top of the file, which
            // is the very thing this is fixing.
            column: line.and(e.column),
            parse: false,
        }
    }

    /// `file` is `None` when the source did not come from one, which is the
    /// playground's case: it has a buffer, not a path.
    fn parse(err: rux_parser::ParseError, file: Option<&Path>) -> Self {
        Self {
            message: err.message,
            file: file.map(Path::to_path_buf),
            line: err.line,
            column: err.column,
            parse: true,
        }
    }
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.parse {
            return write!(f, "{}", self.message);
        }
        match (self.line, self.column) {
            (Some(l), Some(c)) => {
                write!(f, "parse error at line {l}, column {c}: {}", self.message)
            }
            _ => write!(f, "parse error: {}", self.message),
        }
    }
}

impl std::error::Error for LoadError {}

impl Document {
    /// Load a document, flattening any failure to a sentence.
    /// The unit this document's script runs as, and the hash compiled code
    /// for it is registered under: what `rux build --release` compiles (step
    /// 9 of docs/archive/language-build-log.md).
    pub fn compiled_unit(&self) -> (u64, &rux_ir::ir::Unit) {
        (self.engine.source_hash(), self.engine.ir_unit())
    }

    /// How many of its script's functions run compiled.
    pub fn compiled_functions(&self) -> usize {
        self.engine.compiled_functions()
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        Self::load_checked(path).map_err(|e| e.to_string())
    }

    /// Make this document's terms the ones the thread works under: its row
    /// limit, whether it may fetch network images, and which built-ins it was
    /// not granted. A load leaves its own document current, so a process with
    /// one document never needs this. One that serves several (a window for
    /// each, a sandboxed one beside the app's own) calls it before it builds,
    /// runs or paints the one an event is for.
    pub fn make_current(&self) {
        rux_style::set_row_limit(self.terms.as_ref().map(|s| s.limits.max_nodes));
        CURRENT_SANDBOX.with(|s| *s.borrow_mut() = self.terms.clone());
        self.engine.apply_terms();
        rux_style::set_media_prefix(&self.media_prefix);
        IN_BUNDLE.with(|b| b.set(self.bundle_source.is_some()));
        if let Some(files) = &self.bundle_source {
            source::set_source(files.clone());
        }
    }

    /// The terms this document runs under, `None` for an app's own.
    pub fn terms(&self) -> Option<&Sandbox> {
        self.terms.as_ref()
    }

    /// Load a document, keeping the failure's position so a checker can point at
    /// it. [`Document::load`] is this with the structure discarded.
    pub fn load_checked(path: impl AsRef<Path>) -> Result<Self, LoadError> {
        enter_trust(default_sandbox());
        Self::load_with(path.as_ref(), None)
    }

    /// [`Document::load_checked`] for a document that is not the app's own:
    /// run under `sandbox`, which says what it may spend and which native
    /// modules it may reach. Its components and modules are under it too.
    pub fn load_sandboxed(path: impl AsRef<Path>, sandbox: Sandbox) -> Result<Self, LoadError> {
        enter_trust(Some(sandbox));
        Self::load_with(path.as_ref(), None)
    }

    /// Load `path` as a window an app opened with `window.open`: its own
    /// document, with the opener's `props` as the values of the props it
    /// declares. A prop with a default may be left out; one without must be
    /// given; a name it does not declare is an error.
    ///
    /// Its `use` lines resolve as any file's do, beside the file and then from
    /// the project root, so `use stores::project;` is the app's store, which
    /// every window shares ([`reset_shared_stores`]).
    pub fn load_window(path: impl AsRef<Path>, props: &[(String, Value)]) -> Result<Self, LoadError> {
        enter_trust(default_sandbox());
        Self::load_with(path.as_ref(), Some(props))
    }

    /// [`Document::load_window`] for a window `opener` opened: it runs under
    /// the opener's terms when the opener has any, so a sandboxed document
    /// cannot open a window that is not. An app's own opener leaves it to the
    /// process default, as before.
    pub fn load_window_from(
        opener: &Document,
        path: impl AsRef<Path>,
        props: &[(String, Value)],
    ) -> Result<Self, LoadError> {
        enter_trust(opener.terms.clone().or_else(default_sandbox));
        Self::load_with(path.as_ref(), Some(props))
    }

    /// [`Document::load_window_from`], or [`Document::load_window`] with no
    /// `opener`, with the keys of its `<audio>` and `<video>` starting with
    /// `media_prefix`, so that two windows showing one file keep two sounds.
    pub fn load_window_keyed(
        opener: Option<&Document>,
        path: impl AsRef<Path>,
        props: &[(String, Value)],
        media_prefix: &str,
    ) -> Result<Self, LoadError> {
        rux_style::set_media_prefix(media_prefix);
        let loaded = match opener {
            Some(opener) => Self::load_window_from(opener, path, props),
            None => Self::load_window(path, props),
        };
        rux_style::set_media_prefix("");
        let mut document = loaded?;
        document.media_prefix = media_prefix.to_string();
        Ok(document)
    }

    /// What the keys of this document's sounds and videos start with.
    pub fn media_prefix(&self) -> &str {
        &self.media_prefix
    }

    fn load_with(path: &Path, window_props: Option<&[(String, Value)]>) -> Result<Self, LoadError> {
        Self::load_with_props(path, window_props, false)
    }

    /// [`Document::load_with`], saying whether the props it is given are
    /// signals the opener goes on changing (a document shown in a view).
    fn load_with_props(
        path: &Path,
        window_props: Option<&[(String, Value)]>,
        live_props: bool,
    ) -> Result<Self, LoadError> {
        forget_image_sizes();
        // The painter reads image bytes through this, so that an `<image>`
        // resolves the same way a component or a stylesheet does. Installed on
        // every load rather than once, because the provider may have changed
        // since the last one and the reader closes over whichever is current.
        rux_layout::set_image_reader(std::rc::Rc::new(|src: &str| image_bytes(src).ok()));
        let src = source::read_text(path)
            .map_err(|e| LoadError::plain(format!("reading {}: {e}", path.display())))?;
        if let Some(why) = refuse_markup(&src) {
            return Err(LoadError::plain(format!("{}: {why}", path.display())));
        }
        let mut sfc = rux_parser::parse_sfc(&src).map_err(|e| LoadError::parse(e, Some(path)))?;

        // Resolve `use module::component;` imports relative to this file.
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        // What `<image src>` and `url()` resolve against: the folder of the
        // document that runs, so a page or component, which only ever runs
        // inside its app, reads `assets/x.png` from the app's folder even
        // when `rux check` reads it on its own.
        let media_base = MAY_HAVE_CALLER
            .with(std::cell::Cell::get)
            .then(|| project_entry(path))
            .flatten()
            .and_then(|entry| entry.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| base.to_path_buf());
        MEDIA_BASE.with(|b| *b.borrow_mut() = media_base.clone());
        resolve_style_includes(&mut sfc, base, path)?;
        let (main_script, imports) = extract_imports(&sfc.script);
        // A module opened on its own (by `rux check`) is checked as the
        // script it is, held to what a module may say.
        if sfc.module {
            let root = import_root(base);
            modules::load(modules::name_of(path, &root), path.to_path_buf(), main_script.clone(), sfc.script_line)?;
        }
        let main_script = match window_props {
            None => own_props(&mut sfc, &main_script, Some(path)),
            Some(given) => window_own_props(&mut sfc, &main_script, path, given, live_props)?,
        };
        let (main_script, computeds, effects, hooks) = extract_reactives(&main_script);
        let main_script = defer_computeds(&sfc, main_script, &computeds);

        let mut components = HashMap::new();
        let mut component_hooks: HashMap<String, Hooks> = HashMap::new();
        let mut component_computeds: HashMap<String, Vec<Computed>> = HashMap::new();
        let mut component_effects: HashMap<String, Vec<Effect>> = HashMap::new();
        // How much of `combined_script` is *this* file's `<script>`. Component
        // functions are appended below, and a position inside one of those maps
        // to no line of this document at all, so the mapping has to know where
        // its own script stops.
        let main_script_lines = main_script.lines().count();
        let combined_script = main_script;
        // Every file's imports, not just the document's.
        //
        // This used to be one pass over `imports`, with a component's own `use`
        // lines parsed and then thrown away (`let (comp_script, _nested) = ...`).
        // So a component could not use a component: the tag matched nothing in
        // the one shared map, expanded to nothing, and said nothing, unless the
        // root document happened to import the same file too. Proven on a real
        // project 2026-09-15, where a `<task>` list rendered empty and read as
        // "no tasks yet".
        //
        // A worklist rather than recursion, so a cycle is a `contains_key` and
        // not a stack overflow: a file already loaded contributes its tag to the
        // importing file's namespace and is not walked a second time.
        let mut namespaces: HashMap<String, Namespace> = HashMap::new();
        // Types the document brings in with `use types::Task;`, and the other
        // types beside them that those may be built from.
        let mut imported_types: Vec<(String, String)> = Vec::new();
        let mut support_types: Vec<(String, String, String)> = Vec::new();
        // What each component brings in with `use types::X`, for its props to
        // be checked against when the program runs. Kept by the component's
        // key, since its imports are walked after it has been stored.
        let mut component_types: HashMap<String, Vec<(String, String)>> = HashMap::new();
        // Script modules, keyed as components are, by file.
        let mut module_files: HashMap<String, modules::ModuleFile> = HashMap::new();
        // What the document imports from modules, and what each component
        // does, by the component's key: each file's names are its own.
        let mut aliases: Vec<rux_script::link::Alias> = Vec::new();
        let mut component_aliases: HashMap<String, Vec<rux_script::link::Alias>> = HashMap::new();
        // Each component's functions, in a scope of its own.
        let mut component_sources: Vec<rux_script::ComponentSource> = Vec::new();
        // Each component's file and the line its script starts on, by key.
        let mut component_places: HashMap<String, (PathBuf, usize)> = HashMap::new();
        // Each component's `<script>` as written, before its props, computeds
        // and hooks are taken out: what its types are checked over.
        let mut component_whole: HashMap<String, String> = HashMap::new();
        let project_root = import_root(base);
        let mut queue: Vec<ImportJob> = vec![ImportJob {
            owner: DOCUMENT_NAMESPACE.to_string(),
            owner_path: path.to_path_buf(),
            owner_script_line: sfc.script_line,
            base: base.to_path_buf(),
            imports,
        }];
        while let Some(job) = queue.pop() {
            // What this one file's markup may write. Recorded even when it is
            // empty, so "imports nothing" and "not in the map" stay one answer.
            let mut namespace = Namespace::new();
            for import in job.imports {
                let at = job.owner_script_line + import.line - 1;
                if let Some(problem) = import.problem {
                    return Err(LoadError::at_line(problem, at, &job.owner_path));
                }
                // `use native::shop;`: the app's Rust, found in the registry
                // by name, never on disk (step 8 of docs/archive/language-build-log.md).
                if let Some(module) = native_module_of(&import.file) {
                    let written = module.replace('/', "::");
                    let Some(iface) = rux_native::registry::interface(&module) else {
                        return Err(LoadError::at_line(no_native_module(&written), at, &job.owner_path));
                    };
                    let exports = |types: bool| {
                        let names: Vec<String> = iface
                            .items
                            .iter()
                            .filter(|i| i.is_type() == types && !matches!(i.kind, rux_native::ItemKind::Method { .. }))
                            .map(|i| format!("`{}`", i.name))
                            .collect();
                        if names.is_empty() {
                            format!("it exports no {}", if types { "types" } else { "functions" })
                        } else {
                            format!("it exports {}", names.join(", "))
                        }
                    };
                    if let Some(type_name) = &import.type_name {
                        let Some(item) = iface.items.iter().find(|i| &i.name == type_name && i.is_type()) else {
                            return Err(LoadError::at_line(
                                format!("{written} has no type `{type_name}`: {}", exports(true)),
                                at,
                                &job.owner_path,
                            ));
                        };
                        let text = rux_script::native::type_text(item);
                        let declared = vec![(type_name.clone(), text)];
                        // The module's other types come too, as they do for a
                        // file's: a struct's fields may be of them, and a value
                        // is checked against a prop's type field by field, so
                        // `VehicleView { record: Record }` needs `Record`.
                        let others = rux_script::native::types(&module)
                            .into_iter()
                            .filter(|(n, _, _)| n != type_name);
                        if let Some(m) = module_files.get_mut(&job.owner) {
                            m.types.extend(declared);
                        } else if job.owner == DOCUMENT_NAMESPACE {
                            imported_types.extend(declared);
                            support_types.extend(others);
                        } else {
                            let types = component_types.entry(job.owner.clone()).or_default();
                            types.extend(declared);
                            types.extend(others.map(|(n, t, _)| (n, t)));
                        }
                        continue;
                    }
                    let (target, local) = match &import.picked {
                        None => (rux_script::link::Target::Module(module.clone()), import.local.clone()),
                        Some((picked, local)) => match iface.items.iter().find(|i| &i.name == picked) {
                            Some(i) if i.is_type() => {
                                return Err(LoadError::at_line(
                                    format!("`{picked}` is a type: import it with `type`, as `use type {written}::{picked};`"),
                                    at,
                                    &job.owner_path,
                                ))
                            }
                            Some(_) => (rux_script::link::Target::Member(module.clone(), picked.clone()), local.clone()),
                            None => {
                                return Err(LoadError::at_line(
                                    format!("{written} does not export `{picked}`: {}", exports(false)),
                                    at,
                                    &job.owner_path,
                                ))
                            }
                        },
                    };
                    let alias = rux_script::link::Alias { local, target, line: at };
                    if let Some(owner) = module_files.get_mut(&job.owner) {
                        owner.aliases.push(alias);
                    } else if job.owner == DOCUMENT_NAMESPACE {
                        aliases.push(alias);
                    } else {
                        component_aliases.entry(job.owner.clone()).or_default().push(alias);
                    }
                    continue;
                }
                // `use types::Task;` from before a type import was marked with
                // `type`: still read as one, and told how it is written now.
                if import.capital_type {
                    let written = import.file.trim_end_matches(".rux").replace('/', "::");
                    let name = import.type_name.clone().unwrap_or_default();
                    rux_script::in_file(Some(job.owner_path.clone()), || {
                        rux_script::located(Some(at), || {
                            rux_script::warn_script(format!(
                                "a type is imported with `type`: write `use type {written}::{name};` \
                                 (`rux fmt` rewrites it)"
                            ))
                        })
                    });
                }
                // `use types::Task;` imports a type, not a component. The file has
                // to exist; what it declares is checked with the rest of the
                // types, and nothing about it is loaded here.
                if let Some(type_name) = &import.type_name {
                    if import.file == ".rux" {
                        return Err(LoadError::at_line(
                            format!(
                                "`use {type_name};` names no file: a type is imported from the \
                                 file that declares it, as `use types::{type_name};`"
                            ),
                            at,
                            &job.owner_path,
                        ));
                    }
                    let written = import.file.trim_end_matches(".rux").replace('/', "::");
                    let types_path = match resolve_import(&job.base, &import.file, &project_root) {
                        Ok(p) => p,
                        Err((beside, from_root)) => {
                            let mut looked = format!("`{}`", beside.display());
                            if let Some(root) = from_root.filter(|r| *r != beside) {
                                looked.push_str(&format!(" and `{}`", root.display()));
                            }
                            return Err(LoadError::at_line(
                                format!(
                                    "no file for `use {written}::{type_name};`: looked in {looked}"
                                ),
                                at,
                                &job.owner_path,
                            ));
                        }
                    };
                    let declared = declared_types_in(&types_path);
                    if !declared.iter().any(|(n, _)| n == type_name) {
                        let names: Vec<String> = declared.iter().map(|(n, _)| format!("`{n}`")).collect();
                        let has = if names.is_empty() {
                            "it declares no types at all".to_string()
                        } else {
                            format!("it declares {}", names.join(", "))
                        };
                        return Err(LoadError::at_line(
                            format!("`{written}.rux` has no type `{type_name}`: {has}"),
                            at,
                            &job.owner_path,
                        ));
                    }
                    // A type a module declares is imported only when it
                    // exports it; until files say so, that is a warning.
                    if let Some(exported) = exports_in(&types_path) {
                        if !exported.iter().any(|(n, t)| n == type_name && *t) {
                            rux_script::in_file(Some(job.owner_path.clone()), || {
                                rux_script::located(Some(at), || {
                                    rux_script::warn_script(format!(
                                        "`{written}.rux` does not export `{type_name}`: write \
                                         `export type {type_name} = …;` there (`rux fmt` adds the `export`)"
                                    ))
                                })
                            });
                        }
                    }
                    // A module's type imports are its own to check against.
                    if let Some(m) = module_files.get_mut(&job.owner) {
                        m.types.extend(declared.iter().filter(|(n, _)| n == type_name).cloned());
                        continue;
                    }
                    // The document's own imports are what its checker sees.
                    // A component's are for when that component is checked.
                    if job.owner != DOCUMENT_NAMESPACE {
                        component_types.entry(job.owner.clone()).or_default().extend(declared.iter().cloned());
                    }
                    if job.owner == DOCUMENT_NAMESPACE {
                        for (name, text) in declared {
                            if name == *type_name {
                                imported_types.push((name, text));
                            } else {
                                support_types.push((name.clone(), text, format!("{written}::{name}")));
                            }
                        }
                    }
                    continue;
                }
                // Refused (2026-09-26, the project owner's rule): a name in
                // script never has a `-` in it, because `-` is the minus
                // operator, and a `use` path is no exception just because it
                // is read before the script is. `new_task` finds the same file.
                if import.hyphenated_path {
                    let written = import.file.trim_end_matches(".rux").replace('/', "::");
                    return Err(LoadError::at_line(
                        format!(
                            "`use {written};` is not a path: `-` is the minus operator in \
                             script, so a name never has one. Write `use {};`, which finds \
                             the same file, whether it is named with `_` or `-`",
                            written.replace('-', "_")
                        ),
                        at,
                        &job.owner_path,
                    ));
                }
                let written = import.file.trim_end_matches(".rux").replace('/', "::");
                let comp_path =
                    resolve_import(&job.base, &import.file, &project_root).map_err(|(beside, from_root)| {
                        let mut looked = format!("`{}`", beside.display());
                        if let Some(root) = from_root.filter(|r| *r != beside) {
                            looked.push_str(&format!(" and `{}`", root.display()));
                        }
                        LoadError::at_line(
                            format!("no file for `{written}`: looked in {looked}"),
                            at,
                            &job.owner_path,
                        )
                    })?;
                let key = component_key(&comp_path);

                // A component or a module? A file seen before is what it was;
                // one read now is a module when it has no <template>.
                let mut fresh = None;
                if !components.contains_key(&key) && !module_files.contains_key(&key) {
                    let src = source::read_text(&comp_path).map_err(|e| {
                        LoadError::at_line(format!("reading {}: {e}", comp_path.display()), at, &job.owner_path)
                    })?;
                    if let Some(why) = refuse_markup(&src) {
                        return Err(LoadError::at_line(format!("{}: {why}", comp_path.display()), at, &job.owner_path));
                    }
                    let sfc = rux_parser::parse_sfc(&src).map_err(|e| LoadError::parse(e, Some(&comp_path)))?;
                    if sfc.module {
                        let (script, nested) = extract_imports(&sfc.script);
                        let name = modules::name_of(&comp_path, &project_root);
                        let m = modules::load(name, comp_path.clone(), script, sfc.script_line)?;
                        module_files.insert(key.clone(), m);
                        queue.push(ImportJob {
                            owner: key.clone(),
                            owner_path: comp_path.clone(),
                            owner_script_line: sfc.script_line,
                            base: comp_path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf(),
                            imports: nested,
                        });
                    } else {
                        fresh = Some(sfc);
                    }
                }
                if let Some(module) = module_files.get(&key) {
                    let name = module.name.clone();
                    let (target, local) = match &import.picked {
                        None => (rux_script::link::Target::Module(name.clone()), import.local.clone()),
                        Some((picked, local)) => match module.export(picked) {
                            Some(false) => (rux_script::link::Target::Member(name.clone(), picked.clone()), local.clone()),
                            Some(true) => {
                                return Err(LoadError::at_line(
                                    format!("`{picked}` is a type: import it with `type`, as `use type {written}::{picked};`"),
                                    at,
                                    &job.owner_path,
                                ))
                            }
                            None => {
                                return Err(LoadError::at_line(
                                    format!("{name} does not export `{picked}`: {}", module.listed(false)),
                                    at,
                                    &job.owner_path,
                                ))
                            }
                        },
                    };
                    let alias = rux_script::link::Alias { local, target, line: at };
                    if let Some(owner) = module_files.get_mut(&job.owner) {
                        owner.deps.push((name, at));
                        owner.aliases.push(alias);
                        continue;
                    }
                    if job.owner == DOCUMENT_NAMESPACE {
                        aliases.push(alias);
                    } else {
                        component_aliases.entry(job.owner.clone()).or_default().push(alias);
                    }
                    continue;
                }
                if module_files.contains_key(&job.owner) {
                    return Err(LoadError::at_line(
                        format!("`{written}` is a component, and a module has no <template> to use one in"),
                        at,
                        &job.owner_path,
                    ));
                }
                if let Some((picked, _)) = &import.picked {
                    return Err(LoadError::at_line(
                        format!(
                            "`{written}.rux` is a component, and a component exports nothing to pick \
                             `{picked}` from: import it whole, `use {written};`"
                        ),
                        at,
                        &job.owner_path,
                    ));
                }
                // The tag this file may write, and what it resolves to. Recorded
                // before the load is skipped below, so a second importer of the
                // same file still gets the tag in its own namespace.
                namespace.insert(import.tag.clone(), key.clone());
                // Already loaded, by this file or another. Its own imports are
                // already queued, and this is also where a cycle stops.
                if components.contains_key(&key) {
                    continue;
                }

                let mut comp_sfc = fresh.expect("a component not loaded before is read above");
                // Parsing does no IO, so the parser cannot know this and leaves
                // it `None`. Filling it in here is what lets a warning raised
                // while building this component name its file, not the importer's.
                comp_sfc.file = Some(comp_path.clone());
                // A component's `src` is relative to the component, not to
                // whoever imported it. Anything else would make a component
                // unusable from a second directory, which is the point of one.
                let comp_base =
                    comp_path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
                resolve_style_includes(&mut comp_sfc, &comp_base, &comp_path)?;
                component_whole.insert(key.clone(), comp_sfc.script.clone());
                let (comp_script, nested) = extract_imports(&comp_sfc.script);
                // Its props are its caller's to pass, so they leave the script:
                // a `let` would be state any handler in here could write.
                let (comp_script, comp_props, problems) = extract_props(&comp_script, false);
                report_prop_problems(&problems, comp_sfc.script_line, Some(comp_path.clone()));
                comp_sfc.props = comp_props;
                // A component's own computed/effect declarations are not
                // supported yet; strip them so the merged script still compiles.
                let (comp_script, comp_computeds, comp_effects, comp_hooks) =
                    extract_reactives(&comp_script);
                // Kept by the component's key, like the hooks and like its
                // functions: the declaration is shared, the scope it runs in is
                // per instance.
                //
                // A computed is declared in the instance's script as a
                // placeholder rather than as its own expression. Creating an
                // instance runs that script in a scope of its own, without the
                // document's signals, so a computed that reads one would fail
                // there, and a failure takes the whole script with it: the
                // instance would come up with *no* state at all. The real value
                // is computed at mount, before the tree that shows it is built.
                let mut comp_script = comp_script;
                for computed in &comp_computeds {
                    comp_script = comp_script.replace(
                        &computed.declaration(),
                        &format!("let {} = 0;", computed.name),
                    );
                }
                if !comp_computeds.is_empty() {
                    component_computeds.insert(key.clone(), comp_computeds);
                }
                if !comp_effects.is_empty() {
                    component_effects.insert(key.clone(), comp_effects);
                }
                // Its lifecycle hooks are kept, per component, and run per
                // instance.
                //
                // The stripping is not cosmetic: `components` stores the parsed
                // component, and `rux-style` runs its script through `init_scope`
                // to create each instance's state. A `mounted { ... }` block left
                // in there is not a declaration, it is a statement rhai would try
                // to execute once per instance at creation.
                if !comp_hooks.is_empty() {
                    component_hooks.insert(key.clone(), comp_hooks);
                }
                comp_sfc.script = comp_script.clone();
                // Its own `type`s, which a prop may name and an `is` in its
                // functions may test for. Compiled only when there can be one.
                if comp_script.contains("type") {
                    comp_sfc.types = rux_script::Engine::declared_types(&comp_script);
                }
                // Its functions go to the engine in a scope of the component's
                // own (step 7.4 of `docs/archive/language-build-log.md`): they call each other by
                // name and see what the component imports, and a caller's
                // names are not theirs. Its `let`s are each instance's state.
                let functions = component_functions(&comp_script);
                // Its functions that do not parse fail the load at their line,
                // as the document's own script does. Left to the engine they
                // were dropped without a word, and what was reported instead
                // was every handler calling one as a call to nothing
                // (Tracer's AW-002).
                if let Err(e) = rux_syntax::parse(&functions, rux_syntax::Options { declarations: true }) {
                    let (line, column) = e.line_col(&functions);
                    let mut err = LoadError::at_line(e.message, line + comp_sfc.script_line - 1, &comp_path);
                    err.column = Some(column);
                    return Err(err);
                }
                component_sources.push(rux_script::ComponentSource {
                    key: key.clone(),
                    name: modules::name_of(&comp_path, &project_root),
                    functions,
                    script: comp_script.clone(),
                    aliases: Vec::new(),
                });
                let comp_script_line = comp_sfc.script_line;
                component_places.insert(key.clone(), (comp_path.clone(), comp_script_line));
                components.insert(key.clone(), comp_sfc);
                queue.push(ImportJob {
                    owner: key,
                    owner_path: comp_path,
                    owner_script_line: comp_script_line,
                    base: comp_base,
                    imports: nested,
                });
            }
            namespaces.insert(job.owner, namespace);
        }
        for (key, types) in &component_types {
            if let Some(component) = components.get_mut(key) {
                // A type the component declares itself keeps its meaning over
                // one that came in beside an import.
                for (name, text) in types {
                    if !component.types.iter().any(|(n, _)| n == name) {
                        component.types.push((name.clone(), text.clone()));
                    }
                }
            }
        }

        // Whether an undeclared name here could have come from a caller.
        // Decided by whoever opened this file, not by its root tag: see
        // `MAY_HAVE_CALLER`. Set before the first build, since that is when
        // expressions are evaluated.
        rux_script::set_is_fragment(may_have_caller(&sfc));
        // Before the first build: a `:to` calling `path_for` is evaluated
        // during that build, so the names have to be known by then.
        rux_script::set_routes(rux_style::named_routes(&sfc.template));
        // The position rhai reported is relative to the compiled script; the
        // file is `script_line` further down. That offset is this function's to
        // add, because it is the only place that knows both numbers.
        // Where each component's and module's lines are, for a task failure
        // in one of their functions.
        let mut unit_lines: HashMap<String, (PathBuf, usize)> = module_files
            .values()
            .map(|m| (m.name.clone(), (m.path.clone(), m.script_line)))
            .collect();
        for c in &component_sources {
            if let Some((path, line)) = component_places.get(&c.key) {
                unit_lines.insert(c.name.clone(), (path.clone(), *line));
            }
        }
        let ordered: Vec<modules::ModuleFile> = {
            let order = modules::order(&module_files)?;
            order.into_iter().filter_map(|k| module_files.remove(&k)).collect()
        };
        for c in &mut component_sources {
            c.aliases = component_aliases.remove(&c.key).unwrap_or_default();
        }
        let mut engine = build_engine_linked(&combined_script, &ordered, aliases, component_sources, imported_types.clone())
            .map_err(|e| LoadError::in_script(e, sfc.script_line, main_script_lines, Some(path)))?;
        report_module_findings(&engine, &ordered);
        // So a new instance works its computeds out as it is made, before the
        // first tree is built from it.
        for (key, list) in &component_computeds {
            engine.set_component_computeds(
                key,
                list.iter().map(|c| (c.name.clone(), c.expr.clone())).collect(),
            );
        }
        // What `x is T` resolves a name against, beyond the script's own
        // `type`s: what the document imports, and what its components declare
        // and import, since their functions run in this engine too.
        rux_script::validate::know_types(imported_types.iter().cloned());
        rux_script::validate::know_types(support_types.iter().map(|(n, t, _)| (n.clone(), t.clone())));
        for component in components.values() {
            rux_script::validate::know_types(component.types.iter().cloned());
        }
        let mut instances = Instances::new();
        let mut swaps = Swaps::new();
        // What was found before the build (imports, props) is load-time, like
        // the checks after it. See `Document::load_checks`.
        let early = collect_warnings();
        let (mut root, registry) = rux_style::build_styled_tree_tracked(&sfc, &components, &namespaces, &mut engine, &mut instances, &mut swaps)
            .map_err(LoadError::plain)?;
        // What that build found about its rules, so the first reconcile can
        // already build a list alone. See `Document::reconcile_lists`.
        let mut rows = rux_style::RowCache::new();
        rows.after_whole_build(Environment::sane());
        resolve_images(&mut root, &media_base);
        let built = collect_warnings();
        // Before the warnings are drained below, so a handler that cannot
        // compile is reported by `rux check` and by the overlay alike.
        // Which tags are components is a per-file question now, not a
        // document-wide one: a component takes any `@name` as a listener for an
        // event it emits, and a tag that is a component in one file may be
        // nothing at all in the next. Reading it from the whole registry would
        // excuse a typo'd `@handler` on a tag this file cannot even write.
        let tags_in = |key: &str| -> TagProps {
            namespaces
                .get(key)
                .map(|ns| {
                    ns.iter()
                        .map(|(tag, comp)| {
                            let props = components.get(comp).map(|c| c.props.clone());
                            (tag.clone(), props.unwrap_or_default())
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        check_handlers(&sfc.template, &engine, &tags_in(DOCUMENT_NAMESPACE));
        check_route_views(&sfc.template, &tags_in(DOCUMENT_NAMESPACE), &[]);
        for (key, component) in &components {
            // Its handlers are on its lines, so they are reported against its
            // file. Without this they carried the component's line number and
            // the *document's* name, which points a reader confidently at an
            // unrelated line of a file that is fine.
            rux_script::in_file(component.file.clone(), || {
                engine.in_scope(Some(key), || check_handlers(&component.template, &engine, &tags_in(key)));
            });
        }
        let mut callers = names_callers_bring(&sfc.template, &engine);
        for component in components.values() {
            callers.extend(names_callers_bring(&component.template, &engine));
        }
        check_script_functions(&engine, &with_props(&callers, &sfc), main_script_lines, sfc.script_line);
        check_script_types(
            &engine,
            &sfc,
            main_script_lines,
            imported_types,
            support_types,
            &computeds,
            &callers,
            &tags_in(DOCUMENT_NAMESPACE),
        );
        // `window.open("…", { props })` written out is looked up and held to
        // the file it names.
        if let Ok(script) = rux_syntax::parse(&sfc.script, rux_syntax::Options { declarations: true }) {
            window_open::check(&script, &sfc.script, sfc.script_line, &project_root);
        }
        // Each component's and page's script gets the same pass, in its own
        // file and scope. The document's check stops at its own lines, so
        // without this a routed page's type errors were reported only when the
        // page was opened alone (Tracer's AW-005). What an editor records is
        // the document's alone, so the table is set aside meanwhile.
        let recorded = TYPE_TABLE.with(|t| t.borrow_mut().take());
        let mut keys: Vec<&String> = components.keys().collect();
        keys.sort();
        for key in keys {
            let (Some(component), Some(whole)) = (components.get(key), component_whole.get(key)) else { continue };
            let mut sfc = component.clone();
            sfc.script = whole.clone();
            let imported = component_types.get(key).cloned().unwrap_or_default();
            let computeds = component_computeds.get(key).map(Vec::as_slice).unwrap_or(&[]);
            rux_script::in_file(component.file.clone(), || {
                engine.in_scope(Some(key), || {
                    check_script_types(&engine, &sfc, usize::MAX, imported, Vec::new(), computeds, &callers, &tags_in(key))
                });
                if let Ok(script) = rux_syntax::parse(&sfc.script, rux_syntax::Options { declarations: true }) {
                    window_open::check(&script, &sfc.script, sfc.script_line, &project_root);
                }
            });
        }
        TYPE_TABLE.with(|t| *t.borrow_mut() = recorded);
        // Everything the load-time checks said, kept: a rebuild re-raises what
        // the build finds and nothing else, so without this a document whose
        // `mounted` or `computed` ran lost every check error before anyone saw it.
        let mut load_checks = early;
        load_checks.extend(collect_warnings());
        let script_lines = (sfc.script_line, main_script_lines);
        let mut doc = Self {
            script_lines,
            unit_lines,
            sfc,
            components,
            namespaces,
            engine,
            base: media_base,
            focus: None,
            draft: None,
            registry,
            state: InteractionState::default(),
            environment: Environment::sane(),
            // Whatever the build just complained about, or printed, ready for the
            // overlay.
            load_checks: load_checks.clone(),
            tap_warnings: Vec::new(),
            tapping: None,
            linked: false,
            diagnostics: Diagnostics {
                warnings: built.into_iter().chain(load_checks.iter().cloned()).collect(),
                prints: rux_script::take_logs(),
                ..Diagnostics::default()
            },
            instances,
            computeds,
            effects,
            effect_writers: HashMap::new(),
            instance_effect_writers: HashMap::new(),
            holding: false,
            held: None,
            prop_names: HashMap::new(),
            prop_wake: HashMap::new(),
            boundary_dirty: false,
            fault_attributed: 0,
            task_catchers: HashMap::new(),
            task_rows: HashMap::new(),
            terms: CURRENT_SANDBOX.with(|s| s.borrow().clone()),
            bundle_source: None,
            base_url: None,
            media_prefix: String::new(),
            last_catcher: None,
            last_rows: Vec::new(),
            hooks,
            component_hooks,
            component_computeds,
            component_effects,
            instance_computeds: HashMap::new(),
            instance_effects: HashMap::new(),
            timers: Vec::new(),
            tasks: Vec::new(),
            swaps,
            rows,
            lists_alone: 0,
            spliced: 0,
            components_alone: 0,
            styled_alone: 0,
            values_run: 0,
            restyled_alone: 0,
            whole: 0,
            mounted_instances: HashSet::new(),
            close_asked: false,
            native_epoch: rux_native::signal_epoch(),
            settling: false,
            mounted_ran: false,
            history: History::default(),
            pending_scroll: None,
            metrics: Vec::new(),
            pending_reveals: Vec::new(),
            pending_taps: Vec::new(),
            pending_submits: Vec::new(),
            pending_media: Vec::new(),
            pending_inserts: Vec::new(),
            selections: HashMap::new(),
            pending_focus: None,
            remotes: HashMap::new(),
            remote_gen: 0,
            remote_failures: Vec::new(),
            remote_queue: Vec::new(),
            emitted_out: None,
            root: Root::new(root),
        };
        doc.sync_remotes();
        doc.init_reactive();
        if rux_style::take_counts_stale() {
            doc.rebuild();
        }
        Ok(doc)
    }

    /// Process `.rux` source with no import resolution (used for fallbacks/tests).
    pub fn from_source(src: &str) -> Result<Self, String> {
        Self::from_source_checked(src).map_err(|e| e.to_string())
    }

    /// [`Document::from_source`], keeping the failure's position.
    ///
    /// The playground needs this: it has no file to point at, so a parse error
    /// with no line was all it could ever show, and "something is wrong
    /// somewhere" is not much of an editor.
    pub fn from_source_checked(src: &str) -> Result<Self, LoadError> {
        enter_trust(default_sandbox());
        Self::from_source_inside(src, None)
    }

    /// [`Document::from_source_checked`] for a document that is not the app's
    /// own: the playground's source, or anything fetched. It runs under
    /// `sandbox`: its limits, and the native modules it was granted.
    pub fn from_source_sandboxed(src: &str, sandbox: Sandbox) -> Result<Self, LoadError> {
        enter_trust(Some(sandbox));
        Self::from_source_inside(src, None)
    }

    /// [`Document::from_source_sandboxed`] with values for the `prop`s the
    /// document declares: what a remote view hands its document.
    pub fn from_source_sandboxed_with(src: &str, sandbox: Sandbox, props: &[(String, Value)]) -> Result<Self, LoadError> {
        enter_trust(Some(sandbox));
        Self::from_source_inside(src, Some(props))
    }

    /// Open a fetched document that is more than one file: its files are the
    /// provider it loads from, and stay its own while it runs. `props` are
    /// signals the opener may change, as a view's are.
    pub fn from_bundle(
        bundle: &bundle::Bundle,
        sandbox: Sandbox,
        props: &[(String, Value)],
        media_prefix: &str,
    ) -> Result<Self, LoadError> {
        let mut files = source::MemorySource::new();
        for (path, text) in &bundle.files {
            files.insert(path, text.as_bytes());
        }
        let files: std::rc::Rc<dyn source::Source> = std::rc::Rc::new(files);
        let before = source::set_source(files.clone());
        enter_trust(Some(sandbox));
        rux_style::set_media_prefix(media_prefix);
        IN_BUNDLE.with(|b| b.set(true));
        let loaded = Self::load_with_props(Path::new(bundle::ENTRY), Some(props), true);
        IN_BUNDLE.with(|b| b.set(false));
        source::set_source(before);
        let mut doc = loaded?;
        doc.media_prefix = media_prefix.to_string();
        doc.bundle_source = Some(files);
        doc.base_url = Some(bundle.url.clone());
        Ok(doc)
    }

    /// The address a fetched document came from, `None` for any other.
    pub fn base_url(&self) -> Option<&str> {
        self.base_url.as_deref()
    }

    fn from_source_inside(src: &str, props: Option<&[(String, Value)]>) -> Result<Self, LoadError> {
        if let Some(why) = refuse_markup(src) {
            return Err(LoadError::plain(why));
        }
        forget_image_sizes();
        // The painter's reader, as `load_checked` installs it: a picked
        // file's URL is all an `<image>` here can show beyond what is
        // embedded, and without it the painter tried the disk, which a
        // browser does not have.
        rux_layout::set_image_reader(std::rc::Rc::new(|src: &str| image_bytes(src).ok()));
        let sfc = rux_parser::parse_sfc(src).map_err(|e| LoadError::parse(e, None))?;
        // There is no file here, so there is nothing for `src` to be relative
        // to and nothing to read it from. Warn rather than fail: the document
        // still renders, just without the sheet it asked for, and a playground
        // that refused to show anything would be worse than one that shows the
        // document and says what is missing.
        for path in &sfc.style_src {
            warn_unresolvable_include(path);
        }
        let (main_script, imports) = extract_imports(&sfc.script);
        // A native module is not a file, so it is reached from here too.
        let mut native_aliases = Vec::new();
        let mut native_types = Vec::new();
        for import in &imports {
            let Some(module) = native_module_of(&import.file) else { continue };
            let at = sfc.script_line + import.line - 1;
            let written = module.replace('/', "::");
            let Some(iface) = rux_native::registry::interface(&module) else {
                return Err(LoadError::at_line(no_native_module(&written), at, Path::new("")));
            };
            if let Some(type_name) = &import.type_name {
                if let Some(item) = iface.items.iter().find(|i| &i.name == type_name && i.is_type()) {
                    native_types.push((type_name.clone(), rux_script::native::type_text(item)));
                }
                continue;
            }
            let (target, local) = match &import.picked {
                None => (rux_script::link::Target::Module(module), import.local.clone()),
                Some((picked, local)) => (rux_script::link::Target::Member(module, picked.clone()), local.clone()),
            };
            native_aliases.push(rux_script::link::Alias { local, target, line: at });
        }
        let mut sfc = sfc;
        let main_script = match props {
            None => own_props(&mut sfc, &main_script, None),
            Some(given) => window_own_props(&mut sfc, &main_script, Path::new("the document"), given, true)?,
        };
        let (main_script, computeds, effects, hooks) = extract_reactives(&main_script);
        let main_script = defer_computeds(&sfc, main_script, &computeds);
        // Same rule as the file loader above, and the same answer: whoever
        // asked for this source knows whether anything supplies it.
        rux_script::set_is_fragment(may_have_caller(&sfc));
        rux_script::set_routes(rux_style::named_routes(&sfc.template));
        // Same mapping as `load_checked`, and the playground is the case that
        // most wants it: this is the only error surface it has. Nothing is
        // appended here, so the whole compiled text is the document's script.
        let main_script_lines = main_script.lines().count();
        rux_script::validate::know_types(native_types.iter().cloned());
        let mut engine = build_engine_linked(&main_script, &[], native_aliases, Vec::new(), native_types.clone())
            .map_err(|e| LoadError::in_script(e, sfc.script_line, main_script_lines, None))?;
        let mut instances = Instances::new();
        let mut swaps = Swaps::new();
        let early = collect_warnings();
        let (mut root, registry) =
            rux_style::build_styled_tree_tracked(
                &sfc,
                &HashMap::new(),
                &HashMap::new(),
                &mut engine,
                &mut instances,
                &mut swaps,
            )
                .map_err(LoadError::plain)?;
        // What that build found about its rules, so the first reconcile can
        // already build a list alone. See `Document::reconcile_lists`.
        let mut rows = rux_style::RowCache::new();
        rows.after_whole_build(Environment::sane());
        let base = PathBuf::from(".");
        resolve_images(&mut root, &base);
        let built = collect_warnings();
        // `from_source` has no filesystem, so it has no components either.
        check_handlers(&sfc.template, &engine, &TagProps::new());
        // No components here either, so the document's own template is the whole
        // of what a caller can bring.
        // Nothing is appended here, so the whole compiled text is this
        // document's own.
        let callers = names_callers_bring(&sfc.template, &engine);
        check_script_functions(&engine, &with_props(&callers, &sfc), usize::MAX, sfc.script_line);
        // With no filesystem there are no type imports either.
        check_script_types(&engine, &sfc, usize::MAX, native_types, Vec::new(), &computeds, &callers, &TagProps::new());
        // Everything the load-time checks said, kept: a rebuild re-raises what
        // the build finds and nothing else, so without this a document whose
        // `mounted` or `computed` ran lost every check error before anyone saw it.
        let mut load_checks = early;
        load_checks.extend(collect_warnings());
        let script_lines = (sfc.script_line, usize::MAX);
        let mut doc = Self {
            script_lines,
            unit_lines: HashMap::new(),
            sfc,
            components: HashMap::new(),
            namespaces: HashMap::new(),
            engine,
            base,
            focus: None,
            draft: None,
            registry,
            state: InteractionState::default(),
            environment: Environment::sane(),
            load_checks: load_checks.clone(),
            tap_warnings: Vec::new(),
            tapping: None,
            linked: false,
            diagnostics: Diagnostics {
                warnings: built.into_iter().chain(load_checks.iter().cloned()).collect(),
                prints: rux_script::take_logs(),
                ..Diagnostics::default()
            },
            instances,
            computeds,
            effects,
            effect_writers: HashMap::new(),
            instance_effect_writers: HashMap::new(),
            holding: false,
            held: None,
            prop_names: HashMap::new(),
            prop_wake: HashMap::new(),
            boundary_dirty: false,
            fault_attributed: 0,
            task_catchers: HashMap::new(),
            task_rows: HashMap::new(),
            terms: CURRENT_SANDBOX.with(|s| s.borrow().clone()),
            bundle_source: None,
            base_url: None,
            media_prefix: String::new(),
            last_catcher: None,
            last_rows: Vec::new(),
            hooks,
            // No imports were resolved here, so there are no components and
            // nothing can declare a component hook, computed or effect.
            component_hooks: HashMap::new(),
            component_computeds: HashMap::new(),
            component_effects: HashMap::new(),
            instance_computeds: HashMap::new(),
            instance_effects: HashMap::new(),
            timers: Vec::new(),
            tasks: Vec::new(),
            swaps,
            rows,
            lists_alone: 0,
            spliced: 0,
            components_alone: 0,
            styled_alone: 0,
            values_run: 0,
            restyled_alone: 0,
            whole: 0,
            mounted_instances: HashSet::new(),
            close_asked: false,
            native_epoch: rux_native::signal_epoch(),
            settling: false,
            mounted_ran: false,
            history: History::default(),
            pending_scroll: None,
            metrics: Vec::new(),
            pending_reveals: Vec::new(),
            pending_taps: Vec::new(),
            pending_submits: Vec::new(),
            pending_media: Vec::new(),
            pending_inserts: Vec::new(),
            selections: HashMap::new(),
            pending_focus: None,
            remotes: HashMap::new(),
            remote_gen: 0,
            remote_failures: Vec::new(),
            remote_queue: Vec::new(),
            emitted_out: None,
            root: Root::new(root),
        };
        doc.sync_remotes();
        doc.init_reactive();
        if rux_style::take_counts_stale() {
            doc.rebuild();
        }
        Ok(doc)
    }

    /// The script engine, for running `@tap` handlers.
    pub fn engine_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }

    /// How many keyed list rows the last reconcile reused, and how many it
    /// built. See [`rux_style::RowCache`].
    pub fn row_reuse(&self) -> (usize, usize) {
        (self.rows.hits, self.rows.misses)
    }

    /// How many of the rows the last reconcile reused had their own element
    /// styled again: a keyed row in which only what its `:style` reads moved.
    pub fn rows_restyled(&self) -> usize {
        self.rows.restyled
    }

    /// How many component instances the last reconcile that built the whole
    /// document took from the build before it, and how many it expanded
    /// again. See [`rux_style::RowCache`].
    pub fn component_reuse(&self) -> (usize, usize) {
        (self.rows.comp_hits, self.rows.comp_misses)
    }

    /// What updates have done since the last call, counted: rows and
    /// components built, and how many bindings were read again in place.
    pub fn take_work(&mut self) -> (rux_style::Work, usize) {
        (rux_style::take_work(), std::mem::take(&mut self.values_run))
    }

    /// How many times the whole document has been built so far, a load
    /// included. A change that patches in place adds none.
    pub fn whole_builds(&self) -> usize {
        self.whole
    }

    /// How many reconciles so far built the whole document to splice in the
    /// part of it that changed: a `:class`, `:style`, a component's props or a
    /// toggle. Each costs what a whole build does (`tests/frame_cost.rs`).
    pub fn splice_builds(&self) -> usize {
        self.spliced
    }

    /// How many reconciles so far looked at the component instances a change
    /// reached on their own, rather than building the whole document.
    pub fn components_built_alone(&self) -> usize {
        self.components_alone
    }

    /// How many reconciles so far built the elements whose `:class` or
    /// `:style` a change reached on their own, rather than building the whole
    /// document.
    pub fn styled_built_alone(&self) -> usize {
        self.styled_alone
    }

    /// How many hover and press changes so far built only the boxes whose
    /// state changed, rather than building the whole document.
    pub fn restyled_alone(&self) -> usize {
        self.restyled_alone
    }

    /// How many reconciles so far built only the lists that changed rather
    /// than the whole document.
    pub fn lists_built_alone(&self) -> usize {
        self.lists_alone
    }

    /// What is currently wrong with this document, for the dev overlay.
    pub fn diagnostics(&self) -> &Diagnostics {
        &self.diagnostics
    }

    /// Record that a re-load failed. The tree on screen stays as it was, so the
    /// app keeps working while the file is broken; the overlay says so, and marks
    /// what you're looking at as stale.
    pub fn set_load_error(&mut self, error: impl Into<String>) {
        self.diagnostics.error = Some(error.into());
        self.diagnostics.stale = true;
    }

    /// Mark the visible tree as *not* a leftover from before the error, used when
    /// the very first load failed, so there is no earlier version being shown.
    pub fn clear_stale(&mut self) {
        self.diagnostics.stale = false;
    }

    /// Adopt a freshly loaded document's tree and state, keeping this one's
    /// identity. Used by hot-reload so a successful load clears the error.
    pub fn replace_with(&mut self, mut fresh: Document) {
        // The document going away is told so, as a closing window tells it:
        // its `unmounted` bodies are where an app saves.
        self.shut_down();
        // A reload rebuilds from scratch, so focus is legitimately reset, but the
        // The environment and the pointer state belong to the window, not
        // the file.
        fresh.environment = self.environment;
        fresh.state = self.state.clone();
        fresh.rebuild();
        *self = fresh;
    }

    /// Focus an input (by `r-model`), with its caret and selection. `None` clears.
    /// What currently holds the caret, if anything.
    pub fn focus(&self) -> Option<&Focus> {
        self.focus.as_ref()
    }

    pub fn set_focus(&mut self, focus: Option<Focus>) {
        self.forward_focus(focus.as_ref());
        let same = match (&self.focus, &focus) {
            (Some(a), Some(b)) => b.is(&a.model, a.row.as_deref(), a.instance.as_deref()),
            _ => false,
        };
        let left = if same { None } else { self.focus.take() };
        if let Some(f) = &focus {
            // Fields gone from the tree are forgotten, now and then.
            if self.selections.len() >= 256 {
                let live: HashSet<(String, Option<String>, Option<String>)> =
                    self.registry.value.iter().map(|b| (b.model.clone(), b.row.clone(), b.instance.clone())).collect();
                self.selections.retain(|id, _| live.contains(id));
            }
            self.selections.insert((f.model.clone(), f.row.clone(), f.instance.clone()), (f.anchor, f.caret));
        }
        self.focus = focus;
        // A draft belongs to one field and ends with its focus. The field it
        // was shown in goes back to showing its value.
        if left.is_some() && self.draft.take().is_some() {
            let left = left.unwrap();
            let deps: HashSet<String> = self
                .registry
                .value
                .iter()
                .filter(|b| b.model == left.model && b.row == left.row && b.instance == left.instance)
                .flat_map(|b| b.deps.iter().cloned())
                .collect();
            self.patch_values(&deps);
        }
        let real = self.focused_shown();
        apply_focus(self.root.get_mut(), self.focus.as_ref(), real.as_ref());
    }

    /// Show `draft` in the focused field instead of its value, or stop.
    ///
    /// For a `type="number"` part way through being typed: `-` and `1.` are
    /// on the way to a number and are not one yet, so the signal keeps the
    /// last number it had and the field shows what was typed. The shell owns
    /// the text, as it owns a composition; the document only paints it. It
    /// ends when focus leaves the field.
    pub fn set_draft(&mut self, draft: Option<String>) {
        self.forward_draft(&draft);
        if self.draft == draft {
            return;
        }
        let had = self.draft.is_some();
        self.draft = draft;
        if had && self.draft.is_none() {
            // Back to the value, which a patch writes.
            if let Some(f) = self.focus.clone() {
                let deps: HashSet<String> = self
                    .registry
                    .value
                    .iter()
                    .filter(|b| b.model == f.model && b.row == f.row && b.instance == f.instance)
                    .flat_map(|b| b.deps.iter().cloned())
                    .collect();
                self.patch_values(&deps);
            }
        }
        let real = self.focused_shown();
        apply_focus(self.root.get_mut(), self.focus.as_ref(), real.as_ref());
    }

    /// The pointer/focus state pseudo-class selectors match against.
    pub fn interaction(&self) -> &InteractionState {
        &self.state
    }

    /// Update the interaction state (`:hover` / `:active` / `:focus`) and restyle
    /// what it affects. Returns whether anything was restyled, so the shell knows
    /// whether to repaint, `false` for the overwhelmingly common case of the
    /// pointer moving within the same element.
    ///
    /// Only the affected subtree is spliced, not the whole tree: hover moving
    /// between two siblings re-cascades their common parent's subtree, so a caret
    /// or selection anywhere else survives by node identity, the same reconcile
    /// discipline signal changes use.
    pub fn set_interaction(&mut self, next: InteractionState) -> bool {
        let theirs = self.forward_interaction(&next);
        self.set_own_interaction(next) | theirs
    }

    fn set_own_interaction(&mut self, next: InteractionState) -> bool {
        if next == self.state {
            return false;
        }
        self.flush_held();
        // A focus move can restyle anything (a field's `:focus` is matched by
        // model, not by path, and `.field:focus .hint` reaches elsewhere), so it
        // re-cascades from the root. It is rare, one click or Tab, and the caret
        // is being moved anyway, so there is no ephemeral state left to preserve.
        let mut roots: Vec<Vec<usize>> = Vec::new();
        // A field touched or a form attempted re-cascades from the root too:
        // `:user-invalid` reaches every field of the form at once.
        if next.focused_model == self.state.focused_model
            && next.focused_row == self.state.focused_row
            && next.focused_instance == self.state.focused_instance
            && next.focused_path == self.state.focused_path
            && next.focus_visible == self.state.focus_visible
            && next.touched == self.state.touched
            && next.attempted == self.state.attempted
            && next.dragging == self.state.dragging
            && next.drag_over == self.state.drag_over
        {
            roots.push(divergence(self.state.hovered.as_deref(), next.hovered.as_deref()));
            roots.push(divergence(self.state.active.as_deref(), next.active.as_deref()));
        } else {
            roots.push(Vec::new());
        }
        // The pointer moved from one box to another under the same parent:
        // the boxes that stopped being hovered or pressed, and the ones that
        // started, each with everything in it, and nothing above them.
        let only_pointer = roots.len() == 2;
        let heads = only_pointer
            .then(|| {
                let mut heads = Vec::new();
                for (was, now) in [(&self.state.hovered, &next.hovered), (&self.state.active, &next.active)] {
                    if was == now {
                        continue;
                    }
                    let (Some(was), Some(now)) = (was, now) else { return None };
                    let k = was.iter().zip(now).take_while(|(a, b)| a == b).count();
                    for p in [was, now] {
                        if p.len() > k {
                            heads.push(p[..=k].to_vec());
                        }
                    }
                }
                Some(heads)
            })
            .flatten();
        self.state = next;
        if heads.is_some_and(|h| self.restyle_alone(&h)) {
            return true;
        }
        self.restyle(&roots);
        true
    }

    /// [`restyle`](Self::restyle) of the boxes at `heads` without building the
    /// whole document: each one is built again as part of the innermost
    /// component instance or `:class` / `:style` element around it that can be
    /// built alone ([`rux_style::rebuild_components`], forced, and
    /// [`rux_style::rebuild_styled`]). `false`, with nothing done, when one has
    /// none, or a rule could read a sibling's state.
    ///
    /// A pointer moving down a list of 200 components built the whole editor
    /// screen in `tests/frame_cost.rs` on every row it crossed: 51 M
    /// instructions and 11 ms a frame.
    fn restyle_alone(&mut self, heads: &[Vec<usize>]) -> bool {
        if heads.is_empty() {
            return true;
        }
        if self.diagnostics.warnings.len() != self.load_checks.len() || has_label(&self.root) {
            return false;
        }
        // `:hover + .tip` restyles a sibling, which no unit here holds.
        if self.rows.sibling_rules() != Some(false) {
            return false;
        }
        let mut comps: Vec<rux_style::ComponentBinding> = Vec::new();
        let mut styled: Vec<rux_style::StyledBinding> = Vec::new();
        for head in heads {
            let comp = self
                .registry
                .components
                .iter()
                .filter(|c| c.ctx.is_some() && head.starts_with(&c.path))
                .max_by_key(|c| c.path.len());
            let style = self
                .registry
                .styled
                .iter()
                .filter(|s| s.ctx.is_some() && head.starts_with(&s.path))
                .max_by_key(|s| s.path.len());
            match (comp, style) {
                (Some(c), Some(s)) if s.path.len() > c.path.len() => styled.push(s.clone()),
                (Some(c), _) => comps.push(c.clone()),
                (None, Some(s)) => styled.push(s.clone()),
                (None, None) => return false,
            }
        }
        comps.sort_by(|a, b| a.path.cmp(&b.path));
        comps.dedup_by(|a, b| a.path == b.path);
        styled.sort_by(|a, b| a.path.cmp(&b.path));
        styled.dedup_by(|a, b| a.path.starts_with(&b.path));
        // Each once: one inside another is built with it.
        let all: Vec<Vec<usize>> = comps.iter().map(|c| c.path.clone()).chain(styled.iter().map(|s| s.path.clone())).collect();
        let outer = |p: &[usize]| !all.iter().any(|q| q.len() < p.len() && p.starts_with(q));
        comps.retain(|c| outer(&c.path));
        styled.retain(|s| outer(&s.path));
        for c in &comps {
            if !rux_style::can_rebuild_component(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &self.instances,
                &self.swaps,
                self.environment,
                &self.rows,
                c,
            ) {
                return false;
            }
        }
        for s in &styled {
            if !rux_style::can_rebuild_styled(&self.sfc, &self.components, &self.namespaces, &self.instances, &self.swaps, self.environment, &self.rows, s) {
                return false;
            }
        }
        #[cfg(debug_assertions)]
        let before = rux_layout::self_checking().then(|| LayoutNode::clone(&self.root));
        let built_comps = if comps.is_empty() {
            Vec::new()
        } else {
            let Some(built) = rux_style::rebuild_components(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &mut self.engine,
                &mut self.instances,
                &mut self.swaps,
                &self.state,
                self.environment,
                &mut self.rows,
                &comps,
                &comps.iter().map(|c| instances_under(&self.root, &c.path)).collect::<Vec<_>>(),
                true,
            ) else {
                unreachable!("instances that could be expanded alone were refused");
            };
            built
        };
        let built_styled = if styled.is_empty() {
            Vec::new()
        } else {
            let Some(built) = rux_style::rebuild_styled(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &mut self.engine,
                &mut self.instances,
                &mut self.swaps,
                &self.state,
                self.environment,
                &self.rows,
                &styled,
            ) else {
                unreachable!("elements that could be built alone were refused");
            };
            built
        };
        let mut nodes: Vec<(Vec<usize>, LayoutNode, rux_style::BindingRegistry)> = Vec::new();
        for (c, alone) in comps.iter().zip(built_comps) {
            if let rux_style::Alone::Built { node, reg } = alone {
                nodes.push((c.path.clone(), *node, *reg));
            }
        }
        for (s, (node, reg)) in styled.iter().zip(built_styled) {
            nodes.push((s.path.clone(), node, reg));
        }
        for (path, mut node, reg) in nodes {
            resolve_images(&mut node, &self.base);
            self.registry.replace_at(&path, reg);
            let row = row_at(&self.root, &path);
            let real = self.focused_shown();
            if let Some(live) = self.root.get_mut_at(&path) {
                node.key = live.key.take();
                *live = node;
                apply_focus_in(live, self.focus.as_ref(), row.as_deref(), real.as_ref());
            }
        }
        self.restyled_alone += 1;
        self.diagnostics.warnings = self.fresh_warnings();
        #[cfg(debug_assertions)]
        if let Some(before) = before {
            self.prove_components(before, &all, &[]);
        }
        self.sync_remotes();
        self.settle_lifecycle(0);
        true
    }

    /// Tell the document the window size, for `@media`. Returns whether any query
    /// changed answer, i.e. whether the rule set moved and the tree had to be
    /// re-cascaded.
    ///
    /// A resize fires continuously, and almost every one crosses no breakpoint, so
    /// the common case must be free: the media conditions are evaluated at the old
    /// and new size and compared, and the tree is only rebuilt when that vector
    /// actually differs. A document with no `@media` at all compares two empty
    /// vectors and never rebuilds.
    pub fn set_viewport(&mut self, viewport: Viewport) -> bool {
        self.set_environment(Environment { viewport, ..self.environment })
    }

    /// The same, for everything the operating system answers rather than
    /// only the window size.
    ///
    /// One entry point for all of it because the cost that matters is the
    /// re-cascade, and that is decided the same way whichever answer moved:
    /// a preference changing mid-run is exactly a breakpoint being crossed.
    pub fn set_environment(&mut self, environment: Environment) -> bool {
        if environment == self.environment {
            return false;
        }
        let before = self.media_state(self.environment);
        let after = self.media_state(environment);
        // A media query is not the only thing the cascade reads out of the
        // environment: `env(safe-area-inset-*)` reads the insets directly, so a
        // rotation that moves a notch from one edge to another has to
        // re-cascade even though every query still answers the same way.
        let insets_moved = environment.safe_area != self.environment.safe_area
            || environment.titlebar_area != self.environment.titlebar_area;
        // And a viewport unit the cascade put in pixels (`padding: 2vw`) is
        // stale at the new size. Layout resolves the ones it reads itself.
        let viewport_read = rux_style::reads_viewport() && environment.viewport != self.environment.viewport;
        // So is a `light-dark()` that followed the system's light or dark
        // setting through `color-scheme: light dark`.
        let scheme_read = rux_style::reads_scheme() && environment.color_scheme != self.environment.color_scheme;
        self.environment = environment;
        if before == after && !insets_moved && !viewport_read && !scheme_read {
            return false;
        }
        // A breakpoint was crossed: re-cascade everything. Focus is re-applied by
        // `rebuild`, and scroll offsets live in the shell, so nothing is lost.
        self.rebuild();
        true
    }

    /// Whether each `@media` block, in the document and in every component,
    /// applies at `viewport`. A `<style src>` file counts: a Tailwind build
    /// keeps every breakpoint there, and leaving it out meant the first
    /// cascade's guess at the window size was never corrected.
    fn media_state(&self, environment: Environment) -> Vec<bool> {
        let sheets = |sfc: &Sfc| -> Vec<bool> {
            let mut out = Vec::new();
            for include in &sfc.style_includes {
                out.extend(rux_style::media_matches(&include.css, environment));
            }
            out.extend(rux_style::media_matches(&sfc.style, environment));
            out
        };
        let mut out = sheets(&self.sfc);
        // Components are keyed by tag in a HashMap, so sort for a stable order.
        let mut tags: Vec<&String> = self.components.keys().collect();
        tags.sort();
        for tag in tags {
            out.extend(sheets(&self.components[tag]));
        }
        out
    }

    /// Rebuild the given subtrees against the current interaction state and splice
    /// them into the live tree, re-applying focus scoped to each.
    fn restyle(&mut self, roots: &[Vec<usize>]) {
        let Ok((mut fresh_root, fresh_reg)) = rux_style::build_styled_tree_cached(
            &self.sfc,
            &self.components,
            &self.namespaces,
            &mut self.engine,
            &mut self.instances,
            &mut self.swaps,
            &self.state,
            self.environment,
            &mut self.rows,
        ) else {
            return;
        };
        resolve_images(&mut fresh_root, &self.base);
        for path in roots {
            let Some(fresh) = node_at(&fresh_root, path) else { continue };
            let fresh_node = fresh.clone();
            let row = row_at(&fresh_root, path);
            let real = self.focused_shown();
            if let Some(live) = self.root.get_mut_at(path) {
                *live = fresh_node;
                apply_focus_in(live, self.focus.as_ref(), row.as_deref(), real.as_ref());
            }
        }
        self.registry = fresh_reg;
        self.sync_remotes();
        // A restyle is a whole build, so it raises whatever this document has
        // wrong, and it creates and prunes instances like any other even though
        // only some subtrees are spliced in.
        self.diagnostics.warnings = self.fresh_warnings();
        self.settle_lifecycle(0);
    }

    /// Advance enter/leave swaps against the clock, rebuilding when one of them
    /// commits and its element must stop (or start) being built.
    ///
    /// Returns when the next swap needs looking at, or `None` when none is in
    /// flight. The shell folds that into the same deadline set as the caret
    /// blink, the long press, the animator and the intervals, so an app with
    /// nothing swapping still sleeps.
    ///
    /// Time comes in rather than being read, the rule the animator already
    /// follows: it makes this testable without a window, and correct on the web
    /// where `Instant` is not the event loop's clock.
    pub fn advance_swaps(&mut self, now_ms: f64) -> Option<f64> {
        let mut wake = self.advance_own_swaps(now_ms);
        let mut keys: Vec<String> = self.remotes.keys().cloned().collect();
        keys.sort();
        for key in keys {
            let due = self.in_remote_with(&key, |child| child.advance_swaps(now_ms)).and_then(|(due, _)| due);
            wake = match (wake, due) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        }
        wake
    }

    fn advance_own_swaps(&mut self, now_ms: f64) -> Option<f64> {
        if self.swaps.is_empty() {
            return None;
        }
        let (wake, finished) = self.swaps.advance(now_ms);
        if finished {
            // The tree changes when a swap commits: a leaving element stops
            // being built, which is also when its instance stops being touched
            // and so when `unmounted` fires. That is the pairing the live pair
            // was chosen for, and it costs nothing here because pruning already
            // does it.
            self.rebuild();
        }
        // An entering element still wearing `:enter-from` needs one more build,
        // but **not from here**: see [`settle_swaps`] for why that build must
        // wait for the frame after.
        if self.swaps.needs_settling() {
            return Some(wake.map_or(0.0, |w| w.min(0.0)));
        }
        wake
    }

    /// Let an entering element drop `:enter-from`, **after** the frame that
    /// painted it wearing it.
    ///
    /// This is a separate call, and the separation is the whole point. An
    /// entering element is built once at `:enter-from` and once at its real
    /// style, and the animator walks between the two; but it can only do that
    /// if it *saw* the first one. Run this in the same breath as the commit,
    /// before the paint, and the `:enter-from` build is replaced before it ever
    /// reaches the screen: the animator's first sight of the element is its
    /// final style, it settles there, and nothing animates in. The element
    /// appears at its destination and only the departing half moves, which is
    /// exactly how it was reported.
    ///
    /// So the caller paints first, then calls this, then asks for one more
    /// frame. Returns whether anything changed.
    pub fn settle_swaps(&mut self) -> bool {
        let own = self.settle_own_swaps();
        self.each_remote(|child| child.settle_swaps()) | own
    }

    fn settle_own_swaps(&mut self) -> bool {
        if !self.swaps.needs_settling() {
            return false;
        }
        self.rebuild();
        true
    }

    /// Rebuild the layout tree from the engine's current state.
    pub fn rebuild(&mut self) {
        rux_script::profile::time(rux_script::profile::Phase::Rebuild, || self.rebuild_untimed());
    }

    fn rebuild_untimed(&mut self) {
        // A rebuild is asked for when something a row is built from may have
        // changed without a signal saying so, so no kept row is trusted.
        self.rows.clear();
        self.whole += 1;
        let _ = rux_style::take_moved_props();
        if let Ok((mut root, registry)) = rux_style::build_styled_tree_stateful(
            &self.sfc,
            &self.components,
            &self.namespaces,
            &mut self.engine,
            &mut self.instances,
            &mut self.swaps,
            &self.state,
            self.environment,
        ) {
            self.rows.after_whole_build(self.environment);
            resolve_images(&mut root, &self.base);
            let real = self.focused_shown();
            apply_focus(&mut root, self.focus.as_ref(), real.as_ref());
            self.registry = registry;
            self.root.set(root);
            self.sync_remotes();
            self.note_moved_props(&rux_style::take_moved_props());
            // A boundary failed in this build after its siblings were counted
            // from the end: build again, with the failure known, so what counts
            // from the end counts the fallback it shows.
            if rux_style::take_counts_stale() {
                self.rebuild_untimed();
                return;
            }
            // Refresh what the overlay lists: a rebuild re-runs the cascade and
            // every binding, so it re-raises exactly what this document still has
            // wrong.
            self.diagnostics.warnings = self.fresh_warnings();
            self.collect_prints();
            // After the tree is in place, never during the build: a hook body is
            // author code, and it must not run while the tree it will look at is
            // half expanded.
            self.settle_lifecycle(0);
            self.wake_for_props();
        }
    }

    /// A kept instance whose caller handed it a new prop in this build: what
    /// moved, its props and the computeds that followed them, is kept in
    /// `prop_wake` for its effects (MS-041). The build worked those computeds
    /// out as it took the props, before it made anything from them, so the
    /// tree already shows them (Mava's MS-040 was a list over one a step
    /// behind).
    fn note_moved_props(&mut self, before: &HashMap<String, rux_style::PropsMoved>) {
        for (key, was) in before {
            let Some(now) = self.instances.get(key).map(|e| e.props.clone()) else { continue };
            let names: HashSet<String> = now
                .iter()
                .filter(|(n, v)| was.props.iter().find(|(m, _)| m == n).is_none_or(|(_, w)| w != v))
                .map(|(n, _)| n.clone())
                .collect();
            if let Some(list) = self.instance_computeds.get_mut(key) {
                for ran in &was.computeds {
                    if let Some(slot) = list.iter_mut().find(|c| c.name == ran.name) {
                        slot.deps = ran.deps.clone();
                    }
                }
            }
            if names.is_empty() {
                continue;
            }
            #[cfg(debug_assertions)]
            self.prove_computeds(key, &names);
            let wake = self.prop_wake.entry(key.clone()).or_default();
            wake.extend(names);
            wake.extend(was.computeds.iter().filter(|c| c.moved).map(|c| c.name.clone()));
        }
    }

    /// Debug builds check that each computed of `key` that last read one of
    /// `names`, the props a build moved, holds what it comes to now: the build
    /// skips the ones it finds do not read what moved.
    #[cfg(debug_assertions)]
    fn prove_computeds(&mut self, key: &str, names: &HashSet<String>) {
        if !rux_layout::self_checking() {
            return;
        }
        let (Some(list), Some(instance)) = (self.instance_computeds.get(key).cloned(), self.instances.get(key)) else { return };
        let mut locals = instance.state.clone();
        locals.extend(instance.props.iter().cloned());
        for computed in list.iter().filter(|c| !c.deps.is_disjoint(names)) {
            let Some(value) = rux_script::without_effects(|| self.engine.eval_value(&computed.expr, &locals)) else { continue };
            let held = locals.iter().find(|(n, _)| *n == computed.name).map(|(_, v)| v);
            assert_eq!(held, Some(&value), "the computed `{}` was left behind a prop it reads", computed.name);
        }
    }

    /// Run the effects of the instances `note_moved_props` found a prop or a
    /// computed moved in, and put what they wrote on the screen.
    fn wake_for_props(&mut self) {
        let wake = std::mem::take(&mut self.prop_wake);
        if wake.is_empty() {
            return;
        }
        let before = self.instance_states();
        let mut writes = HashSet::new();
        for (key, names) in wake {
            writes.extend(self.run_own_effects(&key, names));
        }
        if self.instance_states() != before {
            self.refresh_instance_computeds(None);
            if !self.patch_instances(&before) {
                self.rebuild_untimed();
            }
        }
        if !writes.is_empty() {
            self.apply_change(&writes);
        }
        // What those effects wrote may be a prop of a component further down.
        if !self.prop_wake.is_empty() {
            self.wake_for_props_nested();
        }
    }

    /// [`Document::wake_for_props`] again for props that moved while it ran,
    /// a bounded number of times (a chain of components each writing the props
    /// of the next is as long as the tree is deep).
    fn wake_for_props_nested(&mut self) {
        for _ in 0..8 {
            if self.prop_wake.is_empty() {
                return;
            }
            self.wake_for_props();
        }
        self.prop_wake.clear();
    }

    /// Apply a set of changed signals *in place* where possible: re-evaluate the
    /// text bindings that read them and write the new strings into their nodes,
    /// without rebuilding the tree (so ephemeral state, caret, scroll, survives
    /// untouched). Returns `false` when the change can't be patched, it touched a
    /// signal that drives structure, an attribute, an input value, or a component
    /// prop, in which case the caller must [`rebuild`](Self::rebuild). Nothing is
    /// mutated on the `false` path.
    #[must_use]
    pub fn patch(&mut self, changed: &HashSet<String>) -> bool {
        rux_script::profile::time(rux_script::profile::Phase::Patch, || self.patch_untimed(changed))
    }

    fn patch_untimed(&mut self, changed: &HashSet<String>) -> bool {
        if changed.is_empty() {
            return true; // nothing changed → nothing to do, and no rebuild needed
        }
        // A non-reconcilable structural read (component prop, `:src`/`:options`, or
        // a toggle's `checked` class) still needs a full rebuild.
        if !self.registry.structural.is_disjoint(changed) {
            return false;
        }
        // r-if/r-for: reconcile just the affected subtrees in place.
        let _ = rux_style::take_moved_props();
        self.reconcile(changed);
        self.note_moved_props(&rux_style::take_moved_props());
        // Text, input values, and r-show update in place.
        self.patch_values(changed);
        true
    }

    /// Re-evaluate the value bindings (text `{{ }}`, input values, `r-show`) whose
    /// deps changed and write them into their nodes, no shape change.
    fn patch_values(&mut self, changed: &HashSet<String>) {
        rux_script::profile::time(rux_script::profile::Phase::Values, || self.patch_values_untimed(changed));
    }

    fn patch_values_untimed(&mut self, changed: &HashSet<String>) {
        // What failed, by the boundary it sits in: given to them at the end.
        let mut caught: Vec<(String, rux_reactive::Value)> = Vec::new();
        // A box that shows a remote document holds its tree, not the page's own
        // children, so a binding written in those has nothing to write to.
        let shown = self.shown_remote_boxes();
        // Where the words moved, for the names taken from them.
        let mut reworded: Vec<Vec<usize>> = Vec::new();
        for binding in &mut self.registry.text {
            if binding.deps.is_disjoint(changed) {
                continue;
            }
            self.values_run += 1;
            // What it reads now, which a branch may have changed: a sound
            // loaded since is read through from here on.
            let frame = self.engine.boundary_open(binding.boundary.as_deref());
            let (text, deps) = rux_style::eval_text_binding_tracked(binding, &mut self.engine);
            caught.extend(frame_end(frame, binding.boundary.as_deref()));
            binding.deps = deps;
            if let Some(node) = self.root.get_mut_at(&binding.path).filter(|_| !behind_remote(&shown, &binding.path)) {
                if let Some(content) = node.text.as_mut() {
                    if content.text != text {
                        content.text = text;
                        reworded.push(binding.path.clone());
                    }
                }
            }
        }
        // Input values live in the input's first child; patch their text + colour
        // so a keystroke doesn't rebuild. The caret/selection on that child are
        // left untouched (the shell sets them via `set_focus`).
        for binding in &self.registry.value {
            if binding.deps.is_disjoint(changed) {
                continue;
            }
            self.values_run += 1;
            let frame = self.engine.boundary_open(binding.boundary.as_deref());
            let (mut text, color) = rux_style::eval_value_binding(binding, &mut self.engine);
            // What a screen reader is told it holds, as the build words it.
            let said = Some(self.engine.eval_display(&binding.model, &binding.locals)).filter(|v| !v.is_empty());
            caught.extend(frame_end(frame, binding.boundary.as_deref()));
            if let Some(node) = self.root.get_mut_at(&binding.path).filter(|_| !behind_remote(&shown, &binding.path)) {
                // A box or switch says checked, not a value.
                if !matches!(
                    node.access.role,
                    rux_layout::AccessRole::CheckBox
                        | rux_layout::AccessRole::RadioButton
                        | rux_layout::AccessRole::Switch
                        | rux_layout::AccessRole::Button
                ) {
                    node.access.value = said;
                }
                // A select shows its chosen option's label, not the value it holds.
                if let (Some(meta), Some(options)) = (&node.option_meta, &node.options) {
                    if let Some(label) = meta.label_for(options, &text) {
                        text = label.to_string();
                    }
                }
                if let Some(content) = node.children.first_mut().and_then(|c| c.text.as_mut()) {
                    // `:marks` that do not read this value were made for the
                    // text before: what no longer lands on it is dropped, and
                    // the rest waits for the marks to be worked out again.
                    if content.text != text {
                        if let Some(rich) = content.rich.take() {
                            let fits = |r: &rux_layout::TextRun| {
                                r.range.end <= text.len()
                                    && text.is_char_boundary(r.range.start)
                                    && text.is_char_boundary(r.range.end)
                            };
                            if !binding.secret && text != binding.placeholder && rich.runs.iter().all(fits) {
                                content.rich = Some(rich);
                            }
                        }
                    }
                    if content.text != text {
                        reworded.push(binding.path.clone());
                    }
                    content.text = text;
                    content.color = color;
                }
            }
        }
        // A number field part way through being typed shows its draft, not
        // the number a keystroke just wrote, which the loop above painted.
        if self.draft.is_some() {
            let real = self.focused_shown();
            apply_focus(self.root.get_mut(), self.focus.as_ref(), real.as_ref());
        }
        // `r-show` only flips paint on/off, rewrite the `hidden` bool in place.
        for binding in &self.registry.show {
            if binding.deps.is_disjoint(changed) {
                continue;
            }
            self.values_run += 1;
            let frame = self.engine.boundary_open(binding.boundary.as_deref());
            let visible = self.engine.eval_bool(&binding.cond, &binding.locals);
            caught.extend(frame_end(frame, binding.boundary.as_deref()));
            if let Some(node) = self.root.get_mut_at(&binding.path).filter(|_| !behind_remote(&shown, &binding.path)) {
                if node.hidden == visible {
                    node.hidden = !visible;
                    reworded.push(binding.path.clone());
                }
            }
        }
        if !reworded.is_empty() {
            rux_style::refresh_names(self.root.get_mut_touching(&reworded), &reworded);
        }
        // `:src`: rewrite the image source and re-resolve it (path + intrinsic size).
        // `:d` rides with it: a `<path>`'s geometry, parsed again.
        for binding in &self.registry.src {
            if binding.deps.is_disjoint(changed) {
                continue;
            }
            self.values_run += 1;
            let frame = self.engine.boundary_open(binding.boundary.as_deref());
            let raw = rux_style::eval_src_binding(binding, &mut self.engine);
            caught.extend(frame_end(frame, binding.boundary.as_deref()));
            if let Some(node) = self.root.get_mut_at(&binding.path).filter(|_| !behind_remote(&shown, &binding.path)) {
                if node.path.is_some() {
                    node.path = Some(rux_layout::PathContent::parse(&raw));
                    continue;
                }
                if let Some(img) = node.image.as_mut() {
                    img.src = raw;
                }
                resolve_images(node, &self.base);
            }
        }
        // `:options`: rewrite a select's option list in place.
        for binding in &self.registry.options {
            if binding.deps.is_disjoint(changed) {
                continue;
            }
            self.values_run += 1;
            let frame = self.engine.boundary_open(binding.boundary.as_deref());
            let (opts, meta) = rux_style::eval_options_binding(binding, &mut self.engine);
            caught.extend(frame_end(frame, binding.boundary.as_deref()));
            // The shown label may have moved with the list: the select's own
            // value binding says what it holds now.
            let held = self
                .registry
                .value
                .iter()
                .find(|b| b.path == binding.path)
                .map(|b| rux_style::eval_value_binding(b, &mut self.engine).0);
            if let Some(node) = self.root.get_mut_at(&binding.path).filter(|_| !behind_remote(&shown, &binding.path)) {
                node.options = Some(opts);
                node.option_meta = meta;
                if let (Some(held), Some(meta), Some(options)) = (held, &node.option_meta, &node.options) {
                    if let Some(label) = meta.label_for(options, &held) {
                        if let Some(content) = node.children.first_mut().and_then(|c| c.text.as_mut()) {
                            content.text = label.to_string();
                        }
                    }
                }
            }
        }
        self.fail_caught(caught);
    }

    /// Give each failure caught while patching to the `<boundary>` the binding
    /// that raised it sits in: the next build shows its fallback.
    fn fail_caught(&mut self, caught: Vec<(String, rux_reactive::Value)>) {
        for (key, error) in caught {
            self.engine.fail_boundary(&key, error);
            self.boundary_dirty = true;
        }
    }

    /// Reconcile the `r-if`/`r-for` parents whose deps changed: build a fresh tree,
    /// splice its affected subtrees into the live one, and re-apply focus *scoped*
    /// to those subtrees. Unaffected subtrees keep their live node identity, so a
    /// caret (or any ephemeral state) elsewhere survives with no whole-tree
    /// restore. Refreshes the registry to the fresh build. No-op if nothing
    /// structural changed.
    fn reconcile(&mut self, changed: &HashSet<String>) {
        // Outermost affected structural parents (a nested one is regenerated by its
        // ancestor's splice), and the toggle nodes whose bound signal changed.
        let mut affected: Vec<Vec<usize>> = self
            .registry
            .structural_parents
            .iter()
            .filter(|p| !p.deps.is_disjoint(changed))
            .map(|p| p.tree_path.clone())
            .collect();
        let toggles: Vec<Vec<usize>> = self
            .registry
            .toggles
            .iter()
            .filter(|t| !t.deps.is_disjoint(changed))
            .map(|t| t.path.clone())
            .collect();
        // Components and `:class`/`:style` nodes both reconcile by node-splice with
        // scoped focus (their subtrees may hold inputs).
        let mut node_splices: Vec<Vec<usize>> = self
            .registry
            .components
            .iter()
            .filter(|c| !c.deps.is_disjoint(changed))
            .map(|c| c.path.clone())
            .collect();
        node_splices.extend(
            self.registry
                .styled
                .iter()
                .filter(|s| !s.deps.is_disjoint(changed))
                .map(|s| s.path.clone()),
        );
        let flipped = self.flipped_roots(changed);
        node_splices.extend(flipped.iter().map(|c| c.path.clone()));
        if affected.is_empty() && toggles.is_empty() && node_splices.is_empty() {
            return;
        }
        affected.sort_by_key(Vec::len);
        let mut roots: Vec<Vec<usize>> = Vec::new();
        for p in affected {
            if !roots.iter().any(|r| p.starts_with(r.as_slice())) {
                roots.push(p);
            }
        }
        if toggles.is_empty() && node_splices.is_empty() && self.reconcile_lists(&roots) {
            return;
        }
        if toggles.is_empty() && self.reconcile_components(changed, flipped) {
            return;
        }

        let failed_before = self.engine.failed_boundaries().len();
        self.spliced += 1;
        let Ok((mut fresh_root, fresh_reg)) = rux_style::build_styled_tree_cached(
            &self.sfc,
            &self.components,
            &self.namespaces,
            &mut self.engine,
            &mut self.instances,
            &mut self.swaps,
            &self.state,
            self.environment,
            &mut self.rows,
        ) else {
            return;
        };
        // A boundary this build failed shows its fallback only where the
        // splice below reaches; the next build shows it everywhere.
        if self.engine.failed_boundaries().len() > failed_before {
            self.boundary_dirty = true;
        }
        resolve_images(&mut fresh_root, &self.base);
        // Structural parents: replace the affected parent's children wholesale.
        for p in &roots {
            let row = row_at(&fresh_root, p);
            // Moved out rather than copied, since the fresh tree is dropped
            // after this. Copied only when a node splice below will still read
            // this subtree from the fresh tree, being an ancestor of it.
            let read_later = toggles.iter().chain(&node_splices).any(|s| p.starts_with(s));
            let Some(fresh) = node_at_mut(&mut fresh_root, p) else { continue };
            let fresh_children = if read_later {
                fresh.children.clone()
            } else {
                std::mem::take(&mut fresh.children)
            };
            let real = self.focused_shown();
            if let Some(live) = self.root.get_mut_at(p) {
                live.children = fresh_children;
                // Put the caret back only within this rebuilt subtree. The rows
                // carry their own keys, so a caret in a row that moved lands in
                // that row rather than in the position it used to hold.
                apply_focus_in(live, self.focus.as_ref(), row.as_deref(), real.as_ref());
            }
        }
        // Toggles: replace just the single node (its checked style + mark). No
        // shape change and no caret on a toggle, so no scoped focus is needed.
        // A node *inside* a respliced parent came with its children; the
        // parent itself did not, only its children did, so a node that is
        // also a structural parent is still replaced whole here: a `<screen>`
        // with a `:class` and an `r-if` child kept its old style (Tracer's
        // AW-043).
        let covered = |p: &Vec<usize>| roots.iter().any(|r| r.len() < p.len() && p.starts_with(r.as_slice()));
        for p in &toggles {
            if covered(p) {
                continue; // already covered by a parent splice above
            }
            if let Some(fresh) = node_at(&fresh_root, p) {
                let fresh_node = fresh.clone();
                if let Some(live) = self.root.get_mut_at(p) {
                    *live = fresh_node;
                }
            }
        }
        // Components and :class/:style nodes: replace the whole node subtree,
        // re-applying focus scoped to it (the subtree may hold inputs).
        //
        // Each once, and only the outermost: a component's root that also has
        // a `:class` is one splice, and a splice inside another comes with it.
        // So no subtree is read twice, each is moved out of the fresh tree
        // rather than copied. Copying 520 of them, half of them twice, was a
        // fifth of a frame that selected a row on the editor screen in
        // `tests/frame_cost.rs`.
        node_splices.sort();
        node_splices.dedup();
        let inner = |p: &Vec<usize>| node_splices.iter().any(|q| q.len() < p.len() && p.starts_with(q));
        let outer: Vec<Vec<usize>> = node_splices.iter().filter(|p| !inner(p)).cloned().collect();
        for p in &outer {
            if covered(p) {
                continue;
            }
            let row = row_at(&fresh_root, p);
            if let Some(fresh) = node_at_mut(&mut fresh_root, p) {
                let fresh_node = std::mem::replace(fresh, LayoutNode::new(Default::default()));
                let real = self.focused_shown();
                if let Some(live) = self.root.get_mut_at(p) {
                    *live = fresh_node;
                    apply_focus_in(live, self.focus.as_ref(), row.as_deref(), real.as_ref());
                }
            }
        }
        self.registry = fresh_reg;
        // Only `rebuild` used to refresh these, and a navigation or an `r-if`
        // usually reconciles instead, so anything a build newly complained about
        // sat in the sink until something else forced a full rebuild. The
        // overlay is supposed to list what the document has wrong *now*.
        self.diagnostics.warnings = self.fresh_warnings();
        self.sync_remotes();
        // The reconcile path is where an `r-if` actually opens and closes, so it
        // is where most mounts and unmounts are found.
        self.settle_lifecycle(0);
    }

    /// The components whose own root has an `r-if` that reads what `changed`
    /// and now answers differently. Asked in the instance's live state and the
    /// props it has: one whose props are about to move is expanded for that.
    fn flipped_roots(&mut self, changed: &HashSet<String>) -> Vec<rux_style::ComponentBinding> {
        let mut flipped = Vec::new();
        let mut caught = Vec::new();
        for b in &mut self.registry.components {
            let Some(root) = b.root_if.as_mut().filter(|r| !r.deps.is_disjoint(changed)) else { continue };
            let Some(instance) = self.instances.get(&root.key) else { continue };
            let mut locals = instance.state.clone();
            locals.extend(instance.props.iter().cloned());
            let frame = self.engine.boundary_open(instance.boundary.as_deref());
            let (shown, deps) = self.engine.eval_bool_tracked(&root.cond, &locals);
            caught.extend(frame_end(frame, instance.boundary.as_deref()));
            // It may have stopped at another name this time (`a && b`).
            root.deps = deps;
            if std::mem::replace(&mut root.shown, shown) != shown {
                flipped.push(b.clone());
            }
        }
        self.fail_caught(caught);
        flipped
    }

    /// [`reconcile`](Self::reconcile) for structural parents alone, building
    /// only their children rather than the whole document
    /// ([`rux_style::rebuild_children`]). Returns `false`, having done
    /// nothing, when any of them cannot be built that way, and the caller
    /// builds the whole document as before.
    ///
    /// Besides what `rebuild_children` refuses, refused here: a document with
    /// a `for=` label anywhere (a whole build links labels across the whole
    /// tree), and one whose last build left warnings (they are gathered per
    /// build, so a build of one list would lose the rest of them).
    fn reconcile_lists(&mut self, roots: &[Vec<usize>]) -> bool {
        if self.diagnostics.warnings.len() != self.load_checks.len() || has_label(&self.root) {
            return false;
        }
        let mut parents = Vec::with_capacity(roots.len());
        for p in roots {
            let Some(parent) = self.registry.structural_parents.iter().find(|b| &b.tree_path == p) else {
                return false;
            };
            if !rux_style::can_rebuild_children(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &self.swaps,
                self.environment,
                &self.rows,
                parent,
            ) {
                return false;
            }
            parents.push(parent.clone());
        }
        #[cfg(debug_assertions)]
        let before = rux_layout::self_checking().then(|| LayoutNode::clone(&self.root));
        let mut caught: Vec<(String, rux_reactive::Value)> = Vec::new();
        for parent in &parents {
            let p = &parent.tree_path;
            // The rows being replaced go to the build, which moves the ones
            // it reuses back into place instead of copying them.
            let live_children = self.root.get_mut_at(p).map(|n| std::mem::take(&mut n.children)).unwrap_or_default();
            let taken = self.registry.take_under(p);
            let frame = self.engine.boundary_open(parent.boundary.as_deref());
            let built = rux_style::rebuild_children(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &mut self.engine,
                &mut self.instances,
                &mut self.swaps,
                &self.state,
                self.environment,
                &mut self.rows,
                parent,
                live_children,
                taken.reg,
            );
            caught.extend(frame_end(frame, parent.boundary.as_deref()));
            let Some(rebuilt) = built else {
                // Checked above; nothing between can change the answer.
                unreachable!("a list that could be rebuilt alone was refused");
            };
            let mut children = rebuilt.children;
            for child in &mut children {
                resolve_images(child, &self.base);
            }
            let row = row_at(&self.root, p);
            let real = self.focused_shown();
            if let Some(live) = self.root.get_mut_at(p) {
                live.children = children;
                apply_focus_in(live, self.focus.as_ref(), row.as_deref(), real.as_ref());
            }
            self.registry.put_under(p, &taken.place, rebuilt.reg, rebuilt.deps);
        }
        // A name taken from the words inside is taken again where the words
        // were built again, as a whole build takes it.
        rux_style::refresh_names(self.root.get_mut_touching(roots), roots);
        self.diagnostics.warnings = self.fresh_warnings();
        // A failed boundary is shown by the next build, which the proof's
        // whole build would already have shown.
        #[cfg(debug_assertions)]
        let failed = !caught.is_empty();
        self.fail_caught(caught);
        #[cfg(debug_assertions)]
        if let Some(before) = before.filter(|_| !failed) {
            self.prove_lists(before, roots);
        }
        self.lists_alone += 1;
        self.sync_remotes();
        self.settle_lifecycle(0);
        true
    }

    /// [`reconcile`](Self::reconcile) for a change that reaches only component
    /// instances' props and what is inside those instances: each instance is
    /// looked at on its own ([`rux_style::rebuild_component`]), left as it is
    /// when its props came out the same, and expanded again alone when they
    /// moved, rather than building the whole document to splice them in.
    /// Returns `false`, having done nothing, when any of them cannot be, or
    /// when the change reaches a `:class` or `:style` that is not inside one
    /// of them reading only that instance's own names.
    ///
    /// Picking a row on the editor screen of `tests/frame_cost.rs` reaches
    /// 320 instances through their props and changes two.
    ///
    /// `flipped` are those to expand whatever their props did: see
    /// [`flipped_roots`](Self::flipped_roots).
    fn reconcile_components(&mut self, changed: &HashSet<String>, flipped: Vec<rux_style::ComponentBinding>) -> bool {
        if self.diagnostics.warnings.len() != self.load_checks.len() || has_label(&self.root) {
            return false;
        }
        let hit: Vec<rux_style::ComponentBinding> =
            self.registry.components.iter().filter(|c| !c.deps.is_disjoint(changed)).cloned().collect();
        for c in &hit {
            if !rux_style::can_rebuild_component(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &self.instances,
                &self.swaps,
                self.environment,
                &self.rows,
                c,
            ) {
                return false;
            }
        }
        // A `:class` or `:style` the change reaches is answered by the instance
        // it is in, when what it read of the change is that instance's own
        // state or props: those are compared whole, so if they held, it did.
        let mut by_path: HashMap<&[usize], HashSet<String>> = HashMap::with_capacity(hit.len());
        for c in &hit {
            if let Some(i) = c.ctx.as_ref().and_then(|x| self.instances.get(x.key())) {
                by_path.insert(&c.path, i.state.iter().chain(&i.props).map(|(n, _)| n.clone()).collect());
            }
        }
        // The innermost instance the path is in, of those the change reached.
        let own_names = |path: &[usize]| (0..=path.len()).rev().find_map(|l| by_path.get(&path[..l]));
        // So is an `r-if` or `r-for` inside one, for the same reason: a
        // component's `r-if` on its own prop reads that prop, whatever the
        // document calls by the same name.
        let answered = |path: &[usize], deps: &HashSet<String>| {
            own_names(path).is_some_and(|names| deps.iter().filter(|d| changed.contains(*d)).all(|d| names.contains(d.as_str())))
        };
        // Any other `:class` or `:style` it reaches is built again on its own,
        // with everything in it, each once and only the outermost: the
        // bindings of one node share its path.
        let reached: Vec<&rux_style::StyledBinding> = self
            .registry
            .styled
            .iter()
            .filter(|s| !s.deps.is_disjoint(changed) && !answered(&s.path, &s.deps))
            .collect();
        // First without its contents, which stay as they are when neither what
        // they inherit nor what a selector sees of it moved.
        let boxes = rux_style::restyle_alone(
            &self.sfc,
            &self.components,
            &self.namespaces,
            &mut self.engine,
            &mut self.instances,
            &mut self.swaps,
            &self.state,
            self.environment,
            &mut self.rows,
            &self.root,
            &self.registry.elements,
            &reached,
        );
        let mut boxed: Vec<(Vec<usize>, LayoutNode, HashSet<String>)> = Vec::new();
        let mut restyled: Vec<rux_style::StyledBinding> = Vec::new();
        for (s, own) in reached.into_iter().zip(boxes) {
            if let Some((node, deps)) = own {
                boxed.push((s.path.clone(), node, deps));
                continue;
            }
            let Some(s) = self.registry.styled.iter().find(|b| b.path == s.path && b.ctx.is_some()) else {
                return false;
            };
            restyled.push(s.clone());
        }
        // One holding an `r-if` or `r-for` that chooses otherwise now is built
        // with it, where it can be: only the box would leave that to a build
        // of the whole document.
        for p in self.registry.structural_parents.iter().filter(|p| !p.deps.is_disjoint(changed)) {
            let around = |path: &[usize]| p.tree_path.starts_with(path);
            if !boxed.iter().any(|(path, ..)| around(path))
                || restyled.iter().any(|s| around(&s.path))
                || answered(&p.tree_path, &p.deps)
                || rux_style::children_unchanged(&self.sfc, p, &mut self.engine)
            {
                continue;
            }
            let whole = self.registry.styled.iter().find(|s| {
                s.ctx.is_some()
                    && around(&s.path)
                    && boxed.iter().any(|(path, ..)| *path == s.path)
                    && rux_style::can_rebuild_styled(&self.sfc, &self.components, &self.namespaces, &self.instances, &self.swaps, self.environment, &self.rows, s)
            });
            restyled.extend(whole.cloned());
        }
        restyled.sort_by(|a, b| a.path.cmp(&b.path));
        restyled.dedup_by(|a, b| a.path.starts_with(&b.path));
        for s in &restyled {
            if !rux_style::can_rebuild_styled(&self.sfc, &self.components, &self.namespaces, &self.instances, &self.swaps, self.environment, &self.rows, s) {
                return false;
            }
        }
        // An `r-if` or `r-for` inside one of those comes with it. Any other
        // in a component, one that reads what is not that instance's own, a
        // store's signal say, comes with its instance expanded again.
        let inside = |path: &[usize]| restyled.iter().any(|s| path.starts_with(&s.path));
        let mut forced = flipped;
        for p in self.registry.structural_parents.iter().filter(|p| !p.deps.is_disjoint(changed)) {
            if answered(&p.tree_path, &p.deps) || inside(&p.tree_path) {
                continue;
            }
            // Its `r-if`s and `r-for`s choose as they did: what moved under it
            // is in the lists above.
            if rux_style::children_unchanged(&self.sfc, p, &mut self.engine) {
                continue;
            }
            let Some(c) = self
                .registry
                .components
                .iter()
                .filter(|c| c.ctx.is_some() && p.tree_path.starts_with(&c.path))
                .max_by_key(|c| c.path.len())
            else {
                return false;
            };
            if !forced.iter().any(|f| f.path == c.path) {
                forced.push(c.clone());
            }
        }
        forced.sort_by(|a, b| a.path.cmp(&b.path));
        forced.dedup_by(|a, b| a.path.starts_with(&b.path));
        for c in &forced {
            if !rux_style::can_rebuild_component(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &self.instances,
                &self.swaps,
                self.environment,
                &self.rows,
                c,
            ) {
                return false;
            }
        }
        if hit.is_empty() && restyled.is_empty() && forced.is_empty() && boxed.is_empty() {
            return false;
        }
        #[cfg(debug_assertions)]
        let before = rux_layout::self_checking().then(|| LayoutNode::clone(&self.root));
        let mut built = 0;
        let alone = if hit.is_empty() {
            Vec::new()
        } else {
            let Some(alone) = rux_style::rebuild_components(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &mut self.engine,
                &mut self.instances,
                &mut self.swaps,
                &self.state,
                self.environment,
                &mut self.rows,
                &hit,
                &hit.iter().map(|c| instances_under(&self.root, &c.path)).collect::<Vec<_>>(),
                false,
            ) else {
                unreachable!("instances that could be expanded alone were refused");
            };
            alone
        };
        // Those of `forced` not already expanded as part of one `hit` built.
        let hit_built: Vec<Vec<usize>> = hit
            .iter()
            .zip(&alone)
            .filter(|(_, a)| matches!(a, rux_style::Alone::Built { .. }))
            .map(|(c, _)| c.path.clone())
            .collect();
        forced.retain(|f| !hit_built.iter().any(|b| f.path.starts_with(b)));
        let forced_alone = if forced.is_empty() {
            Vec::new()
        } else {
            let Some(alone) = rux_style::rebuild_components(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &mut self.engine,
                &mut self.instances,
                &mut self.swaps,
                &self.state,
                self.environment,
                &mut self.rows,
                &forced,
                &forced.iter().map(|c| instances_under(&self.root, &c.path)).collect::<Vec<_>>(),
                true,
            ) else {
                unreachable!("instances that could be expanded alone were refused");
            };
            alone
        };
        // Nor are those of `restyled`: what was just expanded holds the class it
        // has now, and the element may have left with what it was in.
        let forced_built: Vec<&[usize]> = forced
            .iter()
            .zip(&forced_alone)
            .filter(|(_, a)| matches!(a, rux_style::Alone::Built { .. }))
            .map(|(c, _)| c.path.as_slice())
            .collect();
        restyled.retain(|s| {
            !hit_built.iter().map(Vec::as_slice).chain(forced_built.iter().copied()).any(|b| s.path.starts_with(b))
        });
        let nodes = if restyled.is_empty() {
            Vec::new()
        } else {
            let Some(nodes) = rux_style::rebuild_styled(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &mut self.engine,
                &mut self.instances,
                &mut self.swaps,
                &self.state,
                self.environment,
                &self.rows,
                &restyled,
            ) else {
                unreachable!("elements that could be built alone were refused");
            };
            nodes
        };
        // Nor is one inside something built above, which came with it.
        boxed.retain(|(path, ..)| {
            !hit_built.iter().any(|b| path.starts_with(b))
                && !forced_built.iter().any(|b| path.starts_with(b))
                && !restyled.iter().any(|s| path.starts_with(&s.path))
        });
        let boxed_any = !boxed.is_empty();
        #[cfg(debug_assertions)]
        let boxed_at: Vec<Vec<usize>> = boxed.iter().map(|(path, ..)| path.clone()).collect();
        let mut own_deps: HashMap<Vec<usize>, HashSet<String>> = HashMap::with_capacity(boxed.len());
        for (path, mut node, deps) in boxed {
            resolve_images(&mut node, &self.base);
            if let Some(live) = self.root.get_mut_at(&path) {
                node.key = live.key.take();
                node.children = std::mem::take(&mut live.children);
                *live = node;
            }
            own_deps.insert(path, deps);
        }
        if boxed_any {
            for b in &mut self.registry.styled {
                if let Some(deps) = own_deps.remove(&b.path) {
                    b.deps = deps;
                }
            }
        }
        let mut built_paths: Vec<Vec<usize>> = Vec::new();
        for (s, (mut node, reg)) in restyled.iter().zip(nodes) {
            built += 1;
            built_paths.push(s.path.clone());
            resolve_images(&mut node, &self.base);
            self.registry.replace_at(&s.path, reg);
            let row = row_at(&self.root, &s.path);
            let real = self.focused_shown();
            if let Some(live) = self.root.get_mut_at(&s.path) {
                // An `r-for` row's key is put on its node by the list.
                node.key = live.key.take();
                *live = node;
                apply_focus_in(live, self.focus.as_ref(), row.as_deref(), real.as_ref());
            }
        }
        if !restyled.is_empty() || boxed_any {
            self.styled_alone += 1;
        }
        // Brought up to date together, once everything built is in place.
        let mut held: Vec<(&[usize], HashSet<String>, Vec<rux_style::HeldProp>)> = Vec::new();
        for (c, alone) in hit.iter().zip(alone).chain(forced.iter().zip(forced_alone)) {
            match alone {
                rux_style::Alone::Same { deps } => {
                    if let Some(b) = self.registry.components.iter_mut().find(|b| b.path == c.path) {
                        b.deps = deps;
                    }
                }
                rux_style::Alone::Held { deps, moved } => {
                    if let Some(b) = self.registry.components.iter_mut().find(|b| b.path == c.path) {
                        b.deps = deps;
                    }
                    held.push((&c.path, instances_under(&self.root, &c.path), moved));
                }
                rux_style::Alone::Covered => {}
                rux_style::Alone::Built { mut node, reg } => {
                    built += 1;
                    built_paths.push(c.path.clone());
                    resolve_images(&mut node, &self.base);
                    self.registry.replace_at(&c.path, *reg);
                    let row = row_at(&self.root, &c.path);
                    let real = self.focused_shown();
                    if let Some(live) = self.root.get_mut_at(&c.path) {
                        // An `r-for` row's key is put on its node by the list,
                        // after the instance is expanded.
                        node.key = live.key.take();
                        *live = *node;
                        apply_focus_in(live, self.focus.as_ref(), row.as_deref(), real.as_ref());
                    }
                }
            }
        }
        rux_script::profile::time(rux_script::profile::Phase::Held, || {
            let kept: Vec<rux_style::Kept> =
                held.iter().map(|(under, inside, moved)| rux_style::Kept { under, inside, moved }).collect();
            rux_style::refresh_held_all(&mut self.registry, &mut self.instances, &kept);
        });
        let replaced: Vec<Vec<usize>> = built_paths;
        if !replaced.is_empty() {
            rux_style::refresh_names(self.root.get_mut_touching(&replaced), &replaced);
        }
        if !hit.is_empty() || !forced.is_empty() {
            self.components_alone += 1;
        }
        self.diagnostics.warnings = self.fresh_warnings();
        #[cfg(debug_assertions)]
        if let Some(before) = before {
            let paths: Vec<Vec<usize>> = hit
                .iter()
                .chain(&forced)
                .map(|c| c.path.clone())
                .chain(restyled.iter().map(|s| s.path.clone()))
                .collect();
            self.prove_components(before, &paths, &boxed_at);
        }
        // An instance left as it was mounted and unmounted nothing.
        if built > 0 {
            self.sync_remotes();
            self.settle_lifecycle(0);
        }
        true
    }

    /// Debug builds check every [`reconcile_components`](Self::reconcile_components)
    /// against a whole build of the same change: every instance it reached,
    /// left alone or expanded, must come out as the whole build makes it, and
    /// the registry must too.
    #[cfg(debug_assertions)]
    fn prove_components(&mut self, before: LayoutNode, hit: &[Vec<usize>], boxed: &[Vec<usize>]) {
        let mut instances = self.instances.clone();
        let mut swaps = self.swaps.clone();
        let whole = rux_script::without_effects(|| {
            rux_style::build_styled_tree_stateful(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &mut self.engine,
                &mut instances,
                &mut swaps,
                &self.state,
                self.environment,
            )
        });
        let _ = collect_warnings();
        let Ok((mut fresh_root, fresh_reg)) = whole else { return };
        resolve_images(&mut fresh_root, &self.base);
        let mut expected = before;
        // Its box only: what is in it has bindings of its own, and one of
        // them may be patched after this.
        for path in boxed {
            let Some(fresh) = node_at(&fresh_root, path) else { continue };
            let mut fresh = LayoutNode { children: Vec::new(), ..fresh.clone() };
            if let Some(live) = node_at_mut(&mut expected, path) {
                fresh.children = std::mem::take(&mut live.children);
                *live = fresh;
            }
        }
        for path in hit {
            let row = row_at(&fresh_root, path);
            let Some(fresh) = node_at(&fresh_root, path) else { continue };
            let fresh = fresh.clone();
            let real = self.focused_shown();
            if let Some(live) = node_at_mut(&mut expected, path) {
                *live = fresh;
                apply_focus_in(live, self.focus.as_ref(), row.as_deref(), real.as_ref());
            }
        }
        rux_style::refresh_names(&mut expected, hit);
        assert_eq!(
            format!("{:#?}", self.root),
            format!("{expected:#?}"),
            "an instance or element built alone came out different from building the whole document"
        );
        assert_eq!(
            rux_style::registry_digest(&self.registry),
            rux_style::registry_digest(&fresh_reg),
            "an instance or element built alone recorded different bindings from building the whole document"
        );
    }

    /// Debug builds check every [`reconcile_lists`](Self::reconcile_lists)
    /// against what the whole-document reconcile makes of the same change:
    /// the tree and the registry must come out the same, and every test that
    /// reconciles a list drives it.
    #[cfg(debug_assertions)]
    fn prove_lists(&mut self, before: LayoutNode, roots: &[Vec<usize>]) {
        let mut instances = self.instances.clone();
        let mut swaps = self.swaps.clone();
        let whole = rux_script::without_effects(|| {
            rux_style::build_styled_tree_stateful(
                &self.sfc,
                &self.components,
                &self.namespaces,
                &mut self.engine,
                &mut instances,
                &mut swaps,
                &self.state,
                self.environment,
            )
        });
        // What the whole build said has been said already, by the build of
        // the list.
        let _ = collect_warnings();
        let Ok((mut fresh_root, fresh_reg)) = whole else { return };
        resolve_images(&mut fresh_root, &self.base);
        let mut expected = before;
        for p in roots {
            let row = row_at(&fresh_root, p);
            let Some(fresh) = node_at_mut(&mut fresh_root, p) else { continue };
            let children = std::mem::take(&mut fresh.children);
            let real = self.focused_shown();
            if let Some(live) = node_at_mut(&mut expected, p) {
                live.children = children;
                apply_focus_in(live, self.focus.as_ref(), row.as_deref(), real.as_ref());
            }
        }
        rux_style::refresh_names(&mut expected, roots);
        assert_eq!(
            format!("{:#?}", self.root),
            format!("{expected:#?}"),
            "a list built alone came out different from building the whole document"
        );
        assert_eq!(
            rux_style::registry_digest(&self.registry),
            rux_style::registry_digest(&fresh_reg),
            "a list built alone recorded different bindings from building the whole document"
        );
    }

    /// Apply an input edit (a keystroke's new value for `model`) and reflect it the
    /// cheapest correct way: patch the input's shown value in place, falling back
    /// to a rebuild only when `model` is also read structurally. The caller sets
    /// the caret afterward via [`set_focus`](Self::set_focus).
    pub fn apply_edit(&mut self, model: &str, value: &str) {
        self.apply_edit_in(model, None, None, value);
    }

    /// [`apply_edit`](Self::apply_edit) for an input in a known `r-for` row.
    ///
    /// The row matters because an `r-model` is recorded as written: inside a
    /// list it can mention the loop variable, which only exists in that row's
    /// scope. The scope was captured when the input was built, so this looks it
    /// up rather than reconstructing it.
    /// `instance` is the component the input was written in, and is what makes
    /// an `r-model` inside a component work at all: its state is private to the
    /// instance and is not a document signal, so the write has to happen in that
    /// instance's scope and be handed back to it afterwards, exactly as a
    /// handler's writes are.
    pub fn apply_edit_in(
        &mut self,
        model: &str,
        row: Option<&str>,
        instance: Option<&str>,
        value: &str,
    ) {
        self.apply_value_in(model, row, instance, &rux_reactive::Value::Text(value.to_string()));
    }

    /// [`apply_edit_in`](Self::apply_edit_in) for any value, not only text: a
    /// `type="number"` writes a number and a slider does too.
    pub fn apply_value_in(
        &mut self,
        model: &str,
        row: Option<&str>,
        instance: Option<&str>,
        value: &rux_reactive::Value,
    ) {
        if let Some((key, inner_instance)) = Self::remote_instance(instance) {
            let key = key.to_string();
            self.in_remote_with(&key, |child| child.apply_value_in(model, row, inner_instance, value));
            return;
        }
        if !self.holding {
            self.flush_held();
        }
        if self.instance_gone(instance) {
            return;
        }
        let Some(key) = instance.filter(|k| self.instances.contains_key(*k)) else {
            let locals = self.locals_for(model, row, None);
            // Through the row's place in its list, not its loop variable,
            // which is a copy. See `rux_style::model_target`.
            let target = rux_style::model_target(model, &locals);
            let model = target.as_str();
            let changed = match value {
                rux_reactive::Value::Text(text) => self.engine.assign_string(model, text, &locals),
                other => self.engine.assign_value(model, other, &locals),
            };
            if changed.is_empty() {
                return;
            }
            self.apply_change(&changed);
            // An `async fn` an effect started on the edit is the document's.
            self.apply_timer_requests(None);
            return;
        };

        // The same shape as `dispatch_handler`: run the assignment with the
        // instance's own names in scope, then write back only the names the
        // instance owns. The value is handed over as a local rather than
        // spelled out, because text is somebody's typing and may hold a quote
        // or a backslash.
        let key = key.to_string();
        let before = self.instances[&key].state.clone();
        let mut locals = self.scope_for(model, row, Some(&key));
        let target = rux_style::model_target(model, &locals);
        locals.push((rux_script::ASSIGNED.to_string(), value.clone()));
        let src = format!("{target} = {}", rux_script::ASSIGNED);
        let (after, mut changed) = self.engine.run_scoped_handler(&src, &locals);
        let moved = self.write_back_instance(&key, after);
        if !moved.is_empty() {
            let mut wake = moved.clone();
            wake.extend(self.refresh_own_computeds(&key));
            changed.extend(self.run_own_effects(&key, wake));
            if self.holding {
                self.hold_instance(&key, &before);
            }
        }

        if !changed.is_empty() {
            self.apply_change(&changed);
        }
        if !moved.is_empty() {
            self.show_instance(&key, &before);
        }
        // An `async fn` an effect started on the edit belongs to the field's
        // component, as one its handler started does.
        self.apply_timer_requests(Some(&key));
    }

    /// An input's current value, read in its own row's and instance's scope.
    /// A literal the layout carried (a `drag-data`, as
    /// `Value::to_rhai_literal` wrote it) as the value it was.
    pub fn eval_literal(&mut self, literal: &str) -> Option<rux_reactive::Value> {
        // A document in a view wrote it: it is evaluated there, never here.
        if let Some((key, inner)) = remote_view::untag(literal) {
            let (key, inner) = (key.to_string(), inner.to_string());
            return self.in_remote_with(&key, |child| child.eval_literal(&inner)).and_then(|(value, _)| value);
        }
        self.engine.eval_value(literal, &[])
    }

    pub fn value_in(&mut self, model: &str, row: Option<&str>, instance: Option<&str>) -> String {
        if let Some((key, inner_instance)) = Self::remote_instance(instance) {
            let key = key.to_string();
            return self.in_remote_with(&key, |child| child.value_in(model, row, inner_instance)).map(|(v, _)| v).unwrap_or_default();
        }
        if self.instance_gone(instance) {
            return String::new();
        }
        let locals = self.scope_for(model, row, instance);
        self.engine.get_string_in(model, &locals)
    }

    /// [`value_in`](Self::value_in) as the value itself rather than its text,
    /// so a number field can tell a number from text that looks like one.
    pub fn typed_value_in(
        &mut self,
        model: &str,
        row: Option<&str>,
        instance: Option<&str>,
    ) -> Option<rux_reactive::Value> {
        if let Some((key, inner_instance)) = Self::remote_instance(instance) {
            let key = key.to_string();
            return self.in_remote_with(&key, |child| child.typed_value_in(model, row, inner_instance)).and_then(|(v, _)| v);
        }
        if self.instance_gone(instance) {
            return None;
        }
        let locals = self.scope_for(model, row, instance);
        self.engine.eval_value(model, &locals)
    }

    /// Whether a field names a component instance that no longer exists. The
    /// shell holds a field's identity past the frame that removed it (an
    /// autofill list, an input method's last commit, a late picker), and its
    /// model read in the page's scope failed as "not defined", or wrote a page
    /// signal of the same name. Such a field reads as nothing and takes no
    /// writes.
    fn instance_gone(&self, instance: Option<&str>) -> bool {
        instance.is_some_and(|k| !self.instances.contains_key(k))
    }

    /// Everything that was in scope where this input was built: the component
    /// instance's own state and props, then the `r-for` row's loop variables.
    ///
    /// In that order, so a loop variable shadows a state name of the same
    /// spelling, which is what the nesting on the page says should happen.
    fn scope_for(
        &self,
        model: &str,
        row: Option<&str>,
        instance: Option<&str>,
    ) -> Vec<(String, rux_reactive::Value)> {
        let mut locals = match instance.and_then(|k| self.instances.get(k)) {
            Some(entry) => {
                let mut own = entry.state.clone();
                own.extend(entry.props.iter().cloned());
                own
            }
            None => Vec::new(),
        };
        locals.extend(self.locals_for(model, row, instance));
        locals
    }

    /// Hand an instance back the names it owns after something ran in its scope,
    /// and say whether any of them actually moved.
    ///
    /// Only its own state: a prop belongs to the caller, so writing one here
    /// would look like it worked and be forgotten on the next build. That is the
    /// same rule handlers follow, and an `r-model` bound to a prop is the case
    /// it catches.
    /// The names of its state that moved come back, for the effects that read
    /// them ([`run_own_effects`](Self::run_own_effects)).
    fn write_back_instance(&mut self, key: &str, after: Vec<(String, rux_reactive::Value)>) -> HashSet<String> {
        let mut moved = HashSet::new();
        let Some(entry) = self.instances.get(key) else { return moved };
        let state_names: Vec<String> = entry.state.iter().map(|(n, _)| n.clone()).collect();
        for (name, value) in after {
            if !state_names.contains(&name) {
                continue;
            }
            let slot = self
                .instances
                .get_mut(key)
                .and_then(|i| i.state.iter_mut().find(|(n, _)| *n == name));
            if let Some(slot) = slot {
                if slot.1 != value {
                    slot.1 = value;
                    moved.insert(name);
                }
            }
        }
        moved
    }

    /// The loop variables that were in scope where this input was built.
    ///
    /// Matched on model *and* row, since a list's rows all record the same
    /// model. Empty for an input outside a list, which is the common case and
    /// needs nothing.
    fn locals_for(
        &self,
        model: &str,
        row: Option<&str>,
        instance: Option<&str>,
    ) -> Vec<(String, rux_reactive::Value)> {
        self.registry
            .value
            .iter()
            .find(|b| {
                b.model == model
                    && b.row.as_deref() == row
                    && b.instance.as_deref() == instance
            })
            .map(|b| b.locals.clone())
            .unwrap_or_default()
    }

    /// Run an `@tap` handler and reflect its effect the cheapest correct way:
    /// patch the changed bindings in place, falling back to a full rebuild only
    /// when the change is structural. Returns whether anything changed, so the
    /// shell knows whether to repaint.
    pub fn apply_handler(&mut self, handler: impl Into<Handler>) -> bool {
        self.apply_handler_in(handler, None)
    }

    /// Run a handler that was written inside a component instance.
    ///
    /// The instance's state and props are in scope, and whatever the handler
    /// leaves them at is written back: that is what makes a component's own
    /// state writable, and what keeps two instances of one component apart.
    ///
    /// A change to instance state rebuilds rather than patches. The state is
    /// not a signal, so the binding registry has nothing to look it up by, and
    /// claiming otherwise would mean bindings quietly missing updates. A
    /// component is a subtree, so the rebuild is bounded in practice.
    /// [`apply_handler_in`](Self::apply_handler_in), with an `event` in scope.
    ///
    /// The payload is the same mechanism a component's `emit` already uses: the
    /// value is written into the body as a literal, so the handler reads
    /// `event.x` without the engine needing to know what a pointer is.
    ///
    /// What a pointer event carries is decided here rather than in the shell,
    /// because it is a language surface: a **list of touch points**, one per
    /// finger, never a single synthesised pointer. A one-finger event is that
    /// list with one entry in it, so pinch and two-finger gestures arrive later
    /// without changing what any existing handler is handed.
    pub fn apply_handler_with_event(
        &mut self,
        handler: impl Into<Handler>,
        instance: Option<&str>,
        event: &rux_reactive::Value,
    ) -> bool {
        self.apply_handler_event_in(&handler.into(), instance, Some(event))
    }

    pub fn apply_handler_in(&mut self, handler: impl Into<Handler>, instance: Option<&str>) -> bool {
        self.apply_handler_event_in(&handler.into(), instance, None)
    }

    fn apply_handler_event_in(
        &mut self,
        handler: &Handler,
        instance: Option<&str>,
        event: Option<&rux_reactive::Value>,
    ) -> bool {
        // A handler a remote view's document wrote runs in that document.
        if let Some((key, inner, inner_instance)) = Self::remote_route(handler.src(), instance) {
            let (key, inner) = (key.to_string(), handler.with_src(inner));
            // The group a drag carries is named the way the page's tree has
            // it, with the tag; the document knows it as it wrote it.
            let mut owned = event.cloned();
            if let Some(event) = owned.as_mut() {
                event.edit_map(|fields| {
                    for (name, value) in fields.iter_mut() {
                        if name.as_str() == "group" {
                            if let rux_reactive::Value::Text(group) = value {
                                if let Some(rest) = group.strip_prefix(&remote_view::tag(&key)) {
                                    *group = rest.to_string();
                                }
                            }
                        }
                    }
                });
            }
            return self.in_remote(&key, |child| child.apply_handler_event_in(&inner, inner_instance, owned.as_ref()));
        }
        if !self.holding {
            self.flush_held();
        }
        // Anything emitted before this handler was not emitted *by* it: a build
        // evaluates every binding, and a stray `emit` in one of those would
        // otherwise be delivered to the first tap that happened afterwards. The
        // same goes for a `navigate` evaluated during a build.
        let _ = rux_script::take_emissions();
        let _ = rux_script::take_navigations();
        let _ = rux_script::take_close_request();
        // Same reasoning for element actions: a build evaluates every binding,
        // and although a binding cannot call `query()`, an action left over
        // from an earlier handler must not be delivered to this one.
        let _ = rux_script::take_element_actions();
        // What each run in this tap raises is held as it finishes, before a
        // build inside the tap (a write the run made before it failed) can
        // take it for the build's own.
        self.tapping = Some(Vec::new());
        let ran = self.dispatch_handler(handler, instance, 0, event);
        // Whatever the handler printed. Collected here as well as in `rebuild`
        // because a handler usually *patches* rather than rebuilds, so the
        // rebuild path is not on the way out of a tap, and printf-debugging that
        // only worked when a tap happened to change the tree's shape would be
        // worse than none.
        self.collect_prints();
        // A failed tap changes no element, but the panel has to be drawn.
        let said = self.collect_handler_warnings();
        // Navigation is applied once, after the handler and everything it set
        // off have finished. A handler that navigates and then writes a signal
        // would otherwise render the old route with the new state in it.
        let acted = self.apply_element_actions();
        // Timers the handler started or cleared, owned by whoever ran it.
        self.apply_timer_requests(instance);
        self.apply_navigations() || acted || ran || said
    }

    /// Move whatever the script has printed since the last collection onto the
    /// diagnostics, replacing the previous batch.
    ///
    /// Replacing rather than appending, because a `print` in a binding runs on
    /// every single build and an accumulating list would grow without bound with
    /// the newest line sinking off the end of the panel.
    ///
    /// Nothing is replaced when nothing new was printed. That makes the call
    /// order-independent, which matters because a tap can reach here through
    /// either a patch or a rebuild and the two run in different orders; whichever
    /// runs first takes the lines, and the rest are no-ops instead of a race that
    /// blanks the panel. It also means the last thing printed stays readable
    /// until something supersedes it, rather than vanishing on the next unrelated
    /// repaint.
    fn collect_prints(&mut self) {
        let fresh = rux_script::take_logs();
        if !fresh.is_empty() {
            self.diagnostics.prints = fresh;
        }
    }

    /// During a tap, take what the run that just finished raised into
    /// `tapping`. Outside one (a timer, a task resumed) the next build reads
    /// it, as before.
    fn hold_tap_warnings(&mut self) {
        if let Some(held) = &mut self.tapping {
            held.extend(rux_script::take_warnings());
        }
    }

    /// Move what a handler raised (a failure, a stopped loop, a sandbox limit)
    /// onto the diagnostics, for the same reason as [`Self::collect_prints`]: a
    /// tap usually patches, so the rebuild that reads the sinks is not on the
    /// way out of it, and a failed tap was said only on stderr, which the web
    /// does not have. Kept as `tap_warnings`, so a build after the tap (the
    /// press's own restyle replaces the list) puts them back; replaced by the
    /// next tap that raises anything. Whether the list changed, so the caller
    /// draws a frame for it.
    fn collect_handler_warnings(&mut self) -> bool {
        let mut raised = self.tapping.take().unwrap_or_default();
        raised.extend(collect_warnings());
        if raised.is_empty() {
            return false;
        }
        let before = std::mem::take(&mut self.diagnostics.warnings);
        let old_taps = std::mem::replace(&mut self.tap_warnings, raised);
        let mut list = self.load_checks.clone();
        list.extend(self.tap_warnings.iter().cloned());
        // What the last build raised is kept; the last tap's is replaced.
        let built: Vec<Warning> = before
            .iter()
            .filter(|w| !old_taps.iter().any(|t| t.message == w.message))
            .filter(|w| !list.iter().any(|have| have.message == w.message))
            .cloned()
            .collect();
        list.extend(built);
        let changed = list != before;
        self.diagnostics.warnings = list;
        changed
    }

    /// Apply whatever `navigate`/`back`/`forward` the last run asked for.
    ///
    /// Later calls win: a handler that navigates twice ends up where the second
    /// one pointed, and the intermediate path is not a place the user visited.
    fn apply_navigations(&mut self) -> bool {
        // `close()` rides the same drain: asked for by a handler or by a task
        // that went on, and carried out by the shell once the run is over.
        let mut moved = false;
        if rux_script::take_close_request() {
            self.close_asked = true;
            moved = true;
        }
        let asked = rux_script::take_navigations();
        if asked.is_empty() {
            return moved;
        }
        // A page is opened or left at once, held or not.
        self.flush_held();
        let holding = std::mem::replace(&mut self.holding, false);
        for nav in asked {
            moved |= match nav {
                rux_script::Nav::To(path) => self.navigate(&path),
                rux_script::Nav::Replace(path) => self.replace(&path),
                rux_script::Nav::Back => self.back(),
                rux_script::Nav::Forward => self.forward(),
            };
        }
        self.holding = holding;
        moved
    }

    /// The path the document is on, without any query string.
    ///
    /// The same thing the `route` signal holds, so `doc.route()` and
    /// `{{ route }}` cannot disagree. For the whole address, query included,
    /// see [`Document::location`].
    pub fn route(&self) -> &str {
        rux_script::split_query(self.history.current()).0
    }

    /// The whole address the document is on, query string included.
    ///
    /// What a URL bar shows and what `--route` accepts. The history stores
    /// this rather than the bare path, so going back to a search restores what
    /// was being searched for.
    pub fn location(&self) -> &str {
        self.history.current()
    }

    /// How many redirects a chain of guards may make before it is called a loop.
    ///
    /// The same bound, and the same reason, as the `emit` and `tap` chains: a
    /// guard that redirects to a page whose guard redirects back is a mistake
    /// anyone can make in two lines, and hanging the window is a bad way to
    /// report it.
    const GUARD_REDIRECTS: usize = 8;

    /// Ask the guards standing in front of `to` whether the document may go
    /// there, and if not, where instead.
    ///
    /// Guards run **before the history moves**, which is the whole point: a
    /// cancelled navigation must leave no entry behind and must not open a
    /// route transition, and both of those have already happened by the time a
    /// page could refuse to render itself.
    ///
    /// `to` and `from` are in scope, along with whatever parameters the guard's
    /// own level captured, so a guard on `/crew/:id` can decide about that
    /// member rather than only about the section.
    ///
    /// The answers are vue-router's, because that is where the mental model
    /// comes from: **`false` cancels**, **a string redirects**, and anything
    /// else allows. A guard that **fails to evaluate** cancels as well; see the
    /// arm below for why that is not the same rule as everywhere else. Anything else deliberately includes `()`, which is what a
    /// guard body with no explicit answer evaluates to, and what an `if` with no
    /// `else` returns. Treating an absent answer as a refusal would make the
    /// natural shape (`if !user { return "/login"; }`) block every navigation it
    /// did not object to.
    fn ask_guards(&mut self, to: &str) -> Verdict {
        let from = self.route().to_string();
        let guards = rux_style::route_guards(&self.sfc.template, to);
        for (expr, params) in guards {
            let mut locals: Vec<(String, Value)> = vec![
                ("to".to_string(), Value::Text(to.to_string())),
                ("from".to_string(), Value::Text(from.clone())),
                // Whether something outside the app started this navigation.
                // See `open_link`.
                ("linked".to_string(), Value::Bool(self.linked)),
            ];
            locals.extend(params);
            match self.engine.eval_value(&expr, &locals) {
                Some(Value::Bool(false)) => return Verdict::Block,
                Some(Value::Text(path)) if !path.trim().is_empty() => {
                    return Verdict::Redirect(path);
                }
                // **A guard that fails refuses.** Every other expression in Rux
                // reports and falls back to something harmless: an `r-if` goes
                // false, a `{{ }}` goes empty. A guard has no harmless fallback,
                // because the two answers are "let them in" and "do not", and
                // the reason anyone writes one is the second. So the failure
                // that would otherwise read as consent is a refusal instead:
                // `user.is_admin` with `user` still loading admitted everybody
                // and looked exactly like a working app.
                //
                // The route is then unreachable until it is fixed, which is the
                // cost, and the overlay names the expression and the reason.
                None => {
                    rux_script::warn_script(format!(
                        "the guard `{expr}` failed, so the navigation to `{to}` was refused; a \
                         guard that cannot answer is treated as a refusal rather than as consent"
                    ));
                    return Verdict::Block;
                }
                // Anything it *could* evaluate and that is not a refusal or a
                // path allows, `()` included. See the doc comment.
                Some(_) => {}
            }
        }
        Verdict::Allow
    }

    /// Put `to` through the guards and follow any redirects, returning where the
    /// document should actually go, or `None` if it may not go anywhere.
    fn resolve_route(&mut self, to: &str) -> Option<String> {
        let mut target = to.to_string();
        for _ in 0..Self::GUARD_REDIRECTS {
            match self.ask_guards(&target) {
                Verdict::Allow => return Some(target),
                Verdict::Block => {
                    self.surface_guard_warnings();
                    return None;
                }
                // A guard naming where it already is has allowed it, whatever it
                // meant to say. Following it would be the shortest possible loop.
                Verdict::Redirect(next) if next == target => return Some(target),
                Verdict::Redirect(next) => target = next,
            }
        }
        rux_script::warn_script(format!(
            "a route guard redirected {} times without settling, starting from `{to}`; the \
             guards are sending each other in a circle",
            Self::GUARD_REDIRECTS
        ));
        self.surface_guard_warnings();
        None
    }

    /// Put what the guards said into the overlay, on the path where nothing else
    /// will.
    ///
    /// A navigation that goes ahead ends in a rebuild, and the rebuild drains
    /// the sinks like any other. A **refused** one does not rebuild at all, so a
    /// guard that failed to evaluate, or a circle of redirects, would raise a
    /// warning into a sink nobody reads and the screen would simply not change
    /// with no explanation anywhere.
    fn surface_guard_warnings(&mut self) {
        self.diagnostics.warnings.extend(collect_warnings());
    }

    /// The paths a checker has to visit to have looked at every page.
    ///
    /// A router builds the matching route and nothing else, so loading a
    /// document reaches exactly one page: the one at `/`. Every other view is a
    /// file whose template has never been built, which is how a project of six
    /// files could report "checked 1 file, no problems found" and mean it.
    ///
    /// A pattern with parameters in it is visited with [`Self::CHECK_PARAM`] in
    /// each slot, because there is no real id to use and a deep link can carry
    /// anything at all. A page that assumes its parameter names something that
    /// exists is a page that breaks on a link someone typed wrong, so what this
    /// turns up is a finding and not an artefact of the checking.
    ///
    /// The fallback is only visited when there *is* one. Walking off the end of
    /// the routes of a document without a fallback raises "no `<route>` matches"
    /// against a document that has nothing wrong with it.
    pub fn route_visits(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for route in rux_style::route_patterns(&self.sfc.template) {
            let path = if route.fallback {
                format!("/{}-no-such-route", Self::CHECK_PARAM)
            } else {
                route
                    .pattern
                    .split('/')
                    .map(|seg| if seg.starts_with(':') { Self::CHECK_PARAM } else { seg })
                    .collect::<Vec<_>>()
                    .join("/")
            };
            let path = if path.is_empty() { "/".to_string() } else { path };
            if !out.contains(&path) {
                out.push(path);
            }
        }
        out
    }

    /// What a route parameter is filled with while checking. Spelled so that a
    /// path in a message says where it came from.
    pub const CHECK_PARAM: &'static str = rux_style::ROUTE_CHECK_PARAM;

    /// Every route this document declares, views included.
    pub fn route_patterns(&self) -> Vec<RoutePattern> {
        rux_style::route_patterns(&self.sfc.template)
    }

    /// Go to `path`, recording it in the history.
    ///
    /// Returns whether anything changed, so the shell knows whether to repaint.
    /// Navigating to where we already are changes nothing, which is what makes
    /// tapping the current link in a nav bar a no-op rather than a rebuild.
    pub fn navigate(&mut self, path: &str) -> bool {
        let Some(path) = self.resolve_route(path) else { return false };
        let path = path.as_str();
        if !self.history.push(path) {
            return false;
        }
        // A page being opened, not returned to, so it opens at its beginning.
        self.set_scroll_intent(None);
        self.show_current_route()
    }

    /// Open the document *at* `path` instead of at `/`.
    ///
    /// This is what a deep link arrives as: a browser tab opened straight at
    /// `/user/7`, or `rux run app.rux --route /user/7`. It replaces the history
    /// rather than adding to it, so the arrival page is the first page and Back
    /// has nowhere to go, which is what actually happened.
    ///
    /// Called before the first frame. Calling it later would silently discard
    /// wherever the user had got to.
    pub fn start_at(&mut self, path: &str) -> bool {
        // A deep link is the case an auth guard most needs to catch: arriving
        // straight at `/admin` from a URL bar skips every link in the app.
        let path = self.resolve_route(path).unwrap_or_else(|| "/".to_string());
        self.history = History::starting_at(&path);
        self.set_scroll_intent(None);
        self.show_current_route()
    }

    /// Go to `path` because something **outside the app** asked: a deep link,
    /// an App Link, a URL typed or followed in a browser. Pushed onto the
    /// history when `push` is true (the app was already open), started at
    /// otherwise.
    ///
    /// The difference from [`navigate`](Self::navigate) is only what the
    /// guards are told: `linked` is `true` in their scope. A route is input any
    /// app on the phone or any web page can send, so `myapp://delete?id=4`
    /// arrives exactly as an in-app tap on that link would, and a guard is the
    /// one place that runs before the page does. Without this it had `to` and
    /// `from` and no way to tell the two apart.
    pub fn open_link(&mut self, path: &str, push: bool) -> bool {
        self.linked = true;
        let moved = if push { self.navigate(path) } else { self.start_at(path) };
        self.linked = false;
        moved
    }

    /// How far along the history the document is, and how long the history is.
    ///
    /// The pair is what a host history (the browser's) needs to mirror this
    /// one: the index is stamped into each entry it pushes, and comes back
    /// untouched when the user presses Back. See [`Document::go_to`].
    pub fn history_position(&self) -> (usize, usize) {
        (self.history.at, self.history.entries.len())
    }

    /// Move to the history entry at `index`, without recording a visit.
    ///
    /// The browser's Back button reports *where it landed*, not which way it
    /// went, and it can move several entries at once. Returns whether the
    /// document moved; `false` means the index was out of range or already
    /// current, and the caller's history has drifted from this one.
    pub fn go_to(&mut self, index: usize) -> bool {
        if !self.guarded_step(index) {
            return false;
        }
        if !self.history.go_to(index) {
            return false;
        }
        self.restore_scroll_here();
        self.show_current_route()
    }

    /// Ask the guards about the entry a Back, Forward or `go_to` would land on.
    ///
    /// Returns whether the step may happen. A **redirect** is taken here rather
    /// than handed back, because a step through the history has no path of its
    /// own to redirect: it lands where it lands. So a guard that redirects a
    /// Back sends the document there as an arrival, and the step itself does not
    /// happen.
    ///
    /// Guarding these at all is the half that is easy to leave out. A guard
    /// written on `navigate` alone protects nothing: Back reaches the same page
    /// without going through it, and Back is how anyone leaves a login screen.
    fn guarded_step(&mut self, index: usize) -> bool {
        let Some(to) = self.history.peek(index).map(str::to_string) else {
            // Out of range. Let the history method refuse it and say so its own
            // way, rather than inventing a second answer here.
            return true;
        };
        match self.resolve_route(&to) {
            Some(target) if target == to => true,
            Some(target) => {
                self.navigate(&target);
                false
            }
            None => false,
        }
    }

    /// Go to `path` *instead of* where we are, overwriting the current entry.
    ///
    /// What a redirect needs. `navigate` would leave the redirecting page in
    /// the history, so Back would land on it and be redirected forward again,
    /// which reads as the Back button being broken.
    pub fn replace(&mut self, path: &str) -> bool {
        let Some(path) = self.resolve_route(path) else { return false };
        let path = path.as_str();
        if !self.history.replace(path) {
            return false;
        }
        // Still an arrival rather than a return: a redirect lands at the top.
        self.set_scroll_intent(None);
        self.show_current_route()
    }

    /// Whether there is a page to step back to at all.
    ///
    /// **Not the same question as "did [`back`] move", and a phone is why the
    /// difference matters.** `back` answers `false` for two unrelated reasons:
    /// the history is at its first entry, or a route guard refused the step.
    /// Android's Back button leaves the app when there is nowhere to go, and a
    /// guard that says "you have unsaved changes" must not be read as that. So
    /// the shell asks this first and only then tries the step.
    ///
    /// [`back`]: Self::back
    /// The focused field's real text, for the offset mapping a masked field
    /// needs. `None` when nothing is focused.
    fn focused_shown(&mut self) -> Option<Shown> {
        let f = self.focus.clone()?;
        let real = self.value_in(&f.model, f.row.as_deref(), f.instance.as_deref());
        let draft = self.draft.as_ref().and_then(|draft| {
            let binding = self.registry.value.iter().find(|b| {
                b.model == f.model && b.row == f.row && b.instance == f.instance
            })?;
            Some(if draft.is_empty() {
                (binding.placeholder.clone(), binding.placeholder_color)
            } else {
                (draft.clone(), binding.color)
            })
        });
        Some(Shown { real, draft })
    }
    pub fn can_back(&self) -> bool {
        self.history.at > 0
    }

    /// Step back through the history. Returns whether there was anywhere to go.
    pub fn back(&mut self) -> bool {
        if self.history.at == 0 {
            return false;
        }
        if !self.guarded_step(self.history.at - 1) {
            return false;
        }
        if !self.history.back() {
            return false;
        }
        self.restore_scroll_here();
        self.show_current_route()
    }

    /// Step forward again. Returns whether there was anywhere to go.
    pub fn forward(&mut self) -> bool {
        if !self.guarded_step(self.history.at + 1) {
            return false;
        }
        if !self.history.forward() {
            return false;
        }
        self.restore_scroll_here();
        self.show_current_route()
    }

    /// Ask for the offsets recorded on the entry just arrived at. Only called
    /// after a step through the history, which is the one way to arrive
    /// somewhere you have already been.
    fn restore_scroll_here(&mut self) {
        let recorded = self.history.entries[self.history.at].scroll.clone();
        self.set_scroll_intent(Some(recorded));
    }

    /// Remember how far down the current page the user is.
    ///
    /// Called once a frame by the shell, which owns the offsets, rather than at
    /// each place that could navigate: a `navigate()` inside a handler moves the
    /// history before the shell hears about it, so the position has to have been
    /// recorded already. A scroll causes a repaint, so the last frame's record is
    /// current.
    pub fn record_scroll(&mut self, offsets: &[Offset]) {
        let entry = &mut self.history.entries[self.history.at];
        if entry.scroll != offsets {
            entry.scroll = offsets.to_vec();
        }
    }

    /// The offsets the next frame should adopt, if a navigation has chosen some.
    ///
    /// Empty means the top. Taking it clears it, so a frame that has already
    /// obeyed does not keep being told.
    pub fn take_scroll(&mut self) -> Option<Vec<Offset>> {
        self.pending_scroll.take()
    }

    /// The history as a [`SavedState`] keeps it, focus and fields left for
    /// the shell, which is where focus and fields live.
    pub fn saved_state(&self) -> SavedState {
        SavedState {
            entries: self
                .history
                .entries
                .iter()
                .map(|e| (e.location.clone(), e.scroll.clone()))
                .collect(),
            at: self.history.at,
            focus: None,
            fields: Vec::new(),
            picking: None,
        }
    }

    /// Put the history back as it was saved, before the first frame.
    ///
    /// **The guards are asked again**, about the entry being shown. The state
    /// was saved by a process that had its signals, and this one has only
    /// their first values: someone signed in when the app was killed is
    /// signed out now, and restoring them straight onto `/account` would skip
    /// the guard that exists to stop exactly that. A guard that refuses or
    /// redirects is taken as an arrival, as [`Document::start_at`] takes a deep
    /// link, and the rest of the saved history goes with it: its pages were
    /// reached through the page the guard just turned away.
    ///
    /// The scroll comes back **whatever `restore-scroll` says**. That flag is
    /// about Back and Forward; here the person never left the page, and it
    /// coming back anywhere else is the very thing being fixed.
    pub fn restore_state(&mut self, state: &SavedState) -> bool {
        if state.at >= state.entries.len() {
            return false;
        }
        let here = state.entries[state.at].0.clone();
        match self.resolve_route(&here) {
            Some(target) if target == here => {
                let entries =
                    state.entries.iter().map(|(l, s)| Entry { location: l.clone(), scroll: s.clone() });
                self.history = History { entries: entries.collect(), at: state.at };
                self.pending_scroll = Some(state.entries[state.at].1.clone());
                self.show_current_route()
            }
            Some(target) => self.start_at(&target),
            None => self.start_at(ROOT_PATH),
        }
    }

    /// Decide where the page that is arriving should sit.
    ///
    /// The flag means *remember*, not *always restore*: on a new navigation you
    /// go to the top, and only back or forward puts you back where you were.
    /// Which of the two it is comes from **how you arrived**, not from a
    /// preference, and that is what every platform does. A flag meaning "always
    /// restore" would drop you into the middle of a page you had just opened
    /// for the first time, which reads as a bug rather than a feature.
    fn set_scroll_intent(&mut self, restored: Option<Vec<Offset>>) {
        let remembering = rux_style::restore_scroll(&self.sfc.template);
        self.pending_scroll = match restored {
            Some(offsets) if remembering => Some(offsets),
            // Turned off, or a page being opened rather than returned to.
            _ => Some(Vec::new()),
        };
    }

    /// Move the document to whatever the history now points at.
    fn show_current_route(&mut self) -> bool {
        let location = self.history.current().to_string();
        // The *path*, because that is what a view records itself against: a
        // query is an argument to a page and does not make it a different one.
        let path = rux_script::split_query(&location).0.to_string();
        // A route's views are dropped when we leave it, so visiting one a second
        // time starts fresh instead of resuming where it was left. That is what
        // every router does, and the alternative here would be accidental:
        // instance state is keyed by template position and would otherwise
        // simply still be sitting there.
        //
        // The build's own pruning does not cover this case and does not replace
        // it: going from `/user/7` to `/user/12` expands the *same* view at the
        // same template position, so the build reaches that instance and keeps
        // it. Only the recorded route can tell the two visits apart.
        // Two things this used to get wrong. It dropped the instance without
        // queueing its `unmounted`, so a route view's hook never fired at all;
        // and it dropped it immediately, which under a route transition would
        // take the state out from under a page that is still animating out.
        let swaps = &self.swaps;
        self.instances.retain(|key, i| {
            let Some(route) = i.route.as_deref() else { return true };
            if route == path || swaps.holds_route(route) {
                return true;
            }
            let mut locals = std::mem::take(&mut i.state);
            locals.extend(i.props.iter().cloned());
            rux_style::queue_unmount(rux_style::Lifecycle {
                key: key.clone(),
                tag: i.tag.clone(),
                locals,
            });
            false
        });
        let moved = self.publish_route(&location);
        if !moved {
            return false;
        }
        // The route is a signal like any other, so the ordinary change path
        // decides between a reconcile and a rebuild. A `<router>` records itself
        // as a structural read, so this reconciles the router's subtree.
        //
        // All four names, not just the path: a breadcrumb bound to `params.id`
        // or a Back button bound to `can_go_back` subscribed to *that* name,
        // and invalidating only `route` would leave them showing the last page.
        self.apply_change(&HashSet::from_iter(
            rux_script::ROUTER_SIGNALS.iter().map(|s| s.to_string()),
        ));
        true
    }

    /// Put the path and everything derived from it in scope, and say whether
    /// any of it moved.
    ///
    /// The three companions to `route` are all set here rather than where each
    /// is caused, so there is one place where the router's view of the world is
    /// assembled and no way for them to disagree with the path.
    ///
    /// `params` is matched against the template's routes *before* the build.
    /// Falling out of the build instead would leave `{{ params.id }}` written
    /// outside the router rendering one navigation behind.
    fn publish_route(&mut self, location: &str) -> bool {
        // A query is an argument to a page, not a different page, so matching
        // and the `route` signal both see the path alone.
        let (path, query) = rux_script::split_query(location);
        let params = rux_style::route_params(&self.sfc.template, path);
        let (at, len) = (self.history.at, self.history.entries.len());
        let mut moved = self.engine.set_route(path);
        moved |= self.engine.set_provided(rux_script::PARAMS_SIGNAL, Value::map(params));
        moved |= self
            .engine
            .set_provided(rux_script::QUERY_SIGNAL, Value::map(rux_script::parse_query(query)));
        moved |= self.engine.set_provided(rux_script::CAN_BACK_SIGNAL, Value::Bool(at > 0));
        moved |=
            self.engine.set_provided(rux_script::CAN_FORWARD_SIGNAL, Value::Bool(at + 1 < len));
        moved
    }

    /// One handler run, plus whatever its `emit` calls set off. `depth` is the
    /// length of that chain: a component listened to by a component that emits
    /// back is a cycle, and stopping it at a bound is better than a window that
    /// never repaints.
    /// The tree as `query()` sees it, for the duration of one handler.
    ///
    /// Built per dispatch rather than held on the document, because the index it
    /// closes over is replaced by every build and a stale one would answer
    /// confidently about a tree that is no longer on screen. The clone is of a
    /// flat vector of small records, against a tap that is about to patch or
    /// rebuild the tree anyway.
    fn element_resolver(&mut self) -> rux_script::ElementResolver {
        let index = self.registry.elements.clone();
        // Each text field's selection, by its path, in characters: only those
        // that have had focus, which are few, so their values are read now.
        let mut selections: HashMap<Vec<usize>, (usize, usize, usize)> = HashMap::new();
        if !self.selections.is_empty() {
            let fields: Vec<(Vec<usize>, (String, Option<String>, Option<String>))> = self
                .registry
                .value
                .iter()
                .map(|b| (b.path.clone(), (b.model.clone(), b.row.clone(), b.instance.clone())))
                .filter(|(_, id)| self.selections.contains_key(id))
                .collect();
            for (path, id) in fields {
                let (anchor, caret) = self.selections[&id];
                let value = self.value_in(&id.0, id.1.as_deref(), id.2.as_deref());
                let chars = |b: usize| value.get(..b.min(value.len())).map_or(value.chars().count(), |s| s.chars().count());
                let (a, c) = (chars(anchor), chars(caret));
                selections.insert(path, (a.min(c), a.max(c), c));
            }
        }
        // Geometry comes from the frame already on screen, so a handler reads
        // last layout's numbers. That is the same guarantee the browser gives,
        // and the alternative is laying out in the middle of a tap that is
        // about to change what the layout depends on.
        let metrics = self.metrics.clone();
        // Each text field by what it is known by, not where it stands, for a
        // `focus()` after a write in the same handler moved it (MS-033).
        let fields: HashMap<Vec<usize>, rux_script::FieldId> = self
            .registry
            .value
            .iter()
            .filter(|b| self.is_text_field(&b.path))
            .map(|b| (b.path.clone(), (b.model.clone(), b.row.clone(), b.instance.clone())))
            .collect();
        let regions = SCROLL_REGIONS.with(|r| r.borrow().clone());
        std::sync::Arc::new(move |selector: &str| {
            let found = index.query(selector)?;
            // By path, once: finding each match's box by a scan of every
            // box made `query(".row .name")` over two thousand rows take two
            // seconds.
            let by_path: HashMap<&[usize], &rux_layout::NodeMetrics> =
                metrics.iter().map(|e| (&e.path[..], e)).collect();
            Some(
                found
                    .into_iter()
                    .map(|m| rux_script::ElementFacts {
                        bounds: by_path.get(&m.path[..]).map(|e| {
                            rux_script::ElementBox {
                                x: e.x,
                                y: e.y,
                                width: e.width,
                                height: e.height,
                            }
                        }),
                        selection: selections.get(&m.path).copied(),
                        field: fields.get(&m.path).cloned(),
                        scroll: by_path.get(&m.path[..]).and_then(|e| {
                            // The scroller whose box this is: the same rect
                            // the shell's `scrollBy` finds it by.
                            regions.iter().find(|(b, _)| {
                                (b.x - e.x).abs() < 0.5
                                    && (b.y - e.y).abs() < 0.5
                                    && (b.width - e.width).abs() < 0.5
                                    && (b.height - e.height).abs() < 0.5
                            })
                        }).map(|(_, f)| *f),
                        text: by_path
                            .get(&m.path[..])
                            .and_then(|e| e.text.clone())
                            .map(|t| rux_script::TextProbe(std::rc::Rc::new(text_probe::LaidText(t)))),
                        path: m.path,
                        tag: m.tag,
                        id: m.id,
                        classes: m.classes,
                    })
                    .collect(),
            )
        })
    }

    /// Record where the last laid-out frame put everything.
    ///
    /// Called by the shell each frame. Without it `query()` still resolves and
    /// the handles still carry what they are, but their geometry is absent,
    /// which is exactly the state `rux check` runs in.
    pub fn set_metrics(&mut self, metrics: Vec<rux_layout::NodeMetrics>) {
        self.forward_metrics(&metrics);
        self.metrics = metrics;
    }

    /// Record where each scroller is scrolled to: its box and its state.
    /// Called by the shell each frame, beside [`Document::set_metrics`].
    pub fn set_scroll_regions(&mut self, regions: Vec<ScrollSnapshot>) {
        SCROLL_REGIONS.with(|r| {
            *r.borrow_mut() = regions
                .into_iter()
                .map(|s| {
                    (
                        rux_script::ElementBox { x: s.x, y: s.y, width: s.width, height: s.height },
                        rux_script::ScrollFacts {
                            left: s.left,
                            top: s.top,
                            width: s.content_width,
                            height: s.content_height,
                            client_width: s.width,
                            client_height: s.height,
                        },
                    )
                })
                .collect();
        });
    }

    /// Take the `scrollIntoView` requests the last handler made.
    ///
    /// The shell's, because the scroll offsets are the shell's. Focus and blur
    /// are applied by the document itself, since focus lives here.
    pub fn take_reveals(&mut self) -> Vec<Vec<usize>> {
        let mut out = std::mem::take(&mut self.pending_reveals);
        out.extend(self.remote_paths(|child| child.take_reveals()));
        out
    }

    /// Take the `scrollBy` requests the last handler made: the element's path
    /// and how far to scroll it.
    pub fn take_scrolls(&mut self) -> Vec<ScrollRequest> {
        PENDING_SCROLLS.with(|p| std::mem::take(&mut *p.borrow_mut()))
    }

    /// Take the `tap()` requests the last handler made.
    ///
    /// The shell's, because a press is an interaction and the shell owns those:
    /// which element the pointer is over, what has keyboard focus, whether a
    /// dropdown is open. See [`Document::pending_focus`] for what happens when
    /// half of such a fact is set from here instead.
    pub fn take_taps(&mut self) -> Vec<Vec<usize>> {
        let mut out = std::mem::take(&mut self.pending_taps);
        out.extend(self.remote_paths(|child| child.take_taps()));
        out
    }

    /// Take the forms submit buttons asked to submit, by tree path.
    pub fn take_submits(&mut self) -> Vec<Vec<usize>> {
        let mut out = std::mem::take(&mut self.pending_submits);
        out.extend(self.remote_paths(|child| child.take_submits()));
        out
    }

    /// Each `<canvas>`'s key and the `Surface` its `:surface` named when it was
    /// built (Mava's MS-035), for the shell to draw. A key held more than once
    /// (an element rebuilt in place) gives its last. An element no longer on
    /// the page may still be listed: the shell draws only what the layout
    /// shows.
    pub fn canvases(&self) -> Vec<(String, rux_native::Handle)> {
        let mut out: Vec<(String, rux_native::Handle)> = Vec::new();
        for (key, value) in &self.registry.canvases {
            let rux_reactive::Value::Opaque(o) = value else { continue };
            let Ok(handle) = std::rc::Rc::clone(&o.held).downcast::<rux_native::Handle>() else { continue };
            let handle = (*handle).clone();
            match out.iter_mut().find(|(k, _)| k == key) {
                Some(slot) => slot.1 = handle,
                None => out.push((key.clone(), handle)),
            }
        }
        out
    }

    /// Take what was asked of `<audio>` elements' sounds (`play()`, `pause()`,
    /// a play button), by the element's key, in the order asked.
    pub fn take_media_requests(&mut self) -> Vec<(String, rux_script::MediaAsk)> {
        let mut out = std::mem::take(&mut self.pending_media);
        for (key, _) in self.shown_remotes() {
            if let Some((asked, _)) = self.in_remote_with(&key, |child| child.take_media_requests()) {
                out.extend(asked);
            }
        }
        out
    }

    /// Check the fields of the `role="form"` at `path` and gather their values.
    ///
    /// `None` when nothing at `path` is a form, which a rebuild between the
    /// request and now can cause. A field belongs to the nearest form around
    /// it, so a form inside another sends only its own. Disabled fields are
    /// left out entirely, and readonly ones are sent unchecked, as HTML has
    /// both; so is a field hidden by `r-show`, which nobody could fix.
    pub fn check_form(&mut self, path: &[usize]) -> Option<FormReport> {
        let node = node_at(&self.root, path)?;
        let form = node.form.clone()?;
        let instance = node.instance.clone();
        let mut fields = Vec::new();
        form_fields(node, path, row_at(&self.root, path), &mut fields);
        let mut seen: Vec<(String, Option<String>, Option<String>)> = Vec::new();
        let mut values: Vec<(String, rux_reactive::Value)> = Vec::new();
        let mut failures = Vec::new();
        for (field, row, field_instance, focusable) in fields {
            let Some(bind) = field.bind.clone() else { continue };
            // A radio group is several inputs bound to one signal, and one
            // value.
            let identity = (bind.clone(), row.clone(), field_instance.clone());
            if seen.contains(&identity) {
                continue;
            }
            seen.push(identity);
            let value = self.typed_value_in(&bind, row.as_deref(), field_instance.as_deref());
            let name = field.name.clone().unwrap_or_else(|| bind.clone());
            if !field.readonly {
                if let Some(problem) = rux_style::checks::field_problem(&field, value.as_ref()) {
                    failures.push(FormFailure {
                        name: name.clone(),
                        message: problem.message(),
                        focus: focusable.then(|| (bind.clone(), row.clone(), field_instance.clone())),
                    });
                }
            }
            let value = value.unwrap_or(rux_reactive::Value::Text(String::new()));
            // A name used twice (a field in every row of a list) sends every
            // value under it, in order, rather than keeping only the last.
            match values.iter_mut().find(|(k, _)| *k == name) {
                Some((_, rux_reactive::Value::List(items))) => {
                    *items = items.iter().cloned().chain([value]).collect();
                }
                Some((_, existing)) => {
                    let first = std::mem::replace(existing, rux_reactive::Value::Bool(false));
                    *existing = rux_reactive::Value::list(vec![first, value]);
                }
                None => values.push((name, value)),
            }
        }
        Some(FormReport { form, instance, values, failures })
    }

    /// Take the `insertText` and `clearHistory` calls the last handler made,
    /// in order: each field, with the selection an insert replaces, and the
    /// text, or `None` for `clearHistory` (Tracer's AW-050).
    pub fn take_inserts(&mut self) -> Vec<(Focus, Option<String>)> {
        let mut out = std::mem::take(&mut self.pending_inserts);
        out.extend(self.remote_inserts());
        out
    }

    /// The text field at `path`, focused with its selection as it was last,
    /// else with the caret at the end of its value. `None` for anything that
    /// is not a text field.
    fn field_focus(&mut self, path: &[usize]) -> Option<Focus> {
        if !self.is_text_field(path) {
            return None;
        }
        let n = node_at(&self.root, path)?;
        let (model, instance) = (n.model.clone()?, n.instance.clone());
        let row = row_at(&self.root, path);
        self.field_focus_of((model, row, instance))
    }

    /// Whether the node at `path` takes text.
    fn is_text_field(&self, path: &[usize]) -> bool {
        node_at(&self.root, path).is_some_and(|n| {
            matches!(
                n.kind,
                rux_layout::InputKind::Text
                    | rux_layout::InputKind::Textarea
                    | rux_layout::InputKind::Search
                    | rux_layout::InputKind::Password
            ) && n.options.is_none()
                && n.model.is_some()
        })
    }

    /// The text field known as `(model, row, instance)`, focused with its
    /// selection as it was last, else with the caret at the end of its value.
    fn field_focus_of(&mut self, (model, row, instance): rux_script::FieldId) -> Option<Focus> {
        let mut focus = Focus::at_row_in(model.clone(), row.clone(), instance.clone(), 0);
        let len = self.value_in(&model, row.as_deref(), instance.as_deref()).len();
        let (anchor, caret) = self.selections.get(&(model, row, instance)).copied().unwrap_or((len, len));
        focus.anchor = anchor.min(len);
        focus.caret = caret.min(len);
        Some(focus)
    }

    /// Take the `focus()` / `blur()` the last handler asked for, if any.
    ///
    /// The shell applies it through its own focus funnel, so keystrokes, the
    /// IME and the caret blink all follow. See [`Document::pending_focus`].
    pub fn take_focus_request(&mut self) -> Option<Option<Focus>> {
        self.pending_focus.take().or_else(|| self.remote_focus_request())
    }

    /// Apply whatever `focus()`, `blur()` and `scrollIntoView()` the last run
    /// asked for.
    ///
    /// After the handler rather than during it, so a handler that focuses an
    /// input and then writes a signal does not fight the rebuild its own write
    /// causes. Later calls win, as with navigation.
    fn apply_element_actions(&mut self) -> bool {
        let mut acted = false;
        let actions = rux_script::take_element_actions();
        // What acts on an element needs the tree as it is now. A scroll does
        // not: it is found by its box in the last frame.
        let scrolls = |a: &rux_script::ElementAction| {
            matches!(a, rux_script::ElementAction::ScrollBy(..) | rux_script::ElementAction::ScrollTo(..))
        };
        if !actions.iter().all(scrolls) {
            self.flush_held();
        }
        for action in actions {
            match action {
                rux_script::ElementAction::Blur => {
                    self.pending_focus = Some(None);
                    acted = true;
                }
                rux_script::ElementAction::Focus(path, field) => {
                    // Focus is keyed by `r-model` and row, not by path: that is
                    // how the shell tracks it and what survives a reconcile
                    // moving nodes around. So an element is focusable exactly
                    // when it is an input, and asking anything else to take
                    // focus is a no-op rather than a silent half-state.
                    // A text field is found again by what it is, since the
                    // handler may have moved it since `query()` gave its path.
                    let found = field.clone().or_else(|| {
                        node_at(&self.root, &path)
                            .and_then(|n| n.model.clone().map(|m| (m, n.key.clone(), n.instance.clone())))
                    });
                    if let Some((model, row, instance)) = found {
                        // A text field gets its selection back, as it was left
                        // (Tracer's AW-046); never focused, the caret goes to
                        // the end. Read in the input's own scope: read in the
                        // document's, an input inside a component reported its
                        // own model as undefined and the caret landed in an
                        // empty field.
                        let focus = match field {
                            Some(id) => self.field_focus_of(id),
                            None => self.field_focus(&path),
                        }
                        .unwrap_or_else(|| {
                            let end = self.value_in(&model, row.as_deref(), instance.as_deref()).len();
                            Focus::at_row_in(model, row, instance, end)
                        });
                        self.pending_focus = Some(Some(focus));
                        acted = true;
                    } else {
                        rux_script::warn_script(
                            "focus() was called on an element that is not a text input, \
                             so nothing was focused"
                                .to_string(),
                        );
                    }
                }
                rux_script::ElementAction::ScrollIntoView(path) => {
                    self.pending_reveals.push(path);
                    acted = true;
                }
                rux_script::ElementAction::ScrollBy(path, dx, dy) => {
                    PENDING_SCROLLS.with(|p| p.borrow_mut().push(ScrollRequest { path, x: dx, y: dy, by: true, smooth: false }));
                    acted = true;
                }
                rux_script::ElementAction::ScrollTo(path, x, y, smooth) => {
                    PENDING_SCROLLS.with(|p| p.borrow_mut().push(ScrollRequest { path, x, y, by: false, smooth }));
                    acted = true;
                }
                // Handed to the shell rather than run here. Running the
                // element's `@tap` body from the document would cover only one
                // of the things a press does and silently skip opening a
                // select, moving keyboard focus, or putting the caret in an
                // input, all of which are the shell's. The shell resolves the
                // element's box and runs the same dispatch a finger does.
                rux_script::ElementAction::Tap(path) => {
                    self.pending_taps.push(path);
                    acted = true;
                }
                rux_script::ElementAction::Submit(path) => {
                    self.pending_submits.push(path);
                    acted = true;
                }
                // The shell holds the sounds, so it is asked, by the
                // element's key, as it is asked to tap.
                rux_script::ElementAction::Play(path) => acted |= self.ask_media(&path, true),
                rux_script::ElementAction::Pause(path) => acted |= self.ask_media(&path, false),
                rux_script::ElementAction::Media(key, ask) => {
                    self.pending_media.push((key, ask));
                    acted = true;
                }
                rux_script::ElementAction::Select(path, start, end) => match self.field_focus(&path) {
                    Some(mut focus) => {
                        let value = self.value_in(&focus.model, focus.row.as_deref(), focus.instance.as_deref());
                        let byte = |c: usize| value.char_indices().nth(c).map_or(value.len(), |(i, _)| i);
                        let (start, end) = (byte(start.min(end)), byte(end));
                        focus.anchor = start;
                        focus.caret = end;
                        self.selections.insert((focus.model.clone(), focus.row.clone(), focus.instance.clone()), (start, end));
                        self.pending_focus = Some(Some(focus));
                        acted = true;
                    }
                    None => rux_script::warn_script(
                        "setSelectionRange() was called on an element that is not a text field, so nothing was selected"
                            .to_string(),
                    ),
                },
                rux_script::ElementAction::Insert(path, text) => match self.field_focus(&path) {
                    Some(focus) => {
                        // After a `setSelectionRange` in the same handler,
                        // the selection it set is the one replaced.
                        self.pending_inserts.push((focus, Some(text)));
                        acted = true;
                    }
                    None => rux_script::warn_script(
                        "insertText() was called on an element that is not a text field, so nothing was inserted"
                            .to_string(),
                    ),
                },
                rux_script::ElementAction::ClearHistory(path) => match self.field_focus(&path) {
                    Some(focus) => {
                        self.pending_inserts.push((focus, None));
                        acted = true;
                    }
                    None => rux_script::warn_script(
                        "clearHistory() was called on an element that is not a text field, so there was no undo to clear"
                            .to_string(),
                    ),
                },
            }
        }
        acted
    }

    /// Queue `play()` (`play`) or `pause()` for the `<audio>` at `path`.
    /// Anything else is said and left alone.
    fn ask_media(&mut self, path: &[usize], play: bool) -> bool {
        match node_at(&self.root, path).and_then(|n| n.field().media.as_ref()) {
            Some(m) => {
                let ask = if play { rux_script::MediaAsk::Play } else { rux_script::MediaAsk::Pause };
                self.pending_media.push((m.key.clone(), ask));
                true
            }
            None => {
                rux_script::warn_script(format!(
                    "{}() was called on an element that is not an `<audio>` or a `<video>`, so nothing happened",
                    if play { "play" } else { "pause" }
                ));
                false
            }
        }
    }

    /// Run a handler, with `event` in scope when it was handed one: a
    /// gesture's pointer record or an `emit`'s payload. A local, not text
    /// spliced into the body, so the body is compiled once however many
    /// different events reach it.
    fn dispatch_handler(
        &mut self,
        handler: &Handler,
        instance: Option<&str>,
        depth: usize,
        event: Option<&rux_reactive::Value>,
    ) -> bool {
        self.dispatch(Run::Handler(handler), instance, depth, event)
    }

    /// [`Document::dispatch_handler`] for a handler or for a waiting task
    /// going on: both run in their instance's scope and have what they wrote,
    /// emitted and asked for applied the same way.
    fn dispatch(&mut self, run: Run<'_>, instance: Option<&str>, depth: usize, event: Option<&rux_reactive::Value>) -> bool {
        let resolver = self.element_resolver();
        let before = rux_script::faults();
        // A `retry()` is told which boundary by the handler's scope, where the
        // build put it. The rows' values are copied out here: the run may
        // build again and move the row on.
        let (boundary, catcher, rows) = match &run {
            Run::Handler(h) => {
                (rux_style::boundary_of_handler(h), rux_style::catcher_of_handler(h), rux_style::handler_names(h))
            }
            // Going on after an `await`: the boundary and the rows of the
            // handler that started the task.
            Run::Task(id) => {
                (None, self.task_catchers.get(id).cloned(), self.task_rows.get(id).cloned().unwrap_or_default())
            }
            _ => (None, None, Vec::new()),
        };
        let _ = rux_script::take_retries();
        // For the tasks it starts, which are claimed while it runs when it
        // also emits, and after it when not.
        self.last_catcher = catcher.clone();
        self.last_rows = rows.clone();
        let ran = rux_script::with_elements(resolver, || self.dispatch_handler_inner(run, instance, depth, event, &rows));
        self.attribute_fault(instance, catcher.as_deref(), before);
        self.last_catcher = catcher;
        self.last_rows = rows;
        if rux_script::take_retries() > 0 {
            if let Some(key) = boundary {
                if self.engine.retry_boundary(&key) {
                    self.boundary_dirty = true;
                }
            }
        }
        self.settle_boundaries() || ran
    }

    /// A failure since `before` in `instance`'s code fails the `<boundary>`
    /// around that instance, when there is one: its next build shows the
    /// fallback. The innermost call to see a failure takes it, so a listener's
    /// failure is its caller's and not the emitter's.
    ///
    /// `catcher` is the boundary a handler was written in, read from its own
    /// source: the innermost one, so it wins over the instance's.
    fn attribute_fault(&mut self, instance: Option<&str>, catcher: Option<&str>, before: u64) {
        let now = rux_script::faults();
        if now <= before || now <= self.fault_attributed {
            return;
        }
        self.fault_attributed = now;
        let Some(boundary) = catcher
            .map(str::to_string)
            .or_else(|| instance.and_then(|k| self.instances.get(k)).and_then(|i| i.boundary.clone()))
        else {
            return;
        };
        if self.engine.boundary_error(&boundary).is_some() {
            return;
        }
        if let Some(error) = rux_script::last_fault() {
            self.engine.fail_boundary(&boundary, error);
            self.boundary_dirty = true;
        }
    }

    /// Build again if a boundary was failed since the last build. Says whether
    /// it did.
    fn settle_boundaries(&mut self) -> bool {
        if !std::mem::take(&mut self.boundary_dirty) {
            return false;
        }
        self.flush_held();
        self.rebuild();
        true
    }

    /// The body of [`Document::dispatch_handler`], split out so the element
    /// resolver wraps every path out of it, including the early returns.
    fn dispatch_handler_inner(
        &mut self,
        run: Run<'_>,
        instance: Option<&str>,
        depth: usize,
        event: Option<&rux_reactive::Value>,
        rows: &[(String, rux_reactive::Value)],
    ) -> bool {
        // What the handler is handed besides its component's own names. A row
        // may call its variable `event`, and means that.
        let mut handed: Vec<(String, rux_reactive::Value)> =
            event.map(|v| ("event".to_string(), v.clone())).into_iter().collect();
        handed.extend(rows.iter().cloned());
        const MAX_EVENT_DEPTH: usize = 8;
        if depth > MAX_EVENT_DEPTH {
            rux_script::warn_script(format!(
                "an event chain is still going after {MAX_EVENT_DEPTH} rounds and has been \
                 stopped; a component is probably emitting an event that comes back to it"
            ));
            return false;
        }

        // A handler or a waiting task of a component that is gone stops here.
        // Its source is written in that component's scope, so at page level it
        // would read names the page lacks or write a page signal of the same
        // name. As in other frameworks, a late callback to a removed component
        // is ignored. (A callback is document-level and passes no instance.)
        if self.instance_gone(instance) {
            if let Run::Task(id) = run {
                self.engine.drop_tasks(&[id]);
            }
            return false;
        }
        let Some(key) = instance.filter(|k| self.instances.contains_key(*k)) else {
            let changed = match run {
                Run::Handler(h) => self.engine.run_handler_tracked_in(&rux_style::handler_code(h), &handed),
                Run::Task(id) => self.engine.resume_task(id, &handed),
                Run::Callback(id) => self.engine.run_callback(id).unwrap_or_default(),
            };
            // An `emit` outside a component has nobody to tell: the document is
            // the top of the tree. Say so rather than dropping it, since the
            // author plainly expected something to happen.
            for (event, payload) in rux_script::take_emissions() {
                // A document shown in a remote view has one: the page that
                // holds the view, which listens with `@{event}`.
                if let Some(out) = self.emitted_out.as_mut() {
                    out.push((event, payload));
                    continue;
                }
                rux_script::warn_script(format!(
                    "`emit(\"{event}\")` outside a component has no caller to receive it"
                ));
            }
            self.hold_tap_warnings();
            if changed.is_empty() {
                return false;
            }
            rux_script::end_elements();
            self.apply_change(&changed);
            return true;
        };

        // Held, a prop is as the tree last had it. A handler that reads one
        // that has moved since would write back something worked out from the
        // old one, and the key before it would be lost.
        if let Run::Handler(h) = &run {
            if self.held.is_some() && self.reads_stale_prop(key, h.src()) {
                // The rest of this key is not held either, so that what was
                // typed gets past an effect the update ran.
                self.flush_held();
                self.holding = false;
                if self.instance_gone(instance) {
                    return false;
                }
            }
        }
        let entry = &self.instances[key];
        let before = entry.state.clone();
        let mut locals = entry.state.clone();
        locals.extend(entry.props.iter().cloned());
        let own = locals.len();
        locals.extend(handed);
        let (mut after, mut changed) = match run {
            Run::Handler(h) => self.engine.run_scoped_handler_with(&rux_style::handler_code(h), &locals, own),
            Run::Task(id) => self.engine.resume_scoped_task(id, &locals, own),
            // A callback has no component to run in: it is document-level.
            Run::Callback(id) => (locals.clone(), self.engine.run_callback(id).unwrap_or_default()),
        };
        self.hold_tap_warnings();

        // Only the component's own names are written back. A prop belongs to the
        // caller: assigning to one inside a component would look like it worked
        // and be forgotten on the next build, which is worse than not allowing it.
        // By place: a row's variable named like the state is not the state.
        after.truncate(before.len());
        let mut own = self.write_back_instance(key, after);
        let moved = !own.is_empty();

        // A handler that moved this instance's state has moved whatever its
        // computeds derive from, and those are read by the build that is about
        // to happen. Its effects that read that state, or those computeds, run
        // again too, and what they write of the document's goes out with the
        // handler's own.
        if moved {
            own.extend(self.refresh_own_computeds(key));
            let key = key.to_string();
            changed.extend(self.run_own_effects(&key, own));
            if self.holding {
                self.hold_instance(&key, &before);
            }
        }

        // Deliver whatever the handler emitted. After the state write-back
        // above, so a listener that rebuilds rebuilds against the state the
        // handler left, not the state it started from.
        let mut fired = false;
        let emissions = rux_script::take_emissions();
        // What it moved of its own state is put on screen before a listener
        // runs: the listener's change can leave this instance where it is (its
        // caller's props moved only where it does not read them), and the
        // instance would show its old state until the patch after it.
        let heard = emissions.iter().any(|(event, _)| self.instances[key].listeners.iter().any(|(n, _)| n == event));
        let mut before = before;
        let mut moved = moved;
        if moved && heard {
            fired = true;
            self.show_instance(key, &before);
            if let Some(entry) = self.instances.get(key) {
                before = entry.state.clone();
            }
            moved = false;
        }
        for (event, payload) in emissions {
            let heard_by = |doc: &Self| {
                let listeners = &doc.instances.get(key)?.listeners;
                listeners.iter().find(|(name, _)| *name == event).map(|(_, body)| body.clone())
            };
            let mut listener = heard_by(self);
            // One written in an `r-for` reads its row, which is as the tree
            // last had it.
            if self.held.is_some() && listener.as_ref().is_some_and(rux_style::handler_in_row) {
                self.flush_held();
                self.holding = false;
                listener = heard_by(self);
            }
            // An event nobody listens to is ordinary, not a mistake: a
            // component offers events and a caller takes the ones it wants.
            let Some(body) = listener else { continue };
            let caller = self.instances[key].caller.clone();
            // The listener is the caller's code, so what it starts (an `async
            // fn`, an interval) is the caller's and goes on in the caller's
            // scope. Claimed on each side of it: what this handler started
            // first, for this instance, then what the listener started.
            // Claimed only afterwards, by whoever dispatched this handler, a
            // caller's task woke up after a native `await` in the emitting
            // component, where none of the caller's names are (UD-010).
            self.apply_timer_requests(Some(key));
            fired |= self.dispatch_handler(&body, caller.as_deref(), depth + 1, payload.as_ref());
            self.apply_timer_requests(caller.as_deref());
        }

        if !changed.is_empty() {
            // The document signals first, through the reactive pipeline, so
            // computeds refresh and effects fire.
            rux_script::end_elements();
            self.apply_change(&changed);
            // A patch is driven by which document signals changed, and an
            // instance's own names are not among them: a handler that wrote
            // both used to show the document's half and leave its own half
            // stale on screen. They are patched on their own terms.
            if moved {
                self.show_instance(key, &before);
            }
            return true;
        }
        if moved {
            rux_script::end_elements();
            self.show_instance(key, &before);
            return true;
        }
        fired
    }

    /// [`Document::patch_instance`], rebuilding where it cannot, and then the
    /// effects of the components inside that it handed a new prop. A parent
    /// whose handler moved only its own state reaches no other call that runs
    /// them (Mava's MS-041: `n += 1` handed on as a prop).
    fn show_instance(&mut self, key: &str, before: &[(String, rux_reactive::Value)]) {
        if self.holding {
            self.hold_instance(key, before);
            return;
        }
        self.flush_held();
        if self.patch_instance(key, before) {
            self.wake_for_props_nested();
        } else {
            self.rebuild();
        }
    }

    /// Put what instance `key`'s state became, from `before`, on the screen in
    /// place, as [`Document::patch`] does for the document's signals. Says
    /// whether it could; when not, the caller rebuilds, and nothing has moved.
    ///
    /// Each binding keeps the locals it was built with, which inside a
    /// component start with that instance's state, so the ones written in this
    /// instance are given its state as it is now before anything reads them.
    /// A binding elsewhere that reads a name spelled the same is read again
    /// for nothing, and shows what it showed. Until this, any change to a
    /// component's own state rebuilt the whole document: 21.6 ms for one
    /// counter on a page with a list of 1,000, against 0.47 ms for the same
    /// counter in the `<screen>` (Tracer's AW-012).
    /// Every instance's state as it is, for [`Document::patch_instances`].
    fn instance_states(&self) -> Vec<(String, Vec<(String, rux_reactive::Value)>)> {
        rux_script::profile::time(rux_script::profile::Phase::Scope, || {
            self.instances.iter().map(|(k, e)| (k.clone(), e.state.clone())).collect()
        })
    }

    /// [`Document::patch_instance`] for each instance whose state moved since
    /// `before`. An instance that has gone since has nothing to show.
    fn patch_instances(&mut self, before: &[(String, Vec<(String, rux_reactive::Value)>)]) -> bool {
        for (key, was) in before {
            let moved = self.instances.get(key).is_some_and(|e| e.state != *was);
            if moved && !self.patch_instance(key, was) {
                return false;
            }
        }
        true
    }

    /// Bring the stored scope of every input in instance `key` up to date with
    /// its state. An input's locals are also the scope its typing is read and
    /// written in (`scope_for`), after the live state, so every one of them,
    /// whatever it reads.
    fn refresh_field_scopes(&mut self, key: &str) {
        let Some(entry) = self.instances.get(key) else { return };
        for b in &mut self.registry.value {
            if b.instance.as_deref() == Some(key) {
                refresh_state(&mut b.locals, &entry.state);
            }
        }
    }

    fn patch_instance(&mut self, key: &str, before: &[(String, rux_reactive::Value)]) -> bool {
        let Some(now) = self.instances.get(key).map(|e| e.state.clone()) else { return false };
        let moved: HashSet<String> = now
            .iter()
            .filter(|(n, v)| before.iter().find(|(b, _)| b == n).map(|(_, bv)| bv) != Some(v))
            .map(|(n, _)| n.clone())
            .collect();
        if moved.is_empty() {
            return true;
        }
        // Read where a patch cannot follow (a prop handed to a component
        // inside, which is copied into that instance).
        if !self.registry.structural.is_disjoint(&moved) {
            return false;
        }
        rux_script::profile::time(rux_script::profile::Phase::Patch, || {
            self.refresh_field_scopes(key);
            // Whose a binding is: the instance of the innermost node on its way
            // there. Its locals cannot say: every instance of a component has
            // the same scope.
            let root: &LayoutNode = &self.root;
            let mine = |path: &[usize]| {
                let mut node = root;
                let mut on = node.instance.as_deref();
                for &i in path {
                    let Some(next) = node.children.get(i) else { break };
                    node = next;
                    if node.instance.is_some() {
                        on = node.instance.as_deref();
                    }
                }
                on == Some(key)
            };
            let refresh = |locals: &mut [(String, rux_reactive::Value)]| refresh_state(locals, &now);
            // Every one of this instance's, whatever it reads: an element in it
            // may be built again on its own later (`rebuild_styled`), and what
            // it records is then held against a whole build, which records
            // the live state in each.
            for b in &mut self.registry.text {
                if mine(&b.path) {
                    refresh(&mut b.locals);
                }
            }
            for b in &mut self.registry.show {
                if mine(&b.path) {
                    refresh(&mut b.locals);
                }
            }
            for b in self.registry.src.iter_mut().chain(self.registry.options.iter_mut()) {
                if mine(&b.path) {
                    refresh(&mut b.locals);
                }
            }
            // `r-if`, `r-for`, `:class`, `:style` and components inside it are
            // built again from the live state, which is what reconciling does.
            // A component inside that is handed a prop built from this
            // instance's state is given it here, and its effects are woken
            // by it (Mava MS-041: a caller's own effect wrote the props).
            let _ = rux_style::take_moved_props();
            self.reconcile(&moved);
            self.note_moved_props(&rux_style::take_moved_props());
            self.patch_values(&moved);
        });
        true
    }

    /// Reflect a set of changed signals: patch in place, or rebuild when the change
    /// is structural. `RUX_TRACE=1` prints which path was taken, so the reactivity
    /// behavior is observable while driving (the pixels are identical either way).
    /// Record what the computeds and effects read, and run every effect once.
    ///
    /// Effects run on load rather than only on the first change, which is the
    /// only way an effect can *establish* something (a title, a saved value)
    /// rather than merely react to it. It is also where their dependency sets
    /// come from: an effect subscribes to what it read, so it has to read first.
    fn init_reactive(&mut self) {
        // One that comes out different from what the engine worked out when it
        // was built read a store another document had already changed: the
        // tree was built from the old answer.
        let mut differ = false;
        for i in 0..self.computeds.len() {
            let (name, expr) = (self.computeds[i].name.clone(), self.computeds[i].expr.clone());
            let (moved, deps) = self.engine.recompute(&name, &expr);
            differ |= moved;
            self.computeds[i].deps = deps;
        }
        if differ {
            self.rebuild();
        }
        let mut writes: HashSet<String> = HashSet::new();
        self.effect_writers.clear();
        for i in 0..self.effects.len() {
            let body = self.effects[i].body.clone();
            // What it is subscribed to leaves out what it only wrote: see
            // `Engine::run_effect_tracked`.
            let (reads, wrote) = self.engine.run_effect_tracked(&body);
            self.effects[i].deps = reads;
            for n in &wrote {
                self.effect_writers.entry(n.clone()).or_default().push(i);
            }
            writes.extend(wrote);
        }
        // `mounted` runs after the effects and after the first tree exists.
        //
        // The order matters and is not arbitrary: an effect establishes what a
        // value *is*, while `mounted` reacts to the document being on screen, so
        // a hook that reads a signal should see what the effects decided. It
        // runs exactly once, which is the whole difference from an `effect`, and
        // is why it needs a flag rather than a dependency set.
        writes.extend(self.run_mounted());
        // Drained here, before anything else can claim it. A timer request sits
        // in one queue shared by the whole document, and the mounts below take
        // whatever is pending and attribute it to the instance that just
        // mounted. A document `mounted` that starts the app's clock while any
        // component is on the first build would otherwise hand its interval to
        // that component, and the clock would stop the moment the component
        // went away.
        self.apply_timer_requests(None);
        self.diagnostics.warnings.extend(collect_warnings());
        if !writes.is_empty() {
            // An effect or hook that set something on load has to be reflected,
            // or the first frame shows the state it was written to replace.
            self.apply_change_depth(&writes, 1);
        }
        // Every instance the first build created is a mount, and the document's
        // own hook goes first: it is the outermost thing on screen, and it is
        // what an instance's hook is most likely to read.
        self.settle_lifecycle(1);
        // A hook that asked to focus or tap something queued it the way a
        // handler does, and a queue nobody drains is the same as no feature at
        // all. The shell picks these up after the first frame is laid out.
        let _ = self.apply_element_actions();
        // Anything a hook started while settling and nobody claimed belongs to
        // the document. The document's own request was taken above.
        self.apply_timer_requests(None);
        self.diagnostics.warnings.extend(collect_warnings());
    }

    /// Run the document's `mounted` bodies, once, reporting what they wrote.
    fn run_mounted(&mut self) -> HashSet<String> {
        if self.mounted_ran {
            return HashSet::new();
        }
        self.mounted_ran = true;
        // Inside the element resolver, like a handler. A hook is the one place
        // besides a tap where reaching for an element is the obvious thing to
        // write (focus the first field when the screen opens), and without this
        // `query()` refuses on the grounds that it is not in a handler, which
        // from the author's side is a distinction without a difference.
        let resolver = self.element_resolver();
        rux_script::with_elements(resolver, || {
            let mut writes = HashSet::new();
            for body in self.hooks.mounted.clone() {
                let (_, wrote) = self.engine.run_effect_tracked(&body);
                writes.extend(wrote);
            }
            writes
        })
    }

    /// Re-evaluate every instance computed whose dependencies were touched, in
    /// its own instance's scope, and say which of them moved, by instance.
    ///
    /// `None` means refresh all of them, which is what a freshly mounted
    /// instance needs: nothing has changed yet, and the point is to establish
    /// the value and find out what it reads.
    ///
    /// A component's `computed` is already a plain `let` in the instance's
    /// script, so it exists as ordinary instance state from the moment the
    /// instance is created. What was missing was ever recomputing it, which is
    /// all this does.
    ///
    /// **What moved wakes the instance's effects that read it.** Until that,
    /// only the state a handler wrote did, so an effect reading a computed
    /// over a native signal (Urbandrop's `effect { if signedIn { load(); } }`,
    /// UD-012) or over the instance's own state never ran again.
    fn refresh_instance_computeds(&mut self, changed: Option<&HashSet<String>>) -> HashMap<String, HashSet<String>> {
        let keys: Vec<String> = self.instance_computeds.keys().cloned().collect();
        self.refresh_computeds_of(keys, changed)
    }

    /// Instance `key`'s computeds worked out again, and the ones that moved.
    /// Only its own: a run in one component that refreshed every instance's
    /// and kept only its own moves left another instance's computed already
    /// at its new value, so the change that moved it found nothing moved and
    /// never patched what reads it. A page's `signedIn` read a native signal
    /// that a component's `await` set, and its `r-if` stayed on the sign-in
    /// (Urbandrop's UD-012 on Android).
    fn refresh_own_computeds(&mut self, key: &str) -> HashSet<String> {
        self.refresh_computeds_of(vec![key.to_string()], None).remove(key).unwrap_or_default()
    }

    fn refresh_computeds_of(
        &mut self,
        keys: Vec<String>,
        changed: Option<&HashSet<String>>,
    ) -> HashMap<String, HashSet<String>> {
        let mut moved: HashMap<String, HashSet<String>> = HashMap::new();
        for key in keys {
            let Some(list) = self.instance_computeds.get(&key).cloned() else { continue };
            let Some(instance) = self.instances.get(&key) else { continue };
            let mut locals = instance.state.clone();
            locals.extend(instance.props.iter().cloned());
            for (i, computed) in list.iter().enumerate() {
                let stale = match changed {
                    // Its own dependencies, or nothing yet known about them: a
                    // computed that has never run has no dependency set, and
                    // skipping it would leave it stale forever.
                    // An earlier computed of the same instance that just
                    // moved counts as changed, so one built on another follows.
                    Some(changed) => {
                        computed.deps.is_empty()
                            || !computed.deps.is_disjoint(changed)
                            || moved.get(&key).is_some_and(|m| !computed.deps.is_disjoint(m))
                    }
                    None => true,
                };
                if !stale {
                    continue;
                }
                let (value, deps) = self.engine.eval_value_tracked(&computed.expr, &locals);
                self.engine.component_computed_ran(&locals, &computed.name, &computed.expr, &deps);
                if let Some(list) = self.instance_computeds.get_mut(&key) {
                    if let Some(slot) = list.get_mut(i) {
                        slot.deps = deps;
                    }
                }
                let Some(value) = value else { continue };
                let Some(instance) = self.instances.get_mut(&key) else { continue };
                let Some(slot) = instance.state.iter_mut().find(|(n, _)| *n == computed.name) else {
                    continue;
                };
                if slot.1 != value {
                    slot.1 = value.clone();
                    moved.entry(key.clone()).or_default().insert(computed.name.clone());
                    // Later computeds in the same component may read this one,
                    // so the scope they are evaluated against has to carry it.
                    if let Some(local) = locals.iter_mut().find(|(n, _)| *n == computed.name) {
                        local.1 = value;
                    }
                }
            }
        }
        moved
    }

    /// Run every instance effect whose dependencies were touched, in its own
    /// instance's scope, and report the *document* signals they wrote.
    ///
    /// Instance state the effect wrote is written straight back, the same way a
    /// handler's is; only the document's signals have to travel back out, since
    /// those are what the change pipeline reasons about. The instance state that
    /// moved comes back too, as `(instance, name)`, for [`Wake::Own`].
    ///
    /// An effect's dependencies are the document signals it read and its own
    /// instance's state it read (watchlist #34: they were the signals alone, so
    /// a handler moving a row's own `qty` never re-ran the row's effect).
    fn run_instance_effects(&mut self, wake: Wake<'_>) -> (HashSet<String>, Vec<(String, String)>) {
        let keys: Vec<String> = match wake {
            Wake::Own(key, _) | Wake::Mounted(key) => vec![key.to_string()],
            Wake::Signals(..) => self.instance_effects.keys().cloned().collect(),
        };
        let mut writes = HashSet::new();
        let mut moved = Vec::new();
        // A document signal only this effect wrote, in the round before,
        // does not wake it: see `run_effects`.
        let last = match wake {
            Wake::Signals(..) => std::mem::take(&mut self.instance_effect_writers),
            _ => HashMap::new(),
        };
        for key in keys {
            let Some(list) = self.instance_effects.get(&key).cloned() else { continue };
            for (i, effect) in list.iter().enumerate() {
                let Some(instance) = self.instances.get(&key) else { continue };
                let state_names: Vec<String> =
                    instance.state.iter().map(|(n, _)| n.clone()).collect();
                let stale = match wake {
                    Wake::Mounted(_) => true,
                    // A document signal, not a state name that happens to be
                    // spelled the same: the effect read its own, not the
                    // document's.
                    // Or one of its own computeds the change moved.
                    Wake::Signals(changed, computeds) => effect.deps.iter().any(|d| {
                        (changed.contains(d)
                            && !state_names.contains(d)
                            && last.get(d).is_none_or(|by| by.iter().any(|(k, j)| *k != key || *j != i)))
                            || computeds.get(&key).is_some_and(|m| m.contains(d))
                    }),
                    Wake::Own(_, names) => effect.unsettled || effect.deps.iter().any(|d| names.contains(d)),
                };
                if !stale {
                    continue;
                }
                let mut locals = instance.state.clone();
                locals.extend(instance.props.iter().cloned());
                // An `async fn` the effect starts is this instance's. What
                // was started before it is set aside for its own owner, so
                // neither is filed under whoever happens to claim next: a
                // task nobody owns is never resumed, and one filed under the
                // wrong instance goes on in its scope (UD-012).
                let earlier = self.engine.take_started_tasks();
                let faults_before = rux_script::faults();
                let (after, wrote, mut reads) =
                    self.engine.run_scoped_effect(&effect.body, &locals);
                let failed = rux_script::faults() != faults_before;
                self.attribute_fault(Some(&key), None, faults_before);
                let started = self.engine.take_started_tasks();
                self.own_tasks(started, Some(&key));
                self.engine.put_back_started_tasks(earlier);
                // Of the names in scope, the instance's own state and its
                // props can move under it. A prop is kept: the caller's
                // expression need not be a signal the effect read as well
                // (`:asset="files[open].id"`), and `note_moved_props` wakes
                // the effect by the prop's name (Mava's MS-041).
                let prop_names: Vec<String> = self
                    .instances
                    .get(&key)
                    .map(|i| i.props.iter().map(|(n, _)| n.clone()).collect())
                    .unwrap_or_default();
                reads.retain(|n| self.engine.declares(n) || state_names.contains(n) || prop_names.contains(n));
                let mut own_writes = HashSet::new();
                if let Some(instance) = self.instances.get_mut(&key) {
                    for (name, value) in after {
                        if !state_names.contains(&name) {
                            continue;
                        }
                        if let Some(slot) = instance.state.iter_mut().find(|(n, _)| *n == name) {
                            if slot.1 != value {
                                slot.1 = value;
                                moved.push((key.clone(), name.clone()));
                                own_writes.insert(name);
                            }
                        }
                    }
                }
                // An effect is never woken by its own writes. What it wrote
                // without reading is already left out (see
                // `Engine::run_scoped_effect`); its own state's writes are
                // left out here.
                reads.retain(|n| !own_writes.contains(n));
                for n in &wrote {
                    self.instance_effect_writers.entry(n.clone()).or_default().push((key.clone(), i));
                }
                if let Some(list) = self.instance_effects.get_mut(&key) {
                    if let Some(slot) = list.get_mut(i) {
                        slot.deps = reads;
                        slot.unsettled = failed;
                    }
                }
                writes.extend(wrote);
            }
        }
        (writes, moved)
    }

    /// Re-run the effects of one instance that read state of its own which
    /// just moved, and any of its effects that read what those then wrote,
    /// as far as the same eight rounds a document effect gets. Returns the
    /// document signals they wrote.
    fn run_own_effects(&mut self, key: &str, moved: HashSet<String>) -> HashSet<String> {
        const MAX_EFFECT_ROUNDS: u32 = 8;
        let mut writes = HashSet::new();
        let mut moved = moved;
        for _ in 0..MAX_EFFECT_ROUNDS {
            if moved.is_empty() {
                return writes;
            }
            let (wrote, again) = self.run_instance_effects(Wake::Own(key, &moved));
            writes.extend(wrote);
            moved = again.into_iter().map(|(_, n)| n).collect();
            if !moved.is_empty() {
                moved.extend(self.refresh_own_computeds(key));
            }
        }
        if !moved.is_empty() {
            let mut names: Vec<&str> = moved.iter().map(String::as_str).collect();
            names.sort_unstable();
            rux_style::warn_stylesheet(format!(
                "a component's `effect` keeps re-triggering itself (still writing {names:?} after \
                 {MAX_EFFECT_ROUNDS} rounds); it was stopped. An effect must not write state it \
                 also reads."
            ));
            self.diagnostics.warnings.extend(collect_warnings());
        }
        writes
    }

    /// Take the timer starts and cancels a script just asked for, attributing
    /// any new interval to the instance whose handler asked.
    ///
    /// Ownership by instance is the rule that makes an interval safe: a timer
    /// outliving the component that started it would go on running a body
    /// against state nobody can see, which is the shape of every leak this kind
    /// of API has ever had.
    /// Give started tasks to `instance`, which ran the code that started
    /// them, so each goes on in its scope.
    fn own_tasks(&mut self, started: Vec<u64>, instance: Option<&str>) {
        let gone = self.is_gone(instance);
        let catcher = self.last_catcher.take();
        let rows = std::mem::take(&mut self.last_rows);
        let mut orphans = Vec::new();
        for id in started {
            // A module's function writes only the module's state, which lives
            // as long as the document: so does the task.
            let owner = if self.engine.task_is_a_modules(id) { None } else { instance.map(str::to_string) };
            // The run that started it failed its `<boundary>`, and the build
            // that showed the fallback threw the instance away before this
            // ran: nobody is left to go on in.
            if gone && owner.is_some() {
                orphans.push(id);
                continue;
            }
            if let Some(catcher) = &catcher {
                self.task_catchers.insert(id, catcher.clone());
            }
            if !rows.is_empty() {
                self.task_rows.insert(id, rows.clone());
            }
            self.tasks.push((id, owner));
        }
        if !orphans.is_empty() {
            self.engine.drop_tasks(&orphans);
        }
    }

    /// `instance` names a component that is no longer in the tree: the run
    /// that is being finished up failed its boundary, or removed it some other
    /// way, and the build that followed threw it away.
    fn is_gone(&self, instance: Option<&str>) -> bool {
        instance.is_some_and(|k| !self.instances.contains_key(k))
    }

    fn apply_timer_requests(&mut self, instance: Option<&str>) {
        // Tasks an `async fn` call started go the same way: to whoever ran
        // the code that started them. See `docs/07-script.md`, "Async".
        let started = self.engine.take_started_tasks();
        self.own_tasks(started, instance);
        // The script `fn`s native calls were just given are the engine's now.
        self.engine.claim_callbacks();
        // And any the code just ran cancelled are gone.
        let engine = &self.engine;
        self.tasks.retain(|(id, _)| engine.has_task(*id));
        self.task_catchers.retain(|id, _| engine.has_task(*id));
        self.task_rows.retain(|id, _| engine.has_task(*id));
        self.report_task_failures();
        let gone = self.is_gone(instance);
        for request in rux_script::take_timer_requests() {
            match request {
                // An interval its own run failed the instance for belongs to
                // nothing now, and would tick against a scope that is gone.
                rux_script::TimerRequest::Start { .. } if gone => {}
                rux_script::TimerRequest::Start { id, ms, body } => {
                    // A non-positive period would fire every frame forever and
                    // is more likely a mistake than an intent.
                    // `<=` rather than `!(ms > 0.0)`, which also refuses a NaN
                    // period, since a comparison against NaN is false either
                    // way and a timer that can never be due is not one.
                    if ms <= 0.0 || ms.is_nan() {
                        rux_script::warn_script(format!(
                            "setInterval({ms}) never runs: a period has to be more than 0ms"
                        ));
                        continue;
                    }
                    self.timers.push(Timer {
                        id,
                        ms,
                        body,
                        instance: instance.map(str::to_string),
                        next: None,
                    });
                }
                rux_script::TimerRequest::Cancel(id) => self.timers.retain(|t| t.id != id),
            }
        }
    }

    /// When the next interval is due, given what the clock says now.
    ///
    /// `None` means no timer is running and the window may sleep, which is the
    /// same contract the animator's `apply` returns on and the property that
    /// keeps an idle Rux app at zero frames.
    pub fn timer_deadline(&mut self, now_ms: f64) -> Option<f64> {
        let mut soonest = self.own_timer_deadline(now_ms);
        let mut keys: Vec<String> = self.remotes.keys().cloned().collect();
        keys.sort();
        for key in keys {
            let due = self.in_remote_with(&key, |child| child.timer_deadline(now_ms)).and_then(|(due, _)| due);
            soonest = match (soonest, due) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        }
        soonest
    }

    fn own_timer_deadline(&mut self, now_ms: f64) -> Option<f64> {
        let mut soonest: Option<f64> = None;
        for timer in &mut self.timers {
            // First sighting: a timer starts counting from when the clock was
            // first read, not from when the handler that made it ran, because
            // the document has no clock of its own to have read then.
            let due = *timer.next.get_or_insert(now_ms + timer.ms);
            soonest = Some(soonest.map_or(due, |s: f64| s.min(due)));
        }
        soonest
    }

    /// Run every interval that is due, and say whether anything ran.
    ///
    /// A body is dispatched exactly as a tap on the element that started it
    /// would be, in its own instance's scope, so it can move that instance's
    /// state and the document's alike.
    pub fn fire_timers(&mut self, now_ms: f64) -> bool {
        let own = self.fire_own_timers(now_ms);
        self.each_remote(|child| child.fire_timers(now_ms)) | own
    }

    fn fire_own_timers(&mut self, now_ms: f64) -> bool {
        // A timer whose clock has never been read starts counting from here, so
        // firing without having asked for the deadline first cannot silently
        // never run. It is still not due until a full period has passed.
        for timer in &mut self.timers {
            timer.next.get_or_insert(now_ms + timer.ms);
        }
        let due: Vec<(f64, String, Option<String>)> = self
            .timers
            .iter()
            .filter(|t| t.next.map(|n| n <= now_ms).unwrap_or(false))
            .map(|t| (t.id, t.body.clone(), t.instance.clone()))
            .collect();
        if due.is_empty() {
            return false;
        }
        // Rescheduled from now rather than from when it was due, so a window
        // that was asleep or a machine that stalled does not wake up owing a
        // burst of catch-up runs.
        for timer in &mut self.timers {
            if timer.next.map(|n| n <= now_ms).unwrap_or(false) {
                timer.next = Some(now_ms + timer.ms);
            }
        }
        let mut ran = false;
        for (id, body, instance) in due {
            // Cancelled by an earlier body in this same batch: `clearInterval`
            // has to win, or a timer could clear itself and still run.
            if !self.timers.iter().any(|t| t.id == id) {
                continue;
            }
            ran |= self.apply_handler_in(&body, instance.as_deref());
        }
        ran
    }

    /// Read the size of every network image that has come since this last
    /// asked, so its box takes the picture's size. Says whether any came, and
    /// so whether to lay out and paint again. The shell calls this when it
    /// wakes, as for an answer.
    pub fn take_arrived_images(&mut self) -> bool {
        if !remote::take_arrived() {
            return false;
        }
        self.read_arrived_images();
        true
    }

    /// [`Document::take_arrived_images`] once the answer is known to be
    /// there: the pictures of this document's tree, then of every document
    /// shown in it, whose own trees are what the page copies.
    fn read_arrived_images(&mut self) {
        fn walk(node: &mut LayoutNode) {
            let asked = |i: &&mut rux_layout::ImageContent| remote::peek(&i.src).is_some();
            if let Some(img) = node.image.as_mut().filter(|i| remote::is_remote(&i.src) && i.intrinsic == (0.0, 0.0)).filter(asked) {
                if let Some((w, h)) = image_bytes(&img.src).ok().and_then(|bytes| picture_size(&bytes).ok()) {
                    img.intrinsic = (w, h);
                }
            }
            for child in &mut node.children {
                walk(child);
            }
        }
        walk(self.root.get_mut());
        self.each_remote(|child| {
            child.read_arrived_images();
            true
        });
    }

    /// Go on with every waiting `async fn` whose answer has come, each in the
    /// scope of whoever started it, as a tap there would run. Says whether
    /// anything ran. The shell calls this when a host answer wakes it.
    pub fn settle_tasks(&mut self) -> bool {
        let own = self.settle_own_tasks();
        self.each_remote(|child| child.settle_tasks()) | own
    }

    fn settle_own_tasks(&mut self) -> bool {
        let ready = self.engine.collect_answers();
        let mut ran = false;
        for id in ready {
            let Some(owner) = self.tasks.iter().find(|(t, _)| *t == id).map(|(_, o)| o.clone()) else {
                continue;
            };
            let _ = rux_script::take_emissions();
            let _ = rux_script::take_navigations();
            let _ = rux_script::take_close_request();
            let _ = rux_script::take_element_actions();
            // A task that went on ran, whether or not it changed anything:
            // one that failed has a report to show.
            ran = true;
            self.dispatch(Run::Task(id), owner.as_deref(), 0, None);
            self.collect_prints();
            let acted = self.apply_element_actions();
            self.apply_timer_requests(owner.as_deref());
            ran |= self.apply_navigations() || acted;
        }
        let engine = &self.engine;
        self.tasks.retain(|(id, _)| engine.has_task(*id));
        self.task_catchers.retain(|id, _| engine.has_task(*id));
        self.task_rows.retain(|id, _| engine.has_task(*id));
        self.report_task_failures();
        self.diagnostics.warnings.extend(collect_warnings());
        ran
    }

    /// Native code calls back the script `fn` it was given as `handle` (see
    /// [`rux_script::native::Callback`]): run it as a handler runs, here in
    /// the document that gave it. Says whether the document changed. A handle
    /// that is not a callback, or one of another document's, does nothing.
    pub fn run_callback(&mut self, handle: &rux_native::Handle) -> bool {
        let Some(id) = rux_script::native::callback_id(handle) else { return false };
        let _ = rux_script::take_emissions();
        let _ = rux_script::take_navigations();
        let _ = rux_script::take_close_request();
        let _ = rux_script::take_element_actions();
        let changed = self.dispatch(Run::Callback(id), None, 0, None);
        self.collect_prints();
        let acted = self.apply_element_actions();
        self.apply_timer_requests(None);
        let moved = self.apply_navigations() || acted;
        self.diagnostics.warnings.extend(collect_warnings());
        changed || moved
    }

    /// Whether any `async fn` is waiting for an answer.
    pub fn has_waiting_tasks(&self) -> bool {
        !self.tasks.is_empty()
    }

    /// Report the `async fn`s that failed with nothing to catch the error,
    /// as a failing handler is reported, at the file line where one is known.
    fn report_task_failures(&mut self) {
        let (start, own) = self.script_lines;
        for f in self.engine.take_task_failures() {
            // A component's or a module's own function: its file, its line.
            if let Some((path, first)) = f.unit.as_ref().and_then(|u| self.unit_lines.get(u)) {
                let line = f.line.map(|l| l + first - 1);
                rux_script::in_file(Some(path.clone()), || {
                    rux_script::located(line, || rux_script::warn_script(f.message.clone()))
                });
                continue;
            }
            let line = f.line.filter(|l| *l <= own).map(|l| l + start - 1);
            rux_script::located(line, || rux_script::warn_script(f.message.clone()));
        }
    }

    /// Run the `mounted` and `unmounted` bodies of every component instance the
    /// builds since the last drain created or dropped.
    ///
    /// A loop rather than a single pass: a `mounted` body that writes a signal
    /// rebuilds, and that rebuild can open an `r-if` over another component,
    /// which mounts in turn. Bounded on the same terms as an event chain, since
    /// two components whose hooks mount each other would otherwise not stop.
    ///
    /// **Unmounts run before mounts.** When an `r-if` swaps one component for
    /// another in a single build, the leaver's `unmounted` is what saves the
    /// state the arriver's `mounted` may read, and the other order hands the
    /// arriver the value from before the swap.
    fn settle_lifecycle(&mut self, depth: usize) {
        const MAX_LIFECYCLE_ROUNDS: usize = 8;
        // The bodies below rebuild, and a rebuild drains again. Re-entering here
        // would run the same hooks twice; the loop this call is already inside
        // will pick up whatever those rebuilds produced.
        if self.settling {
            return;
        }
        self.settling = true;
        let mut round = 0;
        loop {
            let (mounts, unmounts) = rux_style::take_lifecycle();
            if mounts.is_empty() && unmounts.is_empty() {
                break;
            }
            round += 1;
            if round > MAX_LIFECYCLE_ROUNDS {
                rux_script::warn_script(format!(
                    "component lifecycle hooks are still mounting things after \
                     {MAX_LIFECYCLE_ROUNDS} rounds and have been stopped; a `mounted` block is \
                     probably writing a signal that mounts another component"
                ));
                break;
            }

            let mut writes: HashSet<String> = HashSet::new();
            for gone in unmounts {
                // Never announced as mounted, so it is not announced as
                // unmounted either: it came and went inside one drain and never
                // reached the screen the hooks are about.
                // Whatever it had ticking goes with it. This is the guarantee
                // that makes an interval inside a component safe to write at
                // all: it cannot outlive the state it was written against.
                self.timers.retain(|t| t.instance.as_deref() != Some(gone.key.as_str()));
                // And every `async fn` it started: stopped at the `await` it
                // waits at, so a late answer never writes into a component
                // that is gone.
                let owned: Vec<u64> = self
                    .tasks
                    .iter()
                    .filter(|(_, o)| o.as_deref() == Some(gone.key.as_str()))
                    .map(|(id, _)| *id)
                    .collect();
                if !owned.is_empty() {
                    self.engine.drop_tasks(&owned);
                    self.tasks.retain(|(id, _)| !owned.contains(id));
                }
                // Its computeds and effects go too. An effect left behind would
                // still be woken by a document signal and would run against a
                // scope that no longer exists.
                self.instance_computeds.remove(&gone.key);
                self.instance_effects.remove(&gone.key);
                if !self.mounted_instances.remove(&gone.key) {
                    continue;
                }
                let bodies = self
                    .component_hooks
                    .get(&gone.tag)
                    .map(|h| h.unmounted.clone())
                    .unwrap_or_default();
                let resolver = self.element_resolver();
                for body in bodies {
                    // Run in the dead instance's own scope. What it writes to
                    // its own names goes nowhere, which is correct: the instance
                    // is gone. What it writes to a document signal is the point.
                    let resolver = resolver.clone();
                    let (_, changed) = rux_script::with_elements(resolver, || {
                        self.engine.run_scoped_handler(&body, &gone.locals)
                    });
                    for (event, _) in rux_script::take_emissions() {
                        rux_script::warn_script(format!(
                            "`emit(\"{event}\")` from `unmounted` has nobody to receive it: the \
                             instance is already gone, and so is the caller's listener"
                        ));
                    }
                    writes.extend(changed);
                    // An `unmounted` body may clear a timer, which is
                    // redundant (the instance's timers were just taken) and
                    // harmless. Starting one is neither: there is no instance
                    // left to own it, so it would tick forever against a scope
                    // that no longer exists.
                    let orphans = self.engine.take_started_tasks();
                    if !orphans.is_empty() {
                        self.engine.drop_tasks(&orphans);
                        rux_script::warn_script(
                            "an `async fn` started in `unmounted` was stopped at its first `await`: the \
                             instance it would belong to is already gone",
                        );
                    }
                    for request in rux_script::take_timer_requests() {
                        if let rux_script::TimerRequest::Start { ms, .. } = request {
                            rux_script::warn_script(format!(
                                "setInterval({ms}) in `unmounted` never runs: the instance it \
                                 would belong to is already gone"
                            ));
                        }
                    }
                }
            }

            // One rebuild for all the instances below that came with
            // computeds or effects, not one each: a tab that opens with a
            // dozen fields, each with an effect, rebuilt the whole document a
            // dozen times (MS-050). Taken before the first `mounted` body
            // that runs, so a body still sees the values its own instance
            // and those before it settled, and at the end of the round.
            let mut stale = false;
            for fresh in mounts {
                // Gone again already: a later build in this same drain pruned
                // it. Running its body now would run it in the document's scope,
                // because there is no instance left to scope it to, and every
                // name it mentions would be undefined.
                if !self.instances.contains_key(&fresh.key) {
                    continue;
                }
                self.mounted_instances.insert(fresh.key.clone());
                // What the build drew it with, to patch what its computeds
                // and effects move below.
                let drawn = self.instances.get(&fresh.key).map(|i| i.state.clone());
                // The instance gets its own copies, with their own dependency
                // sets, before any hook runs: a `mounted` body reading a
                // computed should see the value, not the initial `let`.
                if let Some(list) = self.component_computeds.get(&fresh.tag) {
                    self.instance_computeds.insert(fresh.key.clone(), list.clone());
                }
                if let Some(list) = self.component_effects.get(&fresh.tag) {
                    self.instance_effects.insert(fresh.key.clone(), list.clone());
                }
                // Establish both, which is also how each finds out what it
                // reads: a subscription comes from having read something.
                self.refresh_own_computeds(&fresh.key);
                // This instance's alone: the others established theirs when
                // they mounted, and running them again for every later mount
                // ran a side effect once per sibling.
                let (mut effect_writes, own) = self.run_instance_effects(Wake::Mounted(&fresh.key));
                let mut own: HashSet<String> = own.into_iter().map(|(_, n)| n).collect();
                if !own.is_empty() {
                    own.extend(self.refresh_own_computeds(&fresh.key));
                    effect_writes.extend(self.run_own_effects(&fresh.key, own));
                }
                if !effect_writes.is_empty() {
                    self.apply_change_depth(&effect_writes, depth as u32 + 1);
                }
                // Both wrote into instance state *after* the build that will be
                // painted, so the tree still holds the placeholder a computed
                // starts as and whatever an effect replaced. Rebuilt below,
                // once for the round and before the frame is presented, so
                // this is invisible rather than a flash of the wrong value.
                // What moved in its own state is patched where it is read, as
                // a handler's write to it is, and only what cannot be patched
                // waits for the rebuild: selecting on Mava's Styles tab mounts
                // fields whose effects rebuilt the whole window, 30% of the
                // selection.
                if self.instance_computeds.contains_key(&fresh.key)
                    || self.instance_effects.contains_key(&fresh.key)
                {
                    let moved = match (&drawn, self.instances.get(&fresh.key)) {
                        (Some(was), Some(now)) => now.state != *was,
                        _ => false,
                    };
                    if moved {
                        if self.patch_instance(&fresh.key, drawn.as_deref().unwrap_or_default()) {
                            self.wake_for_props_nested();
                        } else {
                            stale = true;
                        }
                    }
                }
                let bodies = self
                    .component_hooks
                    .get(&fresh.tag)
                    .map(|h| h.mounted.clone())
                    .unwrap_or_default();
                if stale && !bodies.is_empty() {
                    stale = false;
                    self.rebuild();
                }
                for body in bodies {
                    // The instance is still live, so this is an ordinary handler
                    // run in its scope: state written back, emissions delivered
                    // to the caller, changes applied. A hook is only special in
                    // *when* it runs.
                    self.dispatch_handler(&body.into(), Some(&fresh.key), depth + 1, None);
                    // `mounted` is where an interval is most naturally started,
                    // and it belongs to the instance that started it.
                    self.apply_timer_requests(Some(&fresh.key));
                }
            }
            if stale {
                self.rebuild();
            }

            if !writes.is_empty() {
                // `unmounted` writes ride the same change-depth guard an effect's
                // do; the round counter above is what bounds the mounting.
                self.apply_change_depth(&writes, depth as u32 + 1);
            }
            // Whatever the bodies asked of an element, on the same terms a
            // handler gets: queued here, delivered by the shell against the next
            // laid-out frame.
            let _ = self.apply_element_actions();
        }
        self.settling = false;
    }

    /// Run the document's `unmounted` bodies.
    ///
    /// Called when this document stops being the one on screen: the window is
    /// closing, or a hot-reload is about to replace it. Nothing is done with
    /// what the bodies write, because there is no longer a tree for a write to
    /// reach; the point of the hook is the side effect (`host::save(…)`), not
    /// the state.
    ///
    /// Safe to call more than once: the bodies are taken, so a second call runs
    /// nothing. A document torn down twice, once by a reload and once by the
    /// window closing, must not save twice.
    pub fn unmount(&mut self) {
        // Nothing may keep ticking against a document that is going away, and
        // the hook bodies below run last precisely so a save sees final state.
        self.timers.clear();
        let ids: Vec<u64> = self.tasks.drain(..).map(|(id, _)| id).collect();
        self.engine.drop_tasks(&ids);
        let bodies = std::mem::take(&mut self.hooks.unmounted);
        for body in bodies {
            let _ = self.engine.run_effect_tracked(&body);
        }
        self.diagnostics.warnings.extend(collect_warnings());
    }

    /// Whether a script called `close()` since the shell last asked. The
    /// shell closes the app without asking `@close` again: the app has already
    /// decided, which is the point of calling it.
    pub fn take_close(&mut self) -> bool {
        std::mem::take(&mut self.close_asked)
    }

    /// The person asked to close the app: run the `@close` on the document's
    /// `<screen>` and say whether it may close. **`false` keeps it open**, as a
    /// route guard's `false` refuses; anything else, and no `@close` at all,
    /// lets it close.
    ///
    /// **A `@close` that fails lets the app close**, the opposite of a guard.
    /// A guard that cannot answer refuses because letting someone into a page
    /// is the risk; here the risk is a window nobody can get rid of, which is
    /// worse than losing what a broken handler meant to protect. It is
    /// reported either way.
    ///
    /// What the handler writes is applied as a tap's would be, so the dialog it
    /// opens is on the next frame. A `close()` inside it lets it close.
    pub fn ask_close(&mut self) -> bool {
        let Some(src) = self.close_handler() else { return true };
        let _ = rux_script::take_emissions();
        let _ = rux_script::take_navigations();
        let _ = rux_script::take_close_request();
        let _ = rux_script::take_element_actions();
        let resolver = self.element_resolver();
        let (answer, changed) =
            rux_script::with_elements(resolver, || self.engine.run_handler_answer_in(&src, &[]));
        if answer.is_none() {
            rux_script::warn_script(format!(
                "`@close=\"{}\"` failed, so the app was let close; a `@close` that cannot answer                  must not leave a window nobody can close",
                src.trim()
            ));
        }
        if !changed.is_empty() {
            self.apply_change(&changed);
        }
        self.collect_prints();
        let _ = self.apply_element_actions();
        let tasks_before = self.tasks.len();
        self.apply_timer_requests(None);
        let started = self.tasks.len() > tasks_before;
        let _ = self.apply_navigations();
        let close = self.take_close() || !matches!(answer, Some(Value::Bool(false)));
        // An `async fn` cannot answer in time to refuse: by the time it could,
        // the app is gone, and so is the task, at its first `await`.
        if close && started {
            rux_script::warn_script(format!(
                "`@close=\"{}\"` started an `async fn` and let the app close, so it was stopped at                  its first `await`. To save before closing, answer `false`, await the save, then                  call `close()`",
                src.trim()
            ));
        }
        self.diagnostics.warnings.extend(collect_warnings());
        close
    }

    /// Run a `@key` body, in `instance`'s scope when it was written in a
    /// component, handed `event`. Says whether it answered `false`, which
    /// stops the key there: no handler further out, and none of the shell's
    /// own handling. Everything else it does is a tap's: writes applied,
    /// emits delivered, navigations and `close()` taken.
    pub fn dispatch_key(&mut self, body: impl Into<Handler>, instance: Option<&str>, event: &Value) -> bool {
        let body = body.into();
        if let Some((key, inner, inner_instance)) = Self::remote_route(body.src(), instance) {
            let (key, inner) = (key.to_string(), body.with_src(inner));
            return self
                .in_remote_with(&key, |child| child.dispatch_key(inner, inner_instance, event))
                .is_some_and(|(answered_false, _)| answered_false);
        }
        let _ = rux_script::take_answered_false();
        let wrapped = body.with_src(format!("{}({{ {} }})", rux_script::ANSWER_FN, body.src()));
        let changes = |doc: &Self| doc.held.as_ref().map_or(0, |h| h.changes);
        let before = changes(self);
        let _ = self.apply_handler_event_in(&wrapped, instance, Some(event));
        let answered_false = rux_script::take_answered_false();
        // What a `@key` changes does not wait, though the key it came with may
        // go on to type: it can close the field, or move what is in it.
        if changes(self) > before {
            self.flush_held();
        }
        answered_false
    }

    /// Whether Rust has set a signal since [`Document::refresh_native_signals`]
    /// last looked: a load and a compare, for deciding whether a frame is due.
    pub fn native_signals_moved(&self) -> bool {
        rux_native::signal_epoch() != self.native_epoch
            || self.engine.stores_moved()
            || self.remotes.values().any(|v| matches!(&v.state, remote_view::State::Shown(child, _) if child.native_signals_moved()))
    }

    /// Native code set a [`rux_native::Signal`]: give the document what each
    /// one it reads holds now, and update whatever read one that moved, as an
    /// answer to an `await` would. Says whether anything moved. Cheap when
    /// nothing did: the signals are only read when one was set since the last
    /// look.
    pub fn refresh_native_signals(&mut self) -> bool {
        let own = self.refresh_own_native_signals();
        let moved: Vec<String> = self
            .remotes
            .iter()
            .filter(|(_, v)| matches!(&v.state, remote_view::State::Shown(child, _) if child.native_signals_moved()))
            .map(|(k, _)| k.clone())
            .collect();
        let mut ran = false;
        for key in moved {
            ran |= self.in_remote(&key, |child| child.refresh_native_signals());
        }
        ran | own
    }

    fn refresh_own_native_signals(&mut self) -> bool {
        let epoch = rux_native::signal_epoch();
        let native_moved = epoch != self.native_epoch;
        if !native_moved && !self.engine.stores_moved() {
            return false;
        }
        self.native_epoch = epoch;
        let mut moved = if native_moved { self.engine.provide_native_signals() } else { HashSet::new() };
        // What another document changed in a store, as if Rust had set it.
        moved.extend(self.engine.adopt_stores());
        if moved.is_empty() {
            return false;
        }
        self.apply_change(&moved);
        // **Claimed, as after a handler**: an `async fn` an effect started on
        // what Rust pushed was never taken into the tasks the answers are
        // matched against, so it never came back from its `await` (Tracer's
        // AW-029). Those started on load were claimed by the load.
        self.apply_timer_requests(None);
        self.diagnostics.warnings.extend(collect_warnings());
        true
    }

    /// Whether the document's `<screen>` has a `@close`.
    pub fn has_close_handler(&self) -> bool {
        self.close_handler().is_some()
    }

    /// The `@close` written on the document's own `<screen>`, if any. Read
    /// from the template each time, so a hot reload that adds or removes one
    /// is honoured at once.
    fn close_handler(&self) -> Option<String> {
        let root = &self.sfc.template;
        (root.tag == "screen")
            .then(|| root.attr("@close"))
            .flatten()
            .map(str::to_string)
            .filter(|s| !s.trim().is_empty())
    }

    /// The app is closing for good: run every live component's `unmounted`,
    /// deepest first, then the document's own (see [`Document::unmount`]).
    /// A window closed by the person, `close()`, Android's Back off the last
    /// page, and a hot reload about to replace the document all come here.
    ///
    /// What the bodies write goes nowhere, since nothing will be drawn again;
    /// what they are for is the side effect, a save. An `async fn` started in
    /// one is stopped at its first `await`, as it is for any instance that has
    /// gone: a save that has to wait belongs in `@close`, before `close()`.
    pub fn shut_down(&mut self) {
        self.close_remotes();
        let mut keys: Vec<String> = self.mounted_instances.drain().collect();
        // A key is a template path, a step per level, so more steps is deeper.
        keys.sort_by(|a, b| b.matches('.').count().cmp(&a.matches('.').count()).then_with(|| a.cmp(b)));
        let resolver = self.element_resolver();
        for key in keys {
            let Some(instance) = self.instances.get(&key) else { continue };
            let mut locals = instance.state.clone();
            locals.extend(instance.props.iter().cloned());
            let bodies = self.component_hooks.get(&instance.tag).map(|h| h.unmounted.clone()).unwrap_or_default();
            for body in bodies {
                let resolver = resolver.clone();
                let _ = rux_script::with_elements(resolver, || self.engine.run_scoped_handler(&body, &locals));
                let _ = rux_script::take_emissions();
                let _ = rux_script::take_timer_requests();
                let orphans = self.engine.take_started_tasks();
                self.engine.drop_tasks(&orphans);
            }
        }
        self.unmount();
        // What the bodies printed, for a hot reload's overlay and for a test.
        self.collect_prints();
    }

    /// Bring the computeds up to date, adding any that actually changed to
    /// `changed` so the bindings reading them are patched too.
    ///
    /// One pass in declaration order, which is enough for a computed that reads
    /// another declared above it, and is where the ordering rule comes from: a
    /// computed may only read computeds declared before it. The alternative is
    /// iterating to a fixpoint, which turns a typo into a hang.
    fn refresh_computed(&mut self, changed: &mut HashSet<String>) {
        for i in 0..self.computeds.len() {
            let stale = !self.computeds[i].deps.is_disjoint(changed);
            if !stale {
                continue;
            }
            let (name, expr) = (self.computeds[i].name.clone(), self.computeds[i].expr.clone());
            let (moved, deps) = self.engine.recompute(&name, &expr);
            self.computeds[i].deps = deps;
            if moved {
                changed.insert(name);
            }
        }
    }

    /// Run the effects whose dependencies changed, and report what they wrote.
    ///
    /// **An effect is never woken by its own writes.** A signal changed only
    /// by the effect's own write in the round before does not wake it; one
    /// anything else changed does, though the effect also writes it, if it
    /// reads it: a drained `inbox` hears the next push (Tracer's AW-027).
    /// Until that, everything an effect wrote was dropped from what it
    /// listened to, and an effect that reads and empties a list heard only
    /// the first push.
    fn run_effects(&mut self, changed: &HashSet<String>) -> HashSet<String> {
        let mut writes = HashSet::new();
        let last = std::mem::take(&mut self.effect_writers);
        for i in 0..self.effects.len() {
            let woken = self.effects[i].deps.iter().any(|n| {
                changed.contains(n) && last.get(n).is_none_or(|by| by.iter().any(|j| *j != i))
            });
            if !woken {
                continue;
            }
            let body = self.effects[i].body.clone();
            let (reads, wrote) = self.engine.run_effect_tracked(&body);
            self.effects[i].deps = reads;
            for n in &wrote {
                self.effect_writers.entry(n.clone()).or_default().push(i);
            }
            writes.extend(wrote);
        }
        writes
    }

    fn apply_change(&mut self, changed: &HashSet<String>) {
        self.apply_change_depth(changed, 0);
    }

    /// Hold what changes from here on, or stop holding: the values move at
    /// once, and the tree waits for [`flush_held`](Self::flush_held).
    ///
    /// For the shell, around a typing key and its `@input` while more keys are
    /// waiting. Bringing the tree up to date after each made typing faster
    /// than one update lag by every update in the queue (Mava's MS-064).
    ///
    /// Held: the tree, the props it hands down, the component effects a prop
    /// or a document signal wakes, and what a build mounts and unmounts. Not
    /// held: signals, the document's computeds and effects, a component's own
    /// state with the computeds and effects that read it. A handler that reads
    /// a prop that has moved, `focus()` and its like, a navigation and a
    /// failed `<boundary>` bring the tree up to date first, and so does
    /// anything that changes the document while nothing is being held.
    ///
    /// **Not to be flushed between an edit and its `@input`**: the document
    /// does not have the text yet, and a component that copies a prop into its
    /// field's state (`effect { draft = value }`) would put the old one back.
    /// [`hold_typing_in`](Self::hold_typing_in) sees to what would need it.
    pub fn hold_updates(&mut self, on: bool) {
        self.holding = on;
    }

    /// Start holding for a key about to be typed in this field, whose `@input`
    /// is `on_input`, and say whether it is held.
    ///
    /// What that `@input` could read out of date is brought up to date here,
    /// before the edit, since between the two is too late.
    pub fn hold_typing_in(
        &mut self,
        model: &str,
        row: Option<&str>,
        instance: Option<&str>,
        on_input: Option<&Handler>,
    ) -> bool {
        self.holding = self.holds_typing_in(model, row, instance);
        if !self.holding {
            self.flush_held();
            return false;
        }
        if let (Some(key), Some(body)) = (instance, on_input) {
            if self.held.is_some() && self.input_reads_stale(key, body.src(), 0) {
                self.flush_held();
            }
        }
        true
    }

    /// Whether `src` in instance `key`, or a listener it can reach by an
    /// `emit`, may read what is held out of date. Which events it emits is not
    /// worked out: any listener counts.
    fn input_reads_stale(&mut self, key: &str, src: &str, depth: usize) -> bool {
        if depth > 8 || self.reads_stale_prop(key, src) {
            return true;
        }
        let Some(entry) = self.instances.get(key) else { return false };
        let bodies: Vec<Handler> = entry.listeners.iter().map(|(_, body)| body.clone()).collect();
        if bodies.iter().any(rux_style::handler_in_row) {
            return true;
        }
        // The document has no props, and its signals are never behind.
        let Some(caller) = entry.caller.clone() else { return false };
        bodies.iter().any(|b| self.input_reads_stale(&caller, b.src(), depth + 1))
    }

    /// Whether typing in this field may be held. Not in a field written in an
    /// `r-for`: its value is read through a copy of its row, and the row is
    /// written into its handlers, both as the tree last had them. A component
    /// in a row is its own scope, and a field in it may be.
    fn holds_typing_in(&self, model: &str, row: Option<&str>, instance: Option<&str>) -> bool {
        let own = match instance {
            None => 0,
            Some(key) => match self.instances.get(key) {
                Some(entry) => entry.state.len() + entry.props.len(),
                None => return false,
            },
        };
        self.registry
            .value
            .iter()
            .find(|b| b.model == model && b.row.as_deref() == row && b.instance.as_deref() == instance)
            .is_some_and(|b| b.locals.len() <= own)
    }

    /// Whether the tree is behind the values. See
    /// [`hold_updates`](Self::hold_updates).
    pub fn has_held_update(&self) -> bool {
        self.held.is_some()
    }

    /// Bring the tree up to date with everything held, in one update, and run
    /// the component effects and hooks that waited for it. Says whether there
    /// was anything.
    pub fn flush_held(&mut self) -> bool {
        let Some(held) = self.held.take() else { return false };
        let holding = std::mem::replace(&mut self.holding, false);
        self.effect_writers.clear();
        self.instance_effect_writers.clear();
        self.show_change(&held.changed, &held.computeds, &held.before, false, 0);
        self.holding = holding;
        // The caret was placed while the field still showed the text from
        // before the held keys, so it was cut to that length.
        let real = self.focused_shown();
        apply_focus(self.root.get_mut(), self.focus.as_ref(), real.as_ref());
        true
    }

    /// The values' half of [`apply_change_depth`](Self::apply_change_depth),
    /// while updates are held.
    fn hold_change(&mut self, changed: &HashSet<String>, depth: u32) {
        let mut changed = changed.clone();
        self.refresh_computed(&mut changed);
        let mut held = self.held.take().unwrap_or_default();
        // The state each was drawn with, before its computeds move.
        for key in self.instance_computeds.keys() {
            if !held.before.iter().any(|(k, _)| k == key) {
                if let Some(entry) = self.instances.get(key) {
                    held.before.push((key.clone(), entry.state.clone()));
                }
            }
        }
        for (key, names) in self.refresh_instance_computeds(Some(&changed)) {
            self.refresh_field_scopes(&key);
            held.computeds.entry(key).or_default().extend(names);
        }
        held.changed.extend(changed.iter().cloned());
        held.changes += 1;
        self.held = Some(held);
        let writes = self.run_effects(&changed);
        if writes.is_empty() {
            return;
        }
        if depth + 1 >= MAX_EFFECT_ROUNDS {
            self.warn_effect_loop(&writes);
            return;
        }
        self.hold_change(&writes, depth + 1);
    }

    /// Hold what moved in instance `key`'s state, from `before`.
    fn hold_instance(&mut self, key: &str, before: &[(String, rux_reactive::Value)]) {
        self.refresh_field_scopes(key);
        let held = self.held.get_or_insert_with(Held::default);
        held.changes += 1;
        if !held.before.iter().any(|(k, _)| k == key) {
            held.before.push((key.to_string(), before.to_vec()));
        }
    }

    /// Whether `src`, about to run in instance `key` while updates are held,
    /// may read a prop that has moved since the tree handed it down. Errs on
    /// the side of yes.
    fn reads_stale_prop(&mut self, key: &str, src: &str) -> bool {
        let Some(tag) = self.instances.get(key).map(|i| i.tag.clone()) else { return false };
        if !self.prop_names.contains_key(&tag) {
            // From the declarations, not from what this instance was given: one
            // left out now may be given by the change being held.
            let names = self.components.get(&tag).map_or_else(Vec::new, |sfc| {
                let (_, declared, _) = extract_props(&sfc.script_written, false);
                let props: Vec<String> = declared.iter().map(|p| p.name.clone()).collect();
                let computeds: Vec<(String, String)> = self
                    .component_computeds
                    .get(&tag)
                    .map(|list| list.iter().map(|c| (c.name.clone(), c.expr.clone())).collect())
                    .unwrap_or_default();
                rux_style::names_of_props(&sfc.script_written, &props, &computeds).into_iter().collect()
            });
            self.prop_names.insert(tag.clone(), names);
        }
        rux_style::names_any(src, &self.prop_names[&tag]) && self.props_moved(key, 0)
    }

    /// Whether what is held may move a prop of instance `key`.
    fn props_moved(&self, key: &str, depth: usize) -> bool {
        let Some(held) = self.held.as_ref() else { return false };
        let binding = self.registry.components.iter().find(|c| c.ctx.as_ref().is_some_and(|x| x.key() == key));
        let Some((binding, ctx)) = binding.and_then(|b| Some((b, b.ctx.as_ref()?))) else { return true };
        if depth > 64 || !binding.deps.is_disjoint(&held.changed) {
            return true;
        }
        let Some(caller) = ctx.caller() else { return ctx.scope_len() > 0 };
        let Some(entry) = self.instances.get(caller) else { return true };
        // A row's variable: what list it is from is not known here.
        if ctx.scope_len() > entry.state.len() + entry.props.len() {
            return true;
        }
        if let Some((_, was)) = held.before.iter().find(|(k, _)| k == caller) {
            let moved = |n: &String| entry.state.iter().find(|(m, _)| m == n) != was.iter().find(|(m, _)| m == n);
            if binding.deps.iter().any(moved) {
                return true;
            }
        }
        entry.props.iter().any(|(n, _)| binding.deps.contains(n)) && self.props_moved(caller, depth + 1)
    }

    /// [`apply_change`](Self::apply_change), counting how many times an effect
    /// has caused another round.
    ///
    /// An effect that writes a signal it also reads is a loop. It is stopped and
    /// reported rather than followed: a window that hangs tells you nothing,
    /// while a warning naming the effect is the whole diagnosis.
    fn apply_change_depth(&mut self, changed: &HashSet<String>, depth: u32) {
        // What was held goes first, or this change would be shown and what
        // came before it would not.
        if !self.holding {
            self.flush_held();
        }
        // A change from outside, which wakes every effect that reads it.
        if depth == 0 {
            self.effect_writers.clear();
            self.instance_effect_writers.clear();
        }
        if self.holding {
            self.hold_change(changed, depth);
            return;
        }
        let mut changed = changed.clone();
        self.refresh_computed(&mut changed);
        // An instance's own computeds are refreshed before the tree is touched,
        // for the same reason the document's are: a binding that reads one must
        // read what this change made it, not what it was.
        let before = self.instance_states();
        let computeds_moved = self.refresh_instance_computeds(Some(&changed));
        let before = if computeds_moved.is_empty() { Vec::new() } else { before };
        self.show_change(&changed, &computeds_moved, &before, true, depth);
    }

    /// Put a change in the tree and run the effects it wakes: the document
    /// signals in `changed`, and the state of the instances in `before`, which
    /// holds each as the tree shows it. `document_effects` is false when the
    /// document's own have run already.
    fn show_change(
        &mut self,
        changed: &HashSet<String>,
        computeds_moved: &HashMap<String, HashSet<String>>,
        before: &[(String, Vec<(String, rux_reactive::Value)>)],
        document_effects: bool,
        depth: u32,
    ) {
        // A patch is chosen by which document signals moved, and instance state
        // is not among them, so what a computed moved is patched on its own.
        let mut patched = self.patch(changed) && self.patch_instances(before);
        // A binding that failed while it was patched in place failed the
        // `<boundary>` it sits in (each remembers its own): that one shows its
        // fallback, which takes a build.
        if std::mem::take(&mut self.boundary_dirty) {
            patched = false;
        }
        if !patched {
            self.rebuild();
        }
        // A component given a new prop by the patch: its effects run now.
        self.wake_for_props();
        let before = self.instance_states();
        let mut writes = if document_effects { self.run_effects(changed) } else { HashSet::new() };
        let (instance_writes, own) = self.run_instance_effects(Wake::Signals(changed, computeds_moved));
        writes.extend(instance_writes);
        let instance_state_moved = !own.is_empty();
        // What those effects wrote of their own instance's state wakes that
        // instance's effects that read it, or a computed built on it.
        let mut by_instance: HashMap<String, HashSet<String>> = HashMap::new();
        for (key, name) in own {
            by_instance.entry(key).or_default().insert(name);
        }
        if !by_instance.is_empty() {
            for (key, names) in self.refresh_instance_computeds(None) {
                by_instance.entry(key).or_default().extend(names);
            }
        }
        for (key, names) in by_instance {
            writes.extend(self.run_own_effects(&key, names));
        }
        // An instance effect that wrote only its own state moved nothing the
        // change pipeline reasons about, so nothing below would put it on the
        // screen. Its computeds may derive from what it just wrote, too.
        if instance_state_moved {
            self.refresh_instance_computeds(None);
            if !self.patch_instances(&before) {
                self.rebuild();
            }
            self.wake_for_props_nested();
        }
        // An effect that failed inside a `<boundary>` has failed it.
        self.settle_boundaries();
        if !writes.is_empty() {
            if depth + 1 >= MAX_EFFECT_ROUNDS {
                self.warn_effect_loop(&writes);
                return;
            }
            self.apply_change_depth(&writes, depth + 1);
            return;
        }
        if std::env::var_os("RUX_TRACE").is_some() {
            let mut names: Vec<&str> = changed.iter().map(String::as_str).collect();
            names.sort_unstable();
            eprintln!(
                "rux: change {names:?} → {}",
                if patched { "patched in place (no rebuild)" } else { "rebuilt (structural)" }
            );
        }
    }

    /// An effect was stopped with `writes` still being written.
    fn warn_effect_loop(&mut self, writes: &HashSet<String>) {
        let mut names: Vec<&str> = writes.iter().map(String::as_str).collect();
        names.sort_unstable();
        rux_style::warn_stylesheet(format!(
            "an `effect` keeps re-triggering itself (still writing {names:?} after \
             {MAX_EFFECT_ROUNDS} rounds); it was stopped. An effect must not write a \
             signal it also reads."
        ));
        self.diagnostics.warnings.extend(collect_warnings());
    }
}

/// What a binding caught while it was evaluated inside a boundary's frame:
/// the boundary and the first failure, when there was one.
/// A stored scope given an instance's state as it is `now`. The state comes
/// first, in its own order; a row's names after it may be spelled the same and
/// are not the state's.
fn refresh_state(locals: &mut [(String, rux_reactive::Value)], now: &[(String, rux_reactive::Value)]) {
    for (slot, (name, value)) in locals.iter_mut().zip(now) {
        if slot.0 != *name {
            break;
        }
        slot.1 = value.clone();
    }
}

fn frame_end(open: bool, boundary: Option<&str>) -> Option<(String, rux_reactive::Value)> {
    if !open {
        return None;
    }
    rux_script::pop_boundary().map(|e| (boundary.unwrap_or_default().to_string(), e))
}

/// Follow a child-index path from the root to a node.
/// Whether `path` is under one of the boxes that show a remote document.
fn behind_remote(shown: &[Vec<usize>], path: &[usize]) -> bool {
    shown.iter().any(|b| path.len() > b.len() && path.starts_with(b))
}

fn node_at<'a>(root: &'a LayoutNode, path: &[usize]) -> Option<&'a LayoutNode> {
    let mut node = root;
    for &i in path {
        node = node.children.get(i)?;
    }
    Some(node)
}

/// What [`Document::check_form`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct FormReport {
    /// The form's handlers.
    pub form: rux_layout::Form,
    /// The component instance the form was written in, which is where its
    /// handlers run.
    pub instance: Option<String>,
    /// Every field's value, by `name=` or else by `r-model`, in document order.
    pub values: Vec<(String, rux_reactive::Value)>,
    /// The fields that failed their checks, in document order. Empty means the
    /// form may be submitted.
    pub failures: Vec<FormFailure>,
}

/// One field that failed its checks.
#[derive(Clone, Debug, PartialEq)]
pub struct FormFailure {
    /// The key it is sent under.
    pub name: String,
    /// What is wrong, as a sentence.
    pub message: String,
    /// `(r-model, row, instance)` when the field takes a caret, so a refused
    /// submission can put the person in it. `None` for a checkbox and the like.
    pub focus: Option<(String, Option<String>, Option<String>)>,
}

/// The fields of the form at `form_path`, in document order: each field's
/// attributes, its row, its instance and whether it takes a caret.
fn form_fields(
    node: &LayoutNode,
    form_path: &[usize],
    row: Option<String>,
    out: &mut Vec<(rux_layout::Field, Option<String>, Option<String>, bool)>,
) {
    if node.hidden || node.style.display == rux_layout::Display::None {
        return;
    }
    let row = node.key.clone().or(row);
    let field = node.field();
    if field.bind.is_some() && !field.disabled && field.form.as_deref() == Some(form_path) {
        out.push((field.clone(), row.clone(), node.instance.clone(), node.model.is_some()));
    }
    for child in &node.children {
        form_fields(child, form_path, row.clone(), out);
    }
}

/// The `r-key` of the row `path` lands inside, if any.
///
/// A splice re-applies focus to a subtree, and the subtree cannot tell you which
/// row it is in: the key is on an ancestor that the splice never looks at. This
/// walks down from the root to recover it.
/// The component instances shown in the node at `path` and inside it.
fn instances_under(root: &LayoutNode, path: &[usize]) -> HashSet<String> {
    fn walk(n: &LayoutNode, out: &mut HashSet<String>) {
        if let Some(k) = &n.instance {
            out.insert(k.clone());
        }
        for c in &n.children {
            walk(c, out);
        }
    }
    let mut out = HashSet::new();
    if let Some(n) = node_at(root, path) {
        walk(n, &mut out);
    }
    out
}

fn row_at(root: &LayoutNode, path: &[usize]) -> Option<String> {
    let mut node = root;
    let mut row = node.key.clone();
    for &i in path {
        node = node.children.get(i)?;
        if node.key.is_some() {
            row = node.key.clone();
        }
    }
    row
}

/// Whether anything in the tree is a `for=` label, which a whole build links
/// to its field across the whole tree. See `Document::reconcile_lists`.
fn has_label(node: &LayoutNode) -> bool {
    node.label_for.is_some() || node.children.iter().any(has_label)
}

/// Follow a child-index path from the root to a node, mutably.
fn node_at_mut<'a>(root: &'a mut LayoutNode, path: &[usize]) -> Option<&'a mut LayoutNode> {
    let mut node = root;
    for &i in path {
        node = node.children.get_mut(i)?;
    }
    Some(node)
}

/// Read the stylesheets a document asked for with `<style src="…">`, relative
/// to the file that asked.
///
/// A missing stylesheet is a load failure, not a warning, and deliberately the
/// same kind of failure as a missing component: both are a file naming another
/// file that is not there, and a document that silently renders unstyled looks
/// like a layout bug rather than a typo in a path. The window keeps the last
/// good tree on screen and puts the message in the overlay, so the cost of
/// being strict is a red panel and not a closed window.
///
/// Then compiles the file's own `<style>` with Tailwind when it uses a
/// Tailwind directive (see [`tailwind`]). What comes back follows the
/// includes, where the block's own rules always sat, and has no lines: the
/// CLI writes its own layout of the rules.
fn resolve_style_includes(sfc: &mut Sfc, base: &Path, file: &Path) -> Result<(), LoadError> {
    read_style_includes(sfc, base)?;
    if !tailwind::uses_directives(&sfc.style) {
        return Ok(());
    }
    let root = workspace_root(base).unwrap_or_else(|| MEDIA_BASE.with(|b| b.borrow().clone()));
    match tailwind::compile(&sfc.style, base, &root) {
        tailwind::Outcome::Compiled(css) => {
            sfc.style_includes.push(StyleInclude { path: "<style> compiled by Tailwind".to_string(), css });
            sfc.style.clear();
        }
        tailwind::Outcome::Unavailable => {}
        tailwind::Outcome::Failed(why) => {
            // On the line of the class it names, else of the first directive.
            let line = tailwind::named_in(&why)
                .and_then(|class| sfc.style.find(class))
                .or_else(|| tailwind::first_directive(&sfc.style))
                .map(|at| sfc.style_line + sfc.style[..at].matches('\n').count());
            return Err(match line {
                Some(line) => LoadError::at_line(why, line, file),
                None => LoadError { file: Some(file.to_path_buf()), ..LoadError::plain(why) },
            });
        }
    }
    Ok(())
}

fn read_style_includes(sfc: &mut Sfc, base: &Path) -> Result<(), LoadError> {
    if sfc.style_src.is_empty() {
        return Ok(());
    }
    let mut includes = Vec::with_capacity(sfc.style_src.len());
    for relative in &sfc.style_src {
        let path = base.join(relative);
        let css = source::read_text(&path).map_err(|e| {
            LoadError::plain(format!("reading stylesheet {}: {e}", path.display()))
        })?;
        includes.push(StyleInclude { path: relative.clone(), css });
    }
    sfc.style_includes = includes;
    Ok(())
}

/// Say that an include could not be resolved because there is no file to be
/// relative to. Only the browser reaches this.
fn warn_unresolvable_include(path: &str) {
    rux_style::warn_stylesheet(format!(
        "`<style src=\"{path}\">` was ignored: this document was loaded from source, \
         not from a file, so there is nothing for the path to be relative to"
    ));
}

/// A `computed name = expr;` declaration.
///
/// Kept beside the script rather than inside it because it has to be
/// *re-evaluated*, and rhai has no lazy value: the line is rewritten to a plain
/// `let` so the name becomes an ordinary signal, and the expression is kept here
/// so the runtime can run it again when something it reads changes.
#[derive(Clone, Debug)]
struct Computed {
    name: String,
    /// The type it was declared with, `computed total: float = …`, as text.
    ty: Option<String>,
    expr: String,
    /// Signals the expression read when it last ran.
    deps: HashSet<String>,
}

impl Computed {
    /// The `let` that declares it in the script rhai sees, with its annotation.
    fn declaration(&self) -> String {
        match &self.ty {
            Some(ty) => format!("let {}: {ty} = {};", self.name, self.expr),
            None => format!("let {} = {};", self.name, self.expr),
        }
    }
}

/// An `effect { … }` block: statements to run when what they read changes.
#[derive(Clone, Debug)]
struct Effect {
    body: String,
    /// Signals the body read when it last ran. Recorded per run, so an effect
    /// whose reads depend on a condition subscribes to what it actually touched.
    deps: HashSet<String>,
    /// Its last run failed, or it has not run: what it read is not known, so a
    /// move of anything its instance holds may be what it needed (Mava's
    /// MS-041: a prop absent at mount failed the first run, which read
    /// nothing, and no later prop ever woke it).
    unsettled: bool,
}

/// Pull `computed`, `effect`, `mounted` and `unmounted` declarations out of a
/// script.
///
/// Returns the script the fork should see, with every declaration taken out
/// and its lines left blank, so line numbers still match the file: a warning
/// pointing at the wrong line is worse than one pointing nowhere. Rux's parser
/// finds the declarations, so a `computed` may run over several lines and a
/// block is closed by its own `}`, not by counting braces line by line.
///
/// `computed x = expr;` becomes `let x = expr;`, which is what makes a computed
/// an ordinary signal, initialised in declaration order alongside the rest.
fn extract_reactives(script: &str) -> (String, Vec<Computed>, Vec<Effect>, Hooks) {
    use rux_syntax::ast::{Lifecycle, StmtKind};

    let mut computeds = Vec::new();
    let mut effects = Vec::new();
    let mut mounted: Vec<String> = Vec::new();
    let mut unmounted: Vec<String> = Vec::new();
    let Some(parsed) = declarations(script) else {
        return (script.to_string(), computeds, effects, Hooks { mounted, unmounted });
    };
    let mut edits = Vec::new();
    for stmt in &parsed.stmts {
        match &stmt.kind {
            StmtKind::Computed { name, ty, value } => {
                let computed = Computed {
                    name: name.name.clone(),
                    ty: ty.as_ref().map(|t| t.span.text(script).to_string()),
                    expr: value.span.text(script).to_string(),
                    deps: HashSet::new(),
                };
                // Declared, not stripped: the value has to exist before any
                // binding reads it, and being a `let` is what makes it a
                // signal the rest of the pipeline already understands. Its
                // annotation goes with it, so the fork records it as it
                // records any `let`'s.
                edits.push((stmt.span, computed.declaration()));
                computeds.push(computed);
            }
            StmtKind::Lifecycle { kind, body } => {
                let inner = &script[body.span.start as usize + 1..body.span.end as usize - 1];
                let body = inner.trim_end().to_string();
                match kind {
                    Lifecycle::Effect => effects.push(Effect { body, deps: HashSet::new(), unsettled: true }),
                    Lifecycle::Mounted => mounted.push(body),
                    Lifecycle::Unmounted => unmounted.push(body),
                }
                edits.push((stmt.span, String::new()));
            }
            _ => {}
        }
    }
    (splice(script, edits), computeds, effects, Hooks { mounted, unmounted })
}

/// Pull the `prop` declarations out of a script.
///
/// `prop label;` is a prop the caller must pass, `prop size = 16;` one it may,
/// and `prop a, b;` declares two at once. The line is blanked so the file's
/// numbering holds, or, with `defaults_as_let`, replaced by `let name =
/// default;`: that is how a component read on its own, with no caller, still
/// has a value to show for a prop that has one.
///
/// The third half is what could not be read, as (script line, sentence).
fn extract_props(
    script: &str,
    defaults_as_let: bool,
) -> (String, Vec<rux_parser::PropDecl>, Vec<(usize, String)>) {
    let mut props: Vec<rux_parser::PropDecl> = Vec::new();
    let mut problems = Vec::new();
    let Some(parsed) = declarations(script) else { return (script.to_string(), props, problems) };
    let lines = rux_syntax::LineIndex::new(script);
    let mut edits = Vec::new();
    for stmt in &parsed.stmts {
        if !matches!(stmt.kind, rux_syntax::ast::StmtKind::Prop(_)) {
            continue;
        }
        let at = lines.line_col(script, stmt.span.start as usize).0;
        let out = read_prop(stmt.span.text(script), at, defaults_as_let, &mut props, &mut problems);
        edits.push((stmt.span, out));
    }
    (splice(script, edits), props, problems)
}

/// One `prop` statement, read from its text: what it declares goes into
/// `props`, what cannot be read into `problems`, and what the script should
/// hold in its place is returned, a `let` of its default when
/// `defaults_as_let` asks for one.
fn read_prop(
    text: &str,
    at: usize,
    defaults_as_let: bool,
    props: &mut Vec<rux_parser::PropDecl>,
    problems: &mut Vec<(usize, String)>,
) -> String {
    let rest = text.trim().strip_prefix("prop").unwrap_or(text).trim();
    let rest = rest.trim_end_matches(';').trim();
    // The `=` that assigns, since a default is an expression and may
    // compare, and a type may be a function's, `(string) => bool`.
    let (names, default) = split_assignment(rest);
    let default = default.map(str::to_string);
    // Split at the commas between declarations, not the ones inside a type
    // such as `{ a: int, b: int }`.
    let names: Vec<&str> = split_top_level_commas(names);
    let mut line_out = String::new();
    if default.as_deref().is_some_and(str::is_empty) {
        problems.push((at, format!("`prop {}` has an `=` and no default after it", names.join(", "))));
    } else if default.is_some() && names.len() > 1 {
        problems.push((
            at,
            format!(
                "`prop {} = …` gives one default to {} props; declare each on its own line",
                names.join(", "),
                names.len()
            ),
        ));
    } else {
        for written in names {
            let (name, ty) = split_annotation(written);
            let bad_type = ty.map(|ty| match rux_script::types::parse_type(ty) {
                Ok(_) => None,
                Err(_) if ty.is_empty() => Some(format!("`prop {name}:` has no type after the `:`")),
                Err(e) => Some(format!("`prop {written}`: {}", e.message)),
            });
            if let Some(Some(problem)) = bad_type {
                problems.push((at, problem));
            } else if name.contains('-') && is_identifier(&name.replace('-', "_")) {
                problems.push((
                    at,
                    format!(
                        "`prop {name}` cannot be read by script: `-` is minus there. Declare \
                         `prop {};`, and a caller may still write `:{name}` on the tag",
                        name.replace('-', "_")
                    ),
                ));
            } else if !is_identifier(name) {
                problems.push((at, format!("`{name}` is not a name a prop can have")));
            } else if props.iter().any(|p| p.name == name) {
                problems.push((at, format!("`prop {name}` is declared twice")));
            } else {
                if defaults_as_let {
                    if let Some(d) = &default {
                        // Typed, so the checker holds the default to it.
                        line_out = match ty {
                            Some(ty) => format!("let {name}: {ty} = {d};"),
                            None => format!("let {name} = {d};"),
                        };
                    }
                }
                props.push(rux_parser::PropDecl {
                    name: name.to_string(),
                    ty: ty.map(str::to_string),
                    default: default.clone(),
                    line: at,
                });
            }
        }
    }
    line_out
}

/// Take the `prop` lines out of the script of the file being opened.
///
/// Opened on its own, a component has no caller, so its props with a default
/// become ordinary `let`s holding the default and the rest are recorded as
/// owed, which keeps reading them from being reported.
///
/// A file that declares a prop is a component by its own say-so, whoever
/// opened it: checked on its own, its undeclared names are then warnings, as
/// a component's are, rather than a page's errors.
fn own_props(sfc: &mut rux_parser::Sfc, script: &str, file: Option<&Path>) -> String {
    let (script, props, problems) = extract_props(script, true);
    report_prop_problems(&problems, sfc.script_line, file.map(Path::to_path_buf));
    rux_script::set_declared_props(
        props.iter().filter(|p| p.default.is_none()).map(|p| p.name.clone()),
    );
    sfc.props = props;
    script
}

/// [`own_props`] for a window an app opened: the props it declares take the
/// values the opener gave, as `let`s ahead of the script's first line, so no
/// line moves. A declared prop is never owed here, since the opener is the
/// caller and has answered for all of them.
fn window_own_props(
    sfc: &mut rux_parser::Sfc,
    script: &str,
    file: &Path,
    given: &[(String, Value)],
    live: bool,
) -> Result<String, LoadError> {
    let (script, props, problems) = extract_props(script, false);
    if let Some((at, message)) = problems.first() {
        return Err(LoadError::at_line(message.clone(), sfc.script_line + at - 1, file));
    }
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let declared = || {
        if props.is_empty() {
            "it declares no props".to_string()
        } else {
            format!("it declares {}", props.iter().map(|p| format!("`{}`", p.name)).collect::<Vec<_>>().join(", "))
        }
    };
    for (key, _) in given {
        if !props.iter().any(|p| p.name == *key) {
            return Err(LoadError::plain(format!(
                "window.open passed the prop `{key}`, and {name} does not declare it: {}",
                declared()
            )));
        }
    }
    let mut lets = String::new();
    for prop in &props {
        let value = match given.iter().find(|(k, _)| *k == prop.name) {
            Some((_, v)) => {
                if let Some(Ok(ty)) = prop.ty.as_deref().map(rux_script::types::parse_type) {
                    if !value_fits(&ty, v) {
                        return Err(LoadError::plain(format!(
                            "window.open passed the prop `{}` {}, and {name} declares it `{ty}`",
                            prop.name,
                            value_kind(v)
                        )));
                    }
                }
                script_literal(v)
            }
            .ok_or_else(|| {
                LoadError::plain(format!(
                    "window.open passed the prop `{}` a value a window cannot take (a name that is not a plain word in a map)",
                    prop.name
                ))
            })?,
            None => match &prop.default {
                Some(default) => default.clone(),
                None => {
                    return Err(LoadError::plain(format!(
                        "{name} needs the prop `{0}`: pass it in `props`, as in `window.open(\"{name}\", {{ props: {{ {0}: … }} }})`",
                        prop.name
                    )))
                }
            },
        };
        // A document shown in a remote view takes new values as its page
        // changes them, so its props are signals; a window's are fixed.
        let value = if live { format!("signal({value})") } else { value };
        match &prop.ty {
            Some(ty) => lets.push_str(&format!("let {}: {ty} = {value}; ", prop.name)),
            None => lets.push_str(&format!("let {} = {value}; ", prop.name)),
        }
    }
    rux_script::set_declared_props(std::iter::empty());
    sfc.props = props;
    Ok(format!("{lets}{script}"))
}

/// Whether `v` is something a prop declared `ty` can hold. A type this cannot
/// judge from a value (a named type, a function, a resource) is let through:
/// the checker has already read the script against it.
fn value_fits(ty: &rux_script::types::Type, v: &Value) -> bool {
    use rux_script::types::Type;
    match (ty, v) {
        (Type::Any, _) => true,
        (Type::Float, Value::Number(_)) | (Type::String, Value::Text(_)) | (Type::Bool, Value::Bool(_)) => true,
        (Type::Int, Value::Number(n)) => n.fract() == 0.0,
        (Type::Null, Value::Null) => true,
        (Type::Literal(l), Value::Text(t)) => l == t,
        (Type::Array(t), Value::List(items)) => items.iter().all(|i| value_fits(t, i)),
        (Type::Dict(t), Value::Map(entries)) => entries.iter().all(|(_, e)| value_fits(t, e)),
        (Type::Record(fields), Value::Map(entries)) => fields.iter().all(|f| match entries.iter().find(|(k, _)| *k == f.name) {
            Some((_, e)) => value_fits(&f.ty, e),
            None => f.optional,
        }),
        (Type::Union(members), _) => members.iter().any(|m| value_fits(m, v)),
        (Type::Named(_) | Type::Generic(..) | Type::Opaque(_) | Type::Function(..), _) => true,
        _ => false,
    }
}

/// What kind of value `v` is, for a message.
fn value_kind(v: &Value) -> &'static str {
    match v {
        Value::Number(_) => "a number",
        Value::Text(_) => "text",
        Value::Bool(_) => "a bool",
        Value::List(_) => "a list",
        Value::Map(_) => "a map",
        Value::Null => "none",
        Value::Opaque(_) => "a resource",
    }
}

/// A value as script reads it, or `None` for a map key that is not a plain
/// word.
fn script_literal(v: &Value) -> Option<String> {
    Some(match v {
        // Not a thing that can be written down as script.
        Value::Opaque(_) => return None,
        Value::Null => "none".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 => format!("{}", *n as i64),
        Value::Number(n) => format!("{n:?}"),
        Value::Text(s) => {
            let mut out = String::from("\"");
            for c in s.chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '"' => out.push_str("\\\""),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c => out.push(c),
                }
            }
            out.push('"');
            out
        }
        Value::List(items) => {
            let parts: Option<Vec<String>> = items.iter().map(script_literal).collect();
            format!("[{}]", parts?.join(", "))
        }
        Value::Map(entries) => {
            let mut parts = Vec::new();
            for (k, v) in entries.iter() {
                if !is_identifier(k) {
                    return None;
                }
                parts.push(format!("{k}: {}", script_literal(v)?));
            }
            format!("{{ {} }}", parts.join(", "))
        }
    })
}

/// In a component opened on its own, start each `computed` as a placeholder.
///
/// A computed is a top-level `let` of its expression, run as the script
/// starts, and a component's computed routinely reads a prop no caller is
/// there to pass, so the whole script failed and nothing else in the file was
/// checked. The refresh pass computes the real value a moment later, where an
/// owed prop is not reported. The same trade an instance's script makes.
fn defer_computeds(sfc: &rux_parser::Sfc, script: String, computeds: &[Computed]) -> String {
    if sfc.props.is_empty() {
        return script;
    }
    let mut script = script;
    for computed in computeds {
        script = script.replace(&computed.declaration(), &format!("let {} = ();", computed.name));
    }
    script
}

/// Whether what the file being opened is missing may come from a caller: its
/// opener says one might, or it declares props, which only a caller passes.
fn may_have_caller(sfc: &rux_parser::Sfc) -> bool {
    MAY_HAVE_CALLER.with(std::cell::Cell::get) || !sfc.props.is_empty()
}

/// Report what [`extract_props`] could not read, against `file`, whose
/// `<script>` starts on `script_line`.
fn report_prop_problems(problems: &[(usize, String)], script_line: usize, file: Option<PathBuf>) {
    for (at, message) in problems {
        rux_script::in_file(file.clone(), || {
            rux_script::located(Some(script_line + at - 1), || {
                rux_script::error_script(message.clone())
            })
        });
    }
}

/// The lifecycle bodies a script declared.
///
/// Blocks rather than named functions, matching `effect { }`. Full lexical
/// scoping (v0.7) removed the original reason for that, which was that a named
/// `fn` could not mutate a signal, so the choice was re-made on its merits: a
/// hook is not something the author calls, and giving it a callable name would
/// invite exactly that.
///
/// A script may declare more than one of each. They run in the order written,
/// which is the only order that is not arbitrary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hooks {
    pub mounted: Vec<String>,
    pub unmounted: Vec<String>,
}

impl Hooks {
    pub fn is_empty(&self) -> bool {
        self.mounted.is_empty() && self.unmounted.is_empty()
    }
}

/// What a dispatch runs: a handler, a waiting task going on, or a
/// script `fn` that native code was given and is now calling back.
#[derive(Clone, Copy)]
enum Run<'a> {
    Handler(&'a Handler),
    Task(u64),
    Callback(u64),
}

/// One running interval.
///
/// The body is text, dispatched like a handler when the timer comes due; see
/// [`rux_script::TimerRequest`] for why it cannot be a callable. `instance` is
/// who owns it, and `None` means the document does.
#[derive(Clone, Debug)]
struct Timer {
    id: f64,
    ms: f64,
    body: String,
    instance: Option<String>,
    /// When it is next due, or `None` until the clock has been read once. The
    /// document has no clock of its own, so a timer cannot know its first
    /// deadline at the moment it is created.
    next: Option<f64>,
}

/// Whether `s` is a plain identifier, so `computed 2 + 2 = x;` is left for rhai
/// to reject rather than quietly becoming a declaration.
fn is_identifier(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with(|c: char| c.is_ascii_digit())
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// Byte offsets of the characters in `s` that sit outside any string and any
/// bracket, brace or parenthesis, with each character. What the declaration
/// splitters below walk, so a `,` or `=` inside a type such as
/// `{ a: int, b: int }` or `(int) => bool` or `"a=b"` is not taken for one
/// between declarations.
fn top_level_chars(s: &str) -> Vec<(usize, char)> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (at, c) in s.char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ if depth == 0 => out.push((at, c)),
            _ => {}
        }
    }
    out
}

/// Split `lhs = rhs` at the `=` that assigns, which is not part of `==`, `!=`,
/// `<=`, `>=` or `=>`, and is not inside a string or brackets.
fn split_assignment(s: &str) -> (&str, Option<&str>) {
    let bytes = s.as_bytes();
    let split = top_level_chars(s).into_iter().find(|&(at, c)| {
        c == '='
            && !matches!(bytes.get(at + 1), Some(b'=' | b'>'))
            && !matches!(at.checked_sub(1).map(|p| bytes[p]), Some(b'=' | b'!' | b'<' | b'>'))
    });
    match split {
        Some((at, _)) => (s[..at].trim(), Some(s[at + 1..].trim())),
        None => (s.trim(), None),
    }
}

/// Split `name: T` into the name and the text of its type, if it has one.
fn split_annotation(s: &str) -> (&str, Option<&str>) {
    match s.split_once(':') {
        Some((name, ty)) => (name.trim(), Some(ty.trim())),
        None => (s.trim(), None),
    }
}

/// Split at the commas that separate declarations, leaving the ones inside a
/// type alone.
fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (at, c) in top_level_chars(s) {
        if c == ',' {
            out.push(s[start..at].trim());
            start = at + 1;
        }
    }
    out.push(s[start..].trim());
    out
}

/// Just the `fn` definitions from a component's script.
///
/// The complement of `rux-style`'s `component_statements`: functions are code
/// and are shared across instances, everything else is state and is not.
fn component_functions(script: &str) -> String {
    let mut out = String::new();
    let lines: Vec<&str> = script.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        // Every other line kept as an empty one, so a line of this text is
        // the same line of the component's script: what a failure in one of
        // its functions is reported at.
        if !declares_fn(lines[i]) {
            out.push('\n');
            i += 1;
            continue;
        }
        let mut depth = 0i32;
        let mut seen = false;
        while i < lines.len() {
            for c in lines[i].chars() {
                match c {
                    '{' => {
                        depth += 1;
                        seen = true;
                    }
                    '}' => depth -= 1,
                    _ => {}
                }
            }
            out.push_str(lines[i]);
            out.push('\n');
            i += 1;
            if seen && depth <= 0 {
                break;
            }
        }
    }
    out
}

/// Whether `line` starts a function: `fn`, `async fn`, and either after
/// `private`.
fn declares_fn(line: &str) -> bool {
    let t = line.trim();
    let t = t.strip_prefix("private ").map(str::trim_start).unwrap_or(t);
    let t = t.strip_prefix("async ").map(str::trim_start).unwrap_or(t);
    t.starts_with("fn ")
}

/// A resolved component import.
/// The entry points that mark the top of a project, in the order `rux run`
/// prefers them.
const WORKSPACE_ENTRIES: [&str; 2] = ["app.rux", "index.rux"];

/// The directory holding this project's entry point, found by walking up from
/// `from`, or `None` outside a project.
///
/// `rux run` already walks up like this so that the tool works from a
/// subdirectory the way `git` does. Imports need the same notion of a root for
/// the fallback below.
fn workspace_root(from: &Path) -> Option<PathBuf> {
    let mut dir = Some(from);
    while let Some(current) = dir {
        if WORKSPACE_ENTRIES.iter().any(|name| source::exists(&current.join(name))) {
            return Some(current.to_path_buf());
        }
        dir = current.parent();
    }
    None
}

/// Where a `use a::b;` in a file under `base` actually points.
///
/// **Beside the importing file first**, which is what Rux has always done and
/// what keeps a component usable from a second directory. Then, if nothing is
/// there, **from the project root**, which is what an author means when they
/// write `use components::task;` in `pages/home.rux`: `components/` is a place
/// in the project, not a place beside this file.
///
/// Relative-first rather than root-first so that no document which resolves
/// today can start resolving somewhere else. The fallback can only turn a hard
/// error into a working import.
///
/// This is the answer to the trap that had no answer: `use` resolved downward
/// only, with no `super::` and no `..`, so a file in a subdirectory could not
/// reach a shared component at all and had to keep its own copy.
/// A `use` path is written in snake, and the file may not be.
///
/// `use new_task;` has to be snake because it is script: a `-` there is the
/// subtraction operator everywhere else on the line, and a name that would be
/// arithmetic one line further down is not a name. But the file beside it is
/// named by a person, and `new-task.rux` is what a person who has been writing
/// `<new-task>` all morning tends to type. Those two cannot both be right and
/// have the author do the reconciling, which is the same split
/// `find_component` closes on the template side.
///
/// So a path that finds nothing is looked for again with its underscores as
/// hyphens. Tried **last**, after every exact candidate, so this can only turn
/// a hard error into a working import and never move a document that resolves
/// today — the same argument the root fallback above is built on.
/// The files a script's `use` lines name, as written (`a/b.rux`), leaving out
/// the app's own Rust and what is wrong at its line (the load says that).
pub(crate) fn imports_written(script: &str) -> Vec<String> {
    let (_, imports) = extract_imports(script);
    imports
        .into_iter()
        .filter(|i| i.problem.is_none() && native_module_of(&i.file).is_none())
        .map(|i| i.file)
        .collect()
}

fn hyphenated(file: &str) -> Option<String> {
    let swapped = file.replace('_', "-");
    (swapped != file).then_some(swapped)
}

/// What a component file is filed under, once for the whole load.
///
/// The **file**, not the tag, because a tag is a local name: two files may each
/// `use` a different `task.rux` and each write `<task>`, and keying the registry
/// by tag meant the second import quietly replaced the first. The path is what
/// is actually unique.
///
/// Canonicalised where the filesystem allows it, so the same file reached two
/// ways is one entry and is loaded once. A path that cannot be canonicalised
/// (it may have been deleted between resolving and here) falls back to itself,
/// which is still unique enough to key a map; the separators are normalised so
/// the fallback cannot disagree with the canonical form about `/` and `\`.
fn component_key(path: &Path) -> String {
    let resolved = source::canonical(path);
    resolved.to_string_lossy().replace('\\', "/")
}

/// The native module an import's file names: `native/shop.rux` is
/// `native/shop`, `native.rux` (`use native::{greet};`) is `native`.
fn native_module_of(file: &str) -> Option<String> {
    let module = file.strip_suffix(".rux").unwrap_or(file);
    // Rux's own (the file dialogs) is there whether or not a shell put it
    // there, so `use native::rux::{pickFile};` resolves in a check too.
    if module == rux_script::native::BUILTIN_MODULE
        || module == rux_script::native::SETTINGS_MODULE
        || module == rux_script::native::CLIPBOARD_MODULE
        || module == rux_script::native::WINDOW_MODULE
        || module == rux_script::native::PERMISSIONS_MODULE
        || module == rux_script::native::APP_MODULE
        || module == rux_script::native::NOTIFICATIONS_MODULE
        || module == rux_script::native::BACKGROUND_MODULE
        || module == rux_script::native::LOCATION_MODULE
        || module == rux_script::native::LINKS_MODULE
    {
        rux_script::native::ensure_builtins();
    }
    rux_script::native::is_native(module).then(|| module.to_string())
}

/// What an import of a native module nobody registered is told.
fn no_native_module(written: &str) -> String {
    let path = written.strip_prefix("native").unwrap_or("").trim_start_matches("::");
    let file = if path.is_empty() {
        "native/src/lib.rs".to_string()
    } else {
        format!("native/src/{}.rs", path.replace("::", "/"))
    };
    format!(
        "there is no native module {written}: an app's Rust goes in a `native/` crate beside rux.toml \
         ({file}, a `pub mod` all the way from lib.rs), with what Rux calls marked `#[rux::export]`. \
         `rux run` builds it in, and `rux check` reads it"
    )
}

///
/// `entry` is the directory of the document being opened, which stands in for
/// the project root where no `app.rux` or `index.rux` marks one: a folder of
/// examples is no project, and `use stores::shop;` in its
/// `components/cart_row.rux` means the `stores/` beside the page that was run.
fn resolve_import(base: &Path, file: &str, entry: &Path) -> Result<PathBuf, (PathBuf, Option<PathBuf>)> {
    // Joined a segment at a time rather than as one `a/b.rux` string, so the
    // result is spelled in the platform's own separator. Joining the whole
    // thing produced `...\pages\components/task.rux` in every message on
    // Windows, which reads like two different paths spliced together.
    let join = |dir: &Path, name: &str| {
        name.split('/').fold(dir.to_path_buf(), |acc, part| acc.join(part))
    };
    let root = workspace_root(base).or_else(|| Some(entry.to_path_buf()));
    let beside = join(base, file);
    let from_root = root.as_ref().map(|r| join(r, file));

    // Exact spelling first, at both bases, then the hyphenated one at both.
    let mut candidates = vec![Some(beside.clone()), from_root.clone()];
    if let Some(swapped) = hyphenated(file) {
        candidates.push(Some(join(base, &swapped)));
        candidates.push(root.as_ref().map(|r| join(r, &swapped)));
    }
    for candidate in candidates.into_iter().flatten() {
        if source::exists(&candidate) {
            return Ok(candidate);
        }
    }
    // None of them: hand back the two exact ones, which are the paths the
    // author actually wrote. Listing four spellings of the same miss would make
    // the message harder to read, not easier.
    Err((beside, from_root))
}

/// One file's imports, waiting to be walked.
///
/// `owner_path` and `owner_script_line` are the *importing* file's, so a bad
/// `use` inside a component is reported against that component and on its own
/// line, rather than against whichever document happened to pull it in.
struct ImportJob {
    /// The namespace key this file's imports belong to: a component's key, or
    /// [`DOCUMENT_NAMESPACE`] for the document itself.
    owner: String,
    owner_path: PathBuf,
    owner_script_line: usize,
    /// The directory its own `use` paths resolve against, which is its own,
    /// not the document's.
    base: PathBuf,
    imports: Vec<Import>,
}

#[derive(Clone)]
struct Import {
    /// Custom-element tag (last path segment, `_` → `-`).
    tag: String,
    /// The name the importing file gives the whole file: the tag's script
    /// spelling, or a module's namespace (`use stores::cart;` gives `cart`).
    local: String,
    /// `use stores::cart::{add as put};`: a name picked out of the file, and
    /// the name the importing file uses for it.
    picked: Option<(String, String)>,
    /// File path relative to the importing document (`a::b` → `a/b.rux`).
    file: String,
    /// 1-based line **within the script section**, so a failure can be placed
    /// in the file the way a script error is.
    ///
    /// Without it a component that would not load was reported with no position
    /// at all and drawn at the top of the file, pointing at `<template>` for a
    /// mistake on the last line of `<script>`.
    line: usize,
    /// Why this import cannot be loaded, said where it was written.
    problem: Option<String>,
    /// `use types::Task;`, a type told by its capital letter rather than
    /// marked with `type`: read as a type import, with a warning.
    capital_type: bool,
    /// The path was written with a `-` in it, as `use new-task;`.
    ///
    /// An error since 2026-09-26: `-` is the minus operator in script, so a
    /// name never has one, and one line further down the same text is `new`
    /// minus `task`. It used to warn and resolve anyway. The error names the
    /// snake form, which finds the same file either way.
    hyphenated_path: bool,
    /// `use type types::Task;`: a type declared in `file`, not a component.
    /// See `docs/07-script.md`.
    type_name: Option<String>,
}

/// Split the imports out of a script, returning the cleaned script and what
/// it imports: one [`Import`] per component, and one per type named.
///
/// A statement taken out leaves its lines behind as blank ones: dropping them
/// shifted every line below, so a script error could no longer be placed in
/// the file.
fn extract_imports(script: &str) -> (String, Vec<Import>) {
    use rux_syntax::ast::{Imported, StmtKind};
    let Some(parsed) = declarations(script) else { return (script.to_string(), Vec::new()) };
    let lines = rux_syntax::LineIndex::new(script);
    let mut edits = Vec::new();
    let mut imports = Vec::new();
    for stmt in &parsed.stmts {
        let StmtKind::Import(i) = &stmt.kind else { continue };
        let line = lines.line_col(script, stmt.span.start as usize).0;
        edits.push((stmt.span, String::new()));
        let mut segments: Vec<&str> = i.path.iter().map(|p| p.name.as_str()).collect();
        let hyphenated_path = segments.iter().any(|s| s.contains('-'));
        let base = Import {
            tag: String::new(),
            local: String::new(),
            picked: None,
            file: String::new(),
            line,
            problem: None,
            capital_type: false,
            hyphenated_path,
            type_name: None,
        };
        match &i.what {
            Imported::Names(names) if i.is_type => {
                let file = format!("{}.rux", segments.join("/"));
                for n in names {
                    let mut import = Import { file: file.clone(), type_name: Some(n.name.name.clone()), ..base.clone() };
                    if n.alias.is_some() {
                        import.problem = Some(format!(
                            "a type keeps its name: import `{}` without `as`",
                            n.name.name
                        ));
                    }
                    imports.push(import);
                }
            }
            Imported::Names(names) => {
                let file = format!("{}.rux", segments.join("/"));
                for n in names {
                    imports.push(Import {
                        file: file.clone(),
                        picked: Some((n.name.name.clone(), n.local().name.clone())),
                        ..base.clone()
                    });
                }
            }
            Imported::Whole(local) => {
                // Before `type` marked a type import, a capital letter did.
                let last = segments.last().copied().unwrap_or_default();
                if i.is_use && segments.len() == 1 && last.starts_with(|c: char| c.is_uppercase()) {
                    imports.push(Import {
                        problem: Some(format!(
                            "`use {last};` names no file: a type is imported from the file that \
                             declares it, as `use type types::{last};`"
                        )),
                        ..base
                    });
                    continue;
                }
                if i.is_use && last.starts_with(|c: char| c.is_uppercase()) && local.name == last && segments.len() > 1 {
                    segments.pop();
                    imports.push(Import {
                        file: format!("{}.rux", segments.join("/")),
                        type_name: Some(last.to_string()),
                        capital_type: true,
                        ..base
                    });
                    continue;
                }
                imports.push(Import {
                    tag: local.name.replace('_', "-"),
                    local: local.name.clone(),
                    file: format!("{}.rux", segments.join("/")),
                    ..base
                });
            }
        }
    }
    (splice(script, edits), imports)
}

/// A document or component script read by Rux's parser, with the
/// declarations only such a script holds: `use`, `prop`, `computed` and the
/// lifecycle blocks. `None` when it does not parse. Then nothing is taken out,
/// and the build that follows reports the syntax error where it really is.
fn declarations(script: &str) -> Option<rux_syntax::ast::Script> {
    rux_syntax::parse(script, rux_syntax::Options { declarations: true }).ok()
}

/// `script` with each span replaced, and padded with the newlines the span
/// held, so every line after it keeps its number.
fn splice(script: &str, mut edits: Vec<(rux_syntax::Span, String)>) -> String {
    edits.sort_by_key(|(span, _)| span.start);
    let mut out = String::with_capacity(script.len());
    let mut at = 0;
    for (span, text) in edits {
        out.push_str(&script[at..span.start as usize]);
        let held = span.text(script).matches('\n').count();
        let missing = held.saturating_sub(text.matches('\n').count());
        out.push_str(&text);
        out.extend(std::iter::repeat('\n').take(missing));
        at = span.end as usize;
    }
    out.push_str(&script[at..]);
    out
}

/// Build the script engine, with script modules linked in, in the order their top
/// levels run, and what the document imports from them.
fn build_engine_linked(
    script: &str,
    modules: &[modules::ModuleFile],
    aliases: Vec<rux_script::link::Alias>,
    components: Vec<rux_script::ComponentSource>,
    types: Vec<(String, String)>,
) -> Result<Engine, rux_script::ScriptError> {
    let mut builder = Builder::new();
    for c in components {
        builder.component(c);
    }
    for m in modules {
        builder.module(rux_script::ModuleSource {
            name: m.name.clone(),
            script: m.script.clone(),
            aliases: m.aliases.clone(),
            types: m.types.clone(),
        });
    }
    builder.aliases(aliases);
    builder.types(types);
    if let Some(sandbox) = CURRENT_SANDBOX.with(|s| s.borrow().clone()) {
        builder.sandbox(sandbox);
    }

    let mut engine = builder.build(script)?;
    // The route has to be in scope before the first build, because a `<router>`
    // reads it during that build. A document that declared `route` itself is
    // told rather than quietly overwritten on the first navigation.
    for name in rux_script::ROUTER_SIGNALS {
        if engine.declares(name) {
            rux_script::warn_script(format!(
                "`{name}` is the router's and is provided for you; a `let {name}` of your own is \
                 overwritten on every navigation"
            ));
        }
    }
    engine.set_route(ROOT_PATH);
    // The companions need to exist before the first build too, or a document
    // reading `params.id` or `can_go_back` on its opening screen would fail to
    // resolve the name rather than see the empty answer that is the truth.
    engine.set_provided(rux_script::PARAMS_SIGNAL, Value::map(Vec::new()));
    engine.set_provided(rux_script::QUERY_SIGNAL, Value::map(Vec::new()));
    engine.set_provided(rux_script::CAN_BACK_SIGNAL, Value::Bool(false));
    engine.set_provided(rux_script::CAN_FORWARD_SIGNAL, Value::Bool(false));
    // What native code has set already, so the first frame shows it.
    let _ = engine.provide_native_signals();
    // The stores another document in this process already holds.
    engine.join_stores();
    Ok(engine)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_stream_of_long_sources_does_not_grow_the_size_table() {
        super::forget_image_sizes();
        for i in 0..(super::IMAGE_SIZES_MAX * 2) {
            let src = format!("data:image/png;base64,{}{i}", "A".repeat(2000));
            super::remember_size(&src, (640.0, 400.0));
        }
        let (entries, whole_key_bytes) = super::IMAGE_SIZES.with(|s| {
            let s = s.borrow();
            let whole = s.keys().map(|k| if let super::SizeKey::Whole(w) = k { w.len() } else { 0 }).sum::<usize>();
            (s.len(), whole)
        });
        assert!(entries <= super::IMAGE_SIZES_MAX, "{entries} entries");
        assert_eq!(whole_key_bytes, 0, "a long source must not be kept whole");
        super::forget_image_sizes();
    }

    #[test]
    fn a_remembered_size_is_found_for_long_and_short_sources_and_not_confused() {
        super::forget_image_sizes();
        let long_a = format!("data:image/png;base64,{}", "A".repeat(3000));
        let long_b = format!("data:image/png;base64,{}B", "A".repeat(2999));
        super::remember_size(&long_a, (10.0, 20.0));
        super::remember_size("tiles/1.png", (256.0, 256.0));
        assert_eq!(super::remembered_size(&long_a), Some((10.0, 20.0)));
        assert_eq!(super::remembered_size(&long_b), None, "same length, different bytes");
        assert_eq!(super::remembered_size("tiles/1.png"), Some((256.0, 256.0)));
        assert_eq!(super::remembered_size("tiles/2.png"), None);
        super::forget_image_sizes();
    }

    use super::*;

    /// Every string the tree renders, for a failure message that says what was
    /// actually on screen rather than dumping the whole node.
    pub(super) fn text_of(node: &LayoutNode) -> Vec<String> {
        let mut out: Vec<String> = node.text.iter().map(|t| t.text.clone()).collect();
        for child in &node.children {
            out.extend(text_of(child));
        }
        out
    }

    /// The **effective** opacity of the node whose subtree holds `needle`, with
    /// every ancestor's folded in, which is what the paint stack actually
    /// composites. Reading one node's own `opacity` answers about the wrong box:
    /// the value is declared on the page's root and the text sits under it.
    pub(super) fn opacity_of(node: &LayoutNode, inherited: f32, needle: &str) -> Option<f32> {
        let here = inherited * node.style.opacity;
        if node.text.as_ref().is_some_and(|t| t.text.contains(needle)) {
            return Some(here);
        }
        node.children.iter().find_map(|c| opacity_of(c, here, needle))
    }

    fn find_text(node: &LayoutNode, needle: &str) -> bool {
        if let Some(t) = &node.text {
            if t.text.contains(needle) {
                return true;
            }
        }
        node.children.iter().any(|c| find_text(c, needle))
    }

    #[test]
    fn loads_document_and_expands_imported_component() {
        // Self-contained fixtures (not the mutable examples): exercises import
        // resolution, component file loading, engine merge, and expansion.
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rux_test_{}", std::process::id()));
        let comp_dir = dir.join("components");
        fs::create_dir_all(&comp_dir).unwrap();
        fs::write(
            comp_dir.join("stat.rux"),
            r#"<template><view><text>{{ label }}: {{ value }}</text></view></template>"#,
        )
        .unwrap();
        fs::write(
            dir.join("app.rux"),
            "<template><screen><stat :label=\"title\" :value=\"n\" /></screen></template>\n\
             <script>\n\
             use components::stat;\n\
             let title = signal(\"Battery\");\n\
             let n = signal(82);\n\
             </script>",
        )
        .unwrap();

        let doc = Document::load(dir.join("app.rux")).expect("load app");
        assert!(find_text(&doc.root, "Battery"), "component label prop rendered");
        assert!(find_text(&doc.root, "82"), "component value prop rendered");

        let _ = fs::remove_dir_all(&dir);
    }

    /// An included sheet styles the document, and the document's own `<style>`
    /// wins a tie. That order is the whole point: you include a palette in
    /// order to override part of it, and needing `!important` to do so would
    /// mean the include had been bolted on top rather than cascaded under.
    #[test]
    fn included_stylesheets_cascade_under_the_document() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rux_css_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("theme.css"),
            ".card { background: #ff0000; } .plain { background: #0000ff; }",
        )
        .unwrap();
        fs::write(
            dir.join("app.rux"),
            "<template><screen><view class=\"card\" /><view class=\"plain\" /></screen></template>\n\
             <style src=\"theme.css\">\n  .card { background: #00ff00; }\n</style>",
        )
        .unwrap();

        let doc = Document::load(dir.join("app.rux")).expect("load app");
        let bg = |i: usize| doc.root.children[i].style.background.clone();
        assert!(
            matches!(bg(0), Some(rux_layout::Background::Color(c)) if c.g == 1.0),
            "same specificity, so the document's own rule wins on source order"
        );
        assert!(
            matches!(bg(1), Some(rux_layout::Background::Color(c)) if c.b == 1.0),
            "and what the document says nothing about still comes from the include"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    /// A stylesheet that is not there fails the load, the same way a missing
    /// component does. A document that renders unstyled reads as a layout bug,
    /// which is a much longer walk back to the typo in the path.
    #[test]
    fn a_missing_stylesheet_fails_the_load() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rux_css_missing_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("app.rux"),
            "<template><screen /></template>\n<style src=\"nope.css\">.a{color:red}</style>",
        )
        .unwrap();

        let Err(err) = Document::load(dir.join("app.rux")) else {
            panic!("a document naming a stylesheet that is not there must not load");
        };
        assert!(err.contains("nope.css"), "names the file that is missing: {err}");

        let _ = fs::remove_dir_all(&dir);
    }

    /// Every warning from a template used to arrive with no line at all, so the
    /// overlay, `rux check --format json` and the editor gutter all put the
    /// squiggle at the top of the file: on the `<` of `<template>`, which is
    /// the one place in the document where nothing is ever wrong.
    ///
    /// The lines here are deliberately awkward. `r-if` and `r-for` are read by
    /// the *parent's* loop, so without placing them they take the parent's
    /// line; `:class` and `@tap` sit on a later line than the tag they belong
    /// to, because elements are routinely written across several lines; and a
    /// `{{ }}` inside an `r-for` row is evaluated once per item, under a
    /// position the loop itself set.
    #[test]
    fn template_warnings_land_on_the_line_that_is_wrong() {
        let _ = take_warnings();
        // Written out with explicit newlines so the assertions below can be
        // read against it: the line numbers are the point of the test.
        let src = "<template>\n\
                   \x20 <screen>\n\
                   \x20   <view r-if=\"missing_one\">a</view>\n\
                   \x20   <view\n\
                   \x20       class=\"x\"\n\
                   \x20       :class=\"missing_two\">b</view>\n\
                   \x20   <view r-for=\"d in missing_three\"><text>x</text></view>\n\
                   \x20   <button @tap=\"no_such_call()\">go</button>\n\
                   \x20   <text>{{ missing_four }}</text>\n\
                   \x20 </screen>\n\
                   </template>";
        let doc = Document::from_source(src).expect("renders anyway");
        let line_of = |needle: &str| {
            doc.diagnostics
                .warnings
                .iter()
                .find(|w| w.message.contains(needle))
                .unwrap_or_else(|| panic!("no warning mentioning {needle}: {:?}", doc.diagnostics.warnings))
                .line
        };
        assert_eq!(line_of("missing_one"), Some(3), "r-if, read by the parent's loop");
        assert_eq!(line_of("missing_two"), Some(6), ":class, three lines below its tag");
        assert_eq!(line_of("missing_three"), Some(7), "r-for, also read by the parent");
        assert_eq!(line_of("no_such_call"), Some(8), "a handler");
        assert_eq!(line_of("missing_four"), Some(9), "a text interpolation");
    }

    /// Calling a `fn` with the wrong number of arguments fails the moment it
    /// runs, and in a handler nothing said so.
    ///
    /// Checked only for the document's own `fn`s. A registered native can be
    /// overloaded on types nothing here can see, so the same check against the
    /// whole registry would flag working code, and a check that does that is
    /// worse than the silence it replaces.
    #[test]
    fn calling_a_fn_with_the_wrong_count_is_reported() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen>\
             <button @tap=\"two(1)\">a</button>\
             <button @tap=\"two(1, 2, 3)\">b</button>\
             <button @tap=\"reset(5)\">c</button>\
             <button @tap=\"two(1, 2)\">right</button>\
             <button @tap=\"reset()\">right</button>\
             </screen></template>\n\
             <script>let n = signal(0); fn two(a, b) { n = a + b } fn reset() { n = 0 }</script>",
        )
        .expect("renders anyway");
        let counts: Vec<&str> = doc
            .diagnostics
            .warnings
            .iter()
            .filter(|w| w.message.contains("takes"))
            .map(|w| w.message.as_str())
            .collect();
        assert_eq!(counts.len(), 3, "three wrong calls, two right ones: {counts:?}");
        assert!(
            counts.iter().any(|m| m.contains("with 1 argument, and `two` takes 2 arguments")),
            "{counts:?}"
        );
        assert!(counts.iter().any(|m| m.contains("with 3 arguments")), "{counts:?}");
        assert!(
            counts.iter().any(|m| m.contains("`reset` takes 0 arguments")),
            "{counts:?}"
        );
    }

    /// A component's handler may call a `fn` its **parent** declared, because
    /// only `fn` definitions are shared into the one engine. Read on its own
    /// that component is an incomplete program, so an unresolvable call there
    /// stays a warning, exactly as an undefined name does.
    ///
    /// Without this, checking any component that calls a shared helper reported
    /// a function that plainly works as missing.
    #[test]
    fn an_unresolvable_call_is_an_error_in_a_page_and_a_warning_in_a_fragment() {
        let _ = take_warnings();
        set_may_have_caller(false);
        let page = Document::from_source(
            "<template><screen><button @tap=\"ghost()\">x</button></screen></template>",
        )
        .expect("renders anyway");
        assert!(
            page.diagnostics
                .warnings
                .iter()
                .find(|w| w.message.contains("ghost"))
                .expect("reported")
                .is_error(),
            "a page has no parent to define it: {:?}",
            page.diagnostics.warnings
        );

        let _ = take_warnings();
        set_may_have_caller(true);
        let fragment = Document::from_source(
            "<template><view><button @tap=\"ghost()\">x</button></view></template>",
        )
        .expect("renders anyway");
        assert!(
            !fragment
                .diagnostics
                .warnings
                .iter()
                .find(|w| w.message.contains("ghost"))
                .expect("still reported")
                .is_error(),
            "a parent may declare it: {:?}",
            fragment.diagnostics.warnings
        );
        set_may_have_caller(false);
    }

    /// `@class="big"` used to check clean and do nothing.
    ///
    /// The gesture vocabulary is fixed and known, so there is no "not honored
    /// yet" for an `@name` to hide behind: if it is not one of the six, nothing
    /// will ever run it.
    #[test]
    fn an_event_the_runtime_never_dispatches_is_an_error() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><view @class=\"big\">x</view></screen></template>",
        )
        .expect("renders anyway");
        let found = doc
            .diagnostics
            .warnings
            .iter()
            .find(|w| w.message.contains("@class"))
            .expect("reported");
        assert!(found.is_error(), "and as an error, not a shrug: {found:?}");
        assert!(
            found.message.contains("@tap") && found.message.contains("@drag"),
            "the message lists what does exist: {found:?}"
        );
    }

    /// `@contextmenu` and `@doubletap` are events (Mava Studio's MS-011), and a
    /// misspelling of one is still refused.
    #[test]
    fn contextmenu_and_doubletap_are_events() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><view @contextmenu=\"n = event.button\" @doubletap=\"n = 2\">x</view>\
             <view @contextmenus=\"n = 3\">y</view></screen></template>\n\
             <script>let n = signal(0);</script>",
        )
        .expect("renders anyway");
        let named: Vec<_> = doc.diagnostics.warnings.iter().map(|w| w.message.clone()).collect();
        assert!(named.iter().any(|m| m.contains("@contextmenus")), "{named:?}");
        assert!(!named.iter().any(|m| m.contains("`@contextmenu` on") || m.contains("`@doubletap` on")), "{named:?}");
        assert!(!named.iter().any(|m| m.contains("button")), "event.button is typed: {named:?}");
    }

    /// A pointer event says which modifier keys were held (Mava's MS-017), typed
    /// as `bool`, on every gesture and on a drop.
    #[test]
    fn a_pointer_event_has_the_modifier_keys() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><view @tap=\"on = event.shift && event.ctrl\" @press=\"on = event.alt || event.meta\"              @drag=\"on = event.primary\">x</view></screen></template>
             <script>let on = signal(false);
             fn pick(e: TapEvent): bool { return e.shift; }</script>",
        )
        .expect("renders");
        let named: Vec<_> = doc.diagnostics.warnings.iter().map(|w| w.message.clone()).collect();
        assert!(named.is_empty(), "{named:?}");
    }

    /// `@wheel` is an event (Mava's MS-019), its `event` carries where the
    /// pointer is and how far the wheel turned, and a misspelling is refused.
    #[test]
    fn wheel_is_an_event_with_a_delta() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><view @wheel=\"z = z + event.deltaY * 0.01 + event.x * 0\">x</view>             <view @wheels=\"z = 3\">y</view></screen></template>
             <script>let z = signal(1.0);</script>",
        )
        .expect("renders anyway");
        let named: Vec<_> = doc.diagnostics.warnings.iter().map(|w| w.message.clone()).collect();
        assert!(named.iter().any(|m| m.contains("@wheels")), "{named:?}");
        assert!(!named.iter().any(|m| m.contains("`@wheel` on") || m.contains("deltaY")), "{named:?}");
    }

    /// The drag-and-drop events are events and their attributes are attributes
    /// (MS-010), a `DropEvent` is what they hand over, and what belongs to a
    /// source says so when there is no source.
    #[test]
    fn drag_and_drop_attributes_and_events_are_known() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><view class=\"t\" drop-group=\"g\" @dragover=\"n = event.index\" @drop=\"n = event.data\">\
             <view :drag-data=\"1\" drag-group=\"g\" drag-handle @dragstart=\"n = 1\" @dragmove=\"n = event.pageX\" \
             @dragend=\"if !event.dropped { n = 0 }\">x</view></view>\
             <view drag-group=\"g\" @dragend=\"n = 2\">y</view>\
             <view drag-data=\"a\" @drag=\"n = 3\">z</view></screen></template>\n\
             <script>let n = signal(0);</script>",
        )
        .expect("renders anyway");
        let named: Vec<_> = doc.diagnostics.warnings.iter().map(|w| w.message.clone()).collect();
        // The first pair of views is whole and says nothing.
        assert!(!named.iter().any(|m| m.contains("is not an attribute") || m.contains("is not an event")), "{named:?}");
        // A group and an end with nothing to carry, and a `@drag` on a source.
        assert!(named.iter().any(|m| m.contains("`drag-group` on <view> does nothing without `drag-data`")), "{named:?}");
        assert!(named.iter().any(|m| m.contains("`@dragend` on <view> does nothing without `drag-data`")), "{named:?}");
        assert!(named.iter().any(|m| m.contains("`@drag` on <view> will never run")), "{named:?}");
        assert_eq!(named.iter().filter(|m| m.contains("does nothing without `drag-data`")).count(), 2, "{named:?}");
    }

    /// A valueless directive given a value says something with nowhere to go.
    /// `r-else` and `r-else=""` are the same to the parser's `value`, so this
    /// needs `Attr::has_value` to be visible at all.
    #[test]
    fn a_value_on_a_valueless_directive_is_an_error() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><text r-if=\"n > 0\">y</text>\
             <text r-else=\"\">n</text></screen></template>\n\
             <script>let n = signal(0);</script>",
        )
        .expect("renders anyway");
        let found = doc
            .diagnostics
            .warnings
            .iter()
            .find(|w| w.message.contains("takes no value"))
            .expect("reported");
        assert!(found.is_error(), "{found:?}");

        // And the correct form says nothing, or the check is noise on every
        // branch anyone writes.
        let _ = take_warnings();
        let fine = Document::from_source(
            "<template><screen><text r-if=\"n > 0\">y</text>\
             <text r-else>n</text></screen></template>\n\
             <script>let n = signal(0);</script>",
        )
        .expect("renders");
        assert!(
            !fine.diagnostics.warnings.iter().any(|w| w.message.contains("takes no value")),
            "{:?}",
            fine.diagnostics.warnings
        );
    }

    /// Reading a name that does not exist is an error in a document and in a
    /// component alike. A caller can pass only what a component declares with
    /// `prop`, and those are owed rather than reported, so any other name is a
    /// mistake wherever the file is read from. (It used to be a warning in a
    /// component, back when props were not declared.)
    #[test]
    fn an_undefined_name_is_an_error_in_a_page_and_in_a_fragment() {
        let _ = take_warnings();
        set_may_have_caller(false);
        let page = Document::from_source(
            "<template><screen><text>{{ absent }}</text></screen></template>",
        )
        .expect("renders anyway");
        let in_page = page
            .diagnostics
            .warnings
            .iter()
            .find(|w| w.message.contains("absent"))
            .expect("reported");
        assert!(in_page.is_error(), "a page has no caller: {in_page:?}");

        let _ = take_warnings();
        set_may_have_caller(true);
        let fragment =
            Document::from_source("<template><view><text>{{ absent }}</text></view></template>")
                .expect("renders anyway");
        let in_fragment = fragment
            .diagnostics
            .warnings
            .iter()
            .find(|w| w.message.contains("absent"))
            .expect("still reported");
        assert!(
            in_fragment.is_error(),
            "a caller can pass only what is declared with `prop`: {in_fragment:?}"
        );
        set_may_have_caller(false);
    }

    /// A warning from inside an imported component names **that** file.
    ///
    /// Errors have done this since components landed (`LoadError::file`);
    /// warnings had no field for it, so they carried the component's line
    /// number and the importing document's name. That pairing is worse than
    /// saying nothing: it looks like a precise location, and it points at
    /// whatever happens to be on that line of the wrong file. Adding line
    /// numbers to template warnings is what made it dangerous, so the two
    /// belong together.
    #[test]
    fn a_warning_inside_a_component_names_the_components_file() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rux_compfile_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("components")).unwrap();
        // The document is deliberately innocent on the lines the component's
        // mistakes are on, so a wrong attribution cannot accidentally be right.
        fs::write(
            dir.join("app.rux"),
            "<template>\n  <screen>\n    <text>ok</text>\n    <badge />\n  </screen>\n\
             </template>\n<script>\nuse components::badge;\n</script>\n",
        )
        .unwrap();
        fs::write(
            dir.join("components/badge.rux"),
            "<template>\n  <view>\n    <text>{{ absent_name }}</text>\n  </view>\n</template>\n",
        )
        .unwrap();

        let _ = take_warnings();
        let doc = Document::load(&dir.join("app.rux")).expect("renders anyway");
        let warning = doc
            .diagnostics
            .warnings
            .iter()
            .find(|w| w.message.contains("absent_name"))
            .expect("the failure is reported");
        assert_eq!(warning.line, Some(3), "the component's line 3");
        assert_eq!(
            warning.file.as_deref().and_then(|p| p.file_name()).and_then(|n| n.to_str()),
            Some("badge.rux"),
            "and the component's file, not the document that imported it"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// The same for the component's `<style>` and its directives. Its rules
    /// were read in the document's file with no line, so an editor put a
    /// typo in `header.rux`'s CSS on line 1 of `app.rux`; and `r-for`'s own
    /// warnings named the component and lost the line.
    /// A picture written into the document, `src="data:image/png;base64,…"`,
    /// has its size read as a file's is, with nothing on the disk.
    #[test]
    fn a_data_url_image_takes_its_pictures_size() {
        let mut png = Vec::new();
        image::RgbaImage::new(2, 3)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut b64 = String::new();
        for chunk in png.chunks(3) {
            let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
            for i in 0..=chunk.len() {
                b64.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            }
        }
        let doc = Document::from_source(&format!(
            r#"<template><screen><image src="data:image/png;base64,{b64}" /></screen></template>"#
        ))
        .expect("renders");
        assert_eq!(doc.root.children[0].image.as_ref().unwrap().intrinsic, (2.0, 3.0));
    }

    #[test]
    fn a_tailwind_block_is_read_from_its_compiled_result() {
        use std::fs;
        // What a built app does: the block's result is already in
        // `.rux-build/tailwind`, so no CLI runs. Found by the block's text and
        // the referenced file's, so this writes both before hashing.
        let dir = std::env::temp_dir().join(format!("rux_tw_cached_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(dir.join("assets/in.css"), "@import \"tailwindcss\";\n").unwrap();
        let doc = "<template><screen><view class=\"card\" /></screen></template>\n\
                   <style>\n@reference \"./assets/in.css\";\n.card { @apply bg-red-500; }\n</style>\n";
        fs::write(dir.join("app.rux"), doc).unwrap();
        let style = rux_parser::parse_sfc(doc).unwrap().style;
        let cached = dir.join(".rux-build/tailwind").join(format!("{}.css", tailwind::hash(&style, &dir)));
        fs::create_dir_all(cached.parent().unwrap()).unwrap();
        fs::write(&cached, ".card { background-color: #ff0000; }").unwrap();

        let _ = take_warnings();
        let doc = Document::load(dir.join("app.rux")).expect("loads from the cache, with no CLI");
        let card = &doc.root.children[0];
        assert!(
            matches!(&card.style.background, Some(rux_layout::Background::Color(c)) if c.r == 1.0 && c.g == 0.0),
            "{:?}",
            card.style.background
        );
        assert!(
            !doc.diagnostics.warnings.iter().any(|w| w.message.contains("@apply")),
            "the compiled CSS has no directive left to warn about: {:?}",
            doc.diagnostics.warnings
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_components_css_and_directives_warn_at_its_own_lines() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rux_compcss_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("app.rux"),
            "<template>\n  <screen>\n    <header />\n  </screen>\n</template>\n<script>\nuse header;\n</script>\n",
        )
        .unwrap();
        fs::write(
            dir.join("header.rux"),
            "<template>\n  <view class=\"bar\">\n    <view r-for=\"(a, b, c) in xs\"></view>\n  </view>\n\
             </template>\n<style>\n  .bar { colr: red; }\n</style>\n<script>\nlet xs = [1];\n</script>\n",
        )
        .unwrap();

        let _ = take_warnings();
        let doc = Document::load(&dir.join("app.rux")).expect("renders anyway");
        let at = |needle: &str| {
            let w = doc.diagnostics.warnings.iter().find(|w| w.message.contains(needle)).expect(needle);
            (w.file.as_deref().and_then(|p| p.file_name()).and_then(|n| n.to_str()).map(str::to_string), w.line)
        };
        assert_eq!(at("`colr`"), (Some("header.rux".into()), Some(7)));
        assert_eq!(at("(a, b, c)"), (Some("header.rux".into()), Some(3)));
        let _ = fs::remove_dir_all(&dir);
    }

    /// The parser is handed the `<template>` body alone, so it counts from 1 at
    /// the template's first line and every position is short by whatever came
    /// before it. A document that opens with `<script>` is the ordinary case,
    /// not a corner one, and getting the shift wrong would move every squiggle
    /// in the file by a constant nobody would think to check.
    #[test]
    fn lines_are_the_files_lines_not_the_templates() {
        let _ = take_warnings();
        let src = "<script>\nlet a = signal(1);\n</script>\n\n\
                   <style>\n.x { color: red; }\n</style>\n\n\
                   <template>\n  <screen>\n    <text>{{ missing_here }}</text>\n  </screen>\n\
                   </template>";
        let doc = Document::from_source(src).expect("renders anyway");
        let warning = doc
            .diagnostics
            .warnings
            .iter()
            .find(|w| w.message.contains("missing_here"))
            .expect("the failure is reported");
        assert_eq!(
            warning.line,
            Some(11),
            "`<template>` opens on line 9 and the text is on line 11: {:?}",
            doc.diagnostics.warnings
        );
    }

    /// A handler calling something that does not exist used to be silent.
    ///
    /// rhai resolves a function name when the call runs, so the handler
    /// compiled clean and did nothing when tapped. The same mistake inside
    /// `{{ }}` was reported during the build, so the language said a typo
    /// mattered in one half and not the other, and the half it ignored is the
    /// one where a dead handler looks exactly like a handler that never fired.
    #[test]
    fn a_handler_calling_nothing_says_so() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><button @tap=\"alert(1)\">go</button></screen></template>",
        )
        .expect("renders anyway");
        assert!(
            doc.diagnostics.warnings.iter().any(|w| w.message.contains("calls `alert`")
                && w.message.contains("does not exist")),
            "the warning names the call: {:?}",
            doc.diagnostics.warnings
        );
    }

    /// `signal.set(x)` is not an invented spelling: it is what `docs/02-spec.md`
    /// taught, and that file was billed as the reference until 2026-08-25. It
    /// escapes the unknown-name check because `set` really is registered, on
    /// arrays, maps, blobs and strings, so it has to be recognised by its shape
    /// and reported as the superseded API rather than as a missing function.
    #[test]
    fn the_pre_v0_3_signal_api_says_what_replaced_it() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><button @tap=\"searching.set(true)\">go</button></screen>\
             </template>\n<script>let searching = signal(false);</script>",
        )
        .expect("renders anyway");
        let said = |needle: &str| doc.diagnostics.warnings.iter().any(|w| w.message.contains(needle));
        assert!(
            said("`searching.set()`") && said("before v0.3"),
            "it must name the call and say what happened to it: {:?}",
            doc.diagnostics.warnings
        );
        assert!(
            !said("does not exist"),
            "`set` does exist, on arrays and maps, and saying otherwise teaches an \
             author to distrust the next message: {:?}",
            doc.diagnostics.warnings
        );
    }

    /// A `fn` nobody has called yet is the quietest place a typo can sit: a
    /// handler at least fails the moment somebody taps it. Functions calling
    /// each other must still resolve, including one declared below its caller,
    /// because that works at run time and a warning about it would be wrong.
    #[test]
    fn a_script_function_calling_nothing_says_so() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><button @tap=\"bump()\">go</button></screen></template>\n\
             <script>\
             let count = signal(0);\
             fn bump() { count += 1; helper() }\
             fn helper() { count += 2 }\
             fn unused() { nonexistent_thing() }\
             </script>",
        )
        .expect("renders");
        let calls: Vec<_> = doc
            .diagnostics
            .warnings
            .iter()
            .filter(|w| w.message.contains("calls "))
            .collect();
        assert_eq!(calls.len(), 1, "one problem, not one per function: {calls:?}");
        assert!(
            calls[0].message.contains("nonexistent_thing"),
            "and it is the one that cannot resolve: {calls:?}"
        );
    }

    /// **The half that matters more than the warnings.** A check that flags
    /// working code is worse than the silence it replaced, because the value of
    /// a diagnostic is entirely that it is worth reading.
    ///
    /// Each of these is a real call that must stay silent: a two-argument `set`
    /// on an array signal (the registered one), an ordinary method, a user
    /// `fn`, an operator, and a signal read the way signals are actually read.
    #[test]
    fn handlers_that_work_are_not_warned_about() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen>\
             <button @tap=\"tasks.set(0, &quot;x&quot;)\">a</button>\
             <button @tap=\"tasks.push(&quot;x&quot;)\">b</button>\
             <button @tap=\"bump()\">c</button>\
             <button @tap=\"count = count + 1\">d</button>\
             <button @tap=\"count += tasks.length\">e</button>\
             </screen></template>\n\
             <script>\
             let tasks = signal([\"a\"]);\
             let count = signal(0);\
             fn bump() { count += 1 }\
             </script>",
        )
        .expect("renders");
        let noise: Vec<_> = doc
            .diagnostics
            .warnings
            .iter()
            .filter(|w| w.message.contains("calls "))
            .collect();
        assert!(noise.is_empty(), "nothing here is wrong: {noise:?}");
    }

    /// `r-for="(pot, index) in pots"` bound a local literally called
    /// `(pot, index)` until 2026-10-28, and two authors reached for it. It
    /// binds both now, the index counting the collection's rows, and an
    /// `r-if` beside it filters them with both in scope.
    #[test]
    fn the_r_for_index_form_binds_both_and_r_if_filters_the_rows() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><text r-for=\"(pot, i) in pots\" r-if=\"i != pots.length - 1\">             {{ i }}:{{ pot }},</text></screen></template>
             <script>let pots: string[] = signal([\"a\", \"b\", \"c\"]);</script>",
        )
        .expect("renders");
        assert_eq!(text_of(&doc.root).join(""), "0:a,1:b,");
        assert!(doc.diagnostics.warnings.is_empty(), "{:?}", doc.diagnostics.warnings);
    }

    /// A form `r-for` does not have still says so, rather than leaving only
    /// an undefined-name warning for the reader to puzzle out.
    #[test]
    fn an_r_for_form_it_does_not_have_says_so() {
        let _ = take_warnings(); // the sinks are global; start from a known state
        let doc = Document::from_source(
            "<template><screen><text r-for=\"(pot, key, index) in pots\">{{ pot }}</text></screen>             </template>
<script>let pots = signal([\"a\", \"b\"]);</script>",
        )
        .expect("the row still builds, so the rest of the document can be checked");
        let said = |needle: &str| doc.diagnostics.warnings.iter().any(|w| w.message.contains(needle));
        assert!(said("an item and its index"), "{:?}", doc.diagnostics.warnings);
        assert!(said("`pot`, `key`, `index`"), "{:?}", doc.diagnostics.warnings);
    }

    /// The ordinary single-name form must stay silent, or the warning above is
    /// noise on every list in every document.
    #[test]
    fn the_ordinary_r_for_form_warns_about_nothing() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><text r-for=\"pot in pots\">{{ pot }}</text></screen></template>\n\
             <script>let pots = signal([\"a\", \"b\"]);</script>",
        )
        .expect("renders");
        assert!(
            !doc.diagnostics.warnings.iter().any(|w| w.message.contains("r-for")),
            "nothing to say about a well-formed loop: {:?}",
            doc.diagnostics.warnings
        );
    }

    /// From source there is no file, so there is nothing for the path to be
    /// relative to. The document still renders; it just says what it lost.
    #[test]
    fn an_include_from_source_warns_instead_of_failing() {
        let _ = take_warnings(); // the sinks are global; start from a known state
        let doc = Document::from_source(
            "<template><screen /></template>\n<style src=\"theme.css\">.a{color:red}</style>",
        )
        .expect("renders anyway");
        assert!(
            doc.diagnostics.warnings.iter().any(|w| w.message.contains("theme.css")),
            "the warning names the sheet that was ignored: {:?}",
            doc.diagnostics.warnings
        );
    }

    /// `<image src>` is relative to the .rux file, not the working directory,
    /// and the intrinsic size comes from the file itself so a sizeless image
    /// lays out at its natural dimensions.
    #[test]
    fn resolves_image_src_and_intrinsic_size() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rux_img_{}", std::process::id()));
        fs::create_dir_all(dir.join("assets")).unwrap();

        // A 2x1 PNG, written by the same decoder the painter uses.
        let png = dir.join("assets/dot.png");
        image::RgbaImage::from_pixel(2, 1, image::Rgba([255, 0, 0, 255]))
            .save(&png)
            .unwrap();
        fs::write(
            dir.join("app.rux"),
            r#"<template><screen><image src="assets/dot.png" /></screen></template>"#,
        )
        .unwrap();

        let doc = Document::load(dir.join("app.rux")).expect("load app");
        let img = doc.root.children[0].image.as_ref().expect("image node");
        assert_eq!(img.intrinsic, (2.0, 1.0));
        assert_eq!(Path::new(&img.src), png, "src resolved against the .rux dir");

        let _ = fs::remove_dir_all(&dir);
    }

    /// A picked file's `url` is shown where it is: not joined to the .rux
    /// file's folder, and read past its escapes and the pick's number.
    #[test]
    fn an_image_src_may_be_a_file_url() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rux_img_url_{}", std::process::id()));
        let elsewhere = std::env::temp_dir().join(format!("rux img elsewhere {}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&elsewhere).unwrap();
        let png = elsewhere.join("dot é.png");
        image::RgbaImage::from_pixel(3, 2, image::Rgba([0, 0, 255, 255])).save(&png).unwrap();
        let text = png.to_string_lossy().replace('\\', "/");
        let escaped: String = text
            .bytes()
            .map(|b| if b.is_ascii_alphanumeric() || b"/:._-".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect();
        let url = format!("file://{}{escaped}#7", if text.starts_with('/') { "" } else { "/" });
        fs::write(dir.join("app.rux"), format!(r#"<template><screen><image src="{url}" /></screen></template>"#)).unwrap();

        let doc = Document::load(dir.join("app.rux")).expect("load app");
        let img = doc.root.children[0].image.as_ref().expect("image node");
        assert_eq!(img.intrinsic, (3.0, 2.0));
        assert_eq!(img.src, url, "a URL is kept as written");
        assert!(rux_layout::read_image_bytes(&url).is_some_and(|b| !b.is_empty()), "the painter reads it too");
        assert!(!is_url(r"C:\a.png") && is_url("blob:https://x/1") && is_url("content://media/1"));

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&elsewhere);
    }

    fn caret_of(node: &LayoutNode, model: &str) -> Option<usize> {
        if node.model.as_deref() == Some(model) {
            return node.children.first()?.text.as_ref()?.caret;
        }
        node.children.iter().find_map(|c| caret_of(c, model))
    }

    /// Moving focus must clear the caret in the input you left. It used to only
    /// ever *set* one, so the old input kept painting a caret until some
    /// unrelated rebuild happened to wipe it.
    #[test]
    fn focus_moves_the_caret_out_of_the_old_input() {
        let mut doc = Document::from_source(
            "<template><screen>             <input r-model=\"name\" /><input r-model=\"city\" />             </screen></template>
             <script>let name = signal(\"abc\"); let city = signal(\"xyz\");</script>",
        )
        .expect("load");

        doc.set_focus(Some(Focus::at("name", 2)));
        assert_eq!(caret_of(&doc.root, "name"), Some(2));
        assert_eq!(caret_of(&doc.root, "city"), None);

        // Focus the other field: the first one must lose its caret immediately,
        // with no rebuild in between.
        doc.set_focus(Some(Focus::at("city", 1)));
        assert_eq!(caret_of(&doc.root, "name"), None, "old input kept its caret");
        assert_eq!(caret_of(&doc.root, "city"), Some(1));

        // Tapping outside clears both.
        doc.set_focus(None);
        assert_eq!(caret_of(&doc.root, "name"), None);
        assert_eq!(caret_of(&doc.root, "city"), None);
    }

    fn selection_of(node: &LayoutNode, model: &str) -> Option<(usize, usize)> {
        if node.model.as_deref() == Some(model) {
            return node.children.first()?.text.as_ref()?.selection;
        }
        node.children.iter().find_map(|c| selection_of(c, model))
    }

    fn preedit_of(node: &LayoutNode, model: &str) -> Option<(usize, usize)> {
        if node.model.as_deref() == Some(model) {
            return node.children.first()?.text.as_ref()?.preedit;
        }
        node.children.iter().find_map(|c| preedit_of(c, model))
    }

    fn two_inputs() -> Document {
        Document::from_source(
            "<template><screen>             <input r-model=\"name\" /><input r-model=\"city\" />             </screen></template>
             <script>let name = signal(\"abc\"); let city = signal(\"xyz\");</script>",
        )
        .expect("load")
    }

    /// The selection is the range between anchor and caret, either way round, and
    /// only the focused input has one.
    #[test]
    fn selection_paints_only_in_the_focused_input() {
        let mut doc = two_inputs();

        doc.set_focus(Some(Focus { model: "name".into(), row: None, instance: None, caret: 3, anchor: 1, preedit: None }));
        assert_eq!(selection_of(&doc.root, "name"), Some((1, 3)));
        assert_eq!(selection_of(&doc.root, "city"), None);

        // Dragging leftwards puts the caret *before* the anchor; same range.
        doc.set_focus(Some(Focus { model: "name".into(), row: None, instance: None, caret: 1, anchor: 3, preedit: None }));
        assert_eq!(selection_of(&doc.root, "name"), Some((1, 3)));
    }

    /// The negative case, which is where the caret bug lived: moving focus must
    /// *clear* the old input's selection, not just set the new one's. A rebuild
    /// isn't required to notice.
    #[test]
    fn focus_moves_the_selection_out_of_the_old_input() {
        let mut doc = two_inputs();

        doc.set_focus(Some(Focus { model: "name".into(), row: None, instance: None, caret: 3, anchor: 0, preedit: None }));
        assert_eq!(selection_of(&doc.root, "name"), Some((0, 3)));

        doc.set_focus(Some(Focus { model: "city".into(), row: None, instance: None, caret: 2, anchor: 0, preedit: None }));
        assert_eq!(selection_of(&doc.root, "name"), None, "old input kept its selection");
        assert_eq!(selection_of(&doc.root, "city"), Some((0, 2)));

        doc.set_focus(None);
        assert_eq!(selection_of(&doc.root, "name"), None);
        assert_eq!(selection_of(&doc.root, "city"), None);
    }

    /// `r-key` stamps each row with what it stands for, and the stamp survives
    /// a reorder: after reversing the data, the row carrying key `b` is the one
    /// at the front. Nothing consumes this yet (see the note on
    /// `LayoutNode::key`), but it is the only thing in a document that says a
    /// row is the same row.
    #[test]
    fn a_key_identifies_a_row_across_a_reorder() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <text r-for=\"row in rows\" r-key=\"row.id\">{{ row.text }}</text>\
             </screen></template>
             <script>\
               let rows = signal([\
                 #{ id: \"a\", text: \"alpha\" },\
                 #{ id: \"b\", text: \"bravo\" }\
               ]);\
               </script>",
        )
        .expect("load");
        let keys = |d: &Document| -> Vec<Option<String>> {
            d.root.children.iter().map(|c| c.key.clone()).collect()
        };
        assert_eq!(keys(&doc), vec![Some("a".into()), Some("b".into())]);

        assert!(
            doc.apply_handler(
                "rows = [#{ id: \"b\", text: \"bravo\" }, #{ id: \"a\", text: \"alpha\" }];"
            ),
            "the reorder changed a signal"
        );
        assert_eq!(
            keys(&doc),
            vec![Some("b".into()), Some("a".into())],
            "the keys moved with their rows"
        );
        assert!(find_text(&doc.root, "bravo"));
    }

    /// Every row of a list is bound to the same `r-model` text, so a model on
    /// its own cannot say which row the caret is in. Before the row was part of
    /// focus, setting the caret in one row put a caret in *every* row of the
    /// list at once.
    fn keyed_inputs() -> Document {
        Document::from_source(
            "<template><screen>\
               <view r-for=\"row in rows\" r-key=\"row.id\">\
                 <input r-model=\"draft\" />\
               </view>\
             </screen></template>
             <script>\
               let rows = signal([#{ id: \"a\" }, #{ id: \"b\" }]);\
               let draft = signal(\"hello\");\
             </script>",
        )
        .expect("load")
    }

    /// The caret inside a keyed row belongs to that row alone.
    #[test]
    fn only_the_focused_row_gets_a_caret() {
        let mut doc = keyed_inputs();
        doc.set_focus(Some(Focus::at_row("draft", Some("b".into()), 2)));

        let carets: Vec<Option<usize>> = doc
            .root
            .children
            .iter()
            .map(|row| caret_of(row, "draft"))
            .collect();
        assert_eq!(
            carets,
            vec![None, Some(2)],
            "the caret is in row b only, not in every row bound to `draft`"
        );
    }

    /// And it stays with its row when the list is reordered, rather than with
    /// the position the row used to hold. Nothing is remapped to achieve this:
    /// the identity *is* the row, so the caret lands wherever that row went.
    #[test]
    fn the_caret_follows_its_row_across_a_reorder() {
        let mut doc = keyed_inputs();
        doc.set_focus(Some(Focus::at_row("draft", Some("b".into()), 2)));

        assert!(
            doc.apply_handler("rows = [#{ id: \"b\" }, #{ id: \"a\" }];"),
            "the reorder changed a signal"
        );
        assert_eq!(doc.root.children[0].key.as_deref(), Some("b"), "row b is first now");

        let carets: Vec<Option<usize>> = doc
            .root
            .children
            .iter()
            .map(|row| caret_of(row, "draft"))
            .collect();
        assert_eq!(
            carets,
            vec![Some(2), None],
            "the caret moved with row b instead of staying in the first slot"
        );
    }

    /// A row's field can be read and written, which needs that row's loop
    /// variable in scope: the `r-model` is recorded as written, so
    /// `rows[row.at.trunc()].note` is not an expression without `row`. Reading
    /// it raw returned "" and warned `Variable not found`, and writing it set a
    /// scope variable *named* `rows[row.at.trunc()].note`, leaving the real
    /// target untouched. Typing into a row's field did nothing at all.
    #[test]
    fn a_rows_field_reads_and_writes_in_its_own_scope() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <input r-for=\"row in rows\" r-key=\"row.id\" r-model=\"rows[row.at.trunc()].note\" />\
             </screen></template>
             <script>\
               let rows = signal([\
                 #{ id: \"a\", at: 0, note: \"alpha\" },\
                 #{ id: \"b\", at: 1, note: \"bravo\" }\
               ]);\
             </script>",
        )
        .expect("load");
        let model = "rows[row.at.trunc()].note";

        assert_eq!(doc.value_in(model, Some("a"), None), "alpha");
        assert_eq!(doc.value_in(model, Some("b"), None), "bravo", "each row reads its own value");

        doc.apply_edit_in(model, Some("b"), None, "bravo!");
        assert_eq!(doc.value_in(model, Some("b"), None), "bravo!", "the edit landed");
        assert_eq!(doc.value_in(model, Some("a"), None), "alpha", "and only in that row");
    }

    /// An `r-model` that is a path rather than a bare signal is written through
    /// too. This never worked, in or out of a list.
    #[test]
    fn a_path_model_is_assigned_not_shadowed() {
        let mut doc = Document::from_source(
            "<template><screen><input r-model=\"user.name\" /></screen></template>
             <script>let user = signal(#{ name: \"ada\" });</script>",
        )
        .expect("load");

        doc.apply_edit("user.name", "grace");
        assert_eq!(doc.value_in("user.name", None, None), "grace");
    }

    /// A value containing quotes and backslashes survives being written, since
    /// the write runs as script and the text is a person's typing.
    #[test]
    fn an_awkward_value_survives_the_round_trip() {
        let mut doc = two_inputs();
        let awkward = "she said \"hi\" \\ then left";
        doc.apply_edit("name", awkward);
        assert_eq!(doc.value_in("name", None, None), awkward);
    }

    /// Write a component with a `<slot />` and a document that fills it, in a
    /// temp dir, then load it. Returns the document.
    fn with_component(component: &str, app: &str) -> Document {
        use std::fs;
        // A counter as well as the clock: tests run in parallel, two of them
        // could read the same time, and the second then wrote its component
        // over the first's. Seen once as a failure of a test that passed on
        // every rerun.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rux_slot_{}_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("components")).unwrap();
        fs::write(dir.join("components/card.rux"), component).unwrap();
        fs::write(dir.join("app.rux"), app).unwrap();
        let doc = Document::load(dir.join("app.rux")).expect("load");
        let _ = fs::remove_dir_all(&dir);
        doc
    }

    /// What the probe store's signal `name` holds, as text.
    fn probe_value(doc: &Document, name: &str) -> String {
        doc.engine.signal_value(&format!("stores/probe::{name}")).map(|v| v.to_display()).unwrap_or_default()
    }

    /// [`with_component`], with a store beside them: `stores/probe.rux`,
    /// which either may import (`use stores::probe;`). A component's names
    /// are its own, so what it shares with the document goes through one
    /// (step 7.4 of `docs/archive/language-build-log.md`). Its state reads back from the
    /// engine by its linked name, `stores/probe::name`.
    fn with_store(component: &str, app: &str, store: &str) -> Document {
        use std::fs;
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rux_store_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("components")).unwrap();
        fs::create_dir_all(dir.join("stores")).unwrap();
        fs::write(dir.join("components/card.rux"), component).unwrap();
        fs::write(dir.join("stores/probe.rux"), store).unwrap();
        fs::write(dir.join("app.rux"), app).unwrap();
        let doc = Document::load(dir.join("app.rux")).expect("load");
        let _ = fs::remove_dir_all(&dir);
        doc
    }

    /// The point of scoping: two instances of one component are two separate
    /// sets of state. Their scripts used to be merged into the single shared
    /// script, so both `<counter>` elements counted the same number.
    #[test]
    fn two_instances_keep_their_own_state() {
        let doc = with_component(
            "<template><view class=\"card\">\
               <text>{{ count }}</text>\
               <view @tap=\"count = count + 1\"><text>add</text></view>\
             </view></template>\n\
             <script>\nlet count = signal(0);\n</script>",
            "<template><screen><card /><card /></screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        // Two instances, two keys, and neither is a document signal.
        assert_eq!(doc.instances.len(), 2, "one entry per instance: {:?}", doc.instances);
        assert!(
            doc.instances.values().all(|i| i.state.iter().any(|(n, _)| n == "count")),
            "each holds its own `count`: {:?}",
            doc.instances
        );
    }

    /// Tapping inside one instance moves that instance's state and no other's.
    #[test]
    fn a_handler_moves_only_its_own_instance() {
        let mut doc = with_component(
            "<template><view>\
               <text>{{ label }}:{{ count }}</text>\
               <view @tap=\"count = count + 1\"><text>add</text></view>\
             </view></template>\n\
             <script>\nlet count = signal(0);\n</script>",
            "<template><screen>\
               <card :label=\"&quot;a&quot;\" /><card :label=\"&quot;b&quot;\" />\
             </screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        assert!(find_text(&doc.root, "a:0"), "{:?}", text_of(&doc.root));
        assert!(find_text(&doc.root, "b:0"), "{:?}", text_of(&doc.root));

        // The second card's handler, found the way the shell finds it: by the
        // instance recorded on the node it was tapped on.
        let second = doc.root.children[1].clone();
        let button = second.children.iter().find(|c| c.on_tap.is_some()).expect("a tappable box");
        let (src, instance) = (button.on_tap.clone().unwrap(), button.instance.clone());
        assert!(instance.is_some(), "the node knows which instance it is in");

        assert!(doc.apply_handler_in(&src, instance.as_deref()), "the tap changed state");
        assert!(find_text(&doc.root, "b:1"), "the tapped card counted: {:?}", text_of(&doc.root));
        assert!(
            find_text(&doc.root, "a:0"),
            "and the other one did not: {:?}",
            text_of(&doc.root)
        );
    }

    /// Tap the one tappable box in a subtree, the way the shell would: with the
    /// instance recorded on the node it was tapped on.
    fn tap(doc: &mut Document, node: &LayoutNode) -> bool {
        fn find(node: &LayoutNode) -> Option<&LayoutNode> {
            if node.on_tap.is_some() {
                return Some(node);
            }
            node.children.iter().find_map(find)
        }
        let button = find(node).expect("a tappable box").clone();
        doc.apply_handler_in(&button.on_tap.clone().unwrap(), button.instance.as_deref())
    }

    /// The other half of props: something comes back out. Without this a
    /// component can only ever be told things, so every piece of state a caller
    /// cares about has to be hoisted out of the component that owns it.
    #[test]
    fn an_emitted_event_runs_the_callers_handler() {
        let mut doc = with_component(
            "<template><view>\
               <view @tap=\"emit(&quot;bumped&quot;)\"><text>add</text></view>\
             </view></template>",
            "<template><screen>\
               <text>total {{ total }}</text>\
               <card @bumped=\"total = total + 1\" />\
             </screen></template>\n\
             <script>\nuse components::card;\nlet total = signal(0);\n</script>",
        );
        let card = doc.root.children[1].clone();
        assert!(tap(&mut doc, &card), "the tap reached the caller");
        assert!(find_text(&doc.root, "total 1"), "{:?}", text_of(&doc.root));
        let card = doc.root.children[1].clone();
        assert!(tap(&mut doc, &card), "and again");
        assert!(find_text(&doc.root, "total 2"), "{:?}", text_of(&doc.root));
    }

    /// A payload arrives as `event`, so a component can say *what* happened
    /// rather than only that something did.
    #[test]
    fn an_event_carries_its_payload() {
        let mut doc = with_component(
            "<template><view>\
               <view @tap=\"emit(&quot;picked&quot;, label)\"><text>pick</text></view>\
             </view></template>",
            "<template><screen>\
               <text>chose {{ chosen }}</text>\
               <card :label=\"&quot;blue&quot;\" @picked=\"chosen = event\" />\
             </screen></template>\n\
             <script>\nuse components::card;\nlet chosen = signal(\"nothing\");\n</script>",
        );
        let card = doc.root.children[1].clone();
        assert!(tap(&mut doc, &card), "the tap reached the caller");
        assert!(find_text(&doc.root, "chose blue"), "{:?}", text_of(&doc.root));
    }

    /// The listener body is the *caller's* code and must run in the caller's
    /// scope. Run in the instance's, it would write to a variable of the same
    /// name inside the component, or to nothing at all, and look like it worked.
    #[test]
    fn a_listener_runs_in_the_callers_scope() {
        let mut doc = with_component(
            "<template><view>\
               <text>inner {{ total }}</text>\
               <view @tap=\"emit(&quot;bumped&quot;)\"><text>add</text></view>\
             </view></template>\n\
             <script>\nlet total = signal(100);\n</script>",
            "<template><screen>\
               <text>outer {{ total }}</text>\
               <card @bumped=\"total = total + 1\" />\
             </screen></template>\n\
             <script>\nuse components::card;\nlet total = signal(0);\n</script>",
        );
        let card = doc.root.children[1].clone();
        assert!(tap(&mut doc, &card));
        assert!(find_text(&doc.root, "outer 1"), "the caller's own: {:?}", text_of(&doc.root));
        assert!(
            find_text(&doc.root, "inner 100"),
            "the component's like-named state is untouched: {:?}",
            text_of(&doc.root)
        );
    }

    /// A component offers events; a caller takes the ones it wants. Emitting
    /// one nobody listens to is ordinary, and must not fail or warn.
    #[test]
    fn an_event_with_no_listener_is_ignored() {
        let _ = take_warnings();
        let mut doc = with_component(
            "<template><view>\
               <view @tap=\"count = count + 1; emit(&quot;bumped&quot;)\"><text>add</text></view>\
               <text>{{ count }}</text>\
             </view></template>\n\
             <script>\nlet count = signal(0);\n</script>",
            "<template><screen><card /></screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        let card = doc.root.children[0].clone();
        assert!(tap(&mut doc, &card), "the handler's own work still happened");
        assert!(find_text(&doc.root, "1"), "{:?}", text_of(&doc.root));
        assert!(take_warnings().is_empty(), "an unheard event is not a mistake");
    }

    /// `emit` outside a component has nobody to tell. Silence there would be a
    /// handler that plainly expected something to happen and did nothing.
    #[test]
    fn emit_outside_a_component_warns() {
        let _ = take_warnings();
        let mut doc = Document::from_source(
            "<template><screen><view @tap=\"emit(&quot;bumped&quot;)\"><text>go</text></view></screen></template>",
        )
        .expect("loads");
        let button = doc.root.children[0].clone();
        doc.apply_handler_in(&button.on_tap.clone().unwrap(), None);
        let warnings = doc.diagnostics().warnings.clone();
        assert!(
            warnings.iter().any(|w| w.message.contains("no caller")),
            "the warning says why nothing happened: {warnings:?}"
        );
    }

    /// Write a document with a router over three views, in a temp dir.
    ///
    /// `home` and `settings` are plain; `user` reads an `:id` captured from the
    /// path and counts taps, so a test can tell whether a view's state survived
    /// a navigation.
    fn with_router(app: &str) -> Document {
        use std::fs;
        let dir = std::env::temp_dir().join(format!(
            "rux_router_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("components")).unwrap();
        fs::write(dir.join("components/home.rux"), "<template><text>the home page</text></template>")
            .unwrap();
        fs::write(
            dir.join("components/settings.rux"),
            "<template><text>settings live here</text></template>",
        )
        .unwrap();
        fs::write(
            dir.join("components/user.rux"),
            "<template><view>\
               <text>user {{ id }} seen {{ seen }}</text>\
               <view @tap=\"seen = seen + 1\"><text>look</text></view>\
             </view></template>\n\
             <script>\nlet seen = signal(0);\n</script>",
        )
        .unwrap();
        fs::write(
            dir.join("components/missing.rux"),
            "<template><text>no such page</text></template>",
        )
        .unwrap();
        fs::write(dir.join("app.rux"), app).unwrap();
        let doc = Document::load(dir.join("app.rux")).expect("load");
        let _ = fs::remove_dir_all(&dir);
        doc
    }

    /// The standard three-route app, used by most of the router tests.
    fn router_app() -> Document {
        with_router(
            "<template><screen>\
               <text to=\"/\">home</text>\
               <text to=\"/settings\">settings</text>\
               <router>\
                 <route path=\"/\" view=\"home\" />\
                 <route path=\"/settings\" view=\"settings\" />\
                 <route path=\"/user/:id\" view=\"user\" />\
                 <route fallback view=\"missing\" />\
               </router>\
             </screen></template>\n\
             <script>\nuse components::home;\nuse components::settings;\n\
             use components::user;\nuse components::missing;\n</script>",
        )
    }

    /// A router with one level of children, written the way vue-router writes
    /// one: relative child paths, an index child, and a `<router-view />` in the
    /// parent view.
    fn nested_router_app() -> Document {
        use std::fs;
        let dir = std::env::temp_dir().join(format!(
            "rux_nested_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("components")).unwrap();
        fs::write(dir.join("components/home.rux"), "<template><text>the home page</text></template>")
            .unwrap();
        fs::write(
            dir.join("components/crew.rux"),
            "<template><view>\
               <text>crew list, seen {{ seen }}</text>\
               <router-view />\
             </view></template>\n\
             <script>\nlet seen = signal(0);\n</script>",
        )
        .unwrap();
        fs::write(
            dir.join("components/pick.rux"),
            "<template><text>pick somebody</text></template>",
        )
        .unwrap();
        fs::write(
            dir.join("components/detail.rux"),
            "<template><text>detail for {{ id }}</text></template>",
        )
        .unwrap();
        fs::write(
            dir.join("components/missing.rux"),
            "<template><text>no such page</text></template>",
        )
        .unwrap();
        fs::write(
            dir.join("app.rux"),
            "<template><screen>\
               <text>params say {{ params?.id ?? \"none\" }}</text>\
               <router>\
                 <route path=\"/\" view=\"home\" />\
                 <route path=\"/crew\" view=\"crew\">\
                   <route path=\"\" view=\"pick\" />\
                   <route name=\"crew-detail\" path=\":id\" view=\"detail\" />\
                 </route>\
                 <route fallback view=\"missing\" />\
               </router>\
             </screen></template>\n\
             <script>\nuse components::home;\nuse components::crew;\n\
             use components::pick;\nuse components::detail;\n\
             use components::missing;\n</script>",
        )
        .unwrap();
        let doc = Document::load(dir.join("app.rux")).expect("load");
        let _ = fs::remove_dir_all(&dir);
        doc
    }

    /// A child path is relative, and the parent view stays on screen with the
    /// child inside its outlet.
    #[test]
    fn a_child_route_renders_inside_its_parent() {
        let mut doc = nested_router_app();
        doc.navigate("/crew/grace");
        let shown = text_of(&doc.root).join("|");
        assert!(shown.contains("crew list"), "the parent is still there: {shown}");
        assert!(shown.contains("detail for grace"), "with the child inside it: {shown}");
        assert!(!shown.contains("pick somebody"), "and not the index child: {shown}");
    }

    /// The parent's own path renders the index child, which is what `path=""`
    /// is for.
    #[test]
    fn the_parent_path_renders_the_index_child() {
        let mut doc = nested_router_app();
        doc.navigate("/crew");
        let shown = text_of(&doc.root).join("|");
        assert!(shown.contains("crew list"), "{shown}");
        assert!(shown.contains("pick somebody"), "the index child fills the outlet: {shown}");
    }

    /// A path that matches a parent but nothing under it is not a half match:
    /// it falls through to the fallback, exactly as vue-router does.
    #[test]
    fn an_unmatched_tail_falls_through_to_the_fallback() {
        let mut doc = nested_router_app();
        doc.navigate("/crew/grace/extra");
        let shown = text_of(&doc.root).join("|");
        assert!(shown.contains("no such page"), "{shown}");
        assert!(!shown.contains("crew list"), "the parent did not half-match: {shown}");
    }

    /// Parameters are merged down the chain, so the `params` signal outside the
    /// router sees what a *child* captured.
    #[test]
    fn a_child_parameter_reaches_the_params_signal() {
        let mut doc = nested_router_app();
        doc.navigate("/crew/ada");
        let shown = text_of(&doc.root).join("|");
        assert!(shown.contains("params say ada"), "{shown}");
    }

    /// A name on a child route resolves to its full path, built from its
    /// ancestors. Without that, naming the leaf would be useless and every link
    /// would have to write the whole path out.
    #[test]
    fn a_named_child_route_resolves_to_its_full_path() {
        let mut doc = nested_router_app();
        assert!(doc.apply_handler("navigate(pathFor(\"crew-detail\", #{ id: \"grace\" }))"));
        assert_eq!(doc.engine_mut().get_string("route"), "/crew/grace");
        assert!(doc.diagnostics().is_empty(), "and quietly: {:?}", doc.diagnostics());
    }

    /// The parent keeps its instance while the child changes under it, which is
    /// what makes a list keep its scroll position and its state.
    #[test]
    fn the_parent_view_survives_a_child_change() {
        let mut doc = nested_router_app();
        doc.navigate("/crew/grace");
        assert!(doc.apply_handler("nothing = 1") || true);
        let before = doc.instances.len();
        doc.navigate("/crew/ada");
        let shown = text_of(&doc.root).join("|");
        assert!(shown.contains("detail for ada"), "{shown}");
        assert_eq!(before, doc.instances.len(), "the same instances, not a fresh set");
    }

    /// A parent view that forgets its outlet loses the child. Saying so is the
    /// whole reason the outlet reports whether it was used.
    #[test]
    fn a_nested_route_with_no_outlet_says_so() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!(
            "rux_nooutlet_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("components")).unwrap();
        fs::write(dir.join("components/crew.rux"), "<template><text>crew list</text></template>")
            .unwrap();
        fs::write(
            dir.join("components/detail.rux"),
            "<template><text>detail for {{ id }}</text></template>",
        )
        .unwrap();
        fs::write(
            dir.join("app.rux"),
            "<template><screen><router>               <route path=\"/crew\" view=\"crew\">                 <route path=\":id\" view=\"detail\" />               </route>             </router></screen></template>
             <script>
use components::crew;
use components::detail;
</script>",
        )
        .unwrap();
        let mut doc = Document::load(dir.join("app.rux")).expect("load");
        let _ = fs::remove_dir_all(&dir);
        doc.navigate("/crew/grace");
        let problems = format!("{:?}", doc.diagnostics());
        assert!(
            problems.contains("no <router-view />"),
            "the missing outlet is reported: {problems}"
        );
    }

    /// `<router-view />` outside a route's view has no chain to draw from, and
    /// rendering nothing in silence is the failure this warns about.
    #[test]
    fn an_outlet_outside_a_route_view_warns() {
        let doc = Document::from_source(
            "<template><screen><router-view /></screen></template>",
        )
        .expect("load");
        let problems = format!("{:?}", doc.diagnostics());
        assert!(problems.contains("not a route's view"), "{problems}");
    }

    /// The whole point: one path renders one view, and only that one.
    #[test]
    fn the_router_renders_the_matching_route() {
        let mut doc = router_app();
        assert!(find_text(&doc.root, "the home page"), "{:?}", text_of(&doc.root));
        assert!(!find_text(&doc.root, "settings live here"), "and not the others");

        assert!(doc.navigate("/settings"), "navigating changed something");
        assert!(find_text(&doc.root, "settings live here"), "{:?}", text_of(&doc.root));
        assert!(!find_text(&doc.root, "the home page"), "the old view is gone");
    }

    /// A `:segment` is captured and handed to the view as a prop, which is what
    /// makes a list-detail app expressible at all.
    #[test]
    fn a_path_parameter_reaches_the_view() {
        let mut doc = router_app();
        doc.navigate("/user/7");
        assert!(find_text(&doc.root, "user 7 seen 0"), "{:?}", text_of(&doc.root));
        doc.navigate("/user/12");
        assert!(find_text(&doc.root, "user 12 seen 0"), "{:?}", text_of(&doc.root));
    }

    /// A path nothing matches renders the fallback, not a blank screen.
    #[test]
    fn an_unmatched_path_falls_back() {
        let mut doc = router_app();
        doc.navigate("/nowhere");
        assert!(find_text(&doc.root, "no such page"), "{:?}", text_of(&doc.root));
    }

    /// A deep link opens the app on the page it names, not on `/`. Without
    /// this a shared URL always landed on the home page, whatever it said.
    #[test]
    fn a_document_can_start_somewhere_other_than_root() {
        let mut doc = router_app();
        assert!(doc.start_at("/user/7"), "the document moved off the home page");
        assert_eq!(doc.route(), "/user/7");
        assert!(find_text(&doc.root, "user 7 seen 0"), "{:?}", text_of(&doc.root));
    }

    /// The arrival page is the *first* page. Seeding `/` underneath it would
    /// invent a visit that never happened and give Back somewhere to go.
    #[test]
    fn starting_at_a_path_leaves_nothing_behind_it() {
        let mut doc = router_app();
        doc.start_at("/settings");
        assert_eq!(doc.history_position(), (0, 1));
        assert!(!doc.back(), "there is nowhere back to");
        assert_eq!(doc.route(), "/settings");
    }

    /// An empty path matches no route at all, and a browser can report one from
    /// a `file://` URL. It means the root.
    #[test]
    fn starting_at_nothing_starts_at_the_root() {
        let mut doc = router_app();
        doc.start_at("");
        assert_eq!(doc.route(), ROOT_PATH);
        assert!(find_text(&doc.root, "the home page"), "{:?}", text_of(&doc.root));
    }

    /// What a host history mirrors with: it stamps an index on each entry and
    /// hands the same index back, because the browser reports where Back landed
    /// rather than which way it went, and can move several entries at once.
    #[test]
    fn the_history_can_be_walked_by_index() {
        let mut doc = router_app();
        doc.navigate("/settings");
        doc.navigate("/user/3");
        assert_eq!(doc.history_position(), (2, 3));

        assert!(doc.go_to(0), "jumped two entries at once, as a long-press Back does");
        assert_eq!(doc.route(), ROOT_PATH);
        assert_eq!(doc.history_position(), (0, 3), "jumping is not a visit: nothing was dropped");

        assert!(doc.go_to(2), "and forward again to where it had been");
        assert_eq!(doc.route(), "/user/3");
    }

    /// An index that is not there means the two histories have drifted. Refused
    /// rather than clamped: landing somewhere near would hide the drift.
    #[test]
    fn an_out_of_range_history_index_is_refused() {
        let mut doc = router_app();
        doc.navigate("/settings");
        assert!(!doc.go_to(9), "there is no ninth entry");
        assert!(!doc.go_to(1), "already there");
        assert_eq!(doc.route(), "/settings");
    }

    /// `replace` goes somewhere instead of here, which is what a redirect
    /// needs. Done with `navigate`, the redirecting page stays in the history,
    /// so Back lands on it and is redirected forward again and the user is
    /// stuck. There is no way to work around that in userland.
    #[test]
    fn replace_leaves_no_entry_to_go_back_to() {
        let mut doc = router_app();
        doc.navigate("/settings");
        assert!(doc.replace("/user/1"), "the document moved");
        assert_eq!(doc.route(), "/user/1");
        assert_eq!(doc.history_position(), (1, 2), "it took the entry, it did not add one");

        assert!(doc.back(), "back goes past the page that was replaced");
        assert_eq!(doc.route(), ROOT_PATH, "and lands on the one before it");
    }

    /// A redirect written the way it actually gets written.
    #[test]
    fn a_handler_can_replace_the_current_page() {
        let mut doc = with_router(
            "<template><screen>\
               <view @tap=\"replace(&quot;/settings&quot;)\"><text>go</text></view>\
               <router>\
                 <route path=\"/\" view=\"home\" />\
                 <route path=\"/settings\" view=\"settings\" />\
                 <route fallback view=\"missing\" />\
               </router>\
             </screen></template>\n\
             <script>\nuse components::home;\nuse components::settings;\n\
             use components::missing;\n</script>",
        );
        let button = doc.root.children[0].clone();
        assert!(doc.apply_handler(&button.on_tap.clone().expect("a tap")));
        assert_eq!(doc.route(), "/settings");
        assert_eq!(doc.history_position(), (0, 1), "nothing was added to go back to");
    }

    /// The matched view already gets its parameters as props. Anything *around*
    /// the router did not: a title bar is in the document's own layout, so the
    /// `id` in `/user/7` was invisible to it. That is what `params` is for.
    #[test]
    fn params_are_readable_outside_the_matched_view() {
        let mut doc = with_router(
            "<template><screen>\
               <text>looking at {{ params.id }}</text>\
               <router>\
                 <route path=\"/\" view=\"home\" />\
                 <route path=\"/user/:id\" view=\"user\" />\
                 <route fallback view=\"missing\" />\
               </router>\
             </screen></template>\n\
             <script>\nuse components::home;\nuse components::user;\n\
             use components::missing;\n</script>",
        );
        doc.navigate("/user/7");
        assert!(find_text(&doc.root, "looking at 7"), "{:?}", text_of(&doc.root));
        // And it empties again when the next route captures nothing, rather
        // than keeping the last page's answer.
        doc.navigate("/");
        assert!(find_text(&doc.root, "looking at"), "{:?}", text_of(&doc.root));
        assert!(!find_text(&doc.root, "looking at 7"), "{:?}", text_of(&doc.root));
    }

    /// What a Back button binds to in order to grey itself out. Signals rather
    /// than functions, because disabling a button is a `:class`, and a `:class`
    /// reads signals.
    #[test]
    fn the_history_says_whether_it_can_be_walked() {
        let mut doc = router_app();
        assert_eq!(doc.value_in("can_go_back", None, None), "false", "nothing behind the first page");
        assert_eq!(doc.value_in("can_go_forward", None, None), "false");

        doc.navigate("/settings");
        assert_eq!(doc.value_in("can_go_back", None, None), "true");
        assert_eq!(doc.value_in("can_go_forward", None, None), "false", "nothing ahead of the last page");

        doc.back();
        assert_eq!(doc.value_in("can_go_back", None, None), "false");
        assert_eq!(doc.value_in("can_go_forward", None, None), "true", "the page just left is ahead");

        // Somewhere new drops what was ahead, so forward closes again.
        doc.navigate("/user/1");
        assert_eq!(doc.value_in("can_go_forward", None, None), "false");
    }

    /// A query is an argument to a page, not a different page. So it does not
    /// take part in matching, and `route` does not carry it: every
    /// `route == "/search"` already written keeps meaning what it says.
    #[test]
    fn a_query_is_readable_and_does_not_change_the_page() {
        let mut doc = with_router(
            "<template><screen>\
               <text>looking for {{ query.q }}</text>\
               <router>\
                 <route path=\"/\" view=\"home\" />\
                 <route path=\"/settings\" view=\"settings\" />\
                 <route fallback view=\"missing\" />\
               </router>\
             </screen></template>\n\
             <script>\nuse components::home;\nuse components::settings;\n\
             use components::missing;\n</script>",
        );
        doc.navigate("/settings?q=dark+mode&page=2");
        assert_eq!(doc.route(), "/settings", "the path alone");
        assert_eq!(doc.location(), "/settings?q=dark+mode&page=2", "the whole address");
        assert!(find_text(&doc.root, "settings live here"), "it matched: {:?}", text_of(&doc.root));
        assert!(find_text(&doc.root, "looking for dark mode"), "{:?}", text_of(&doc.root));

        // And the history holds the whole address, so Back restores what was
        // being searched for rather than a bare page.
        doc.navigate("/");
        assert!(!find_text(&doc.root, "looking for dark mode"), "{:?}", text_of(&doc.root));
        doc.back();
        assert_eq!(doc.location(), "/settings?q=dark+mode&page=2");
        assert!(find_text(&doc.root, "looking for dark mode"), "{:?}", text_of(&doc.root));
    }

    /// A path is written into every link that leads to it, so a URL scheme that
    /// can never be changed afterwards is not much of a scheme. `path_for`
    /// returns a string, so it composes with `navigate`, `replace`, `to` and
    /// `:to` rather than needing a second form of each.
    #[test]
    fn a_named_route_builds_its_own_path() {
        let mut doc = with_router(
            "<template><screen>\
               <view @tap=\"navigate(pathFor(&quot;who&quot;, #{ id: &quot;7&quot; }))\">\
                 <text>go</text>\
               </view>\
               <router>\
                 <route path=\"/\" view=\"home\" />\
                 <route name=\"who\" path=\"/user/:id\" view=\"user\" />\
                 <route fallback view=\"missing\" />\
               </router>\
             </screen></template>\n\
             <script>\nuse components::home;\nuse components::user;\n\
             use components::missing;\n</script>",
        );
        let button = doc.root.children[0].clone();
        assert!(doc.apply_handler(&button.on_tap.clone().expect("a tap")));
        assert_eq!(doc.route(), "/user/7");
        assert!(find_text(&doc.root, "user 7 seen 0"), "{:?}", text_of(&doc.root));
    }

    /// Whatever the pattern does not take becomes a query, which is what makes
    /// `path_for` usable for a route with no path parameters at all.
    #[test]
    fn path_for_puts_what_is_left_over_in_the_query() {
        let mut doc = with_router(
            "<template><screen>\
               <view @tap=\"navigate(pathFor(&quot;who&quot;, \
                 #{ id: &quot;7&quot;, tab: &quot;posts&quot; }))\">\
                 <text>go</text>\
               </view>\
               <text>tab {{ query.tab }}</text>\
               <router>\
                 <route path=\"/\" view=\"home\" />\
                 <route name=\"who\" path=\"/user/:id\" view=\"user\" />\
                 <route fallback view=\"missing\" />\
               </router>\
             </screen></template>\n\
             <script>\nuse components::home;\nuse components::user;\n\
             use components::missing;\n</script>",
        );
        let button = doc.root.children[0].clone();
        doc.apply_handler(&button.on_tap.clone().expect("a tap"));
        assert_eq!(doc.location(), "/user/7?tab=posts");
        assert_eq!(doc.route(), "/user/7", "the leftover did not become a path segment");
        assert!(find_text(&doc.root, "tab posts"), "{:?}", text_of(&doc.root));
    }

    /// A value carrying a `/` or a `&` must survive being put in a URL and read
    /// back, or it would silently become extra path segments or extra
    /// parameters.
    #[test]
    fn path_for_escapes_what_it_is_given() {
        let mut doc = with_router(
            "<template><screen>\
               <view @tap=\"navigate(pathFor(&quot;who&quot;, \
                 #{ id: &quot;a/b&quot;, q: &quot;x&amp;y z&quot; }))\">\
                 <text>go</text>\
               </view>\
               <text>q is {{ query.q }}</text>\
               <router>\
                 <route path=\"/\" view=\"home\" />\
                 <route name=\"who\" path=\"/user/:id\" view=\"user\" />\
                 <route fallback view=\"missing\" />\
               </router>\
             </screen></template>\n\
             <script>\nuse components::home;\nuse components::user;\n\
             use components::missing;\n</script>",
        );
        let button = doc.root.children[0].clone();
        doc.apply_handler(&button.on_tap.clone().expect("a tap"));
        assert_eq!(doc.location(), "/user/a%2Fb?q=x%26y%20z");
        assert!(find_text(&doc.root, "user a/b"), "the id came back whole: {:?}", text_of(&doc.root));
        assert!(find_text(&doc.root, "q is x&y z"), "and so did the query: {:?}", text_of(&doc.root));
    }

    fn at_y(y: f32) -> Vec<Offset> {
        vec![Offset { x: 0.0, y }]
    }

    /// The flag means *remember*, not *always restore*. Which of the two you
    /// get is decided by how you arrived: a page you open starts at the top, a
    /// page you go back to comes back where you left it. Always restoring would
    /// drop you into the middle of a page you had just opened for the first
    /// time, which reads as a bug.
    #[test]
    fn back_returns_to_where_the_page_was_left() {
        let mut doc = router_app();
        doc.record_scroll(&at_y(120.0));

        doc.navigate("/settings");
        assert_eq!(doc.take_scroll(), Some(Vec::new()), "a page being opened starts at the top");
        doc.record_scroll(&at_y(40.0));

        doc.back();
        assert_eq!(doc.take_scroll(), Some(at_y(120.0)), "and one returned to does not");
        doc.forward();
        assert_eq!(doc.take_scroll(), Some(at_y(40.0)), "forward is a return too");
    }

    /// Nothing to obey when nothing navigated, or every frame would drag the
    /// page back to wherever the last navigation put it.
    #[test]
    fn scrolling_alone_asks_for_nothing() {
        let mut doc = router_app();
        doc.navigate("/settings");
        assert!(doc.take_scroll().is_some(), "the navigation spoke");
        doc.record_scroll(&at_y(80.0));
        assert_eq!(doc.take_scroll(), None, "and then stopped speaking");
    }

    fn router_app_forgetting() -> Document {
        with_router(
            "<template><screen>\
               <router restore-scroll=\"false\">\
                 <route path=\"/\" view=\"home\" />\
                 <route path=\"/settings\" view=\"settings\" />\
                 <route fallback view=\"missing\" />\
               </router>\
             </screen></template>\n\
             <script>\nuse components::home;\nuse components::settings;\n\
             use components::missing;\n</script>",
        )
    }

    /// Turned off, every arrival is the top, including a return.
    #[test]
    fn restore_scroll_false_always_starts_at_the_top() {
        let mut doc = router_app_forgetting();
        doc.record_scroll(&at_y(150.0));
        doc.navigate("/settings");
        assert_eq!(doc.take_scroll(), Some(Vec::new()));
        doc.back();
        assert_eq!(doc.take_scroll(), Some(Vec::new()), "a return is the top too, when off");
    }

    /// A redirect is an arrival, not a return, so it lands at the top.
    #[test]
    fn a_replace_lands_at_the_top() {
        let mut doc = router_app();
        doc.record_scroll(&at_y(90.0));
        doc.replace("/settings");
        assert_eq!(doc.take_scroll(), Some(Vec::new()));
    }

    /// Android keeps the state as text while the process is gone. What comes
    /// back must be what went, strings with line breaks and spaces included.
    #[test]
    fn a_saved_state_reads_back_as_written() {
        let state = SavedState {
            entries: vec![
                ("/".into(), Vec::new()),
                ("/search?q=a b".into(), vec![Offset { x: 0.0, y: 120.5 }, Offset { x: 3.25, y: 0.0 }]),
            ],
            at: 1,
            focus: Some(SavedFocus {
                model: "draft".into(),
                row: Some("r 2".into()),
                instance: None,
                caret: 7,
                anchor: 3,
                text: Some("two\nlines \\ and a slash".into()),
            }),
            fields: vec![
                SavedField { model: "name".into(), text: "Ada Lovelace".into(), ..SavedField::default() },
                SavedField {
                    model: "note".into(),
                    row: Some("7".into()),
                    instance: Some("c 1".into()),
                    text: "field-text in\nthe text".into(),
                },
                SavedField { model: "empty".into(), ..SavedField::default() },
            ],
            picking: Some(("photo".into(), Some("r 2".into()), Some("c\n1".into()))),
        };
        assert_eq!(SavedState::decode(&state.encode()), Some(state));
        let bare = SavedState { entries: vec![("/".into(), Vec::new())], ..SavedState::default() };
        assert_eq!(SavedState::decode(&bare.encode()), Some(bare));
    }

    /// A state the build before this one saved still reads: an app update
    /// keeps the task, and nothing it wrote changed meaning.
    #[test]
    fn a_first_version_state_still_reads() {
        let state = SavedState::decode("rux-state 1\nat 0\nentry  /\nfocus 1 1 q\ntext a\n").expect("reads");
        assert_eq!(state.focus.and_then(|f| f.text).as_deref(), Some("a"));
        assert!(state.fields.is_empty());
    }

    /// Anything else starts the app fresh, which is always safe.
    #[test]
    fn a_saved_state_from_elsewhere_is_refused() {
        assert_eq!(SavedState::decode(""), None);
        assert_eq!(SavedState::decode("rux-state 3\nat 0\nentry  /\n"), None, "another version");
        assert_eq!(SavedState::decode("rux-state 2\nat 0\nentry  /\nfield-text x\n"), None, "text for no field");
        assert_eq!(SavedState::decode("rux-state 1\nat 1\nentry  /\n"), None, "at past the end");
        assert_eq!(SavedState::decode("rux-state 1\nat 0\n"), None, "no history");
        assert_eq!(SavedState::decode("rux-state 1\nat 0\nentry x /\n"), None, "bad scroll");
    }

    /// The history comes back, where the person was in it, and the page they
    /// were on comes back scrolled where they left it.
    #[test]
    fn a_restored_app_is_where_it_was() {
        let mut doc = router_app();
        doc.navigate("/settings");
        doc.record_scroll(&at_y(80.0));
        doc.navigate("/user/3");
        doc.record_scroll(&at_y(40.0));
        doc.back();
        let saved = doc.saved_state();

        let mut fresh = router_app();
        let _ = fresh.take_scroll();
        assert!(fresh.restore_state(&saved));
        assert_eq!(fresh.route(), "/settings");
        assert!(find_text(&fresh.root, "settings live here"), "{:?}", text_of(&fresh.root));
        assert_eq!(fresh.take_scroll(), Some(at_y(80.0)), "where it was left");
        assert_eq!(fresh.history_position(), (1, 3), "Back and Forward both still go somewhere");
        assert!(fresh.forward());
        assert_eq!(fresh.route(), "/user/3");
        assert_eq!(fresh.take_scroll(), Some(at_y(40.0)));
    }

    /// Where the person never left, the scroll comes back even with the
    /// Back-and-Forward flag off.
    #[test]
    fn a_restore_keeps_the_scroll_with_the_flag_off() {
        let mut doc = router_app_forgetting();
        doc.record_scroll(&at_y(60.0));
        let saved = doc.saved_state();
        let mut fresh = router_app_forgetting();
        fresh.restore_state(&saved);
        assert_eq!(fresh.take_scroll(), Some(at_y(60.0)));
    }

    /// A trailing slash is not a different path. Anyone typing one by hand
    /// produces both spellings and means the same place.
    #[test]
    fn a_trailing_slash_is_the_same_path() {
        let mut doc = router_app();
        doc.navigate("/settings/");
        assert!(find_text(&doc.root, "settings live here"), "{:?}", text_of(&doc.root));
    }

    /// `to="/path"` navigates when tapped: the spec's promise since v0.1.
    #[test]
    fn a_link_navigates_when_tapped() {
        let mut doc = router_app();
        let link = doc.root.children[1].clone();
        assert_eq!(link.access.role, rux_layout::AccessRole::Link, "announced as a link");
        assert!(doc.apply_handler(&link.on_tap.clone().expect("a link taps")));
        assert_eq!(doc.route(), "/settings");
        assert!(find_text(&doc.root, "settings live here"), "{:?}", text_of(&doc.root));
    }

    /// Back and forward walk the same list, and forward is only available after
    /// going back.
    #[test]
    fn history_walks_both_ways() {
        let mut doc = router_app();
        doc.navigate("/settings");
        doc.navigate("/user/3");
        assert!(!doc.forward(), "nothing ahead of the newest entry");

        assert!(doc.back(), "back to settings");
        assert_eq!(doc.route(), "/settings");
        assert!(doc.back(), "back to home");
        assert_eq!(doc.route(), "/");
        assert!(!doc.back(), "and no further");

        assert!(doc.forward(), "forward again");
        assert_eq!(doc.route(), "/settings");
        assert!(find_text(&doc.root, "settings live here"), "{:?}", text_of(&doc.root));
    }

    /// Going somewhere new after going back drops what was ahead, which is the
    /// behaviour a back button has everywhere else.
    #[test]
    fn a_new_path_after_going_back_drops_the_forward_entries() {
        let mut doc = router_app();
        doc.navigate("/settings");
        doc.back();
        doc.navigate("/user/1");
        assert!(!doc.forward(), "settings is no longer ahead: {:?}", doc.history);
        assert!(doc.back(), "but home is still behind");
        assert_eq!(doc.route(), "/");
    }

    /// Navigating to where we already are is not a visit. Otherwise tapping the
    /// current link fills the history with repeats and Back does nothing.
    #[test]
    fn navigating_to_the_current_path_is_not_a_visit() {
        let mut doc = router_app();
        doc.navigate("/settings");
        assert!(!doc.navigate("/settings"), "no change, so nothing to repaint");
        assert!(doc.back());
        assert_eq!(doc.route(), "/", "one Back is enough to leave");
    }

    /// A view keeps its state while you are on it, and starts fresh when you
    /// come back to it. Instance state is keyed by template position, so
    /// *keeping* it across a visit is what would happen by accident.
    #[test]
    fn a_route_view_is_fresh_on_a_second_visit() {
        let mut doc = router_app();
        doc.navigate("/user/7");

        let view = doc.root.children[2].clone();
        let button = view.children.iter().find(|c| c.on_tap.is_some()).expect("the look button");
        let (src, instance) = (button.on_tap.clone().unwrap(), button.instance.clone());
        doc.apply_handler_in(&src, instance.as_deref());
        assert!(find_text(&doc.root, "user 7 seen 1"), "state moves while here: {:?}", text_of(&doc.root));

        doc.navigate("/settings");
        doc.navigate("/user/7");
        assert!(
            find_text(&doc.root, "user 7 seen 0"),
            "and starts over on return: {:?}",
            text_of(&doc.root)
        );
    }

    /// `:current` is how a nav bar shows where you are. It reads the route, so
    /// the link restyles on navigation without the tree being rebuilt.
    #[test]
    fn the_current_link_matches_the_current_pseudo() {
        let mut doc = with_router(
            "<template><screen>\
               <text to=\"/\" class=\"nav\">home</text>\
               <text to=\"/settings\" class=\"nav\">settings</text>\
               <router><route path=\"/\" view=\"home\" />\
                 <route path=\"/settings\" view=\"settings\" /></router>\
             </screen></template>\n\
             <style>.nav { color: #888888; } .nav:current { color: #ff0000; }</style>\n\
             <script>\nuse components::home;\nuse components::settings;\n</script>",
        );
        // As a tuple, since `Rgba` is deliberately not `PartialEq`.
        let lit = |n: &LayoutNode| -> Option<(f32, f32, f32)> {
            n.text.as_ref().map(|t| (t.color.r, t.color.g, t.color.b))
        };
        assert_ne!(lit(&doc.root.children[0]), lit(&doc.root.children[1]), "one of them is current");
        let home_on_home = lit(&doc.root.children[0]);

        doc.navigate("/settings");
        assert_eq!(
            lit(&doc.root.children[1]),
            home_on_home,
            "the current colour moved to the settings link"
        );
        assert_ne!(lit(&doc.root.children[0]), home_on_home, "and off the home link");
    }

    /// A route naming a view that was never imported is a mistake worth saying
    /// out loud: the screen would otherwise just be empty.
    #[test]
    fn a_route_naming_an_unimported_view_warns() {
        let _ = take_warnings();
        let doc = with_router(
            "<template><screen><router>\
               <route path=\"/\" view=\"nowhere\" />\
             </router></screen></template>\n\
             <script>\nuse components::home;\n</script>",
        );
        // A load drains the sink into its own diagnostics, which is where the
        // overlay reads from.
        let warnings = &doc.diagnostics.warnings;
        assert!(
            warnings.iter().any(|w| w.message.contains("nowhere")),
            "the warning names the view: {warnings:?}"
        );
    }

    /// A component's state is not a document signal, so the app cannot reach in
    /// and read it by name. That isolation is the reason a component can be
    /// used in a second app at all.
    #[test]
    fn component_state_is_not_a_document_signal() {
        let mut doc = with_component(
            "<template><view><text>{{ count }}</text></view></template>\n\
             <script>\nlet count = signal(7);\n</script>",
            "<template><screen><card /><text>{{ count }}</text></screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        assert!(find_text(&doc.root, "7"), "the component sees its own: {:?}", text_of(&doc.root));
        // The document's own `{{ count }}` has nothing to read, and says so
        // rather than borrowing the component's.
        assert_eq!(doc.value_in("count", None, None), "", "{:?}", text_of(&doc.root));
    }

    /// Two documents over one project, as a main window and a child window
    /// are: the same store file, each document loaded on its own.
    fn shared_pair(app: &str, store: &str) -> (Document, Document) {
        use std::fs;
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rux_shared_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("stores")).unwrap();
        fs::write(dir.join("stores/probe.rux"), store).unwrap();
        fs::write(dir.join("app.rux"), app).unwrap();
        let a = Document::load(dir.join("app.rux")).expect("load a");
        let b = Document::load(dir.join("app.rux")).expect("load b");
        let _ = fs::remove_dir_all(&dir);
        (a, b)
    }

    const COUNTER_APP: &str = "<template><screen>          <text>n={{ probe.count }} twice={{ twice }}</text>          <view @tap=\"probe.bump()\"><text>go</text></view>        </screen></template>
        <script>
use stores::probe;
computed twice = probe.count * 2;
</script>";
    const COUNTER_STORE: &str =
        "export let count = signal(0);
export fn bump() { count = count + 1; }";

    /// A write in one window shows in the other once it looks: the binding is
    /// patched and a computed that reads the store is read again.
    #[test]
    fn a_store_written_in_one_document_reaches_the_other() {
        let (mut a, mut b) = shared_pair(COUNTER_APP, COUNTER_STORE);
        assert!(find_text(&b.root, "n=0 twice=0"), "{:?}", text_of(&b.root));
        let go = a.root.children[1].clone();
        assert!(tap(&mut a, &go));
        assert!(find_text(&a.root, "n=1 twice=2"), "{:?}", text_of(&a.root));
        // B has not looked yet.
        assert!(find_text(&b.root, "n=0 twice=0"), "{:?}", text_of(&b.root));
        assert!(b.engine.stores_moved(), "B can tell a store moved");
        assert!(b.refresh_native_signals());
        assert!(find_text(&b.root, "n=1 twice=2"), "{:?}", text_of(&b.root));
        assert_eq!(probe_value(&b, "count"), "1");
    }

    /// What a document adopts is not written back: the writer has nothing new
    /// to read afterwards, and neither has the reader.
    #[test]
    fn adopting_a_store_does_not_echo() {
        let (mut a, mut b) = shared_pair(COUNTER_APP, COUNTER_STORE);
        let go = a.root.children[1].clone();
        assert!(tap(&mut a, &go));
        assert!(!a.engine.stores_moved(), "the writer is up to date");
        assert!(b.refresh_native_signals());
        assert!(!b.engine.stores_moved());
        assert!(!a.engine.stores_moved(), "B's adopting wrote nothing");
    }

    /// Either window can write, and they stay in step.
    #[test]
    fn the_second_document_can_write_too() {
        let (mut a, mut b) = shared_pair(COUNTER_APP, COUNTER_STORE);
        let go = a.root.children[1].clone();
        assert!(tap(&mut a, &go));
        assert!(b.refresh_native_signals());
        let go = b.root.children[1].clone();
        assert!(tap(&mut b, &go));
        assert!(a.refresh_native_signals());
        assert!(find_text(&a.root, "n=2 twice=4"), "{:?}", text_of(&a.root));
        assert!(find_text(&b.root, "n=2 twice=4"), "{:?}", text_of(&b.root));
    }

    /// A document opened later finds the state as it is, not as the store's
    /// source starts it.
    #[test]
    fn a_later_document_adopts_the_state_as_it_is() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rux_shared_late_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("stores")).unwrap();
        fs::write(dir.join("stores/probe.rux"), COUNTER_STORE).unwrap();
        fs::write(dir.join("app.rux"), COUNTER_APP).unwrap();
        let mut a = Document::load(dir.join("app.rux")).expect("load a");
        let go = a.root.children[1].clone();
        assert!(tap(&mut a, &go));
        assert!(tap(&mut a, &go));
        let b = Document::load(dir.join("app.rux")).expect("load b");
        let _ = fs::remove_dir_all(&dir);
        assert!(find_text(&b.root, "n=2 twice=4"), "{:?}", text_of(&b.root));
        assert!(!b.engine.stores_moved());
    }

    /// An `int` stays an `int`, a list changed in place and a record keep what
    /// they are across the hand-over.
    #[test]
    fn shared_values_keep_their_kind() {
        let (mut a, mut b) = shared_pair(
            "<template><screen>               <text>items={{ probe.items.length }} first={{ probe.items[0] }} who={{ probe.who.name }}</text>               <view @tap=\"probe.grow()\"><text>go</text></view>             </screen></template>
             <script>
use stores::probe;
</script>",
            "type Who = { name: string, age: int };
             export let items = signal([1]);
             export let who = signal({ name: \"ann\", age: 3 });
             export fn grow() { items.push(2); who = { name: \"bo\", age: who.age + 1 }; }",
        );
        let go = a.root.children[1].clone();
        assert!(tap(&mut a, &go));
        assert!(b.refresh_native_signals());
        assert!(find_text(&b.root, "items=2 first=1 who=bo"), "{:?}", text_of(&b.root));
        let go = b.root.children[1].clone();
        assert!(tap(&mut b, &go));
        assert!(find_text(&b.root, "items=3 first=1 who=bo"), "{:?}", text_of(&b.root));
        assert!(a.refresh_native_signals());
        assert!(find_text(&a.root, "items=3 first=1 who=bo"), "{:?}", text_of(&a.root));
        assert_eq!(probe_value(&a, "who"), probe_value(&b, "who"));
    }

    /// A project with a main page, a store, and a window file under
    /// `windows/`; returns the directory, to be removed by the caller.
    fn window_project(window: &str) -> std::path::PathBuf {
        use std::fs;
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rux_window_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("stores")).unwrap();
        fs::create_dir_all(dir.join("windows")).unwrap();
        fs::write(dir.join("rux.toml"), "[app]
name = \"probe\"
").unwrap();
        fs::write(dir.join("stores/probe.rux"), COUNTER_STORE).unwrap();
        fs::write(dir.join("app.rux"), COUNTER_APP).unwrap();
        fs::write(dir.join("windows/inspector.rux"), window).unwrap();
        dir
    }

    const INSPECTOR: &str = "<template><screen>          <text>id={{ id }} title={{ title }} n={{ probe.count }}</text>          <view @tap=\"probe.bump()\"><text>go</text></view>        </screen></template>
        <script>
use stores::probe;
prop id: int;
prop title = \"none\";
</script>";

    fn given(pairs: &[(&str, Value)]) -> Vec<(String, Value)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    /// The opener's props are the values of the props the file declares, a
    /// default fills one the opener left out, and the window shares the app's
    /// store with the main page, though it lives under `windows/`.
    #[test]
    fn a_window_takes_its_props_and_shares_the_apps_store() {
        let dir = window_project(INSPECTOR);
        let mut main = Document::load(dir.join("app.rux")).expect("main");
        let mut win = Document::load_window(dir.join("windows/inspector.rux"), &given(&[("id", Value::Number(3.0))]))
            .expect("window");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(find_text(&win.root, "id=3 title=none n=0"), "{:?}", text_of(&win.root));
        let go = main.root.children[1].clone();
        assert!(tap(&mut main, &go));
        assert!(win.refresh_native_signals());
        assert!(find_text(&win.root, "id=3 title=none n=1"), "{:?}", text_of(&win.root));
        // And the other way.
        let go = win.root.children[1].clone();
        assert!(tap(&mut win, &go));
        assert!(main.refresh_native_signals());
        assert!(find_text(&main.root, "n=2 twice=4"), "{:?}", text_of(&main.root));
    }

    #[test]
    fn a_window_takes_text_lists_and_maps_as_props() {
        let dir = window_project(
            "<template><screen><text>{{ title }}|{{ tags.length }}|{{ who.name }}</text></screen></template>
             <script>
prop title: string;
prop tags: string[];
prop who: { name: string };
</script>",
        );
        let win = Document::load_window(
            dir.join("windows/inspector.rux"),
            &given(&[
                ("title", Value::Text("say \"hi\" \\ {x}".into())),
                ("tags", Value::list(vec![Value::Text("a".into()), Value::Text("b".into())])),
                ("who", Value::map(vec![("name".into(), Value::Text("bo".into()))])),
            ]),
        )
        .expect("window");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(find_text(&win.root, "say \"hi\" \\ {x}|2|bo"), "{:?}", text_of(&win.root));
    }

    #[test]
    fn a_window_missing_a_required_prop_says_which() {
        let dir = window_project(INSPECTOR);
        let err = Document::load_window(dir.join("windows/inspector.rux"), &[]).err().expect("an error");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(err.to_string().contains("needs the prop `id`"), "{err}");
    }

    #[test]
    fn a_window_given_a_prop_it_does_not_declare_says_which() {
        let dir = window_project(INSPECTOR);
        let err = Document::load_window(
            dir.join("windows/inspector.rux"),
            &given(&[("id", Value::Number(1.0)), ("colour", Value::Text("red".into()))]),
        )
        .err()
        .expect("an error");
        let _ = std::fs::remove_dir_all(&dir);
        let said = err.to_string();
        assert!(said.contains("`colour`") && said.contains("declares `id`, `title`"), "{said}");
    }

    #[test]
    fn a_window_given_the_wrong_kind_of_prop_does_not_open() {
        let dir = window_project(INSPECTOR);
        let err = Document::load_window(dir.join("windows/inspector.rux"), &given(&[("id", Value::Text("x".into()))]))
            .err()
            .expect("an error");
        let _ = std::fs::remove_dir_all(&dir);
        let said = err.to_string();
        assert!(said.contains("`id`") && said.contains("text") && said.contains("int"), "{said}");
    }

    /// A reload starts the stores again.
    #[test]
    fn resetting_the_shared_stores_lets_a_reload_start_fresh() {
        let (mut a, _b) = shared_pair(COUNTER_APP, COUNTER_STORE);
        let go = a.root.children[1].clone();
        assert!(tap(&mut a, &go));
        reset_shared_stores();
        let (c, _) = shared_pair(COUNTER_APP, COUNTER_STORE);
        assert!(find_text(&c.root, "n=0 twice=0"), "{:?}", text_of(&c.root));
    }

    /// A component's names are its own, all of them (step 7.4 of
    /// `docs/archive/language-build-log.md`): its template, handlers and functions see its state,
    /// its props, what it imports and what the runtime provides (`{{ route }}`
    /// inside a route view), and not the document's signals. State the two
    /// share lives in a store both import; the component reads it and changes
    /// it through the store's functions.
    #[test]
    fn a_component_reads_and_writes_a_store_and_not_the_document() {
        let mut doc = with_store(
            "<template><view>\
               <text>saw {{ probe.theme }}</text>\
               <view @tap=\"probe.set(`dark`)\"><text>go</text></view>\
             </view></template>\n\
             <script>\nuse stores::probe;\nlet count = signal(0);\n</script>",
            "<template><screen><card /></screen></template>\n\
             <script>\nuse components::card;\nlet theme = signal(\"light\");\n</script>",
            "export let theme = signal(\"light\");\nexport fn set(t: string) { theme = t; }",
        );
        assert!(find_text(&doc.root, "saw light"), "the store is visible inside: {:?}", text_of(&doc.root));
        let card = doc.root.children[0].clone();
        assert!(tap(&mut doc, &card), "the handler changed the store");
        assert_eq!(probe_value(&doc, "theme"), "dark");
        assert_eq!(doc.engine_mut().get_string("theme"), "light", "the document's own signal of that name is not the store's");
        assert!(find_text(&doc.root, "saw dark"), "{:?}", text_of(&doc.root));
    }

    /// And the document's own signal is not visible inside at all.
    #[test]
    fn a_component_does_not_see_the_documents_signals() {
        let doc = with_component(
            "<template><view><text>saw {{ theme }}</text></view></template>",
            "<template><screen><card /></screen></template>\n\
             <script>\nuse components::card;\nlet theme = signal(\"light\");\n</script>",
        );
        assert!(!find_text(&doc.root, "saw light"), "{:?}", text_of(&doc.root));
        let said: Vec<String> = doc.diagnostics().warnings.iter().map(|w| w.message.clone()).collect();
        assert!(said.iter().any(|m| m.contains("`theme` is not defined")), "{said:?}");
    }

    /// A component that leaves the screen leaves the instance map with it.
    ///
    /// Nothing said an instance had gone before this: the router's was the only
    /// removal anywhere, so an `r-if` that closed over a component kept its
    /// state for the life of the process and handed it back on the way in. The
    /// map grew and never shrank, and a hidden component was quietly different
    /// from a route view, which does start fresh.
    #[test]
    fn hiding_a_component_drops_its_state() {
        let mut doc = with_component(
            "<template><view @tap=\"count = count + 1\"><text>n {{ count }}</text></view>\
             </template>\n\
             <script>\nlet count = signal(0);\n</script>",
            "<template><screen><card r-if=\"shown\" /></screen></template>\n\
             <script>\nuse components::card;\nlet shown = signal(true);\n</script>",
        );
        let card = doc.root.children[0].clone();
        tap(&mut doc, &card);
        assert!(find_text(&doc.root, "n 1"), "it counted: {:?}", text_of(&doc.root));

        doc.apply_handler("shown = false");
        assert!(doc.instances.is_empty(), "gone from the map: {:?}", doc.instances.keys());

        doc.apply_handler("shown = true");
        assert!(
            find_text(&doc.root, "n 0"),
            "and comes back new, not where it was left: {:?}",
            text_of(&doc.root)
        );
    }

    /// The same for a row of a list, whose instance is keyed by its `r-key`.
    /// Without this a long-lived list leaks one instance per row ever shown.
    #[test]
    fn a_row_that_goes_away_takes_its_instance_with_it() {
        let mut doc = with_component(
            "<template><view><text>{{ label }}</text></view></template>\n\
             <script>\nlet seen = signal(0);\n</script>",
            "<template><screen>\
               <card r-for=\"row in rows\" r-key=\"row.id\" :label=\"row.id\" />\
             </screen></template>\n\
             <script>\nuse components::card;\n\
             let rows = signal([#{ id: \"a\" }, #{ id: \"b\" }, #{ id: \"c\" }]);\n</script>",
        );
        assert_eq!(doc.instances.len(), 3, "one per row: {:?}", doc.instances.keys());

        doc.apply_handler("rows = [#{ id: \"a\" }]");
        assert_eq!(doc.instances.len(), 1, "two rows left, so two instances did: {:?}", doc.instances.keys());
        assert!(find_text(&doc.root, "a"), "{:?}", text_of(&doc.root));
    }

    /// The whole point of a slot: a component can wrap markup it never saw.
    /// Before this, the children written between the tags were silently thrown
    /// away, so a component could only ever be a fixed shape.
    #[test]
    fn a_slot_renders_the_callers_children() {
        let doc = with_component(
            "<template><view class=\"card\"><text>title</text><slot /></view></template>",
            "<template><screen>\
               <card><text>from the caller</text></card>\
             </screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        assert!(find_text(&doc.root, "title"), "the component's own markup: {:?}", text_of(&doc.root));
        assert!(
            find_text(&doc.root, "from the caller"),
            "and the children it was handed: {:?}",
            text_of(&doc.root)
        );
    }

    /// Slot content is the caller's, so it is evaluated in the caller's scope,
    /// which includes the caller's own instance state the component cannot see.
    #[test]
    fn slot_content_reads_the_callers_scope() {
        let doc = with_component(
            "<template><view><slot /></view></template>",
            "<template><screen>\
               <card><text>{{ greeting }}</text></card>\
             </screen></template>\n\
             <script>\nuse components::card;\nlet greeting = signal(\"hello there\");\n</script>",
        );
        assert!(
            find_text(&doc.root, "hello there"),
            "the caller's signal resolved inside the slot: {:?}",
            text_of(&doc.root)
        );
    }

    /// An unfilled slot falls back to its own children, as in HTML, so a
    /// component can offer a default without the caller writing one.
    #[test]
    fn an_empty_slot_falls_back_to_its_own_children() {
        let doc = with_component(
            "<template><view><slot><text>nothing here yet</text></slot></view></template>",
            "<template><screen><card /></screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        assert!(
            find_text(&doc.root, "nothing here yet"),
            "the fallback showed: {:?}",
            text_of(&doc.root)
        );
    }

    /// The slot leaves no box of its own: the caller's children sit exactly
    /// where the `<slot />` was, so a component adds no wrapper nobody wrote.
    #[test]
    fn a_slot_adds_no_node_of_its_own() {
        let doc = with_component(
            "<template><view><slot /></view></template>",
            "<template><screen>\
               <card><text>a</text><text>b</text></card>\
             </screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        // screen > view(card root) > the two texts, with nothing in between.
        let card = &doc.root.children[0];
        assert_eq!(card.children.len(), 2, "two children, no wrapper: {:?}", text_of(card));
        assert!(card.children.iter().all(|c| c.text.is_some()));
    }

    /// A number reads the same whether it went through `{{ }}` or through
    /// string concatenation in a handler. Every Rux number is an f64, so rhai
    /// rendered a whole one as "32.0" beside the same value shown as "32" a
    /// line above it.
    #[test]
    fn numbers_render_the_same_in_text_and_in_script() {
        let doc = Document::from_source(
            "<template><screen>\
               <text>{{ total }}</text>\
               <text>{{ \"total is \" + total }}</text>\
               <text>{{ half }}</text>\
               <text>{{ \"half is \" + half }}</text>\
             </screen></template>
             <script>\n\
               let total = signal(32);\n\
               let half = signal(2.5);\n\
             </script>",
        )
        .expect("load");
        let shown = text_of(&doc.root);
        assert!(shown.contains(&"32".to_string()), "{shown:?}");
        assert!(shown.contains(&"total is 32".to_string()), "{shown:?}");
        // A fraction still shows its fraction; only the ".0" tail goes.
        assert!(shown.contains(&"2.5".to_string()), "{shown:?}");
        assert!(shown.contains(&"half is 2.5".to_string()), "{shown:?}");
    }

    /// A computed is derived state: it is written once, read anywhere, and
    /// keeps itself current. Before this the only "computed" was a `{{ }}`
    /// expression, so the same derivation was retyped at every use.
    #[test]
    fn a_computed_tracks_what_it_reads() {
        let mut doc = Document::from_source(
            "<template><screen><text>{{ total }} for {{ count }}</text></screen></template>
             <script>\
               let count = signal(2);\n\
               let price = signal(10);\n\
               computed total = count * price;\n\
             </script>",
        )
        .expect("load");
        assert!(find_text(&doc.root, "20 for 2"), "computed on load: {:?}", doc.root);

        assert!(doc.apply_handler("count = 3;"), "the handler changed a signal");
        assert!(find_text(&doc.root, "30 for 3"), "and the computed followed");
    }

    /// A computed may read one declared above it, and the refresh is a single
    /// pass in declaration order, so a chain settles in one go.
    #[test]
    fn a_computed_may_read_an_earlier_computed() {
        let mut doc = Document::from_source(
            "<template><screen><text>{{ shout }}</text></screen></template>
             <script>\n\
               let name = signal(\"ada\");\n\
               computed greeting = \"hi \" + name;\n\
               computed shout = greeting + \"!\";\n\
             </script>",
        )
        .expect("load");
        assert!(find_text(&doc.root, "hi ada!"));

        assert!(doc.apply_handler("name = \"grace\";"));
        assert!(find_text(&doc.root, "hi grace!"), "the whole chain refreshed");
    }

    /// An effect runs on load, so it can *establish* something rather than only
    /// react to a later change, and again whenever what it read changes.
    #[test]
    fn an_effect_runs_on_load_and_on_change() {
        let mut doc = Document::from_source(
            "<template><screen><text>{{ mirror }}</text></screen></template>
             <script>\n\
               let count = signal(1);\n\
               let mirror = signal(0);\n\
               effect {\n\
                 mirror = count * 100;\n\
               }\n\
             </script>",
        )
        .expect("load");
        assert!(find_text(&doc.root, "100"), "ran once on load: {:?}", text_of(&doc.root));

        assert!(doc.apply_handler("count = 2;"));
        assert!(
            find_text(&doc.root, "200"),
            "ran again when count changed: {:?}",
            text_of(&doc.root)
        );
    }

    /// An effect only re-runs for what it actually read. A signal it never
    /// touches must not wake it, or "runs when its dependencies change" is just
    /// "runs on everything".
    #[test]
    fn an_effect_ignores_signals_it_never_read() {
        let mut doc = Document::from_source(
            "<template><screen><text>{{ mirror }}</text></screen></template>
             <script>\n\
               let watched = signal(1);\n\
               let other = signal(1);\n\
               let mirror = signal(0);\n\
               effect {\n\
                 mirror = watched * 100;\n\
               }\n\
             </script>",
        )
        .expect("load");
        // The subscription itself, which is the thing under test: an effect
        // that subscribed to everything would still pass a behavioural check.
        assert_eq!(doc.effects.len(), 1);
        assert!(doc.effects[0].deps.contains("watched"), "it read `watched`");
        assert!(!doc.effects[0].deps.contains("other"), "it never read `other`");
        assert!(
            !doc.effects[0].deps.contains("mirror"),
            "writing a signal is not reading it, or every effect would feed itself"
        );

        assert!(doc.apply_handler("other = 2;"));
        assert!(find_text(&doc.root, "100"), "an unread signal leaves it alone");

        assert!(doc.apply_handler("watched = 3;"));
        assert!(find_text(&doc.root, "300"), "the one it read wakes it");
    }

    /// An effect that writes the signal it reads settles instead of looping,
    /// because its own writes do not wake it.
    #[test]
    fn an_effect_is_not_woken_by_its_own_writes() {
        let _ = take_warnings();
        let mut doc = Document::from_source(
            "<template><screen><text>{{ n }}</text></screen></template>
             <script>\n\
               let n = signal(0);\n\
               effect {\n\
                 n = n + 1;\n\
               }\n\
             </script>",
        )
        .expect("load");
        assert!(find_text(&doc.root, "1"), "ran once: {:?}", text_of(&doc.root));

        // It read `n`, so a write from outside wakes it, once: its own
        // write back does not (AW-027; it used to stop listening to `n`).
        assert!(doc.apply_handler("n = 100;"));
        assert!(
            find_text(&doc.root, "101"),
            "an outside write wakes the effect that reads n, once: {:?}",
            text_of(&doc.root)
        );
        assert!(doc.diagnostics.warnings.is_empty(), "{:?}", doc.diagnostics.warnings);
    }

    /// Two effects feeding each other still loop, and that is stopped and
    /// reported: a window that hangs says nothing at all.
    #[test]
    fn effects_that_feed_each_other_are_stopped_and_reported() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><text>{{ a }}</text></screen></template>
             <script>\n\
               let a = signal(0);\n\
               let b = signal(0);\n\
               effect {\n\
                 b = a + 1;\n\
               }\n\
               effect {\n\
                 a = b + 1;\n\
               }\n\
             </script>",
        )
        .expect("load");
        // Reaching here at all is half the assertion: the loop is bounded.
        assert!(
            doc.diagnostics.warnings.iter().any(|w| w.message.contains("re-triggering")),
            "the cycle is named rather than hung on: {:?}",
            doc.diagnostics.warnings
        );
    }

    /// A `<select>` in each row is a separate select. The layout has to say so,
    /// or the shell opens the first row's dropdown wherever you tapped, draws it
    /// over that row, and writes the chosen option into it.
    #[test]
    fn each_rows_select_is_its_own() {
        let doc = Document::from_source(
            "<template><screen>\
               <input r-for=\"row in rows\" r-key=\"row.id\" type=\"select\" \
                      r-model=\"pick\" :options=\"row.options\" />\
             </screen></template>
             <script>\
               let pick = signal(\"a\");\
               let rows = signal([\
                 #{ id: \"one\", options: [\"a\", \"b\"] },\
                 #{ id: \"two\", options: [\"c\", \"d\"] }\
               ]);\
             </script>",
        )
        .expect("load");

        let mut measure = |_: &rux_layout::TextContent, _: Option<f32>| (10.0, 10.0);
        let out = rux_layout::layout(&doc.root, 800.0, 600.0, &mut measure);
        let rows: Vec<Option<String>> = out.selects.iter().map(|s| s.row.clone()).collect();
        assert_eq!(
            rows,
            vec![Some("one".to_string()), Some("two".to_string())],
            "two selects, each stamped with the row it is in"
        );
        // Same model text on both, which is exactly why the row is needed.
        assert_eq!(out.selects[0].model, out.selects[1].model);
        assert_eq!(out.selects[0].options, vec!["a", "b"]);
        assert_eq!(out.selects[1].options, vec!["c", "d"]);
    }

    /// An inset that moves has to re-cascade, and nothing in a media query
    /// tells the runtime that it did.
    ///
    /// `set_environment` used to return early whenever every `@media` block
    /// still answered the same way, which was the whole story while the
    /// environment was only read by queries. `env(safe-area-inset-*)` reads the
    /// insets directly, so a rotation that moves a notch from one edge to
    /// another changes what the stylesheet computes while every query stands
    /// still.
    #[test]
    fn moving_a_safe_area_inset_re_cascades() {
        let mut doc = Document::from_source(
            "<template><screen><view class=\"bar\" /></screen></template>\
             <style>.bar { padding-top: env(safe-area-inset-top) }</style>",
        )
        .expect("loads");
        assert_eq!(doc.root.children[0].style.padding.top, 0.0, "a desktop takes nothing");

        let moved = doc.set_environment(Environment {
            safe_area: Insets { top: 59.0, ..Insets::default() },
            ..Environment::sane()
        });
        assert!(moved, "the tree had to be rebuilt");
        assert_eq!(
            doc.root.children[0].style.padding.top, 59.0,
            "and the padding is the inset the device reported"
        );
    }

    /// `env(titlebar-area-*)` reads the environment directly too: the width of
    /// the title row follows the window, with no query crossed.
    #[test]
    fn moving_the_titlebar_area_re_cascades() {
        let mut doc = Document::from_source(
            "<template><screen><view class=\"bar\" /></screen></template>             <style>.bar { padding-left: env(titlebar-area-x, 9px) }</style>",
        )
        .expect("loads");
        assert_eq!(doc.root.children[0].style.padding.left, 9.0, "no overlay: the fallback");
        let area = rux_style::Area { x: 4.0, y: 0.0, width: 300.0, height: 32.0 };
        assert!(doc.set_environment(Environment { titlebar_area: Some(area), ..Environment::sane() }));
        assert_eq!(doc.root.children[0].style.padding.left, 4.0);
    }

    /// `<screen>` means the whole display, not a box. Written inside a small
    /// clipped parent it still covers the window: that is what the word has
    /// meant since the language was described and what nothing implemented.
    ///
    /// The root case is not the interesting one (the layout has always forced
    /// the root to the viewport, whatever its tag); a `<screen>` that is not
    /// the root is.
    #[test]
    fn a_screen_below_the_root_is_still_the_whole_display() {
        let doc = Document::from_source(
            "<template><screen>               <view class=\"box\">                 <screen class=\"sheet\"><text>over everything</text></screen>               </view>             </screen></template>             <style>               screen { padding: 60px }               .box { width: 240px; height: 120px; overflow: hidden }             </style>",
        )
        .expect("load");

        let mut measure = |_: &rux_layout::TextContent, _: Option<f32>| (10.0, 10.0);
        let out = rux_layout::layout(&doc.root, 800.0, 600.0, &mut measure);
        let sheet = out
            .metrics
            .iter()
            .find(|m| *m.path == [0, 0])
            .expect("the nested screen is measured");
        assert_eq!(
            (sheet.x, sheet.y, sheet.width, sheet.height),
            (0.0, 0.0, 800.0, 600.0),
            "not the 240x120 box it is written in, and not inset by the root's padding"
        );
    }

    /// Two rows claiming one identity is worse than none, so it is said out
    /// loud. Same for a key on an element that is not a row at all.
    #[test]
    fn keys_that_cannot_work_are_warned_about() {
        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen>\
               <text r-for=\"row in rows\" r-key=\"row.id\">{{ row.id }}</text>\
             </screen></template>
             <script>let rows = signal([#{ id: \"a\" }, #{ id: \"a\" }]);</script>",
        )
        .expect("load");
        assert!(
            doc.diagnostics.warnings.iter().any(|w| w.message.contains("duplicate key")),
            "duplicate keys are reported: {:?}",
            doc.diagnostics.warnings
        );

        let _ = take_warnings();
        let doc = Document::from_source(
            "<template><screen><text r-key=\"x\">hi</text></screen></template>",
        )
        .expect("load");
        assert!(
            doc.diagnostics.warnings.iter().any(|w| w.message.contains("without `r-for`")),
            "a key with no list is reported: {:?}",
            doc.diagnostics.warnings
        );
    }

    /// A collapsed selection is no selection: a plain caret must not paint a
    /// zero-width highlight.
    #[test]
    fn a_collapsed_selection_is_none() {
        let mut doc = two_inputs();
        doc.set_focus(Some(Focus::at("name", 2)));
        assert_eq!(caret_of(&doc.root, "name"), Some(2));
        assert_eq!(selection_of(&doc.root, "name"), None);
    }

    /// Both caret and selection are re-applied after a rebuild, the whole-tree
    /// rebuild throws the tree away, so anything ephemeral must be put back.
    #[test]
    fn selection_survives_a_rebuild() {
        let mut doc = two_inputs();
        doc.set_focus(Some(Focus { model: "name".into(), row: None, instance: None, caret: 3, anchor: 1, preedit: None }));
        doc.rebuild();
        assert_eq!(selection_of(&doc.root, "name"), Some((1, 3)));
        assert_eq!(caret_of(&doc.root, "name"), Some(3));
        assert_eq!(selection_of(&doc.root, "city"), None);
    }

    /// Text being composed through an input method is marked on the focused
    /// input only, and is cleared the same way a selection is when focus moves.
    /// Without the clearing, leaving a field mid-composition left the underline
    /// behind on text that had since been committed.
    #[test]
    fn a_composition_marks_only_the_focused_input() {
        let mut doc = two_inputs();

        doc.set_focus(Some(Focus {
            model: "name".into(),
            row: None,
            instance: None,
            caret: 3,
            anchor: 3,
            preedit: Some((1, 3)),
        }));
        assert_eq!(preedit_of(&doc.root, "name"), Some((1, 3)));
        assert_eq!(preedit_of(&doc.root, "city"), None);

        doc.set_focus(Some(Focus::at("city", 1)));
        assert_eq!(preedit_of(&doc.root, "name"), None, "old input kept its composition");
        assert_eq!(preedit_of(&doc.root, "city"), None);
    }

    /// A composition outlives the rebuild that showing it causes: the shell
    /// writes the composed text into the bound signal, and that edit can rebuild
    /// the tree, so a range applied before it must be put back after.
    #[test]
    fn a_composition_survives_a_rebuild() {
        let mut doc = two_inputs();
        doc.set_focus(Some(Focus {
            model: "name".into(),
            row: None,
            instance: None,
            caret: 2,
            anchor: 2,
            preedit: Some((0, 2)),
        }));
        doc.rebuild();
        assert_eq!(preedit_of(&doc.root, "name"), Some((0, 2)));
    }

    fn patch_doc() -> Document {
        // `n` is displayed only in a `{{ }}` text binding (patchable); `name` is
        // read by an input's r-model value (structural → forces a rebuild).
        Document::from_source(
            "<template><screen><text class=\"c\">{{ n }}</text><input r-model=\"name\" /></screen></template>
             <script>let n = signal(0); let name = signal(\"hi\");</script>",
        )
        .expect("load")
    }

    /// A display-only change patches the text node in place, no rebuild, so the
    /// caret in an unrelated input survives without any restore pass running.
    #[test]
    fn patch_updates_text_and_preserves_caret() {
        let mut doc = patch_doc();
        doc.set_focus(Some(Focus::at("name", 1)));

        let changed = doc.engine_mut().run_handler_tracked("n = n + 1");
        assert!(doc.patch(&changed), "a display-only change patches in place");
        assert_eq!(doc.root.children[0].text.as_ref().unwrap().text, "1");
        // The caret survived: patch never touched focus, and no rebuild happened.
        assert_eq!(caret_of(&doc.root, "name"), Some(1));
    }

    /// Changing an input-bound signal patches the input's value in place (it is a
    /// patchable value binding, not structural), leaving the sibling display alone.
    #[test]
    fn patch_updates_input_value_in_place() {
        let mut doc = patch_doc();
        let changed = doc.engine_mut().run_handler_tracked("name = \"yo\"");
        assert!(doc.patch(&changed), "an input value change patches in place");
        // The input (child 1) shows the new value; the `{{ n }}` display is untouched.
        assert_eq!(doc.root.children[1].children[0].text.as_ref().unwrap().text, "yo");
        assert_eq!(doc.root.children[0].text.as_ref().unwrap().text, "0");
    }

    fn input_text(doc: &Document) -> &str {
        // screen → input → text child.
        &doc.root.children[0].children[0].text.as_ref().unwrap().text
    }

    /// A keystroke patches the input's shown value in place, `patch` returns true
    /// (no rebuild needed) and the text updates, and the caret survives.
    #[test]
    fn typing_patches_the_input_value_in_place() {
        let mut doc = Document::from_source(
            "<template><screen><input r-model=\"name\" placeholder=\"type…\" /></screen></template>
             <script>let name = signal(\"ab\");</script>",
        )
        .expect("load");
        doc.set_focus(Some(Focus::at("name", 2)));
        assert_eq!(input_text(&doc), "ab");

        doc.engine_mut().set_string("name", "abc");
        let changed: HashSet<String> = std::iter::once("name".to_string()).collect();
        assert!(doc.patch(&changed), "value-only input edit patches in place");
        assert_eq!(input_text(&doc), "abc");

        // Emptying the field falls back to the placeholder (patched, not rebuilt).
        doc.engine_mut().set_string("name", "");
        assert!(doc.patch(&changed));
        assert_eq!(input_text(&doc), "type…");
    }

    /// `:options` rewrites a select's option list in place, no rebuild.
    #[test]
    fn options_patch_in_place() {
        let mut doc = Document::from_source(
            "<template><screen><input type=\"select\" r-model=\"fruit\" :options=\"fruits\" /></screen></template>
             <script>let fruit = signal(\"a\"); let fruits = signal([\"a\", \"b\"]);</script>",
        )
        .expect("load");
        assert_eq!(doc.root.children[0].options.as_ref().unwrap().len(), 2);

        let changed = doc.engine_mut().run_handler_tracked("fruits = [\"a\", \"b\", \"c\"]");
        assert!(doc.patch(&changed), "an :options change patches in place");
        assert_eq!(doc.root.children[0].options.as_ref().unwrap().len(), 3, "list grew in place");
    }

    /// A component prop change reconciles the instance subtree in place: the
    /// re-expanded component shows the new prop value, no wholesale rebuild.
    #[test]
    fn component_prop_reconciles_in_place() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rux_prop_{}", std::process::id()));
        let comp_dir = dir.join("components");
        fs::create_dir_all(&comp_dir).unwrap();
        fs::write(
            comp_dir.join("stat.rux"),
            r#"<template><view><text>{{ value }}</text></view></template>"#,
        )
        .unwrap();
        fs::write(
            dir.join("app.rux"),
            "<template><screen><stat :value=\"n\" /></screen></template>\n\
             <script>\nuse components::stat;\nlet n = signal(1);\n</script>",
        )
        .unwrap();

        let mut doc = Document::load(dir.join("app.rux")).expect("load app");
        assert!(find_text(&doc.root, "1"), "prop starts at 1");
        let changed = doc.engine_mut().run_handler_tracked("n = 2");
        assert!(doc.patch(&changed), "a component prop change reconciles in place");
        assert!(find_text(&doc.root, "2"), "component re-expanded with the new prop");

        let _ = fs::remove_dir_all(&dir);
    }

    /// Toggling a checkbox reconciles just that node (its checked style + mark) in
    /// place, and a caret on an input elsewhere survives with no whole-tree
    /// restore.
    #[test]
    fn toggle_reconciles_and_preserves_an_outside_caret() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <input r-model=\"name\" />\
               <input type=\"checkbox\" class=\"box\" r-model=\"on\" />\
             </screen></template>
             <style>.box { background: #000000; } .box.checked { background: #00ff00; }</style>
             <script>let name = signal(\"ab\"); let on = signal(false);</script>",
        )
        .expect("load");
        doc.set_focus(Some(Focus::at("name", 1)));
        let green = |n: &LayoutNode| matches!(&n.style.background, Some(rux_layout::Background::Color(c)) if c.g == 1.0);
        assert!(!green(&doc.root.children[1]), "unchecked → not green");

        let changed = doc.engine_mut().run_handler_tracked("on = true");
        assert!(doc.patch(&changed), "a toggle reconciles in place");
        assert!(green(&doc.root.children[1]), "checked → .box.checked (green) applied");
        assert!(doc.root.children[1].children.len() == 1, "checkmark added");
        // Only the toggle node was spliced; the sibling input node is untouched, so
        // its caret persists by identity.
        assert_eq!(caret_of(&doc.root, "name"), Some(1));
    }

    // ── Pointer state (`:hover` / `:active`) ────────────────────────────────

    // ── Diagnostics / dev overlay ───────────────────────────────────────────

    /// A document that builds but whose CSS partly does nothing reports it,
    /// instead of the silence that made unknown CSS the worst failure mode here.
    #[test]
    fn warnings_are_collected_for_the_overlay() {
        let doc = Document::from_source(
            "<template><screen><view class=\"card\" /></screen></template>
             <style>.card { float: left; background: var(--nope); }</style>",
        )
        .expect("load");
        let warnings = &doc.diagnostics().warnings;
        assert!(
            warnings.iter().any(|w| w.message.contains("float")),
            "unhonored property reported: {warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.message.contains("--nope")),
            "undefined var reported: {warnings:?}"
        );
        assert!(doc.diagnostics().error.is_none(), "the document still built");
    }

    /// `print(…)` reaches the overlay, and is not mistaken for a problem.
    ///
    /// Both halves matter. Printf-debugging that only reached stderr would not
    /// be debugging at all for someone running a GUI, which is why it is carried
    /// on the diagnostics at all. And a leftover `print` must not fail
    /// `rux check` or turn the overlay amber, which is why it is a field of its
    /// own rather than one more warning.
    #[test]
    fn prints_reach_the_overlay_without_becoming_problems() {
        let _ = take_warnings();
        let _ = take_prints();
        let doc = Document::from_source(
            "<template><screen><text>{{ n }}</text></screen></template>
             <script>let n = signal(2); print(\"n started at \" + n);</script>",
        )
        .expect("load");

        assert_eq!(doc.diagnostics().prints, vec!["n started at 2"]);
        // A whole number prints as "2", the way `{{ n }}` renders it, rather
        // than as rhai's "2.0".
        assert!(doc.diagnostics().warnings.is_empty(), "a print is not a warning");
        assert!(doc.diagnostics().error.is_none());
        // Nothing is wrong, so `rux check` passes …
        assert!(!doc.diagnostics().has_problems(), "a print must not fail a check");
        // … but the overlay still has something to show.
        assert!(!doc.diagnostics().is_empty(), "and it still reaches the screen");
    }

    /// A print from a handler survives the rebuild that the handler triggers.
    /// This is where printf-debugging is actually used, so it is the case that
    /// has to work.
    #[test]
    fn a_print_from_a_handler_reaches_the_overlay() {
        let _ = take_warnings();
        let _ = take_prints();
        let mut doc = Document::from_source(
            "<template><screen><text @tap=\"n = n + 1; print(`now ${n}`)\">go</text></screen></template>
             <script>let n = signal(0);</script>",
        )
        .expect("load");
        assert!(doc.diagnostics().prints.is_empty(), "nothing printed at build");

        let tap = doc.root.children[0].on_tap.clone().expect("a tap handler");
        assert!(doc.apply_handler(&tap));
        assert_eq!(doc.diagnostics().prints, vec!["now 1"]);

        // The next build replaces the list rather than appending to it, so a
        // print in a binding cannot grow the panel without bound.
        assert!(doc.apply_handler(&tap));
        assert_eq!(doc.diagnostics().prints, vec!["now 2"]);
    }

    /// A handler written as a named `fn`, driven through a real tap, updating
    /// the screen.
    ///
    /// The whole point of lexical scoping, end to end rather than in the script
    /// tier alone. Every handler in every example is inline because this did not
    /// work: a `fn` could not see a signal, let alone write one. What is checked
    /// here is not that the call succeeds but that the *rendered text changes*,
    /// since a write the reactivity graph does not notice would leave the screen
    /// exactly as it was.
    #[test]
    fn a_named_function_can_be_a_handler() {
        let mut doc = Document::from_source(
            "<template><screen><text @tap=\"bump()\">{{ n }}</text></screen></template>
             <script>
               let n = signal(0);
               fn bump() { n++ }
             </script>",
        )
        .expect("load");

        let text = |doc: &Document| {
            doc.root.children[0]
                .text
                .iter()
                .map(|t| t.text.clone())
                .collect::<String>()
        };
        assert_eq!(text(&doc), "0");

        let tap = doc.root.children[0].on_tap.clone().expect("a tap handler");
        assert!(doc.apply_handler(&tap));
        assert_eq!(text(&doc), "1", "the screen moved, so the write was seen");
        assert!(doc.apply_handler(&tap));
        assert_eq!(text(&doc), "2");
        assert!(doc.diagnostics().warnings.is_empty(), "{:?}", doc.diagnostics());
    }

    /// `mounted { }` runs once, after the first tree exists, and what it writes
    /// reaches the screen.
    ///
    /// The second half is the one worth testing. A hook that ran before the
    /// first build would write into a tree that has already been laid out, and
    /// the window would show the value the hook was written to replace.
    #[test]
    fn mounted_runs_once_and_reaches_the_screen() {
        let doc = Document::from_source(
            "<template><screen><text>{{ greeting }}</text></screen></template>
             <script>
               let greeting = signal(\"…\");
               mounted { greeting = \"ready\"; }
             </script>",
        )
        .expect("load");

        assert_eq!(text_of(&doc.root).join(""), "ready", "the hook wrote before the first paint");
        assert!(doc.diagnostics().warnings.is_empty(), "{:?}", doc.diagnostics());
    }

    /// It runs *once*, which is the whole difference from an `effect`.
    #[test]
    fn mounted_does_not_re_run_when_its_signals_change() {
        let mut doc = Document::from_source(
            "<template><screen><text @tap=\"n++\">{{ runs }}/{{ n }}</text></screen></template>
             <script>
               let n = signal(0);
               let runs = signal(0);
               mounted { runs++; n++; }
             </script>",
        )
        .expect("load");
        assert_eq!(text_of(&doc.root).join(""), "1/1");

        // Tapping changes `n`, which `mounted` both read and wrote. An `effect`
        // would fire again here; a hook must not.
        let tap = doc.root.children[0].on_tap.clone().expect("a handler");
        assert!(doc.apply_handler(&tap));
        assert_eq!(text_of(&doc.root).join(""), "1/2", "`runs` did not move");
    }

    /// Several blocks run in the order they were written, which is the only
    /// order that is not arbitrary.
    #[test]
    fn several_mounted_blocks_run_in_order() {
        let doc = Document::from_source(
            "<template><screen><text>{{ trail }}</text></screen></template>
             <script>
               let trail = signal(\"\");
               mounted { trail += \"a\"; }
               mounted { trail += \"b\"; }
             </script>",
        )
        .expect("load");
        assert_eq!(text_of(&doc.root).join(""), "ab");
    }

    /// `unmounted { }` runs when the document stops being the one on screen,
    /// and not before. Running it twice must not repeat the side effect.
    #[test]
    fn unmounted_runs_on_teardown_and_only_once() {
        let mut doc = Document::from_source(
            "<template><screen><text>{{ saves }}</text></screen></template>
             <script>
               let saves = signal(0);
               unmounted { saves++; }
             </script>",
        )
        .expect("load");
        assert_eq!(text_of(&doc.root).join(""), "0", "not run while the document is alive");

        doc.unmount();
        assert_eq!(doc.engine_mut().get_string("saves"), "1");
        // A document torn down by a reload and then by the window closing must
        // not save twice.
        doc.unmount();
        assert_eq!(doc.engine_mut().get_string("saves"), "1");
    }

    /// A component's `mounted` runs in *its own* instance's scope, once per
    /// instance, and what it writes reaches the screen.
    ///
    /// The per-instance part is the whole point: two `<card>`s are two scopes,
    /// so the hook has to run twice and write two different variables.
    #[test]
    fn component_mounted_runs_per_instance() {
        let doc = with_component(
            "<template><view><text>{{ label }}:{{ ready }}</text></view></template>\n\
             <script>\nlet ready = signal(\"no\");\nmounted { ready = \"yes\"; }\n</script>",
            "<template><screen>\
               <card :label=\"&quot;a&quot;\" /><card :label=\"&quot;b&quot;\" />\
             </screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        let shown = text_of(&doc.root).join("|");
        assert!(shown.contains("a:yes"), "the first instance mounted: {shown}");
        assert!(shown.contains("b:yes"), "and so did the second: {shown}");
    }

    /// The block is a declaration, not a statement: it must be stripped before
    /// the component's script is run to create an instance's state.
    ///
    /// Left in, `mounted { … }` is a line rhai executes once per instance at
    /// creation, which both runs the hook at the wrong moment and can fail to
    /// compile the state it was supposed to be declaring alongside.
    #[test]
    fn a_component_hook_is_not_part_of_its_state_script() {
        let doc = with_component(
            "<template><view><text>{{ count }}</text></view></template>\n\
             <script>\nlet count = signal(7);\nmounted { count = count + 1; }\n</script>",
            "<template><screen><card /></screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        let instance = doc.instances.values().next().expect("one instance");
        assert!(
            instance.state.iter().any(|(n, _)| n == "count"),
            "the state survived the stripping: {:?}",
            instance.state
        );
        assert_eq!(text_of(&doc.root).join(""), "8", "and the hook ran exactly once");
    }

    /// `unmounted` fires when the instance leaves, not when the document does,
    /// and it can still read what the instance was holding.
    ///
    /// This is the hook's reason to exist: the last moment the state is
    /// readable is the only moment it can be saved.
    #[test]
    fn component_unmounted_fires_when_the_instance_leaves() {
        let mut doc = with_store(
            "<template><view><text>{{ note }}</text></view></template>\n\
             <script>\nuse stores::probe;\nlet note = signal(\"draft\");\nunmounted { probe.save(note); }\n</script>",
            "<template><screen>\
               <text>{{ probe.saved }}</text>\
               <card r-if=\"open\" />\
             </screen></template>\n\
             <script>\nuse components::card;\nuse stores::probe;\nlet open = signal(true);\n</script>",
            "export let saved = signal(\"nothing\");\nexport fn save(s: string) { saved = s; }",
        );
        assert_eq!(probe_value(&doc, "saved"), "nothing", "not while it is on screen");
        assert_eq!(doc.instances.len(), 1);

        assert!(doc.apply_handler("open = false"), "closing the r-if rebuilt");
        assert!(doc.instances.is_empty(), "the instance was pruned");
        assert_eq!(
            probe_value(&doc, "saved"),
            "draft",
            "and its `unmounted` read the state it was holding as it went"
        );
    }

    /// A hook fires on the transition, never on a rebuild that changed nothing
    /// about which instances exist.
    #[test]
    fn a_rebuild_does_not_re_fire_a_component_hook() {
        let mut doc = with_component(
            "<template><view><text>{{ runs }}</text></view></template>\n\
             <script>\nlet runs = signal(0);\nmounted { runs++; }\n</script>",
            "<template><screen>\
               <text>{{ n }}</text>\
               <card />\
             </screen></template>\n\
             <script>\nuse components::card;\nlet n = signal(0);\n</script>",
        );
        assert!(text_of(&doc.root).join("|").contains('1'), "mounted once on load");

        // A document signal moving rebuilds the tree; the instance is reached
        // again, which is not a mount.
        assert!(doc.apply_handler("n = 1"));
        let instance = doc.instances.values().next().expect("still one instance");
        let runs = instance.state.iter().find(|(n, _)| n == "runs").map(|(_, v)| v.to_display());
        assert_eq!(runs.as_deref(), Some("1"), "still one run: {:?}", instance.state);
    }

    /// Leaving and coming back is a new instance, so the hook runs again and
    /// the state starts fresh. Anything meant to outlive the visit belongs in a
    /// document signal, which is the rule components already follow.
    #[test]
    fn coming_back_mounts_a_new_instance() {
        let mut doc = with_store(
            "<template><view><text>{{ runs }}</text></view></template>\n\
             <script>\nuse stores::probe;\nlet runs = signal(0);\nmounted { runs++; probe.count(); }\n</script>",
            "<template><screen>\
               <text>total {{ probe.total }}</text>\
               <card r-if=\"open\" />\
             </screen></template>\n\
             <script>\nuse components::card;\nuse stores::probe;\nlet open = signal(true);\n</script>",
            "export let total = signal(0);\nexport fn count() { total++; }",
        );
        assert_eq!(probe_value(&doc, "total"), "1");

        assert!(doc.apply_handler("open = false"));
        assert!(doc.apply_handler("open = true"));
        assert_eq!(
            probe_value(&doc, "total"),
            "2",
            "the second visit is a second mount"
        );
    }

    /// A handler that writes a document signal *and* its own instance's state
    /// must show both. Patching the document signal in place says nothing about
    /// the instance's own names, so the component's own text went stale.
    ///
    /// Found by the lifecycle example, where writing both is the normal shape of
    /// a `mounted` body: tell the document you are here, and remember something
    /// locally. It was never specific to hooks; an `@tap` did the same.
    #[test]
    fn a_handler_that_writes_both_shows_both() {
        let mut doc = with_store(
            "<template><view>\
               <text>{{ mine }}</text>\
               <view @tap=\"mine = mine + 1; probe.bump()\"><text>go</text></view>\
             </view></template>\n\
             <script>\nuse stores::probe;\nlet mine = signal(0);\n</script>",
            "<template><screen><text>{{ probe.theirs }}</text><card /></screen></template>\n\
             <script>\nuse components::card;\nuse stores::probe;\n</script>",
            "export let theirs = signal(0);\nexport fn bump() { theirs = theirs + 1; }",
        );
        let button = doc.root.children[1]
            .children
            .iter()
            .find(|c| c.on_tap.is_some())
            .expect("a tappable box")
            .clone();
        let (src, instance) = (button.on_tap.clone().unwrap(), button.instance.clone());
        assert!(doc.apply_handler_in(&src, instance.as_deref()));

        let shown = text_of(&doc.root).join("|");
        assert!(shown.contains('1'), "the document signal moved: {shown}");
        assert!(
            shown.matches('1').count() >= 2,
            "and so did the component's own state: {shown}"
        );
    }

    /// An instance created by one build and pruned by the next, before either
    /// hook was drained, runs neither and warns about nothing.
    ///
    /// Found in the window: a document `mounted` that closes an `r-if` does
    /// exactly this. The mount body used to run with no instance to scope it to,
    /// which meant it ran against the document and reported every one of the
    /// component's own names as undefined.
    #[test]
    fn an_instance_that_never_settled_runs_no_hooks() {
        let doc = with_component(
            "<template><view><text>{{ mine }}</text></view></template>\n\
             <script>\nlet mine = signal(0);\n\
             mounted { opens++; mine = opens; }\n\
             unmounted { saved = \"left\"; }\n</script>",
            "<template><screen>\
               <text>{{ opens }}:{{ saved }}</text>\
               <card r-if=\"open\" />\
             </screen></template>\n\
             <script>\nuse components::card;\nlet open = signal(true);\n\
             let opens = signal(0);\nlet saved = signal(\"nothing\");\n\
             mounted { open = false; }\n</script>",
        );
        assert_eq!(
            text_of(&doc.root).join(""),
            "0:nothing",
            "neither hook ran for an instance that never settled"
        );
        assert!(
            doc.diagnostics().is_empty(),
            "and nothing was reported as undefined: {:?}",
            doc.diagnostics()
        );
    }

    /// A hook can reach for an element, and what it asks for is queued for the
    /// shell exactly as a handler's request is.
    ///
    /// `query()` is handler-only, because a *binding* that read the tree would
    /// rebuild the tree it read. A hook is not a binding, and focusing the first
    /// field when a screen opens is the obvious thing to want, so it runs inside
    /// the same resolver a tap does.
    #[test]
    fn a_mounted_hook_can_reach_for_an_element() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <view class=\"go\" @tap=\"n = n + 1\"><text>go</text></view>\
             </screen></template>
             <script>
               let n = signal(0);
               mounted { query(\".go\")[0].tap(); }
             </script>",
        )
        .expect("load");
        assert!(
            doc.diagnostics().is_empty(),
            "query() is allowed here: {:?}",
            doc.diagnostics()
        );
        assert_eq!(doc.take_taps().len(), 1, "and the tap is queued for the shell");
    }

    /// An interval ticks on its period, and the document sleeps between ticks:
    /// the deadline is what the shell waits on, and nothing runs before it.
    #[test]
    fn an_interval_ticks_on_its_period() {
        let mut doc = Document::from_source(
            "<template><screen><text>{{ ticks }}</text></screen></template>
             <script>
               let ticks = signal(0);
               mounted { setInterval(1000) { ticks++; } }
             </script>",
        )
        .expect("load");
        assert_eq!(doc.timer_deadline(0.0), Some(1000.0), "due one period from the first look");
        assert!(!doc.fire_timers(999.0), "nothing runs early");
        assert!(doc.fire_timers(1000.0), "and the tick runs when it is due");
        assert_eq!(text_of(&doc.root).join(""), "1");
        assert_eq!(doc.timer_deadline(1000.0), Some(2000.0), "rescheduled from now");
    }

    /// The handle is the point: an interval has to be stoppable on a condition,
    /// which is the whole reason it is not spelled as a declaration.
    #[test]
    fn an_interval_can_be_cleared_by_its_handle() {
        let mut doc = Document::from_source(
            "<template><screen><text>{{ ticks }}</text></screen></template>
             <script>
               let ticks = signal(0);
               let timer = signal(0);
               mounted { timer = setInterval(100) { ticks++; if ticks >= 2 { clearInterval(timer); } } }
             </script>",
        )
        .expect("load");
        // The shell reads the deadline before it sleeps, which is what starts
        // the timer's clock.
        assert_eq!(doc.timer_deadline(0.0), Some(100.0));
        doc.fire_timers(100.0);
        doc.fire_timers(200.0);
        assert_eq!(text_of(&doc.root).join(""), "2", "two ticks, then it stopped itself");
        assert_eq!(doc.timer_deadline(200.0), None, "and the window can sleep again");
        assert!(!doc.fire_timers(10_000.0), "however long it waits");
    }

    /// An interval started by a component dies with that component's instance.
    ///
    /// This is what makes one safe to write inside a component at all: a timer
    /// outliving its instance would run a body against state nobody can reach.
    #[test]
    fn an_interval_dies_with_its_instance() {
        let mut doc = with_store(
            "<template><view><text>{{ own }}</text></view></template>\n\
             <script>\nuse stores::probe;\nlet own = signal(0);\n\
             mounted { setInterval(50) { own++; probe.beat(); } }\n</script>",
            "<template><screen>\
               <text>{{ probe.beats }}</text>\
               <card r-if=\"open\" />\
             </screen></template>\n\
             <script>\nuse components::card;\nuse stores::probe;\nlet open = signal(true);\n</script>",
            "export let beats = signal(0);\nexport fn beat() { beats++; }",
        );
        assert_eq!(doc.timer_deadline(0.0), Some(50.0), "the instance started one");
        assert!(doc.fire_timers(50.0), "the instance's timer ticks");
        assert_eq!(probe_value(&doc, "beats"), "1");

        assert!(doc.apply_handler("open = false"), "close the r-if");
        assert_eq!(doc.timer_deadline(50.0), None, "the timer went with the instance");
        assert!(!doc.fire_timers(10_000.0));
        assert_eq!(probe_value(&doc, "beats"), "1", "and never ticked again");
    }

    /// The document's own interval belongs to the document, even when a
    /// component mounts in the same pass that started it.
    ///
    /// Timer requests queue in one place for the whole document, and the mounts
    /// settled on the first build take whatever is pending. A document `mounted`
    /// that starts the app's clock while any component is on screen had its
    /// interval handed to that component, so the clock stopped the first time
    /// the component went away: a router whose landing page declared a `mounted`
    /// hook froze the app on the first navigation, with no error anywhere.
    #[test]
    fn a_document_interval_is_not_claimed_by_a_component_mounting_beside_it() {
        let mut doc = with_component(
            "<template><view><text>card</text></view></template>
             <script>
mounted { }
</script>",
            "<template><screen>               <text>{{ beats }}</text>               <card r-if=\"open\" />             </screen></template>
             <script>
use components::card;
let open = signal(true);
             let beats = signal(0);
             mounted { setInterval(50) { beats++; } }
</script>",
        );
        assert_eq!(doc.timer_deadline(0.0), Some(50.0), "the document started one");
        assert!(doc.fire_timers(50.0));
        assert_eq!(doc.engine_mut().get_string("beats"), "1");

        assert!(doc.apply_handler("open = false"), "drop the component beside it");
        assert_eq!(
            doc.timer_deadline(50.0),
            Some(100.0),
            "the document's clock is still running"
        );
        assert!(doc.fire_timers(100.0), "and still ticks");
        assert_eq!(doc.engine_mut().get_string("beats"), "2");
    }

    /// Install `native::<name>`, whose `async` `call(x)` answers with `f(x)`
    /// after `ms`, off the UI thread. For the `async fn` tests below, each
    /// under a name of its own, since the registry is process-wide.
    fn native_later(
        name: &str,
        ms: u64,
        f: impl Fn(rux_native::Any) -> Result<rux_native::Any, rux_native::Error> + Send + Sync + 'static,
    ) {
        let f = std::sync::Arc::new(f);
        let call = rux_native::Call::future(move |mut args: Vec<rux_native::Any>| {
            let f = std::sync::Arc::clone(&f);
            let arg = args.pop().unwrap_or_default();
            async move {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                f(arg)
            }
        });
        rux_native::Module::new(name)
            .export(rux_native::Export::function("call", &[("x", "any")], "any", call))
            .install();
    }

    /// `native::<name>.call(x)` answers `prefix + x`, a little later.
    fn answer_later(name: &str, prefix: &'static str) {
        native_later(name, 5, move |x| {
            let shown = match x {
                rux_native::Any::Int(i) => i.to_string(),
                rux_native::Any::Str(s) => s,
                other => format!("{other:?}"),
            };
            Ok(rux_native::Any::Str(format!("{prefix}{shown}")))
        });
    }

    /// Wait, a while at most, for another thread to set `flag`.
    fn wait_for(flag: &std::sync::atomic::AtomicBool, what: &str) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !flag.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(std::time::Instant::now() < deadline, "waited for {what}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// Settle `doc`'s tasks until one runs, as the shell does when an answer
    /// wakes it.
    fn settle_one(doc: &mut Document) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !doc.settle_tasks() {
            assert!(std::time::Instant::now() < deadline, "no answer came");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// A native signal: Rust sets it, the document shows the newest value
    /// once it refreshes, as the shell does when the set wakes it. An `int`
    /// from Rust stays an `int`.
    #[test]
    fn a_native_signal_set_from_rust_updates_what_reads_it() {
        static TICK: rux_native::Signal<i64> = rux_native::Signal::new();
        rux_native::Module::new("rts_sim").export(rux_native::Export::signal("tick", "int?", || TICK.__read())).install();
        let mut doc = Document::from_source(
            "<template><screen><text>{{ rts_sim.tick ?? \"waiting\" }}</text><text>{{ rts_sim.tick is int }}</text></screen></template>
             <script>use native::rts_sim;</script>",
        )
        .expect("load");
        assert_eq!(text_of(&doc.root).join("|"), "waiting|false");
        TICK.set(41);
        TICK.set(42);
        assert!(doc.refresh_native_signals(), "two sets, one refresh");
        assert_eq!(text_of(&doc.root).join("|"), "42|true", "the newest, and an int");
        assert!(!doc.refresh_native_signals(), "nothing set since");
    }

    /// Tracer's AW-019: a `computed`, a top-level `let` and a `fn` a computed
    /// calls all read native state while the top level first runs, and the
    /// document failed to load, the signal "not defined". Each now reads
    /// what Rust holds, or `none`, and a computed follows later sets.
    #[test]
    fn a_computed_reads_a_native_signal_on_the_first_run() {
        static LINK: rux_native::Signal<String> = rux_native::Signal::new();
        rux_native::Module::new("aw019")
            .export(rux_native::Export::signal("link", "string?", || LINK.__read()))
            .export(rux_native::Export::channel("events", "int[]", || Ok(rux_native::Any::Array(Vec::new()))))
            .install();
        let mut doc = Document::from_source(
            "<template><screen><text>{{ connected }}</text><text>{{ first ?? \"none\" }}</text><text>{{ viaFn }}</text><text>{{ seen }}</text></screen></template>
             <script>
               use native::aw019;
               fn isUp(): bool { aw019.link == \"up\" }
               computed connected = aw019.link == \"up\";
               let first = aw019.link;
               computed viaFn = isUp();
               computed seen = aw019.events.length;
             </script>",
        )
        .expect("loads, the native signals in scope from the start");
        assert_eq!(text_of(&doc.root).join("|"), "false|none|false|0");
        LINK.set("up".to_string());
        assert!(doc.refresh_native_signals());
        assert_eq!(text_of(&doc.root).join("|"), "true|none|true|0", "the computeds follow; the let kept its first read");
    }

    /// Tracer's AW-024: an effect that writes `pick` without reading it is
    /// not woken when a key handler changes `pick`. It was, whenever its last
    /// run had left `pick` as it found it, and undid the key.
    #[test]
    fn an_effect_is_not_woken_by_what_it_only_writes() {
        let mut doc = Document::from_source(
            "<template><screen><input r-model=\"search\" /><text>{{ pick }}</text></screen></template>
             <script>
               let search = signal(\"\");
               let pick = signal(0);
               effect { let q = search; pick = 0; }
             </script>",
        )
        .expect("load");
        doc.apply_edit("search", "r");
        doc.apply_edit("search", "re");
        assert!(doc.apply_handler("pick += 1;"));
        assert_eq!(text_of(&doc.root).last().map(String::as_str), Some("1"), "the key's change stands");
        doc.apply_edit("search", "req");
        assert_eq!(text_of(&doc.root).last().map(String::as_str), Some("0"), "a new search still resets it");
    }

    /// Tracer's AW-027: an effect that drains a signal it reads (`read it,
    /// act, set it to []`) stays woken by it. It heard the first push and no
    /// other.
    #[test]
    fn an_effect_that_empties_what_it_reads_still_hears_it() {
        let mut doc = Document::from_source(
            "<template><screen><view @tap=\"add()\"><text>push</text></view>
               <text>{{ pushed }}|{{ drained }}|{{ inbox.length }}</text></screen></template>
             <script>
               let inbox: int[] = signal([]);
               let pushed = signal(0);
               let drained = signal(0);
               fn add() { pushed += 1; inbox.push(pushed); }
               effect {
                 if inbox.length > 0 {
                   let batch = inbox;
                   inbox = [];
                   drained += batch.length;
                 }
               }
             </script>",
        )
        .expect("load");
        let tap = find_node(&doc.root, &|n| n.on_tap.is_some()).unwrap().on_tap.clone().unwrap();
        for _ in 0..3 {
            doc.apply_handler(&tap);
        }
        assert_eq!(text_of(&doc.root).join("|"), "push|3|3|0");
    }

    /// Tracer's AW-021: an entity in text is decoded as in an attribute and
    /// as HTML does, inside `{{ }}` and out of it.
    #[test]
    fn an_entity_in_text_is_decoded() {
        let doc = Document::from_source(
            "<template><screen><text>[{{ a ?? &quot;none&quot; }}]</text><text>Tom &amp; Jerry &lt;3</text></screen></template>
             <script>let a: string? = none;</script>",
        )
        .expect("loads");
        assert_eq!(text_of(&doc.root).join("|"), "[none]|Tom & Jerry <3");
    }

    /// Tracer's AW-020: JavaScript's everyday helpers, with JavaScript's
    /// answers, through `rux check`'s types and the interpreter both.
    /// `reverse` and `replace` gave `none` back, and `replace` changed its
    /// receiver, every match.
    #[test]
    fn javascripts_everyday_helpers_answer_as_javascript_does() {
        let cases = [
            ("[1, 2, 3].reverse()", "3, 2, 1"),
            ("s.replace(\"a\", \"b\")", "b-a"),
            ("s", "a-a"),
            ("s.replaceAll(\"a\", \"b\")", "b-b"),
            ("a.concat([4], 5)", "1, 2, 3, 4, 5"),
            ("[[1, 2], [3]].flat()", "1, 2, 3"),
            ("a.flatMap(x => [x, x])", "1, 1, 2, 2, 3, 3"),
            ("a.findLast(x => 3 > x)", "2"),
            ("a.findLastIndex(x => x > 5)", "-1"),
            ("[1, 2, 1].lastIndexOf(1)", "2"),
            ("a.at(-1)", "3"),
            ("a.toReversed()", "3, 2, 1"),
            ("[3, 1, 2].toSorted()", "1, 2, 3"),
            ("[0, 0, 0].fill(7, 1)", "0, 7, 7"),
            ("\"5\".padStart(3, \"0\")", "005"),
            ("\"ab\".padEnd(5, \"xy\")", "abxyx"),
            ("\"  x \".trimStart().length", "2"),
            ("\"  x \".trimEnd().length", "3"),
            ("\"abc\".at(-1)", "c"),
            ("(12.345).toFixed(1)", "12.3"),
            ("(1.4).toFixed()", "1"),
            ("[...a, 4].join(\"\")", "1234"),
            ("[0, ...a, ...[9]].length", "5"),
            ("[...\"hi\", \"!\"].join(\"|\")", "h|i|!"),
            ("[...a].reverse().join(\"\") + a.join(\"\")", "321123"),
            ("Math.max(1, 7, 3)", "7"),
            ("Math.floor(2.7)", "2"),
            ("Math.round(Math.PI * 100)", "314"),
            ("Math.pow(2, 10)", "1024"),
            ("Object.keys({ b: 1, a: 2 }).join(\"\")", "ba"),
            ("Object.entries({ a: 1 })[0].join(\"=\")", "a=1"),
            ("Array.from(\"hi\").join(\"|\")", "h|i"),
            ("Array.isArray(a)", "true"),
            ("JSON.stringify({ a: [1, \"x\"], b: none })", "{\"a\":[1,\"x\"],\"b\":null}"),
            // Shown as text, whose newlines and runs of spaces fold into one.
            ("JSON.stringify([1], none, \"--\").split(\"\\n\").join(\"|\")", "[|--1|]"),
            ("JSON.stringify([1], none, 2).length", "7"),
            ("JSON.parse(\"{\\\"n\\\": [1, 2.5, true]}\").n[1]", "2.5"),
        ];
        let texts: String = cases.iter().map(|(e, _)| format!("<text>{{{{ {e} }}}}</text>")).collect();
        let src = format!(
            "<template><screen>{texts}</screen></template>
             <script>let a = [1, 2, 3]; let s = \"a-a\";</script>"
        );
        let mut doc = Document::from_source(&src).expect("load");
        doc.fire_timers(0.0);
        let shown = text_of(&doc.root);
        for (i, (expr, want)) in cases.iter().enumerate() {
            assert_eq!(shown.get(i).map(String::as_str), Some(*want), "{expr}");
        }
    }

    /// Tracer's AW-033: the wall clock, and a time's parts in the local time
    /// zone, from milliseconds since 1970.
    #[test]
    fn date_reads_the_wall_clock_and_a_times_parts() {
        let ms: i64 = 1_793_345_000_000;
        let at = jiff::Timestamp::from_millisecond(ms).unwrap().to_zoned_datetime(jiff::tz::TimeZone::system());
        let cases: Vec<(&str, String)> = vec![
            ("Date.time(at)", at.strftime("%H:%M").to_string()),
            ("Date.date(at)", at.strftime("%-d %b %Y").to_string()),
            ("Date.hours(at)", at.hour().to_string()),
            ("Date.minutes(at)", at.minute().to_string()),
            ("Date.seconds(at)", at.second().to_string()),
            ("Date.day(at)", at.day().to_string()),
            ("Date.month(at)", at.month().to_string()),
            ("Date.year(at)", at.year().to_string()),
            ("Date.weekday(at)", at.weekday().to_sunday_zero_offset().to_string()),
            ("intDiv(at + 180000 - at, 60000)", "3".into()),
            ("Date.now() > 1700000000000", "true".into()),
        ];
        let texts: String = cases.iter().map(|(e, _)| format!("<text>{{{{ {e} }}}}</text>")).collect();
        let src = format!("<template><screen>{texts}</screen></template><script>let at = {ms};</script>");
        let doc = Document::from_source(&src).expect("load");
        assert!(doc.diagnostics().warnings.is_empty(), "{:?}", doc.diagnostics().warnings);
        let shown = text_of(&doc.root);
        for (i, (expr, want)) in cases.iter().enumerate() {
            assert_eq!(shown.get(i).map(String::as_str), Some(want.as_str()), "{expr}");
        }
    }

    /// A resource that only Rust changes, with a writable property `level`
    /// and a read-only one `label`, as a playing sound has `volume` and
    /// `currentTime`.
    struct Meter {
        level: std::sync::Mutex<f64>,
    }

    impl rux_native::Resource for Meter {
        const NAME: &'static str = "Meter";
    }

    fn meter_module(name: &str, meter: std::sync::Arc<Meter>) {
        let of = |args: &[rux_native::Any]| match args.first() {
            Some(rux_native::Any::Resource(h)) => h.get::<Meter>().ok_or_else(|| rux_native::Error::new("type", "not a Meter")),
            _ => Err(rux_native::Error::new("type", "not a Meter")),
        };
        rux_native::Module::new(name)
            .export(rux_native::Export {
                item: rux_native::Item { name: "Meter".into(), kind: rux_native::ItemKind::Resource },
                call: None,
            })
            .export(rux_native::Export::function(
                "meter",
                &[],
                "Meter",
                rux_native::Call::sync(move |_| Ok(rux_native::Any::Resource(rux_native::Handle::from_arc(meter.clone())))),
            ))
            .property(
                "Meter",
                "level",
                "float",
                rux_native::Call::sync(move |args| Ok(rux_native::Any::Float(*of(&args)?.level.lock().unwrap()))),
                Some(rux_native::Call::sync(move |args| {
                    let v = match args.get(1) {
                        Some(rux_native::Any::Float(f)) => *f,
                        Some(rux_native::Any::Int(i)) => *i as f64,
                        _ => return Err(rux_native::Error::new("type", "a number")),
                    };
                    *of(&args)?.level.lock().unwrap() = v;
                    rux_native::notify();
                    Ok(rux_native::Any::None)
                })),
            )
            .property("Meter", "label", "string", rux_native::Call::sync(|_| Ok(rux_native::Any::Str("meter".into()))), None)
            .install();
    }

    /// A sound as an `<audio>`'s controls see it: `Sound`'s properties and
    /// methods, on a resource of its own name so no shell is needed.
    #[derive(Default)]
    struct Tape {
        playing: std::sync::Mutex<bool>,
        time: std::sync::Mutex<f64>,
        volume: std::sync::Mutex<f64>,
    }

    impl rux_native::Resource for Tape {
        const NAME: &'static str = "Tape";
    }

    static TAPE: std::sync::OnceLock<std::sync::Arc<Tape>> = std::sync::OnceLock::new();
    static TAPE_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    fn tape_module() {
        TAPE.get_or_init(|| std::sync::Arc::new(Tape { volume: std::sync::Mutex::new(1.0), ..Tape::default() }));
        let of = |args: &[rux_native::Any]| match args.first() {
            Some(rux_native::Any::Resource(h)) => h.get::<Tape>().ok_or_else(|| rux_native::Error::new("type", "not a Tape")),
            _ => Err(rux_native::Error::new("type", "not a Tape")),
        };
        let method = |name: &str, params: &[(&str, &str)]| rux_native::Item {
            name: name.into(),
            kind: rux_native::ItemKind::Method {
                on: "Tape".into(),
                sig: rux_native::Sig {
                    params: params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
                    result: "()".into(),
                    is_async: false,
                },
            },
        };
        let play = move |on: bool| {
            rux_native::Call::sync(move |args| {
                *of(&args)?.playing.lock().unwrap() = on;
                rux_native::notify();
                Ok(rux_native::Any::None)
            })
        };
        let float = |f: fn(&Tape) -> f64| rux_native::Call::sync(move |args| Ok(rux_native::Any::Float(f(&*of(&args)?))));
        rux_native::Module::new("rts_tape")
            .export(rux_native::Export { item: rux_native::Item { name: "Tape".into(), kind: rux_native::ItemKind::Resource }, call: None })
            .export(rux_native::Export { item: method("play", &[]), call: Some(play(true)) })
            .export(rux_native::Export { item: method("pause", &[]), call: Some(play(false)) })
            .export(rux_native::Export {
                item: method("seek", &[("seconds", "float")]),
                call: Some(rux_native::Call::sync(move |args| {
                    if let Some(rux_native::Any::Float(t)) = args.get(1) {
                        *of(&args)?.time.lock().unwrap() = *t;
                    }
                    rux_native::notify();
                    Ok(rux_native::Any::None)
                })),
            })
            .property("Tape", "playing", "bool", rux_native::Call::sync(move |args| Ok(rux_native::Any::Bool(*of(&args)?.playing.lock().unwrap()))), None)
            .property("Tape", "currentTime", "float", float(|t| *t.time.lock().unwrap()), None)
            .property("Tape", "duration", "float?", float(|_| 60.0), None)
            .property(
                "Tape",
                "volume",
                "float",
                float(|t| *t.volume.lock().unwrap()),
                Some(rux_native::Call::sync(move |args| {
                    if let Some(rux_native::Any::Float(v)) = args.get(1) {
                        *of(&args)?.volume.lock().unwrap() = *v;
                    }
                    rux_native::notify();
                    Ok(rux_native::Any::None)
                })),
            )
            .install();
        // Every `<audio>` is this one tape, once it has "loaded".
        rux_script::native::set_media(|_| {
            if TAPE_READY.load(std::sync::atomic::Ordering::Acquire) {
                rux_native::Any::Resource(rux_native::Handle::from_arc(TAPE.get().expect("made").clone()))
            } else {
                rux_native::Any::None
            }
        });
    }

    /// Every node under `node` with the accessible role `role`, by label.
    fn labels_of(node: &LayoutNode, role: rux_layout::AccessRole, out: &mut Vec<String>) {
        if node.access.role == role {
            out.push(node.access.label.clone().unwrap_or_default());
        }
        for c in &node.children {
            labels_of(c, role, out);
        }
    }

    fn find_node<'a>(node: &'a LayoutNode, f: &dyn Fn(&LayoutNode) -> bool) -> Option<&'a LayoutNode> {
        if f(node) {
            return Some(node);
        }
        node.children.iter().find_map(|c| find_node(c, f))
    }

    /// `<audio controls>`: drawn from the element's sound, which the shell
    /// holds and `__rux_media` reaches by the element's key. Nothing to show
    /// while it loads; the time and the button follow it once it is there,
    /// as a property read does; its buttons play it; `query()` reaches it.
    #[test]
    fn audio_controls_follow_the_sound_and_drive_it() {
        tape_module();
        let mut doc = Document::from_source(
            "<template><screen><audio controls src=\"song.mp3\" @play=\"n += 1\" /><text>{{ n }}</text></screen></template>
             <script>let n = signal(0);
fn go() { query(\"audio\")[0].play(); }
fn stop() { query(\"audio\")[0].pause(); }
fn wrong() { query(\"text\")[0].play(); }</script>",
        )
        .expect("load");
        assert!(doc.diagnostics.warnings.is_empty(), "{:?}", doc.diagnostics.warnings);
        let audio = find_node(&doc.root, &|n| n.field().media.is_some()).expect("an audio node");
        let media = audio.field().media.clone().unwrap();
        assert_eq!(media.src, "song.mp3");
        assert!(media.on[0].is_some(), "@play is carried");
        assert_eq!(text_of(&doc.root).join("|"), "0:00|0");
        let mut buttons = Vec::new();
        labels_of(&doc.root, rux_layout::AccessRole::Button, &mut buttons);
        assert_eq!(buttons, ["Play", "Mute"]);

        TAPE_READY.store(true, std::sync::atomic::Ordering::Release);
        *TAPE.get().unwrap().time.lock().unwrap() = 5.0;
        rux_native::notify();
        assert!(doc.refresh_native_signals(), "the sound arriving is a move");
        assert_eq!(text_of(&doc.root).join("|"), "0:05 / 1:00|0");

        let key = media.key.clone();
        let play = find_node(&doc.root, &|n| n.access.label.as_deref() == Some("Play")).unwrap().on_tap.clone().unwrap();
        doc.apply_handler(&play);
        assert_eq!(doc.take_media_requests(), [(key.clone(), MediaAsk::Toggle)], "the button asks the shell");
        // As the shell does what it asks.
        *TAPE.get().unwrap().playing.lock().unwrap() = true;
        rux_native::notify();
        assert!(doc.refresh_native_signals());
        let mut buttons = Vec::new();
        labels_of(&doc.root, rux_layout::AccessRole::Button, &mut buttons);
        assert_eq!(buttons, ["Pause", "Mute"], "and now offers to pause");

        let mute = find_node(&doc.root, &|n| n.access.label.as_deref() == Some("Mute")).unwrap().on_tap.clone().unwrap();
        doc.apply_handler(&mute);
        assert_eq!(*TAPE.get().unwrap().volume.lock().unwrap(), 0.0);
        let mut buttons = Vec::new();
        labels_of(&doc.root, rux_layout::AccessRole::Button, &mut buttons);
        assert_eq!(buttons, ["Pause", "Unmute"]);

        doc.apply_handler("go()");
        doc.apply_handler("stop()");
        assert_eq!(
            doc.take_media_requests(),
            [(key.clone(), MediaAsk::Play), (key, MediaAsk::Pause)]
        );
        let _ = take_warnings();
        doc.apply_handler("wrong()");
        assert!(doc.take_media_requests().is_empty());
        let w: Vec<String> = take_warnings().iter().map(|w| w.message.clone()).collect();
        assert!(w.iter().any(|m| m.contains("not an `<audio>`")), "{w:?}");

        // A tap halfway along the seek bar goes halfway into the sound. The
        // handler is Rux's own, so nothing else would say it does not run.
        let seek = find_node(&doc.root, &|n| n.on_tap.as_ref().is_some_and(|h| h.src().contains(".seek(")))
            .expect("a seek bar")
            .on_tap
            .clone()
            .unwrap();
        let at = rux_reactive::Value::map(
            [("x", 45.0), ("width", 60.0)].map(|(k, v)| (k.to_string(), rux_reactive::Value::Number(v))).into(),
        );
        doc.apply_handler_with_event(seek, None, &at);
        assert!(take_warnings().is_empty());
        assert_eq!(*TAPE.get().unwrap().time.lock().unwrap(), 45.0);

        // A kept row of a list is drawn again when its sound moves. Here
        // rather than in a test of its own: there is one tape, and two tests
        // would move it under each other.
        *TAPE.get().unwrap().time.lock().unwrap() = 5.0;
        let mut list = Document::from_source(
            "<template><screen><view r-for=\"it in items\" r-key=\"it\"><audio r-if=\"it != &quot;&quot;\" controls src=\"song.mp3\" /></view></screen></template>
             <script>let items = signal([]);</script>",
        )
        .expect("load");
        TAPE_READY.store(false, std::sync::atomic::Ordering::Release);
        assert!(list.apply_handler("items = [\"a\", \"b\"]"));
        assert_eq!(text_of(&list.root).join("|"), "0:00|0:00");
        TAPE_READY.store(true, std::sync::atomic::Ordering::Release);
        rux_native::notify();
        assert!(list.refresh_native_signals(), "the sound arriving is a move");
        assert_eq!(text_of(&list.root).join("|"), "0:05 / 1:00|0:05 / 1:00");
        *TAPE.get().unwrap().time.lock().unwrap() = 7.0;
        rux_native::notify();
        assert!(list.refresh_native_signals());
        assert_eq!(text_of(&list.root).join("|"), "0:07 / 1:00|0:07 / 1:00");
    }

    /// Without `controls` an `<audio>` is nothing on screen, as in a
    /// browser, and still carries its sound. Its events belong to it alone.
    #[test]
    fn audio_without_controls_and_its_events() {
        let doc = Document::from_source(
            "<template><screen><audio src=\"a.ogg\" autoplay loop muted preload=\"none\" @ended=\"x = 1\" /></screen></template>
             <script>let x = signal(0);</script>",
        )
        .expect("load");
        assert!(doc.diagnostics.warnings.is_empty(), "{:?}", doc.diagnostics.warnings);
        let audio = find_node(&doc.root, &|n| n.field().media.is_some()).expect("an audio node");
        assert_eq!(audio.style.display, rux_layout::Display::None);
        assert!(audio.children.is_empty());
        let m = audio.field().media.as_deref().unwrap();
        assert!(m.autoplay && m.looping && m.muted && m.lazy);
        assert!(m.on[2].is_some());

        let said = |src: &str| {
            let doc = Document::from_source(src).expect("load");
            doc.diagnostics.warnings.iter().map(|w| w.message.clone()).collect::<Vec<_>>().join("\n")
        };
        let w = said("<template><screen><view @play=\"go()\" /></screen></template><script>fn go() {}</script>");
        assert!(w.contains("belongs on an `<audio>`"), "{w}");
        let w = said("<template><screen><audio src=\"a.mp3\" @playing=\"go()\" /></screen></template><script>fn go() {}</script>");
        assert!(w.contains("`@timeupdate`"), "the audio's own are listed: {w}");
    }

    /// A `<video>` before its video is there: a box of a browser's 300 by
    /// 150, its poster filling it as a picture, its controls in a band over
    /// it, and its own events (`@loadedmetadata` among them) allowed.
    #[test]
    fn video_before_it_loads() {
        let doc = Document::from_source(
            "<template><screen><video src=\"clip.mp4\" poster=\"p.png\" controls playsinline                @loadedmetadata=\"x = event.videoWidth\" /></screen></template>
             <script>let x = signal(0);</script>",
        )
        .expect("load");
        assert!(doc.diagnostics.warnings.is_empty(), "{:?}", doc.diagnostics.warnings);
        let video = find_node(&doc.root, &|n| n.field().media.is_some()).expect("a video node");
        let m = video.field().media.as_deref().unwrap();
        assert!(m.video && m.src == "clip.mp4" && m.on[5].is_some());
        assert_eq!(video.style.width, Some(rux_layout::Len::Px(300.0)));
        assert_eq!(video.style.height, Some(rux_layout::Len::Px(150.0)));
        let picture = video.children[0].image.as_ref().expect("the picture first");
        assert!(picture.src.ends_with("p.png"), "the poster until it plays: {}", picture.src);
        assert_eq!(picture.fit, rux_layout::ObjectFit::Contain);
        // Their labels follow whatever `__rux_media` answers, which another
        // test may have set for every key: here only that they are there.
        let mut buttons = Vec::new();
        labels_of(&doc.root, rux_layout::AccessRole::Button, &mut buttons);
        assert_eq!(buttons.len(), 3, "play, mute and fullscreen: {buttons:?}");

        // Without a poster, the picture is the frame the shell puts up.
        let doc = Document::from_source("<template><screen><video src=\"clip.mp4\" /></screen></template>").expect("load");
        let video = find_node(&doc.root, &|n| n.field().media.is_some()).expect("a video node");
        let src = &video.children[0].image.as_ref().unwrap().src;
        assert!(src.starts_with(rux_layout::VIDEO_FRAME), "{src}");
        assert_eq!(video.children.len(), 1, "no controls asked for");
    }

    /// Mava's MS-035: a `<canvas :surface>` is a 300 by 150 box (as an image
    /// is) holding the frame the shell puts up, the `Surface` it names is told
    /// to the shell by its key, and what is written wrongly is said.
    #[test]
    fn a_canvas_shows_the_surface_it_names() {
        struct Nothing;
        impl rux_native::gpu::Draw for Nothing {
            fn draw(&mut self, _: &rux_native::gpu::Frame) -> rux_native::gpu::Next {
                rux_native::gpu::Next::Wait
            }
        }
        use rux_native::IntoRux;
        rux_native::Module::new("rts_gpu")
            .export(rux_native::Export::function(
                "view",
                &[],
                "Surface",
                rux_native::Call::sync(|_| rux_native::gpu::Surface::new(Nothing).into_rux()),
            ))
            .install();
        let doc = Document::from_source(
            "<template><screen><canvas :surface=\"view\" label=\"A heart\" /></screen></template>
             <script>use native::rts_gpu;\nlet view = rts_gpu.view();</script>",
        )
        .expect("load");
        assert!(doc.diagnostics.warnings.is_empty(), "{:?}", doc.diagnostics.warnings);
        let canvas = find_node(&doc.root, &|n| {
            n.children.first().and_then(|c| c.image.as_ref()).is_some_and(|i| i.src.starts_with(rux_layout::CANVAS_FRAME))
        })
        .expect("a canvas node");
        assert_eq!(canvas.style.width, Some(rux_layout::Len::Px(300.0)));
        assert_eq!(canvas.style.height, Some(rux_layout::Len::Px(150.0)));
        assert_eq!(canvas.children[0].image.as_ref().unwrap().fit, rux_layout::ObjectFit::Fill);
        assert_eq!(canvas.access.role, rux_layout::AccessRole::Image);
        assert_eq!(canvas.access.label.as_deref(), Some("A heart"));
        let listed = doc.canvases();
        assert_eq!(listed.len(), 1);
        let key = &canvas.children[0].image.as_ref().unwrap().src[rux_layout::CANVAS_FRAME.len()..];
        assert_eq!(listed[0].0, key);
        assert!(listed[0].1.get::<rux_native::gpu::Surface>().is_some(), "the shell can draw it");

        // One side given: the other follows by the box's proportions.
        let doc = Document::from_source(
            "<template><screen><canvas :surface=\"view\" style=\"width: 200px\" /></screen></template>
             <script>use native::rts_gpu;\nlet view = rts_gpu.view();</script>",
        )
        .expect("load");
        let canvas = find_node(&doc.root, &|n| n.children.first().and_then(|c| c.image.as_ref()).is_some()).unwrap();
        assert_eq!(canvas.style.aspect_ratio, Some(2.0));
        assert_eq!(canvas.style.width, Some(rux_layout::Len::Px(200.0)));
    }

    #[test]
    fn a_canvas_without_a_surface_says_what_to_write() {
        let said = |src: &str| {
            let doc = Document::from_source(src).expect("load");
            doc.diagnostics.warnings.iter().map(|w| w.message.as_str()).collect::<Vec<_>>().join("\n")
        };
        let w = said("<template><screen><canvas /></screen></template>");
        assert!(w.contains("no `:surface`"), "{w}");
        let w = said("<template><screen><canvas surface=\"view\" /></screen></template>");
        assert!(w.contains("`:surface`, with the colon"), "{w}");
        let w = said("<template><screen><canvas :surface=\"name\" /></screen></template><script>let name = \"heart\";</script>");
        assert!(w.contains("not a `Surface`"), "{w}");
        let w = said("<template><screen><canvas :surface=\"name\"><text>x</text></canvas></screen></template><script>let name = \"heart\";</script>");
        assert!(w.contains("never shown"), "{w}");
    }

    /// A resource's properties: read in a binding, which follows a change
    /// Rust makes on its own once Rust says so ([`rux_native::notify`]);
    /// written by a handler through the setter, a plain `let` and `+=`
    /// included, and shown at once; `?.` on one not there yet is `none`.
    #[test]
    fn a_native_property_is_read_written_and_followed() {
        let meter = std::sync::Arc::new(Meter { level: std::sync::Mutex::new(2.0) });
        meter_module("rts_meter", meter.clone());
        let mut doc = Document::from_source(
            "<template><screen><text>{{ m.level }}</text><text>{{ later?.level ?? -1 }}</text><text>{{ m.label }}</text></screen></template>
             <script>use native::rts_meter;
use type native::rts_meter::Meter;
let m = rts_meter.meter();
let later: Meter? = signal(none);
fn bump() { m.level += 1.5; }
fn set() { m.level = 10; }</script>",
        )
        .expect("load");
        assert!(doc.diagnostics.warnings.is_empty(), "{:?}", doc.diagnostics.warnings);
        assert_eq!(text_of(&doc.root).join("|"), "2|-1|meter");
        let from_rust = meter.clone();
        std::thread::spawn(move || {
            *from_rust.level.lock().unwrap() = 5.0;
            rux_native::notify();
        })
        .join()
        .unwrap();
        assert!(doc.refresh_native_signals(), "Rust said it moved");
        assert_eq!(text_of(&doc.root).join("|"), "5|-1|meter");
        doc.apply_handler("bump()");
        assert_eq!(text_of(&doc.root).join("|"), "6.5|-1|meter", "written through the setter, shown at once");
        doc.apply_handler("set()");
        assert_eq!(*meter.level.lock().unwrap(), 10.0, "an int given to a float property");
    }

    static KEPT: std::sync::Mutex<Vec<(String, rux_native::Handle)>> = std::sync::Mutex::new(Vec::new());

    /// `cbprobe.keep(name, options)`: keeps the handle of the `fn` that
    /// `options.onDone` is, as a native call that calls back later would.
    fn callback_module() {
        rux_native::Module::new("rts_callbacks")
            .export(rux_native::Export::function(
                "keep",
                &[("name", "string"), ("options", "any")],
                "void",
                rux_native::Call::sync(|args| {
                    let (Some(rux_native::Any::Str(name)), Some(rux_native::Any::Map(options))) = (args.first(), args.get(1))
                    else {
                        return Err(rux_native::Error::new("type", "a name and options"));
                    };
                    match options.get("onDone") {
                        Some(rux_native::Any::Resource(h)) => KEPT.lock().unwrap().push((name.clone(), h.clone())),
                        _ => return Err(rux_native::Error::new("type", "onDone is not a callback")),
                    }
                    Ok(rux_native::Any::None)
                }),
            ))
            .install();
    }

    fn kept(name: &str) -> rux_native::Handle {
        let mut all = KEPT.lock().unwrap();
        let at = all.iter().position(|(n, _)| n == name).expect("the call kept a handle");
        all.remove(at).1
    }

    fn callback_doc(name: &str) -> Document {
        callback_module();
        let src = format!(
            "<template><screen><text>{{{{ seen }}}}</text></screen></template>
             <script>use native::rts_callbacks;
let seen = signal(0);
fn arm() {{ rts_callbacks.keep(\"{name}\", {{ onDone: () => {{ seen = 5; }} }}); }}</script>"
        );
        Document::from_source(&src).expect("load")
    }

    /// A script `fn` given to a native call is kept for the engine, and Rust
    /// runs it later, from nowhere near a handler: it writes the document's
    /// signal and the binding follows.
    #[test]
    fn a_callback_given_to_native_runs_later_and_writes_a_signal() {
        let mut doc = callback_doc("cb_runs");
        doc.apply_handler("arm()");
        assert_eq!(text_of(&doc.root).join("|"), "0");
        let handle = kept("cb_runs");
        assert!(doc.run_callback(&handle), "the callback changed the document");
        assert_eq!(text_of(&doc.root).join("|"), "5");
        assert!(doc.diagnostics.warnings.is_empty(), "{:?}", doc.diagnostics.warnings);
    }

    /// Rust that drops the handle lets the closure go, the next time the
    /// engine looks; a handle held keeps it.
    #[test]
    fn a_dropped_callback_is_released() {
        let mut doc = callback_doc("cb_drops");
        doc.apply_handler("arm()");
        let handle = kept("cb_drops");
        assert_eq!(doc.engine.callbacks_held(), 1);
        drop(handle);
        doc.apply_handler("seen = 1");
        assert_eq!(doc.engine.callbacks_held(), 0);
    }

    /// A callback is its own document's: another document, handed the handle,
    /// does nothing (a closure's code ids mean something only to its engine).
    #[test]
    fn a_callback_is_not_run_by_another_document() {
        let mut a = callback_doc("cb_owner");
        let mut b = callback_doc("cb_other");
        a.apply_handler("arm()");
        let handle = kept("cb_owner");
        assert!(!b.run_callback(&handle));
        assert_eq!(text_of(&b.root).join("|"), "0");
        assert!(a.run_callback(&handle));
    }

    /// A read-only property cannot be written, from script or from a
    /// template's handler, and a property that is not there is named as
    /// missing.
    #[test]
    fn a_read_only_native_property_says_so() {
        meter_module("rts_meter_ro", std::sync::Arc::new(Meter { level: std::sync::Mutex::new(0.0) }));
        let head = "<template><screen></screen></template><script>use native::rts_meter_ro;\nlet m = rts_meter_ro.meter();\n";
        let said = |script: &str| {
            let doc = Document::from_source(&format!("{head}{script}</script>")).expect("load");
            doc.diagnostics.warnings.iter().map(|w| w.message.clone()).collect::<Vec<_>>().join("\n")
        };
        let w = said("fn f() { m.label = \"x\"; }");
        assert!(w.contains("`label` of a `Meter` is read-only"), "{w}");
        let w = said("fn f(): float { m.levle }");
        assert!(w.contains("levle"), "{w}");
        let mut doc = Document::from_source(&format!("{head}</script>")).expect("load");
        doc.apply_handler("m.label = \"x\"");
        let w: Vec<String> = doc.diagnostics().warnings.iter().map(|w| w.message.clone()).collect();
        assert!(w.iter().any(|m| m.contains("read-only")), "{w:?}");
    }

    /// A binding that first ran while the resource was `none`, so read only
    /// the variable, follows the resource's properties once it is there: its
    /// reads are taken again each time it is patched. Before, it showed the
    /// sound's first `currentTime` for as long as the sound played.
    #[test]
    fn a_binding_follows_a_resource_that_arrives_later() {
        let meter = std::sync::Arc::new(Meter { level: std::sync::Mutex::new(1.0) });
        meter_module("rts_meter_late", meter.clone());
        let mut doc = Document::from_source(
            "<template><screen><text>{{ later?.level ?? -1 }}</text></screen></template>
             <script>use native::rts_meter_late;
use type native::rts_meter_late::Meter;
let later: Meter? = signal(none);
fn arrive() { later = rts_meter_late.meter(); }</script>",
        )
        .expect("load");
        assert_eq!(text_of(&doc.root).join("|"), "-1");
        doc.apply_handler("arrive()");
        assert_eq!(text_of(&doc.root).join("|"), "1");
        *meter.level.lock().unwrap() = 4.0;
        rux_native::notify();
        assert!(doc.refresh_native_signals());
        assert_eq!(text_of(&doc.root).join("|"), "4", "followed once it arrived");
    }

    /// A template's handler writes a property through its setter too, though
    /// nothing there is typed.
    #[test]
    fn a_template_handler_writes_a_native_property() {
        let meter = std::sync::Arc::new(Meter { level: std::sync::Mutex::new(1.0) });
        meter_module("rts_meter_tpl", meter.clone());
        let mut doc = Document::from_source(
            "<template><screen><text>{{ m.level }}</text></screen></template>
             <script>use native::rts_meter_tpl;
let m = rts_meter_tpl.meter();</script>",
        )
        .expect("load");
        doc.apply_handler("m.level += 2");
        assert_eq!(*meter.level.lock().unwrap(), 3.0);
        assert_eq!(text_of(&doc.root).join("|"), "3");
    }

    /// A signal set on another thread reaches the document the same way.
    #[test]
    fn a_native_signal_set_on_another_thread_arrives() {
        static STATUS: rux_native::Signal<String> = rux_native::Signal::new();
        rux_native::Module::new("rts_save").export(rux_native::Export::signal("status", "string?", || STATUS.__read())).install();
        let mut doc = Document::from_source(
            "<template><screen><text>{{ rts_save.status ?? \"idle\" }}</text></screen></template>
             <script>use native::rts_save;</script>",
        )
        .expect("load");
        std::thread::spawn(|| STATUS.set("saved".to_string())).join().unwrap();
        assert!(doc.refresh_native_signals());
        assert_eq!(text_of(&doc.root).join(""), "saved");
    }

    /// A handler reads what the Rust call it just made set (Mava's L-008),
    /// not what the signal held when the handler began, and the screen shows
    /// it without waiting for a refresh.
    #[test]
    fn a_handler_reads_a_native_signal_its_call_just_set() {
        static DIRTY: rux_native::Signal<bool> = rux_native::Signal::new();
        rux_native::Module::new("rts_l8")
            .export(rux_native::Export::signal("dirty", "bool?", || DIRTY.__read()))
            .export(rux_native::Export::function(
                "edit",
                &[],
                "void",
                rux_native::Call::sync(|_| {
                    DIRTY.set(true);
                    Ok(rux_native::Any::None)
                }),
            ))
            .install();
        let mut doc = Document::from_source(
            "<template><screen><text>{{ seen }}</text><text>{{ rts_l8.dirty ?? false }}</text></screen></template>
             <script>use native::rts_l8;
let seen = signal(\"\");
fn press() { rts_l8.edit(); if rts_l8.dirty ?? false { seen = \"dirty\"; } else { seen = \"clean\"; } }</script>",
        )
        .expect("load");
        assert_eq!(text_of(&doc.root).join("|"), "|false");
        doc.apply_handler("press()");
        assert_eq!(text_of(&doc.root).join("|"), "dirty|true", "read after the call, and shown");
    }

    /// The same after an `await`: what the awaited Rust call set before it
    /// answered is what the code after the `await` reads.
    #[test]
    fn code_after_an_await_reads_what_the_native_call_set() {
        static DONE: rux_native::Signal<i64> = rux_native::Signal::new();
        let call = rux_native::Call::future(|_args: Vec<rux_native::Any>| async move {
            std::thread::sleep(std::time::Duration::from_millis(5));
            DONE.set(7);
            Ok(rux_native::Any::None)
        });
        rux_native::Module::new("rts_l8a")
            .export(rux_native::Export::signal("done", "int?", || DONE.__read()))
            .export(rux_native::Export::function("work", &[], "void", call))
            .install();
        let mut doc = Document::from_source(
            "<template><screen><text>{{ seen }}</text></screen></template>
             <script>use native::rts_l8a;
let seen = signal(0);
async fn go() { await rts_l8a.work(); seen = rts_l8a.done ?? -1; }</script>",
        )
        .expect("load");
        doc.apply_handler("go()");
        settle_one(&mut doc);
        assert_eq!(text_of(&doc.root).join(""), "7");
    }

    /// Only Rust writes a native signal.
    #[test]
    fn a_native_signal_cannot_be_written_from_script() {
        static FLAG: rux_native::Signal<bool> = rux_native::Signal::new();
        rux_native::Module::new("rts_flag").export(rux_native::Export::signal("on", "bool?", || FLAG.__read())).install();
        let doc = Document::from_source(
            "<template><screen><text>x</text></screen></template>
             <script>use native::rts_flag;
fn flip() { rts_flag.on = true; }</script>",
        )
        .expect("load");
        let said: Vec<_> = doc.diagnostics().warnings.iter().map(|w| w.message.clone()).collect();
        assert!(said.iter().any(|m| m.contains("is a signal Rust sets, and only Rust changes it")), "{said:?}");
    }

    /// "Save changes?": `@close` answers `false` and starts the save; the
    /// save, once its answer comes, calls `close()`, which the shell takes.
    #[test]
    fn a_close_can_wait_for_a_save_and_then_close() {
        answer_later("rtc_save", "saved ");
        let mut doc = Document::from_source(
            "<template><screen @close=\"saveAndClose(); false\"><text>{{ status }}</text></screen></template>
             <script>
               use native::rtc_save;
               let status = signal(\"editing\");
               async fn saveAndClose() {
                 status = await rtc_save.call(1);
                 close();
               }
             </script>",
        )
        .expect("load");
        assert!(!doc.ask_close(), "open while the save runs");
        assert!(!doc.take_close());
        settle_one(&mut doc);
        assert_eq!(text_of(&doc.root).join(""), "saved 1");
        assert!(doc.take_close(), "the save asked to close, and the shell takes it");
        let said: Vec<_> = doc.diagnostics().warnings.iter().map(|w| w.message.clone()).collect();
        assert!(!said.iter().any(|w| w.contains("started an `async fn`")), "{said:?}");
    }

    /// An `async fn` cannot refuse: it answers nothing in time, the app
    /// closes, and the task is stopped at its `await`. The author is told.
    #[test]
    fn an_async_close_handler_that_lets_it_close_is_told() {
        answer_later("rtc_slow", "x");
        let mut doc = Document::from_source(
            "<template><screen @close=\"save()\"><text>a</text></screen></template>
             <script>
               use native::rtc_slow;
               async fn save() { let ok = await rtc_slow.call(1); }
             </script>",
        )
        .expect("load");
        assert!(doc.ask_close());
        let said: Vec<_> = doc.diagnostics().warnings.iter().map(|w| w.message.clone()).collect();
        assert!(said.iter().any(|w| w.contains("started an `async fn` and let the app close")), "{said:?}");
    }

    /// A tap starts an `async fn`: what it writes before the `await` renders
    /// with the tap, and what it writes after renders when the answer comes.
    #[test]
    fn an_async_fn_renders_before_and_after_its_await() {
        answer_later("rt1_user", "Grace ");
        let mut doc = Document::from_source(
            "<template><screen><text>{{ status }} {{ name }}</text></screen></template>
             <script>
               use native::rt1_user;
               let status = signal(\"idle\");
               let name = signal(\"\");
               async fn load(id: int) {
                 status = \"loading\";
                 name = await rt1_user.call(id);
                 status = \"done\";
               }
             </script>",
        )
        .expect("load");
        assert!(doc.apply_handler("load(31)"));
        // No trailing space: `name` is still empty, and the space before it
        // ends the text, which `white-space: normal` drops as CSS does.
        assert_eq!(text_of(&doc.root).join(""), "loading");
        assert!(doc.has_waiting_tasks());
        settle_one(&mut doc);
        assert_eq!(text_of(&doc.root).join(""), "done Grace 31");
        assert!(!doc.has_waiting_tasks(), "finished, and let go");
    }

    /// Tracer's AW-029: an effect woken by a channel's push starts an
    /// `async fn`, and it comes back from its `await`. It started and never
    /// finished when the push came into an idle window.
    #[test]
    fn an_async_fn_an_effect_starts_on_a_push_finishes() {
        static QUEUE: std::sync::Mutex<Vec<i64>> = std::sync::Mutex::new(Vec::new());
        answer_later("rt29_list", "listed ");
        rux_native::Module::new("rt29_core")
            .export(rux_native::Export::channel("events", "int[]", || {
                let taken: Vec<rux_native::Any> = QUEUE.lock().unwrap().drain(..).map(rux_native::Any::Int).collect();
                Ok(rux_native::Any::Array(taken))
            }))
            .install();
        let mut doc = Document::from_source(
            "<template><screen><text>{{ started }}|{{ finished }}|{{ last }}</text></screen></template>
             <script>
               use native::rt29_core;
               use native::rt29_list;
               let started = signal(0);
               let finished = signal(0);
               let last = signal(\"\");
               async fn load(n: int) {
                 started += 1;
                 last = await rt29_list.call(n);
                 finished += 1;
               }
               effect {
                 for e in rt29_core.events { load(e); }
               }
             </script>",
        )
        .expect("load");
        assert_eq!(text_of(&doc.root).join(""), "0|0|");
        std::thread::spawn(|| {
            QUEUE.lock().unwrap().push(7);
            rux_native::notify();
        })
        .join()
        .unwrap();
        assert!(doc.refresh_native_signals(), "the push arrives");
        assert_eq!(text_of(&doc.root).join(""), "1|0|", "started");
        settle_one(&mut doc);
        assert_eq!(text_of(&doc.root).join(""), "1|1|listed 7", "and finished");
    }

    /// Tracer's AW-028: a page that loads again, as a hot reload loads it,
    /// does not hear the list the page before it already handled. Every
    /// value reaches the app exactly once.
    #[test]
    fn a_reloaded_page_starts_with_an_empty_channel() {
        static QUEUE: std::sync::Mutex<Vec<i64>> = std::sync::Mutex::new(Vec::new());
        rux_native::Module::new("rt28_core")
            .export(rux_native::Export::channel("events", "int[]", || {
                let taken: Vec<rux_native::Any> = QUEUE.lock().unwrap().drain(..).map(rux_native::Any::Int).collect();
                Ok(rux_native::Any::Array(taken))
            }))
            .install();
        let source = "<template><screen><text>{{ seen }}</text></screen></template>
             <script>
               use native::rt28_core;
               let seen = signal(0);
               effect {
                 for e in rt28_core.events { seen += 1; }
               }
             </script>";
        let mut doc = Document::from_source(source).expect("load");
        QUEUE.lock().unwrap().extend([1, 2]);
        rux_native::notify();
        assert!(doc.refresh_native_signals(), "the push arrives");
        assert_eq!(text_of(&doc.root).join(""), "2");
        doc.replace_with(Document::from_source(source).expect("reload"));
        assert_eq!(text_of(&doc.root).join(""), "0", "the old list is not heard again");
        rux_native::notify();
        let _ = doc.refresh_native_signals();
        assert_eq!(text_of(&doc.root).join(""), "0", "nor on the first frame");
        QUEUE.lock().unwrap().push(3);
        rux_native::notify();
        assert!(doc.refresh_native_signals(), "a new push arrives");
        assert_eq!(text_of(&doc.root).join(""), "1");
    }

    /// Tracer's AW-025: a script reaches the clipboard by its bare name. A
    /// tap copies with a plain call; a read is awaited and lands in the page.
    #[test]
    fn a_script_copies_to_and_reads_the_clipboard() {
        static HELD: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
        let mut calls = std::collections::HashMap::new();
        calls.insert(
            "writeText".to_string(),
            rux_native::Call::sync(|args: Vec<rux_native::Any>| {
                if let Some(rux_native::Any::Str(s)) = args.into_iter().next() {
                    *HELD.lock().unwrap() = s;
                }
                Ok(rux_native::Any::None)
            }),
        );
        calls.insert(
            "readText".to_string(),
            rux_native::Call::future(|_| async { Ok(rux_native::Any::Str(format!("got {}", HELD.lock().unwrap()))) }),
        );
        let _ = rux_native::install(rux_native::Module { interface: builtins::clipboard_interface(), calls });
        let mut doc = Document::from_source(
            "<template><screen><view @tap=\"clipboard.writeText(`curl ${url}`)\"><text>[{{ pasted }}]</text></view>\
             <view @tap=\"paste()\"><text>paste</text></view></screen></template>
             <script>
               let url = signal(\"https://x\");
               let pasted = signal(\"\");
               async fn paste() { pasted = await clipboard.readText(); }
             </script>",
        )
        .expect("load");
        assert!(doc.diagnostics().warnings.is_empty(), "{:?}", doc.diagnostics().warnings);
        fn taps(n: &LayoutNode, out: &mut Vec<LayoutNode>) {
            if n.on_tap.is_some() {
                out.push(n.clone());
            }
            n.children.iter().for_each(|c| taps(c, out));
        }
        let mut buttons = Vec::new();
        taps(&doc.root, &mut buttons);
        let _ = doc.apply_handler_in(&buttons[0].on_tap.clone().unwrap(), None);
        assert_eq!(*HELD.lock().unwrap(), "curl https://x", "copied");
        let _ = doc.apply_handler_in(&buttons[1].on_tap.clone().unwrap(), None);
        settle_one(&mut doc);
        assert_eq!(text_of(&doc.root).join("|"), "[got curl https://x]|paste");
    }

    /// A task a component started goes on in that instance's scope: it
    /// writes the instance's own state, which renders.
    #[test]
    fn an_async_fn_goes_on_in_the_instance_that_started_it() {
        answer_later("rt2_note", "note ");
        let mut doc = with_component(
            "<template><view><text>[{{ own }}]</text></view></template>\n\
             <script>\nuse native::rt2_note;\nlet own = signal(\"\");\n\
             async fn fetch() { own = \"...\"; own = await rt2_note.call(1); }\n\
             mounted { fetch(); }\n</script>",
            "<template><screen><card /></screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        assert_eq!(text_of(&doc.root).join(""), "[...]");
        settle_one(&mut doc);
        assert_eq!(text_of(&doc.root).join(""), "[note 1]");
    }

    /// Started by a tap, as Tracer's probe 3 sends: what the task writes after
    /// its `await` is on screen when the answer is settled (Tracer's AW-017).
    #[test]
    fn a_tapped_async_fn_shows_what_it_wrote_after_its_await() {
        native_later("rt2b_send", 10, |_| Ok(rux_native::Any::Str("200".into())));
        let mut doc = with_component(
            "<template><view><view @tap=\"send()\"><text>{{ if busy { \"Sending\" } else { \"Send\" } }}</text></view>\
             <text>[{{ res }}]</text></view></template>\n\
             <script>\nuse native::rt2b_send;\nlet busy = signal(false);\nlet res = signal(\"\");\n\
             async fn send() { if busy { return; } busy = true; try { res = await rt2b_send.call(1); } catch e { res = \"failed\"; } busy = false; }\n</script>",
            "<template><screen><router><route path=\"/\" view=\"card\" /></router></screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        fn tappable(n: &LayoutNode) -> Option<&LayoutNode> {
            if n.on_tap.is_some() {
                return Some(n);
            }
            n.children.iter().find_map(tappable)
        }
        let button = tappable(&doc.root).expect("the button").clone();
        assert!(doc.apply_handler_in(&button.on_tap.clone().unwrap(), button.instance.as_deref()));
        assert_eq!(text_of(&doc.root).join("|"), "Sending|[]");
        // The frames drawn while it waits read what Rust set, as the shell's do.
        rux_native::notify();
        let _ = doc.refresh_native_signals();
        // Until the answer comes, not a fixed 40 ms: with the whole suite
        // running at once, a 10 ms answer sometimes took longer.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !doc.settle_tasks() {
            assert!(std::time::Instant::now() < deadline, "the answer never came");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(text_of(&doc.root).join("|"), "Send|[200]");
    }

    /// An instance that goes takes its waiting tasks with it: the answer
    /// that comes later writes nothing and says nothing.
    #[test]
    fn an_async_fn_dies_with_its_instance() {
        native_later("rt3_slow", 30, |_| Ok(rux_native::Any::Str("late".into())));
        let mut doc = with_store(
            "<template><view><text>card</text></view></template>\n\
             <script>\nuse stores::probe;\nuse native::rt3_slow;\nasync fn fetch() { let v: string = await rt3_slow.call(none); probe.set(v); }\n\
             mounted { fetch(); }\n</script>",
            "<template><screen><text>{{ probe.beats }}</text><card r-if=\"open\" /></screen></template>\n\
             <script>\nuse components::card;\nuse stores::probe;\nlet open = signal(true);\n</script>",
            "export let beats = signal(\"none yet\");\nexport fn set(s: string) { beats = s; }",
        );
        assert!(doc.has_waiting_tasks());
        assert!(doc.apply_handler("open = false"), "close the r-if");
        assert!(!doc.has_waiting_tasks(), "the task went with the instance");
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert!(!doc.settle_tasks(), "and the late answer runs nothing");
        assert_eq!(probe_value(&doc, "beats"), "none yet");
    }

    /// Tracer's AW-026: the Rust future an instance was waiting on is
    /// dropped when the instance goes, rather than running on to its end, so
    /// a request it was making goes no further.
    #[test]
    fn the_rust_future_is_dropped_with_its_instance() {
        static DROPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        struct Guard;
        impl Drop for Guard {
            fn drop(&mut self) {
                DROPPED.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        rux_native::Module::new("rt3b_forever")
            .export(rux_native::Export::function(
                "call",
                &[("x", "any")],
                "string",
                rux_native::Call::future(|_| async {
                    let _held = Guard;
                    STARTED.store(true, std::sync::atomic::Ordering::SeqCst);
                    std::future::pending::<()>().await;
                    Ok(rux_native::Any::None)
                }),
            ))
            .install();
        let mut doc = with_component(
            "<template><view><text>card</text></view></template>\n\
             <script>\nuse native::rt3b_forever;\nasync fn fetch() { let v: string = await rt3b_forever.call(none); }\n\
             mounted { fetch(); }\n</script>",
            "<template><screen><card r-if=\"open\" /></screen></template>\n\
             <script>\nuse components::card;\nlet open = signal(true);\n</script>",
        );
        assert!(doc.has_waiting_tasks());
        wait_for(&STARTED, "the future to start");
        assert!(!DROPPED.load(std::sync::atomic::Ordering::SeqCst), "still waiting");
        assert!(doc.apply_handler("open = false"), "close the r-if");
        wait_for(&DROPPED, "the future to be dropped");
    }

    /// Tracer's AW-026: starting an `async fn` hands back a handle, as
    /// `setInterval` does, and `cancel(handle)` stops it and drops the Rust
    /// future it waits on.
    #[test]
    fn cancel_stops_a_started_async_fn_and_its_rust_future() {
        static DROPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        struct Guard;
        impl Drop for Guard {
            fn drop(&mut self) {
                DROPPED.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        rux_native::Module::new("rt26_forever")
            .export(rux_native::Export::function(
                "call",
                &[("x", "any")],
                "string",
                rux_native::Call::future(|_| async {
                    let _held = Guard;
                    STARTED.store(true, std::sync::atomic::Ordering::SeqCst);
                    std::future::pending::<()>().await;
                    Ok(rux_native::Any::None)
                }),
            ))
            .install();
        let mut doc = Document::from_source(
            "<template><screen><text>{{ res }}</text></screen></template>
             <script>
               use native::rt26_forever;
               let job = signal(0);
               let res = signal(\"\");
               async fn send() { res = \"sending\"; res = await rt26_forever.call(none); }
               fn go() { job = send(); }
               fn stop() { cancel(job); res = \"cancelled\"; }
             </script>",
        )
        .expect("load");
        assert!(doc.diagnostics().warnings.is_empty(), "{:?}", doc.diagnostics().warnings);
        assert!(doc.apply_handler("go()"));
        assert_eq!(text_of(&doc.root).join(""), "sending");
        assert!(doc.has_waiting_tasks());
        wait_for(&STARTED, "the future to start");
        assert!(doc.apply_handler("stop()"));
        assert!(!doc.has_waiting_tasks(), "cancelled");
        assert_eq!(text_of(&doc.root).join(""), "cancelled");
        wait_for(&DROPPED, "the future to be dropped");
        // Again, or a handle never given: nothing, and no error.
        let _ = doc.apply_handler("stop()");
        let _ = doc.apply_handler("cancel(0)");
        assert!(doc.diagnostics().warnings.is_empty(), "{:?}", doc.diagnostics().warnings);
    }

    /// A task that cancels itself, between two awaits, stops there.
    #[test]
    fn a_task_that_cancels_itself_stops() {
        answer_later("rt26b_echo", "echo ");
        let mut doc = Document::from_source(
            "<template><screen><text>{{ res }}</text></screen></template>
             <script>
               use native::rt26b_echo;
               let job = signal(0);
               let res = signal(\"\");
               async fn twice() {
                 res = await rt26b_echo.call(1);
                 cancel(job);
                 res = await rt26b_echo.call(2);
               }
               fn go() { job = twice(); }
             </script>",
        )
        .expect("load");
        assert!(doc.apply_handler("go()"));
        settle_one(&mut doc);
        assert_eq!(text_of(&doc.root).join(""), "echo 1");
        assert!(!doc.has_waiting_tasks(), "it let itself go");
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(!doc.settle_tasks(), "and the second answer runs nothing");
        assert_eq!(text_of(&doc.root).join(""), "echo 1");
    }

    /// An error nothing catches is reported as a failing handler is, at the
    /// file line of the `await` that failed.
    #[test]
    fn an_async_fn_that_fails_is_reported_at_its_line() {
        native_later("rt4_bad", 0, |_| Err(rux_native::Error::new("error", "offline")));
        let mut doc = Document::from_source(
            "<template><screen><text>x</text></screen></template>
<script>
use native::rt4_bad;
let n = signal(0);
async fn go() {
  n = 1;
  await rt4_bad.call(none);
}
</script>",
        )
        .expect("load");
        assert!(doc.apply_handler("go()"));
        settle_one(&mut doc);
        let found = &doc.diagnostics().warnings;
        let hit = found.iter().find(|w| w.message.contains("async fn go") && w.message.contains("offline"));
        assert_eq!(hit.map(|w| w.line), Some(Some(7)), "{found:#?}");
    }

    /// A component's `async fn` that fails is reported in the component's
    /// file, at the line of its `await` (step 6.x of docs/archive/language-build-log.md; it
    /// had no line before).
    #[test]
    fn a_components_async_fn_that_fails_is_reported_in_its_file() {
        native_later("rt5_bad", 0, |_| Err(rux_native::Error::new("error", "offline")));
        let mut doc = with_component(
            "<template><view><text>x</text></view></template>\n\
             <script>\n\
             use native::rt5_bad;\n\
             async fn go() {\n\
               await rt5_bad.call(none);\n\
             }\n\
             mounted { go(); }\n\
             </script>",
            "<template><screen><card /></screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        settle_one(&mut doc);
        let found = &doc.diagnostics().warnings;
        let hit = found.iter().find(|w| w.message.contains("async fn go") && w.message.contains("offline"));
        let hit = hit.unwrap_or_else(|| panic!("{found:#?}"));
        assert_eq!(hit.line, Some(5), "{found:#?}");
        assert!(format!("{:?}", hit).contains("card.rux"), "{hit:#?}");
    }

    /// A period of zero would fire every frame forever, so it is refused out
    /// loud rather than accepted and regretted.
    #[test]
    fn an_interval_needs_a_real_period() {
        let doc = Document::from_source(
            "<template><screen><text>{{ n }}</text></screen></template>
             <script>
               let n = signal(0);
               mounted { setInterval(0) { n++; } }
             </script>",
        )
        .expect("load");
        let problems = format!("{:?}", doc.diagnostics());
        assert!(problems.contains("more than 0ms"), "said out loud: {problems}");
    }

    /// A component's `computed` tracks that instance's own state, and two
    /// instances hold two different answers.
    #[test]
    fn a_component_computed_tracks_its_own_instance() {
        let mut doc = with_component(
            "<template><view>\
               <text>{{ label }}:{{ total }}</text>\
               <view @tap=\"qty = qty + 1\"><text>more</text></view>\
             </view></template>\n\
             <script>\nlet qty = signal(2);\nlet price = signal(3);\n\
             computed total = qty * price;\n</script>",
            "<template><screen>\
               <card :label=\"&quot;a&quot;\" /><card :label=\"&quot;b&quot;\" />\
             </screen></template>\n\
             <script>\nuse components::card;\n</script>",
        );
        let shown = text_of(&doc.root).join("|");
        assert!(shown.contains("a:6") && shown.contains("b:6"), "both start at 2x3: {shown}");

        // Tap the first card only.
        let button = doc.root.children[0]
            .children
            .iter()
            .find(|c| c.on_tap.is_some())
            .expect("a tappable box")
            .clone();
        let (src, instance) = (button.on_tap.clone().unwrap(), button.instance.clone());
        assert!(doc.apply_handler_in(&src, instance.as_deref()));

        let shown = text_of(&doc.root).join("|");
        assert!(shown.contains("a:9"), "the tapped instance recomputed: {shown}");
        assert!(shown.contains("b:6"), "and the other one did not: {shown}");
    }

    /// A component computed may read a document signal, and re-reads it when
    /// that signal moves.
    #[test]
    fn a_component_computed_follows_a_document_signal() {
        let mut doc = with_store(
            "<template><view><text>{{ shown }}</text></view></template>\n\
             <script>\nuse stores::probe;\nlet factor = signal(2);\ncomputed shown = probe.base * factor;\n</script>",
            "<template><screen><card /></screen></template>\n\
             <script>\nuse components::card;\nuse stores::probe;\n</script>",
            "export let base = signal(5);\nexport fn set(n: int) { base = n; }",
        );
        assert_eq!(text_of(&doc.root).join(""), "10");
        assert!(doc.apply_handler("probe.set(7)"));
        assert_eq!(text_of(&doc.root).join(""), "14", "the store's signal reached it");
    }

    /// A component's `effect` runs on load and again when what it read moves,
    /// in its own instance's scope.
    #[test]
    fn a_component_effect_runs_per_instance() {
        let mut doc = with_store(
            "<template><view><text>{{ seen }}</text></view></template>\n\
             <script>\nuse stores::probe;\nlet seen = signal(\"\");\n\
             effect { seen = \"saw \" + probe.theme; }\n</script>",
            "<template><screen><card /></screen></template>\n\
             <script>\nuse components::card;\nuse stores::probe;\n</script>",
            "export let theme = signal(\"dark\");\nexport fn set(t: string) { theme = t; }",
        );
        assert_eq!(text_of(&doc.root).join(""), "saw dark", "established on mount");
        assert!(doc.apply_handler("probe.set(\"light\")"));
        assert_eq!(text_of(&doc.root).join(""), "saw light", "and re-ran on the change");
    }

    /// A component's `effect` re-runs when its own state moves, not only a
    /// document signal: what it read of its instance is a dependency too.
    /// Only that instance's effects wake, and an effect that reads nothing
    /// that moved stays put. Watchlist #34: the `+` on one row of
    /// examples/component-reactives.rux moved its line total and left its
    /// note saying the old quantity.
    #[test]
    fn a_component_effect_follows_its_own_state() {
        let mut doc = with_store(
            "<template><view><text>{{ note }}|{{ runs }}|</text><text @tap=\"qty++\">+</text></view></template>\n\
             <script>\nuse stores::probe;\nlet qty = signal(1);\nlet note = signal(\"\");\nlet runs = signal(0);\n\
             effect { note = qty + \" in\"; }\n\
             effect { let t = probe.theme; runs++; }\n</script>",
            "<template><screen><card /><card /></screen></template>\n\
             <script>\nuse components::card;\nuse stores::probe;\n</script>",
            "export let theme = signal(\"dark\");",
        );
        assert_eq!(text_of(&doc.root).join(""), "1 in|1|+1 in|1|+");

        // The first card's `+`, found the way the shell finds it: by the
        // instance recorded on the node it was tapped on.
        let first = doc.root.children[0].clone();
        let button = first.children.iter().find(|c| c.on_tap.is_some()).expect("a tappable box");
        let (src, instance) = (button.on_tap.clone().unwrap(), button.instance.clone());
        assert!(doc.apply_handler_in(&src, instance.as_deref()));
        assert_eq!(
            text_of(&doc.root).join(""),
            "2 in|1|+1 in|1|+",
            "the first row's note followed, the second row stayed, and the effect that read no `qty` did not run"
        );
    }

    /// Both go with the instance. An effect left behind would still be woken by
    /// a document signal and would run against a scope that is gone.
    #[test]
    fn instance_reactives_die_with_the_instance() {
        let mut doc = with_store(
            "<template><view><text>{{ seen }}</text></view></template>\n\
             <script>\nuse stores::probe;\nlet seen = signal(0);\n\
             effect { seen = probe.theme; probe.ran(); }\n</script>",
            "<template><screen>\
               <text>{{ probe.runs }}</text>\
               <card r-if=\"open\" />\
             </screen></template>\n\
             <script>\nuse components::card;\nuse stores::probe;\nlet open = signal(true);\n</script>",
            "export let theme = signal(1);\nexport let runs = signal(0);\n\
             export fn ran() { runs++; }\nexport fn set(n: int) { theme = n; }",
        );
        assert_eq!(probe_value(&doc, "runs"), "1", "ran once on mount");

        assert!(doc.apply_handler("open = false"));
        assert!(doc.apply_handler("probe.set(2)"));
        assert_eq!(
            probe_value(&doc, "runs"),
            "1",
            "the effect went with the instance"
        );
    }

    /// A handler is handed `event`, and what a pointer event carries is a list
    /// of touch points rather than one synthesised pointer.
    ///
    /// The list is the contract: a one-finger event is that list with one entry,
    /// so a two-finger gesture arrives later without changing what any existing
    /// handler reads.
    #[test]
    fn a_handler_is_handed_its_touch_points() {
        let mut doc = Document::from_source(
            "<template><screen><text>{{ report }}</text></screen></template>
             <script>
               let report = signal(\"\");
               fn note(e) { report = e.touches.length + \" at \" + e.x + \",\" + e.y; }
             </script>",
        )
        .expect("load");
        let event = Value::map(vec![
            ("x".to_string(), Value::Number(12.0)),
            ("y".to_string(), Value::Number(4.0)),
            (
                "touches".to_string(),
                Value::list(vec![
                    Value::map(vec![
                        ("id".to_string(), Value::Number(0.0)),
                        ("x".to_string(), Value::Number(12.0)),
                        ("y".to_string(), Value::Number(4.0)),
                    ]),
                    Value::map(vec![
                        ("id".to_string(), Value::Number(1.0)),
                        ("x".to_string(), Value::Number(30.0)),
                        ("y".to_string(), Value::Number(9.0)),
                    ]),
                ]),
            ),
        ]);
        assert!(doc.apply_handler_with_event("note(event)", None, &event));
        assert_eq!(text_of(&doc.root).join(""), "2 at 12,4");
    }

    /// Each point says which finger it is, so a handler can follow one across a
    /// gesture rather than guessing from position.
    #[test]
    fn a_touch_point_carries_its_own_id() {
        let mut doc = Document::from_source(
            "<template><screen><text>{{ report }}</text></screen></template>
             <script>
               let report = signal(\"\");
             </script>",
        )
        .expect("load");
        let event = Value::map(vec![
            ("x".to_string(), Value::Number(0.0)),
            ("y".to_string(), Value::Number(0.0)),
            (
                "touches".to_string(),
                Value::list(vec![Value::map(vec![
                    ("id".to_string(), Value::Number(7.0)),
                    ("x".to_string(), Value::Number(1.0)),
                    ("y".to_string(), Value::Number(2.0)),
                ])]),
            ),
        ]);
        assert!(doc.apply_handler_with_event("report = \"finger \" + event.touches[0].id", None, &event));
        assert_eq!(text_of(&doc.root).join(""), "finger 7");
    }

    /// A clean document reports nothing, so the overlay stays out of the way.
    #[test]
    fn a_clean_document_has_no_diagnostics() {
        let doc = Document::from_source(
            "<template><screen><view class=\"card\" /></screen></template>
             <style>.card { background: #313244; }</style>",
        )
        .expect("load");
        assert!(doc.diagnostics().is_empty(), "{:?}", doc.diagnostics());
    }

    /// A failed reload keeps the tree that is on screen and marks it stale,
    /// a typo mid-edit must not blank the window.
    #[test]
    fn a_failed_reload_keeps_the_last_good_tree() {
        let mut doc = Document::from_source(
            "<template><screen><text>hello</text></screen></template>",
        )
        .expect("load");
        let before = doc.root.children.len();

        doc.set_load_error("parse error at line 6, column 13: mismatched closing tag");
        assert_eq!(doc.root.children.len(), before, "the tree is untouched");
        assert!(doc.diagnostics().error.is_some());
        assert!(doc.diagnostics().stale, "what's on screen predates the error");
    }

    /// Loading a good document over a broken one clears the error.
    #[test]
    fn a_successful_reload_clears_the_error() {
        let mut doc = Document::from_source("<template><screen><text>old</text></screen></template>")
            .expect("load");
        doc.set_load_error("something was wrong");

        let fresh = Document::from_source("<template><screen><text>new</text></screen></template>")
            .expect("load");
        doc.replace_with(fresh);
        assert!(doc.diagnostics().error.is_none(), "error cleared");
        assert!(!doc.diagnostics().stale);
        assert_eq!(doc.root.children[0].text.as_ref().unwrap().text, "new");
    }

    /// The window owns the viewport, not the file, a reload must not reset it,
    /// or a hot-reload in a narrow window would come back with desktop styling.
    #[test]
    fn a_reload_keeps_the_window_viewport() {
        let mut doc = media_doc();
        doc.set_viewport(Viewport { width: 480.0, height: 800.0 });
        assert!(is_red(&doc.root.children[0]));

        let fresh = Document::from_source(
            "<template><screen><view class=\"card\" /></screen></template>
             <style>
               .card { background: #00ff00; }
               @media (max-width: 600px) { .card { background: #ff0000; } }
             </style>",
        )
        .expect("load");
        doc.replace_with(fresh);
        assert!(
            is_red(&doc.root.children[0]),
            "still narrow after the reload, so the @media rule still applies"
        );
    }

    // ── @media / viewport ───────────────────────────────────────────────────

    fn media_doc() -> Document {
        Document::from_source(
            "<template><screen><view class=\"card\" /></screen></template>
             <style>
               .card { background: #00ff00; }
               @media (max-width: 600px) { .card { background: #ff0000; } }
             </style>",
        )
        .expect("load")
    }

    fn is_red(n: &LayoutNode) -> bool {
        matches!(&n.style.background, Some(rux_layout::Background::Color(c)) if c.r == 1.0 && c.g == 0.0)
    }

    /// Crossing a breakpoint re-cascades; crossing back restores.
    #[test]
    fn resize_across_a_breakpoint_restyles() {
        let mut doc = media_doc();
        assert!(!is_red(&doc.root.children[0]), "the default viewport is wide");

        assert!(doc.set_viewport(Viewport { width: 480.0, height: 800.0 }), "breakpoint crossed");
        assert!(is_red(&doc.root.children[0]), "narrow → the @media rule applies");

        assert!(doc.set_viewport(Viewport { width: 1000.0, height: 800.0 }), "crossed back");
        assert!(!is_red(&doc.root.children[0]), "wide again → the base rule");
    }

    /// The case that has to stay free: a resize crossing no breakpoint reports no
    /// change, so dragging a window edge doesn't re-cascade on every pixel.
    #[test]
    fn resize_within_a_breakpoint_is_not_a_change() {
        let mut doc = media_doc();
        doc.set_viewport(Viewport { width: 400.0, height: 800.0 });
        assert!(
            !doc.set_viewport(Viewport { width: 500.0, height: 800.0 }),
            "still under 600px, nothing to redo"
        );
        assert!(is_red(&doc.root.children[0]), "and the styling is still correct");
    }

    /// A breakpoint that lives only in a `<style src>` file is a breakpoint
    /// too. Tailwind writes every `md:` there, and a window opening narrower
    /// than the first cascade's guess kept the wide layout.
    #[test]
    fn resize_across_an_included_breakpoint_restyles() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("rux_css_media_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("tw.css"), "@layer utilities { @media (width < 600px) { .card { background: #ff0000; } } }")
            .unwrap();
        fs::write(
            dir.join("app.rux"),
            "<template><screen><view class=\"card\" /></screen></template>\n\
             <style src=\"tw.css\"></style>",
        )
        .unwrap();

        let mut doc = Document::load(dir.join("app.rux")).expect("load app");
        assert!(!is_red(&doc.root.children[0]), "the default viewport is wide");
        assert!(doc.set_viewport(Viewport { width: 480.0, height: 800.0 }), "breakpoint crossed");
        assert!(is_red(&doc.root.children[0]), "narrow → the included @media rule applies");

        let _ = fs::remove_dir_all(&dir);
    }

    /// A document with no `@media` at all never re-cascades on resize.
    #[test]
    fn resize_does_nothing_without_media_queries() {
        let mut doc = Document::from_source(
            "<template><screen><view class=\"card\" /></screen></template>
             <style>.card { background: #00ff00; }</style>",
        )
        .expect("load");
        assert!(!doc.set_viewport(Viewport { width: 320.0, height: 480.0 }));
        assert!(!doc.set_viewport(Viewport { width: 1600.0, height: 900.0 }));
    }

    /// Two sibling cards, only the second of which holds an input, plus a
    /// `:hover` rule that repaints a card green.
    fn hover_doc() -> Document {
        Document::from_source(
            "<template><screen>\
               <view class=\"card\"><text>one</text></view>\
               <view class=\"card\"><input r-model=\"name\" /></view>\
             </screen></template>
             <style>.card { background: #000000; } .card:hover { background: #00ff00; }</style>
             <script>let name = signal(\"ab\");</script>",
        )
        .expect("load")
    }

    fn hovering(path: &[usize]) -> InteractionState {
        InteractionState { hovered: Some(path.to_vec()), ..InteractionState::default() }
    }

    fn is_green(n: &LayoutNode) -> bool {
        matches!(&n.style.background, Some(rux_layout::Background::Color(c)) if c.g == 1.0)
    }

    /// The hovered element restyles, its unhovered sibling does not, and leaving
    /// puts it back, the negative case is the point.
    #[test]
    fn hover_restyles_only_the_hovered_element() {
        let mut doc = hover_doc();
        assert!(!is_green(&doc.root.children[0]), "nothing hovered → no green");

        assert!(doc.set_interaction(hovering(&[0])), "entering a card restyles");
        assert!(is_green(&doc.root.children[0]), "hovered card is green");
        assert!(!is_green(&doc.root.children[1]), "its sibling is NOT");

        assert!(doc.set_interaction(InteractionState::default()), "leaving restyles");
        assert!(!is_green(&doc.root.children[0]), "hover ends → back to black");
    }

    /// The pointer moving *within* the same element is not a state change, so it
    /// must not restyle anything, this is the every-mouse-move path.
    #[test]
    fn same_hover_target_is_not_a_change() {
        let mut doc = hover_doc();
        assert!(doc.set_interaction(hovering(&[0])));
        assert!(
            !doc.set_interaction(hovering(&[0])),
            "re-reporting the same target does no work"
        );
    }

    /// Hover moves between siblings while a caret sits in an input elsewhere: the
    /// caret survives, because only the diverging subtree is spliced.
    #[test]
    fn hover_change_preserves_a_caret_elsewhere() {
        let mut doc = hover_doc();
        doc.set_focus(Some(Focus::at("name", 1)));
        assert_eq!(caret_of(&doc.root, "name"), Some(1));

        assert!(doc.set_interaction(hovering(&[0])));
        assert_eq!(caret_of(&doc.root, "name"), Some(1), "caret survives a hover change");
        assert!(is_green(&doc.root.children[0]));
    }

    /// Clearing the pointer state (the pointer left the window) un-styles what was
    /// hovered or pressed. Found by driving it: leaving the window fires
    /// `CursorLeft`, not a `CursorMoved`, so a hovered button stayed lit after the
    /// pointer was gone. This is the "assert it is *cleared*" half of the rule.
    #[test]
    fn clearing_pointer_state_unstyles_the_hovered_element() {
        let mut doc = hover_doc();
        doc.set_interaction(InteractionState {
            hovered: Some(vec![0]),
            active: Some(vec![0]),
            ..InteractionState::default()
        });
        assert!(is_green(&doc.root.children[0]));

        assert!(doc.set_interaction(InteractionState::default()), "clearing restyles");
        assert!(!is_green(&doc.root.children[0]), "nothing is hovered any more");
    }

    /// `:hover` holds for the whole chain under the pointer, as in CSS: hovering a
    /// child leaves its ancestor hovered too.
    #[test]
    fn hover_applies_to_the_ancestor_chain() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <view class=\"card\"><view class=\"inner\"><text>x</text></view></view>\
             </screen></template>
             <style>\
               .card { background: #000000; } .card:hover { background: #00ff00; }\
               .inner:hover { background: #0000ff; }\
             </style>",
        )
        .expect("load");
        // Pointer over the inner box (path [0, 0]).
        assert!(doc.set_interaction(hovering(&[0, 0])));
        assert!(is_green(&doc.root.children[0]), "the ancestor card is hovered too");
        let inner = &doc.root.children[0].children[0];
        assert!(
            matches!(&inner.style.background, Some(rux_layout::Background::Color(c)) if c.b == 1.0),
            "the inner box is hovered"
        );
    }

    /// A document with no pointer-state rules emits no state regions, so hover
    /// costs nothing at all.
    #[test]
    fn no_pointer_rules_means_no_state_regions() {
        let doc = Document::from_source(
            "<template><screen><view class=\"card\"><text>x</text></view></screen></template>
             <style>.card { background: #000000; }</style>",
        )
        .expect("load");
        fn any_marked(n: &LayoutNode) -> bool {
            n.state_path.is_some() || n.children.iter().any(any_marked)
        }
        assert!(!any_marked(&doc.root), "no :hover/:active rule → nothing to track");
    }

    /// The element a `:hover` rule could match carries a path, so the layout emits
    /// a region the shell can hit-test.
    #[test]
    fn hoverable_elements_are_marked_for_the_shell() {
        let doc = hover_doc();
        assert_eq!(doc.root.children[0].state_path.as_deref(), Some(&[0][..]));
        assert_eq!(doc.root.children[1].state_path.as_deref(), Some(&[1][..]));
        assert!(doc.root.state_path.is_none(), "the screen has no :hover rule");
    }

    /// `r-show` flips the node's `hidden` flag in place, no shape change, no
    /// rebuild, both ways.
    #[test]
    fn r_show_toggles_hidden_in_place() {
        let mut doc = Document::from_source(
            "<template><screen><text r-show=\"on\">hi</text></screen></template>
             <script>let on = signal(true);</script>",
        )
        .expect("load");
        assert!(!doc.root.children[0].hidden, "on=true → visible");

        let changed = doc.engine_mut().run_handler_tracked("on = false");
        assert!(doc.patch(&changed), "r-show change patches in place");
        assert!(doc.root.children[0].hidden, "on=false → hidden");

        let changed = doc.engine_mut().run_handler_tracked("on = true");
        assert!(doc.patch(&changed));
        assert!(!doc.root.children[0].hidden, "on=true → visible again");
    }

    /// An `r-if` toggling patches its owning subtree in place, and a caret on an
    /// input in a *different* subtree survives untouched, with no whole-tree
    /// `apply_focus`. This is the reconciliation payoff.
    #[test]
    fn r_if_reconciles_and_preserves_an_outside_caret() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <view class=\"top\"><input r-model=\"name\" /></view>\
               <view class=\"list\"><text r-if=\"show\">secret</text></view>\
             </screen></template>
             <script>let name = signal(\"ab\"); let show = signal(false);</script>",
        )
        .expect("load");
        doc.set_focus(Some(Focus::at("name", 1)));
        assert_eq!(caret_of(&doc.root, "name"), Some(1));
        assert!(!find_text(&doc.root, "secret"), "hidden while show=false");

        // Reveal the r-if branch: reconciles the `.list` subtree only.
        let changed = doc.engine_mut().run_handler_tracked("show = true");
        assert!(doc.patch(&changed), "an r-if change reconciles in place");
        assert!(find_text(&doc.root, "secret"), "branch now shown");
        // The input is in `.top`, an untouched subtree, its caret persists with no
        // whole-tree restore.
        assert_eq!(caret_of(&doc.root, "name"), Some(1), "outside caret survived");

        // And hiding it again removes the branch.
        let changed = doc.engine_mut().run_handler_tracked("show = false");
        assert!(doc.patch(&changed));
        assert!(!find_text(&doc.root, "secret"));
        assert_eq!(caret_of(&doc.root, "name"), Some(1));
    }

    /// An `r-for` list change reconciles the row count in place.
    #[test]
    fn r_for_reconciles_row_count() {
        let mut doc = Document::from_source(
            "<template><screen><view class=\"list\"><text r-for=\"n in nums\">{{ n }}</text></view></screen></template>
             <script>let nums = signal([1, 2]);</script>",
        )
        .expect("load");
        assert_eq!(doc.root.children[0].children.len(), 2, "two rows initially");

        let changed = doc.engine_mut().run_handler_tracked("nums = [1, 2, 3, 4]");
        assert!(doc.patch(&changed), "an r-for change reconciles in place");
        assert_eq!(doc.root.children[0].children.len(), 4, "grew to four rows");
        assert!(find_text(&doc.root, "4"), "new row content present");
    }

    /// A label with `for="id"` inherits the `@tap` of the input with that `id`, so
    /// tapping the label toggles the input, even though the label doesn't wrap it.
    #[test]
    fn label_for_inherits_the_targets_tap() {
        let doc = Document::from_source(
            "<template><screen>\
               <input type=\"checkbox\" id=\"chk\" r-model=\"on\" />\
               <text for=\"chk\">Remember me</text>\
             </screen></template>
             <script>let on = signal(false);</script>",
        )
        .expect("load");
        // The label (child 1) picks up the checkbox's auto-generated toggle handler.
        assert_eq!(
            doc.root.children[1].on_tap.as_ref().map(|h| h.src()),
            Some("on = !on"),
            "label with for= inherits the checkbox's @tap"
        );
        // An authored @tap on a label is not overridden.
        let doc2 = Document::from_source(
            "<template><screen>\
               <input type=\"checkbox\" id=\"chk\" r-model=\"on\" />\
               <text for=\"chk\" @tap=\"on = true\">Set</text>\
             </screen></template>
             <script>let on = signal(false);</script>",
        )
        .expect("load");
        assert_eq!(doc2.root.children[1].on_tap.as_ref().map(|h| h.src()), Some("on = true"));
    }

    /// A label whose `for=` targets a *text* input (no `@tap`) gets a `focus_model`
    /// instead, so the shell focuses that input when the label is tapped.
    #[test]
    fn label_for_focuses_a_text_input() {
        let doc = Document::from_source(
            "<template><screen>\
               <input id=\"nm\" r-model=\"name\" />\
               <text for=\"nm\">Name</text>\
             </screen></template>
             <script>let name = signal(\"\");</script>",
        )
        .expect("load");
        let label = &doc.root.children[1];
        assert_eq!(label.on_tap, None, "a text-input label has no tap handler");
        assert_eq!(
            label.focus_model.as_deref(),
            Some("name"),
            "label focuses the text input's model"
        );
    }

    fn bg_rgb(n: &LayoutNode) -> Option<(f32, f32, f32)> {
        match &n.style.background {
            Some(rux_layout::Background::Color(c)) => Some((c.r, c.g, c.b)),
            _ => None,
        }
    }

    /// `:class` feeds a signal-driven class into the cascade, and a change to that
    /// signal reconciles the node's style in place.
    #[test]
    fn dynamic_class_reconciles() {
        let mut doc = Document::from_source(
            "<template><screen><view class=\"chip\" :class=\"tone\" /></screen></template>
             <style>.hot { background: #ff0000; } .cool { background: #0000ff; }</style>
             <script>let tone = signal(\"hot\");</script>",
        )
        .expect("load");
        assert_eq!(bg_rgb(&doc.root.children[0]), Some((1.0, 0.0, 0.0)), ":class=hot → .hot");

        let changed = doc.engine_mut().run_handler_tracked("tone = \"cool\"");
        assert!(doc.patch(&changed), ":class change reconciles in place");
        assert_eq!(bg_rgb(&doc.root.children[0]), Some((0.0, 0.0, 1.0)), "reconciled to .cool");
    }

    /// `:style` with a rhai backtick template literal (string interpolation) sets an
    /// inline style, overriding the cascade, and reconciles on change.
    #[test]
    fn dynamic_inline_style_interpolates_and_reconciles() {
        let mut doc = Document::from_source(
            "<template><screen><view :style=\"`background: ${col}`\" /></screen></template>
             <script>let col = signal(\"#00ff00\");</script>",
        )
        .expect("load");
        assert_eq!(bg_rgb(&doc.root.children[0]), Some((0.0, 1.0, 0.0)), ":style set green");

        let changed = doc.engine_mut().run_handler_tracked("col = \"#ff0000\"");
        assert!(doc.patch(&changed));
        assert_eq!(bg_rgb(&doc.root.children[0]), Some((1.0, 0.0, 0.0)), "reconciled to red");
    }

    /// The chip example: `:style` reads the `r-for` loop variable, so each item gets
    /// its own colour; the `r-for` drives it (no per-node binding needed).
    #[test]
    fn r_for_chip_styles() {
        let doc = Document::from_source(
            "<template><screen><view class=\"chips\">\
               <view class=\"chip\" r-for=\"c in colors\" :style=\"`background: ${c}`\"><text>{{ c }}</text></view>\
             </view></screen></template>
             <script>let colors = signal([\"#ff0000\", \"#00ff00\"]);</script>",
        )
        .expect("load");
        let chips = &doc.root.children[0];
        assert_eq!(bg_rgb(&chips.children[0]), Some((1.0, 0.0, 0.0)), "first chip red");
        assert_eq!(bg_rgb(&chips.children[1]), Some((0.0, 1.0, 0.0)), "second chip green");
    }

    /// `:class` object/conditional form (`#{ hot: cond }`), keys whose value is
    /// truthy become classes; a change flips them and reconciles.
    #[test]
    fn conditional_class_object_form() {
        let mut doc = Document::from_source(
            "<template><screen><view class=\"chip\" :class=\"#{ hot: warm, cool: !warm }\" /></screen></template>
             <style>.hot { background: #ff0000; } .cool { background: #0000ff; }</style>
             <script>let warm = signal(true);</script>",
        )
        .expect("load");
        assert_eq!(bg_rgb(&doc.root.children[0]), Some((1.0, 0.0, 0.0)), "warm → .hot");

        let changed = doc.engine_mut().run_handler_tracked("warm = false");
        assert!(doc.patch(&changed), "conditional class change reconciles");
        assert_eq!(bg_rgb(&doc.root.children[0]), Some((0.0, 0.0, 1.0)), "!warm → .cool");
    }

    /// The same, written `{ hot: cond }` the way a web author writes it.
    #[test]
    fn conditional_class_bare_brace_form() {
        let mut doc = Document::from_source(
            "<template><screen><view class=\"chip\" :class=\"{ hot: warm, cool: !warm }\" :style=\"{ opacity: 1 }\" /></screen></template>
             <style>.hot { background: #ff0000; } .cool { background: #0000ff; }</style>
             <script>let warm = signal(true);</script>",
        )
        .expect("load");
        assert_eq!(bg_rgb(&doc.root.children[0]), Some((1.0, 0.0, 0.0)), "warm → .hot");

        let changed = doc.engine_mut().run_handler_tracked("warm = false");
        assert!(doc.patch(&changed), "conditional class change reconciles");
        assert_eq!(bg_rgb(&doc.root.children[0]), Some((0.0, 0.0, 1.0)), "!warm → .cool");
    }

    /// A map inside `{{ }}` has `}}` of its own; the interpolation must not end
    /// there.
    #[test]
    fn a_nested_map_does_not_end_an_interpolation() {
        let doc = Document::from_source(
            "<template><screen><text>{{ {a: {b: \"deep\"}}.a.b }} and {{ #{c: {d: 1}}.c.d + 1 }}</text></screen></template>",
        )
        .expect("load");
        assert!(find_text(&doc.root, "deep and 2"), "both interpolations whole");
    }

    /// The shipped `css-showcase.rux` (the `:class`/`:style` chip demo) loads and
    /// builds, a smoke test that the example stays valid.
    #[test]
    fn css_showcase_example_builds() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/css-showcase.rux");
        let doc = Document::load(path).expect("css-showcase.rux builds");
        assert!(find_text(&doc.root, "teal"), "a :style-coloured chip rendered");
    }

    /// `:style` object form (`#{ background: c }`), each entry a declaration.
    #[test]
    fn style_object_form() {
        let doc = Document::from_source(
            "<template><screen><view :style=\"#{ background: col }\" /></screen></template>
             <script>let col = signal(\"#00ff00\");</script>",
        )
        .expect("load");
        assert_eq!(bg_rgb(&doc.root.children[0]), Some((0.0, 1.0, 0.0)), ":style object → green");
    }

    /// A checked box gets a synthetic `checked` class, so its checked look is
    /// plain CSS. A radio matches on its `value`.
    #[test]
    fn checked_toggles_get_a_checked_class() {
        let doc = Document::from_source(
            "<template><screen>             <input type=\"checkbox\" class=\"box\" r-model=\"on\" />             <input type=\"radio\" class=\"box\" r-model=\"plan\" value=\"pro\" />             <input type=\"radio\" class=\"box\" r-model=\"plan\" value=\"free\" />             </screen></template>
             <style>.box { background: #000000; } .box.checked { background: #00ff00; }</style>
             <script>let on = signal(true); let plan = signal(\"pro\");</script>",
        )
        .expect("load");

        let green = |n: &LayoutNode| {
            matches!(&n.style.background, Some(rux_layout::Background::Color(c)) if c.g == 1.0)
        };
        let boxes = &doc.root.children;
        assert!(green(&boxes[0]), "checked checkbox should match .checked");
        assert!(green(&boxes[1]), "radio whose value == signal is checked");
        assert!(!green(&boxes[2]), "the other radio is not checked");

        // ...and the checked ones carry a mark, the unchecked one doesn't.
        assert_eq!(boxes[0].children.len(), 1);
        assert_eq!(boxes[1].children.len(), 1);
        assert_eq!(boxes[2].children.len(), 0);
    }

    // ── query() from a handler ──────────────────────────────────────────────

    const QUERYABLE: &str = r#"<template><screen>
        <text>{{ found }}</text>
        <view class="card"><text class="title">One</text></view>
        <view class="card wide"><text class="title">Two</text></view>
    </screen></template>
    <script>let found = "-"</script>"#;

    /// The whole feature, end to end: a handler counts nodes the build produced
    /// and writes the answer into a signal, and the screen shows it.
    #[test]
    fn a_handler_can_query_the_tree_it_is_running_against() {
        let mut doc = Document::from_source(QUERYABLE).unwrap();
        assert!(doc.apply_handler("found = query(\".card\").length"));
        assert_eq!(text_of(&doc.root)[0], "2");
    }

    /// The selector reaches what the stylesheet reaches, combinators included,
    /// which is the point of reusing the stylesheet's own matcher.
    #[test]
    fn combinators_work_from_a_handler() {
        let mut doc = Document::from_source(QUERYABLE).unwrap();
        assert!(doc.apply_handler("found = query(\".card > .title\").length"));
        assert_eq!(text_of(&doc.root)[0], "2");

        assert!(doc.apply_handler("found = query(\".card + .card\").length"));
        assert_eq!(text_of(&doc.root)[0], "1");
    }

    /// A handle carries what it is, not just where it is.
    #[test]
    fn a_handle_reads_back_its_tag_and_classes() {
        let mut doc = Document::from_source(QUERYABLE).unwrap();
        assert!(doc.apply_handler("found = query(\".wide\")[0].tag"));
        assert_eq!(text_of(&doc.root)[0], "view");

        assert!(doc.apply_handler("found = query(\".wide\")[0].classes.join(\"|\")"));
        assert_eq!(text_of(&doc.root)[0], "card|wide");
    }

    /// The index tracks the tree rather than the template: a node that an
    /// `r-if` has closed over is not there to be found.
    #[test]
    fn the_index_follows_the_tree_not_the_template() {
        let mut doc = Document::from_source(
            r#"<template><screen>
                <text>{{ found }}</text>
                <view class="card" r-if="open"><text>x</text></view>
            </screen></template>
            <script>let found = "-";
            let open = false;</script>"#,
        )
        .unwrap();
        assert!(doc.apply_handler("found = query(\".card\").length"));
        assert_eq!(text_of(&doc.root)[0], "0", "closed r-if is not in the tree");

        assert!(doc.apply_handler("open = true"));
        assert!(doc.apply_handler("found = query(\".card\").length"));
        assert_eq!(text_of(&doc.root)[0], "1", "and reappears once it opens");
    }

    /// Lay a document out the way the shell would, and give it back its own
    /// metrics, which is the shell's job every frame.
    fn lay_out(doc: &mut Document) {
        let mut measure = |tc: &rux_layout::TextContent, _: Option<f32>| {
            (tc.text.chars().count() as f32 * 8.0, 16.0)
        };
        let layout = rux_layout::layout(&doc.root, 1000.0, 800.0, &mut measure);
        doc.set_metrics(layout.metrics);
    }

    /// Geometry comes back once a frame has been laid out, and it is the box
    /// that frame produced.
    #[test]
    fn a_handle_reads_the_geometry_of_the_last_frame() {
        let mut doc = Document::from_source(
            r#"<template><screen>
                <text>{{ found }}</text>
                <view class="card" style="width: 120px; height: 40px"></view>
            </screen></template>
            <script>let found = "-";</script>"#,
        )
        .unwrap();
        lay_out(&mut doc);

        assert!(doc.apply_handler("found = query(\".card\")[0].width"));
        assert_eq!(text_of(&doc.root)[0], "120");
        assert!(doc.apply_handler("found = query(\".card\")[0].height"));
        assert_eq!(text_of(&doc.root)[0], "40");
    }

    /// With no frame laid out there is no geometry, and it reads as absent
    /// rather than as zero. This is the permanent state under `rux check`, which
    /// has no window and no GPU on purpose, so a document must still check.
    #[test]
    fn geometry_is_absent_rather_than_zero_before_any_layout() {
        let mut doc = Document::from_source(
            r#"<template><screen>
                <text>{{ found }}</text>
                <view class="card" style="width: 120px"></view>
            </screen></template>
            <script>let found = "-";</script>"#,
        )
        .unwrap();

        assert!(doc.apply_handler("found = query(\".card\")[0].width ?? \"unlaid\""));
        assert_eq!(text_of(&doc.root)[0], "unlaid");
    }

    /// A key typed while the tree is held places the caret against the text
    /// from before it, so the flush has to place it again (Mava MS-078).
    #[test]
    fn a_held_key_leaves_the_caret_after_it() {
        let mut doc = Document::from_source(
            r#"<template><screen><input r-model="name" /></screen></template>
            <script>let name = signal("ab");</script>"#,
        )
        .unwrap();
        doc.set_focus(Some(Focus::at("name", 2)));
        assert!(doc.hold_typing_in("name", None, None, None));
        doc.apply_edit("name", "abc");
        doc.set_focus(Some(Focus::at("name", 3)));
        assert!(doc.flush_held());
        assert_eq!(caret_of(&doc.root, "name"), Some(3));
    }

    /// `focus()` puts the caret in an input, with the caret at the end of what
    /// is already there.
    #[test]
    fn focus_moves_the_caret_into_an_input() {
        let mut doc = Document::from_source(
            r#"<template><screen>
                <input id="name" r-model="name" />
            </screen></template>
            <script>let name = "abc";</script>"#,
        )
        .unwrap();
        assert!(doc.focus.is_none(), "nothing is focused to start with");

        doc.apply_handler("query(\"#name\")[0].focus()");

        // The *request* is what focus() produces, and the shell is what applies
        // it. Asserting `doc.focus` here instead is what let a real bug ship:
        // the document owns the caret, while the shell separately owns which
        // input keystrokes reach, so setting the caret alone painted a focused
        // input that ignored every key. Driving the window is what caught it.
        let request = doc.take_focus_request().expect("focus() asked for focus");
        let focus = request.expect("and asked to focus something, not to blur");
        assert_eq!(focus.model, "name");
        assert_eq!(focus.caret, 3, "the caret lands after the existing text");
        assert!(doc.take_focus_request().is_none(), "taking it clears the request");

        // …and blur asks for the opposite.
        doc.apply_handler("blur()");
        assert_eq!(doc.take_focus_request(), Some(None), "blur asks to focus nothing");
    }

    /// Mava MS-033: a tap that changes the tree (rows folded away before the
    /// field) must leave `query()` answering with paths of the tree now on
    /// screen, so the next tap's `focus()` finds the field.
    #[test]
    fn focus_finds_a_field_after_an_earlier_tap_changed_the_tree() {
        let mut doc = Document::from_source(
            r#"<template><screen>
                <view r-for="row in rows" r-key="row"><text>{{ row }}</text></view>
                <view r-if="open"><text>more</text></view>
                <input id="cap" r-model="cap" />
            </screen></template>
            <script>let rows = ["a", "b", "c", "d"];
            let open = true;
            let cap = "";</script>"#,
        )
        .unwrap();
        for step in ["rows = [\"a\"]", "open = false", "rows = [\"a\", \"b\", \"c\"]", "open = true"] {
            assert!(doc.apply_handler(step));
            let _ = rux_script::take_warnings();
            doc.apply_handler("query(\"#cap\")[0].focus()");
            let said: String = rux_script::take_warnings().iter().map(|w| w.message.clone()).collect();
            assert!(said.is_empty(), "after `{step}`: {said:?}");
            let request = doc.take_focus_request().expect("focus() asked for focus");
            assert_eq!(request.expect("focus").model, "cap", "after `{step}`");
        }
    }

    /// Mava MS-033, the other way round: one handler writes what changes the
    /// tree before the field, then asks for focus. The path `query()` gave was
    /// the tree before the write.
    #[test]
    fn focus_after_a_write_that_moves_the_field_in_the_same_handler() {
        let mut doc = Document::from_source(
            r#"<template><screen>
                <view r-if="open"><text>more</text></view>
                <view r-for="row in rows" r-key="row"><text>{{ row }}</text></view>
                <input id="cap" r-model="cap" />
            </screen></template>
            <script>let rows = ["a", "b", "c", "d"];
            let open = true;
            let cap = "";</script>"#,
        )
        .unwrap();
        let _ = rux_script::take_warnings();
        doc.apply_handler("let f = query(\"#cap\")[0]; open = false; rows = [\"a\"]; f.focus()");
        let said: String = rux_script::take_warnings().iter().map(|w| w.message.clone()).collect();
        assert!(said.is_empty(), "{said:?}");
        let request = doc.take_focus_request().expect("focus() asked for focus");
        assert_eq!(request.expect("focus").model, "cap");
    }

    /// Focus is keyed by `r-model`, so only an input can take it. Asking
    /// anything else says so rather than half-focusing.
    #[test]
    fn focusing_something_that_is_not_an_input_is_reported() {
        let mut doc = Document::from_source(
            r#"<template><screen><view id="box"></view></screen></template>"#,
        )
        .unwrap();
        let _ = rux_script::take_warnings();

        doc.apply_handler("query(\"#box\")[0].focus()");
        assert!(doc.take_focus_request().is_none(), "nothing was asked to take focus");
        let said: String =
            rux_script::take_warnings().iter().map(|w| w.message.clone()).collect();
        assert!(said.contains("not a text input"), "{said:?}");
    }

    /// `scrollIntoView()` is handed to the shell rather than applied here, since
    /// the scroll offsets are the shell's. It queues the element that asked.
    #[test]
    fn scroll_into_view_is_queued_for_the_shell() {
        let mut doc = Document::from_source(
            r#"<template><screen><view id="far"></view></screen></template>"#,
        )
        .unwrap();
        assert!(doc.take_reveals().is_empty());

        doc.apply_handler("query(\"#far\")[0].scrollIntoView()");
        let reveals = doc.take_reveals();
        assert_eq!(reveals.len(), 1, "the element is queued");
        assert!(doc.take_reveals().is_empty(), "and taking it empties the queue");
    }

    /// `scrollBy(dx, dy)` is the shell's too: it queues the element and how far.
    /// Whole numbers and floats both count, and anything else is refused.
    #[test]
    fn scroll_by_is_queued_for_the_shell() {
        let mut doc = Document::from_source(
            r#"<template><screen><view id="list"></view></screen></template>"#,
        )
        .unwrap();
        assert!(doc.take_scrolls().is_empty());

        doc.apply_handler("query(\"#list\")[0].scrollBy(0, 12.5)");
        let scrolls = doc.take_scrolls();
        assert_eq!(scrolls.len(), 1, "{scrolls:?}");
        assert_eq!((scrolls[0].x, scrolls[0].y), (0.0, 12.5));
        assert!(doc.take_scrolls().is_empty(), "and taking it empties the queue");
    }

    // ── Handlers are compiled at load ───────────────────────────────────────

    /// A handler that cannot compile is reported when the document loads.
    ///
    /// Nothing compiled a handler until it was tapped, so a syntax error
    /// reached the window as a button that looked fine and did nothing. Found
    /// the hard way: `query('#note')` shipped in an example and checked clean,
    /// because `'x'` is a character in a script and not a string.
    #[test]
    fn a_handler_that_cannot_compile_is_reported_at_load() {
        let doc = Document::from_source(
            r#"<template><screen>
                <button @tap="query('#note')[0].focus()"><text>Tap</text></button>
            </screen></template>"#,
        )
        .unwrap();

        let said: String =
            doc.diagnostics().warnings.iter().map(|w| w.message.clone()).collect();
        assert!(said.contains("@tap"), "names the attribute: {said:?}");
        assert!(said.contains("never run"), "says what it means: {said:?}");
    }

    /// A handler naming something that only exists at runtime is fine. This is
    /// syntax checking, and an `r-for` local or a component's own state is a
    /// lookup, not a compile error, so the check must not cry wolf.
    #[test]
    fn a_handler_naming_a_runtime_only_value_is_not_reported() {
        let doc = Document::from_source(
            r#"<template><screen>
                <view r-for="row in rows" r-key="row">
                    <button @tap="picked = row"><text>{{ row }}</text></button>
                </view>
            </screen></template>
            <script>let rows = ["a", "b"];
            let picked = "";</script>"#,
        )
        .unwrap();

        let said: String =
            doc.diagnostics().warnings.iter().map(|w| w.message.clone()).collect();
        assert!(!said.contains("never run"), "the loop local is not a syntax error: {said:?}");
    }

    /// Every handler in the template, not only the ones on screen: a branch
    /// behind a false `r-if` is exactly where a broken handler hides longest.
    #[test]
    fn a_handler_in_an_unrendered_branch_is_still_checked() {
        let doc = Document::from_source(
            r#"<template><screen>
                <view r-if="never">
                    <button @tap="query('#x')[0].focus()"><text>Tap</text></button>
                </view>
            </screen></template>
            <script>let never = false;</script>"#,
        )
        .unwrap();

        let said: String =
            doc.diagnostics().warnings.iter().map(|w| w.message.clone()).collect();
        assert!(said.contains("never run"), "checked though it is not built: {said:?}");
    }

    /// `tap()` is queued for the shell rather than run here, because a press is
    /// not one action: it also follows links, toggles, opens a select and moves
    /// keyboard focus, and those are the shell's.
    #[test]
    fn tap_is_queued_for_the_shell() {
        let mut doc = Document::from_source(
            r#"<template><screen>
                <text>{{ n }}</text>
                <button id="go" @tap="n = n + 1"><text>Go</text></button>
            </screen></template>
            <script>let n = 0;</script>"#,
        )
        .unwrap();
        assert!(doc.take_taps().is_empty());

        doc.apply_handler("query(\"#go\")[0].tap()");
        assert_eq!(doc.take_taps().len(), 1, "the element is queued");
        assert!(doc.take_taps().is_empty(), "and taking it empties the queue");
        // Nothing ran here: the document did not fire the handler itself.
        assert_eq!(text_of(&doc.root)[0], "0");
    }

    /// Outside a handler the capability does not exist, so a binding that tries
    /// to query is reported rather than quietly rendering nothing.
    #[test]
    fn a_binding_cannot_query() {
        let doc = Document::from_source(
            r#"<template><screen><text>{{ query(".card").length }}</text></screen></template>"#,
        )
        .unwrap();
        let problems: String =
            doc.diagnostics().warnings.iter().map(|w| w.message.clone()).collect();
        assert!(
            problems.contains("only available inside a handler"),
            "the overlay says why: {problems:?}"
        );
    }
}


#[cfg(test)]
mod swap_tests {
    use super::tests::{opacity_of, text_of};
    use super::*;

    /// The whole enter/leave loop on an `r-if`, in one test: the element is held
    /// on screen after the condition turns it off, styled by `:leave-to` while
    /// it is, and gone once the clock passes the duration its own `transition`
    /// declared.
    #[test]
    fn a_leaving_element_is_held_until_its_transition_is_over() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <text r-if=\"open\" r-transition class=\"panel\">hello</text>\
             </screen></template>\n\
             <style>\n.panel { opacity: 1; transition: opacity 200ms; }\n\
             .panel:leave-to { opacity: 0; }\n</style>\n\
             <script>\nlet open = signal(true);\n</script>",
        )
        .expect("builds");
        assert_eq!(text_of(&doc.root).join(""), "hello", "on screen to start with");

        assert!(doc.apply_handler("open = false"), "the condition changed");
        assert_eq!(
            text_of(&doc.root).join(""),
            "hello",
            "still built: the swap is holding it there, which is the feature"
        );

        // The clock starts on the first frame the driver sees the swap, not at
        // the build: the build has no clock, on purpose.
        assert_eq!(doc.advance_swaps(1000.0), Some(200.0), "its own 200ms, from now");
        assert_eq!(text_of(&doc.root).join(""), "hello", "not yet");
        assert_eq!(doc.advance_swaps(1100.0), Some(100.0), "half way: 100ms still to run");
        assert_eq!(text_of(&doc.root).join(""), "hello", "still not yet");

        assert_eq!(doc.advance_swaps(1200.0), None, "nothing left in flight");
        assert_eq!(text_of(&doc.root).join(""), "", "and now it is gone");
    }

    /// The condition coming back mid-swap reverses the swap rather than opening
    /// a second one. This is the property the live pair exists for: a swap that
    /// can change its mind.
    #[test]
    fn a_swap_reverses_instead_of_stacking() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <text r-if=\"open\" r-transition class=\"panel\">hello</text>\
             </screen></template>\n\
             <style>\n.panel { transition: opacity 200ms; }\n</style>\n\
             <script>\nlet open = signal(true);\n</script>",
        )
        .expect("builds");
        assert!(doc.apply_handler("open = false"));
        let _ = doc.advance_swaps(50.0);
        assert!(doc.apply_handler("open = true"), "changed its mind");
        assert_eq!(text_of(&doc.root).join(""), "hello", "never left");
        // One swap, not two, and it is now entering.
        assert_eq!(doc.swaps.pending().count(), 1, "reversed, not stacked");
    }

    /// `:enter-from` is worn for exactly one build and taken off by the next,
    /// and the runtime asks for that next build itself.
    ///
    /// The failure this pins is silent rather than loud: hold `:enter-from` a
    /// build too long and the element simply sits at its entering offset,
    /// looking like a layout bug rather than a stuck animation.
    #[test]
    fn enter_from_is_worn_for_one_build_and_then_dropped() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <text r-if=\"open\" r-transition class=\"panel\">hello</text>\
             </screen></template>\n\
             <style>\n.panel { opacity: 1; transition: opacity 200ms; }\n\
             .panel:enter-from { opacity: 0; }\n</style>\n\
             <script>\nlet open = signal(false);\n</script>",
        )
        .expect("builds");
        assert_eq!(text_of(&doc.root).join(""), "", "not on screen yet");

        assert!(doc.apply_handler("open = true"), "the condition changed");
        assert_eq!(doc.root.children[0].style.opacity, 0.0, "first build: wearing :enter-from");

        // The runtime asks for the settling frame itself rather than waiting for
        // an event that is never coming...
        assert_eq!(doc.advance_swaps(0.0), Some(0.0), "a frame is due now");
        // ...but `advance_swaps` must NOT be the thing that takes it off. It
        // runs before the paint, so dropping `:enter-from` here would replace
        // the entering build before it was ever drawn: the animator's first
        // sight of the element would be its final style, it would settle there,
        // and nothing would animate in. Reported from the window as "a page
        // renders first and then the transition happens after I have already
        // seen it in the final position".
        assert_eq!(
            doc.root.children[0].style.opacity,
            0.0,
            "still wearing it: this frame is the one that gets painted"
        );

        // The frame after, once it has been drawn, is when it lets go.
        assert!(doc.settle_swaps(), "there was something to settle");
        assert_eq!(
            doc.root.children[0].style.opacity,
            1.0,
            "now the target has moved and tier 1 has something to animate"
        );
        assert!(!doc.settle_swaps(), "and only once");
    }

    /// A keyed row removed from the middle of a list is held on screen while it
    /// animates, and held *where it was* rather than at the end.
    ///
    /// Position is the part that is easy to get wrong and obvious on screen: a
    /// row that leaves from the middle and reappears at the bottom to fade out
    /// looks like a bug in the list, not a transition.
    #[test]
    fn a_departed_row_is_held_in_the_place_it_left() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <text r-for=\"n in items\" r-key=\"n\" r-transition class=\"row\">{{ n }}</text>\
             </screen></template>\n\
             <style>\n.row { opacity: 1; transition: opacity 200ms; }\n\
             .row:leave-to { opacity: 0; }\n</style>\n\
             <script>\nlet items = signal([\"a\", \"b\", \"c\"]);\n</script>",
        )
        .expect("builds");
        assert_eq!(text_of(&doc.root), vec!["a", "b", "c"]);

        // Drop the middle one.
        assert!(doc.apply_handler("items = [\"a\", \"c\"]"), "the collection changed");
        assert_eq!(
            text_of(&doc.root),
            vec!["a", "b", "c"],
            "b is still on screen, and still between a and c"
        );

        let _ = doc.advance_swaps(0.0);
        assert_eq!(text_of(&doc.root), vec!["a", "b", "c"], "still leaving");
        assert_eq!(doc.advance_swaps(200.0), None, "the swap is over");
        assert_eq!(text_of(&doc.root), vec!["a", "c"], "and now b is gone");
    }

    /// A row added to a list wears `:enter-from` for one build, the same rule
    /// an `r-if` follows.
    #[test]
    fn an_added_row_enters() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <text r-for=\"n in items\" r-key=\"n\" r-transition class=\"row\">{{ n }}</text>\
             </screen></template>\n\
             <style>\n.row { opacity: 1; transition: opacity 200ms; }\n\
             .row:enter-from { opacity: 0; }\n</style>\n\
             <script>\nlet items = signal([\"a\"]);\n</script>",
        )
        .expect("builds");
        assert!(doc.apply_handler("items = [\"a\", \"b\"]"));
        assert_eq!(text_of(&doc.root), vec!["a", "b"]);
        assert_eq!(doc.root.children[1].style.opacity, 0.0, "b arrives at :enter-from");
        assert_eq!(doc.root.children[0].style.opacity, 1.0, "a was already there");

        let _ = doc.advance_swaps(0.0);
        assert_eq!(doc.root.children[1].style.opacity, 0.0, "still worn for the painted frame");
        assert!(doc.settle_swaps(), "and dropped by the frame after");
        assert_eq!(doc.root.children[1].style.opacity, 1.0, "which is what animates it in");
    }

    /// `r-transition` on an unkeyed list says so rather than animating the
    /// wrong row: without a key a removal and a reorder look identical.
    #[test]
    fn an_unkeyed_animated_list_warns() {
        let doc = Document::from_source(
            "<template><screen>\
               <text r-for=\"n in items\" r-transition>{{ n }}</text>\
             </screen></template>\n\
             <script>\nlet items = signal([\"a\"]);\n</script>",
        )
        .expect("builds anyway");
        assert!(
            doc.diagnostics.warnings.iter().any(|w| w.message.contains("needs `r-key`")),
            "it names the missing piece: {:?}",
            doc.diagnostics.warnings
        );
    }

    /// A bound swap does not finish on time, however much of it passes: only
    /// the author's value ends it.
    ///
    /// Positioning belongs to the animator and is tested there; what the
    /// runtime owns is holding the element and deciding when the swap is over.
    #[test]
    fn a_bound_swap_never_finishes_on_the_clock() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <text r-if=\"open\" :r-transition=\"p\" class=\"panel\">hello</text>\
             </screen></template>\n\
             <style>\n.panel { opacity: 1; transition: opacity 300ms; }\n\
             .panel:leave-to { opacity: 0; }\n</style>\n\
             <script>\nlet open = signal(true);\nlet p = signal(0);\n</script>",
        )
        .expect("builds");
        assert!(doc.apply_handler("open = false"), "the swap opens");

        // A quarter of the way out, and there it stays.
        assert!(doc.apply_handler("p = 0.25"));
        assert_eq!(doc.advance_swaps(0.0), None, "nothing is waiting on a clock");
        assert_eq!(doc.advance_swaps(100_000.0), None, "and time alone never ends it");
        assert_eq!(text_of(&doc.root).join(""), "hello", "still held, however long");

        // The progress reaches the node, which is how the animator hears about
        // it: the two are identified differently and this is the bridge.
        assert_eq!(doc.root.children[0].style.swap_progress, Some(0.25));

        assert!(doc.apply_handler("p = 0.75"));
        assert_eq!(doc.root.children[0].style.swap_progress, Some(0.75));
        assert_eq!(text_of(&doc.root).join(""), "hello", "and still held");
    }

    /// Released short of the end, a bound swap abandons and the element stays.
    /// Released past it, the swap commits and the element goes.
    ///
    /// Reversibility is the argument that chose the live pair over a snapshot:
    /// a corpse cannot be resurrected, and this is the test that would fail if
    /// it were one.
    #[test]
    fn a_bound_swap_can_change_its_mind() {
        let source = "<template><screen>\
               <text r-if=\"open\" :r-transition=\"p\" class=\"panel\">hello</text>\
             </screen></template>\n\
             <style>\n.panel { opacity: 1; transition: opacity 300ms; }\n\
             .panel:leave-to { opacity: 0; }\n</style>\n\
             <script>\nlet open = signal(true);\nlet p = signal(0);\n</script>";

        // Dragged out a third of the way, then let go: the author puts the
        // condition back and drives progress home to 0.
        let mut doc = Document::from_source(source).expect("builds");
        assert!(doc.apply_handler("open = false"));
        assert!(doc.apply_handler("p = 0.33"));
        assert!(doc.apply_handler("open = true; p = 0"), "changed its mind");
        let _ = doc.advance_swaps(0.0);
        assert_eq!(text_of(&doc.root).join(""), "hello", "never left");
        assert_eq!(doc.root.children[0].style.opacity, 1.0, "and is fully back");

        // Dragged all the way: it commits.
        let mut doc = Document::from_source(source).expect("builds");
        assert!(doc.apply_handler("open = false"));
        assert!(doc.apply_handler("p = 1"));
        let _ = doc.advance_swaps(0.0);
        assert_eq!(text_of(&doc.root).join(""), "", "gone, because progress arrived");
    }

    /// A bound swap whose expression is `null` from the outset runs on the
    /// clock for the element's declared duration.
    ///
    /// One binding serving both drivers is the shape an author reaches for as
    /// soon as a screen can be changed by a tap *and* by a finger: a tab bar
    /// and a swipe back, driving the same page swap. `null` until something
    /// grabs it means "the clock owns this", and the clock has to be told how
    /// long. It was not: a swap opens at zero duration and the driver's arming
    /// fills it in, and the `null` path only filled it in for a swap that had
    /// already been bound. A swap that had only ever been null therefore ran
    /// for 0ms, so a tap-driven navigation simply cut, and only a *second*
    /// navigation, after a drag had once set the driver, animated at all.
    #[test]
    fn a_bound_swap_that_was_never_driven_still_runs_on_the_clock() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <text r-if=\"open\" :r-transition=\"p\" class=\"panel\">hello</text>\
             </screen></template>\n\
             <style>\n.panel { opacity: 1; transition: opacity 300ms; }\n\
             .panel:leave-to { opacity: 0; }\n</style>\n\
             <script>\nlet open = signal(true);\nlet p = signal(null);\n</script>",
        )
        .expect("builds");
        assert!(doc.apply_handler("open = false"), "the swap opens");

        // Held, and waiting on a clock rather than on an author who is never
        // going to write a number.
        assert!(doc.advance_swaps(0.0).is_some(), "a clock is running it");
        assert_eq!(text_of(&doc.root).join(""), "hello", "still on screen");

        // Halfway through the declared 300ms it is still there. This is the
        // assertion the bug failed: at zero duration it had gone by now.
        assert!(doc.advance_swaps(150.0).is_some(), "still going");
        assert_eq!(text_of(&doc.root).join(""), "hello", "half a duration in");

        // And it ends when the duration says, not before and not never.
        let _ = doc.advance_swaps(300.0);
        assert_eq!(text_of(&doc.root).join(""), "", "gone on time");
    }

    /// Two route views, so a navigation has something to swap between.
    fn probe_value(doc: &Document, name: &str) -> String {
        doc.engine.signal_value(&format!("stores/probe::{name}")).map(|v| v.to_display()).unwrap_or_default()
    }

    fn routed(app: &str) -> Document {
        use std::fs;
        let dir = std::env::temp_dir().join(format!(
            "rux_route_swap_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("components")).unwrap();
        fs::write(
            dir.join("components/home.rux"),
            "<template><view class=\"page\"><text>home</text></view></template>",
        )
        .unwrap();
        fs::write(
            dir.join("components/about.rux"),
            "<template><view class=\"page\"><text>about</text></view></template>",
        )
        .unwrap();
        fs::write(dir.join("app.rux"), app).unwrap();
        let doc = Document::load(dir.join("app.rux")).expect("load");
        let _ = fs::remove_dir_all(&dir);
        doc
    }

    const ROUTED_APP: &str = "<template><screen>\
           <router r-transition>\
             <route path=\"/\" view=\"home\" />\
             <route path=\"/about\" view=\"about\" />\
           </router>\
         </screen></template>\n\
         <style>\n.page { opacity: 1; transition: opacity 200ms; }\n\
         .page:leave-to { opacity: 0; }\n</style>\n\
         <script>\nuse components::home;\nuse components::about;\n</script>";

    /// Navigating with `r-transition` on the `<router>` holds the page being
    /// left on screen beside the page being entered, and lets go when the swap
    /// commits.
    ///
    /// The point of building this on enter/leave rather than as a one-off: the
    /// router contributes the identity (the matched path) and nothing else.
    #[test]
    fn a_navigation_holds_the_outgoing_page() {
        let mut doc = routed(ROUTED_APP);
        assert_eq!(text_of(&doc.root), vec!["home"]);

        assert!(doc.apply_handler("navigate(\"/about\")"), "navigated");
        assert_eq!(
            text_of(&doc.root),
            vec!["home", "about"],
            "both pages are really there, outgoing first so the new one paints over it"
        );

        let _ = doc.advance_swaps(0.0);
        assert_eq!(text_of(&doc.root), vec!["home", "about"], "still crossing");
        assert_eq!(doc.advance_swaps(200.0), None, "the swap is over");
        assert_eq!(text_of(&doc.root), vec!["about"], "and home is gone");
    }

    /// The page being left is **visible while it leaves**: it starts where it
    /// was, travels the whole declared duration, and is near its target on the
    /// frame the swap commits.
    ///
    /// This is the test the suite did not have, and its absence is why a page
    /// that left at `opacity: 0` from the first frame went unnoticed through a
    /// release: every other enter/leave test asks the tree *which* elements are
    /// there, and this one asks what they look like. Nothing in the runtime
    /// ever drove [`Animator`], so nothing here had an opinion about a value.
    ///
    /// The frame order matters and is the shell's, not a convenient one:
    /// `advance_swaps`, then the animator, then read (that is where the paint
    /// goes), and only then `settle_swaps`, which runs after the frame. Read
    /// after the settle and every value is the freshly built authored one, so
    /// the departing page reads `0` throughout and the test would assert the
    /// bug rather than the fix.
    #[test]
    fn a_leaving_page_is_visible_for_its_whole_transition() {
        const SLOW: &str = "<template><screen>               <router r-transition>                 <route path=\"/\" view=\"home\" />                 <route path=\"/about\" view=\"about\" />               </router>             </screen></template>
             <style>
.page { opacity: 1; transition: opacity 1400ms; }
             .page:leave-to { opacity: 0; }
             .page:enter-from { opacity: 0; }
</style>
             <script>
use components::home;
use components::about;
</script>";

        let mut doc = routed(SLOW);
        let mut anim = Animator::new();
        let frame = |doc: &mut Document, anim: &mut Animator, now: f64| {
            let _ = doc.advance_swaps(now);
            let _ = anim.apply(doc.root.get_mut(), now);
            let painted = opacity_of(&doc.root, 1.0, "home");
            let _ = doc.settle_swaps();
            painted
        };

        // The document's first page enters too, so let that finish: a leave
        // measured over an unfinished enter is measuring the enter.
        // Long enough for the whole 1400ms, in frames of `FRAME_MS`, with room
        // to spare rather than a count that has to be re-derived if either
        // number changes.
        let frames = (2.0 * 1400.0 / FRAME_MS) as usize;
        for i in 0..frames {
            frame(&mut doc, &mut anim, i as f64 * FRAME_MS);
        }
        let settled = frames as f64 * FRAME_MS;
        assert!(doc.apply_handler("navigate(\"/about\")"), "navigated");

        let mut samples: Vec<(f64, f32)> = Vec::new();
        let mut gone_at = None;
        for i in 0..frames {
            let now = settled + i as f64 * FRAME_MS;
            match frame(&mut doc, &mut anim, now) {
                Some(o) => samples.push((now - settled, o)),
                None => {
                    gone_at = Some(now - settled);
                    break;
                }
            }
        }

        let gone_at = gone_at.expect("the leaving page commits and stops being built");
        assert!(
            gone_at >= 1400.0 && gone_at < 1400.0 + 2.0 * FRAME_MS,
            "the swap lasts the duration the style declared, not less: went at {gone_at}ms"
        );

        let (_, first) = samples[0];
        assert!(
            first > 0.95,
            "the page being left starts where it was, rather than jumping to \
             `:leave-to` on the first frame: {first}"
        );
        let (_, half) = *samples
            .iter()
            .min_by(|(a, _), (b, _)| {
                (a - 700.0).abs().partial_cmp(&(b - 700.0).abs()).unwrap()
            })
            .expect("a sample near the halfway point");
        assert!(
            (0.15..0.85).contains(&half),
            "halfway through it is halfway out, so the leave is something you \
             can see: {half}"
        );
        let (_, last) = *samples.last().expect("a last painted frame");
        assert!(
            last < 0.05,
            "and it is at its target when it is taken away, so there is no pop \
             at the end: {last}"
        );
    }

    /// Navigating back before the swap commits reverses it rather than leaving
    /// the first page stranded on screen.
    #[test]
    fn navigating_back_mid_swap_does_not_strand_a_page() {
        let mut doc = routed(ROUTED_APP);
        assert!(doc.apply_handler("navigate(\"/about\")"));
        let _ = doc.advance_swaps(0.0);
        assert!(doc.apply_handler("navigate(\"/\")"), "back again, mid swap");

        let _ = doc.advance_swaps(50.0);
        let _ = doc.advance_swaps(1000.0);
        assert_eq!(text_of(&doc.root), vec!["home"], "one page, and the right one");
    }

    /// Without `r-transition` on the router, a navigation replaces the page at
    /// once: exactly the old behaviour.
    #[test]
    fn an_unmarked_router_still_swaps_instantly() {
        let mut doc = routed(&ROUTED_APP.replace("<router r-transition>", "<router>"));
        assert_eq!(text_of(&doc.root), vec!["home"]);
        assert!(doc.apply_handler("navigate(\"/about\")"));
        assert_eq!(text_of(&doc.root), vec!["about"], "replaced, not held");
        assert_eq!(doc.advance_swaps(0.0), None, "nothing in flight");
    }

    /// The outgoing page's `unmounted` fires when the swap **commits**, not when
    /// the navigation starts.
    ///
    /// This is the check that settled the whole design. Under a snapshot the
    /// page is removed the moment you navigate, so a cancelled navigation would
    /// already have run a save hook for a page you never left. Under a live pair
    /// it falls out of instance pruning for free, because the build keeps
    /// reaching the outgoing instance the whole time.
    #[test]
    fn the_outgoing_pages_unmounted_waits_for_the_commit() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!(
            "rux_route_unmount_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("components")).unwrap();
        fs::create_dir_all(dir.join("stores")).unwrap();
        fs::write(
            dir.join("stores/probe.rux"),
            "export let left = signal(\"no\");\nexport fn leave() { left = \"yes\"; }",
        )
        .unwrap();
        fs::write(
            dir.join("components/home.rux"),
            "<template><view class=\"page\"><text>home</text></view></template>\n\
             <script>\nuse stores::probe;\nunmounted { probe.leave(); }\n</script>",
        )
        .unwrap();
        fs::write(
            dir.join("components/about.rux"),
            "<template><view class=\"page\"><text>about</text></view></template>",
        )
        .unwrap();
        fs::write(
            dir.join("app.rux"),
            "<template><screen>\
               <router r-transition>\
                 <route path=\"/\" view=\"home\" />\
                 <route path=\"/about\" view=\"about\" />\
               </router>\
             </screen></template>\n\
             <style>\n.page { opacity: 1; transition: opacity 200ms; }\n\
             .page:leave-to { opacity: 0; }\n</style>\n\
             <script>\nuse components::home;\nuse components::about;\n\
             </script>",
        )
        .unwrap();
        let mut doc = Document::load(dir.join("app.rux")).expect("load");
        let _ = fs::remove_dir_all(&dir);

        assert!(doc.apply_handler("navigate(\"/about\")"), "navigated");
        assert_eq!(
            probe_value(&doc, "left"),
            "no",
            "not yet: the page is still on screen animating out"
        );

        let _ = doc.advance_swaps(0.0);
        assert_eq!(probe_value(&doc, "left"), "no", "still not");

        assert_eq!(doc.advance_swaps(200.0), None, "the swap commits");
        assert_eq!(probe_value(&doc, "left"), "yes", "and now it fires");
    }

    /// A route view's `unmounted` fires when you navigate away, with no
    /// transition involved at all.
    ///
    /// This was broken and nothing had noticed. The `<route>` element stands in
    /// for the component tag when a view is expanded, so every route view was
    /// filed under the tag `route`; everything an instance looks up afterwards
    /// is keyed by that tag, so route views silently had **no** `mounted`, no
    /// `unmounted`, no `computed` and no `effect`. Found while checking what
    /// route transitions do to the lifecycle, which is the argument for
    /// building them on the same machinery rather than beside it.
    #[test]
    fn a_route_view_runs_its_unmounted_at_all() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!(
            "rux_rt_base_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(dir.join("components")).unwrap();
        fs::create_dir_all(dir.join("stores")).unwrap();
        fs::write(
            dir.join("stores/probe.rux"),
            "export let left = signal(\"no\");\nexport fn leave() { left = \"yes\"; }",
        )
        .unwrap();
        fs::write(dir.join("components/home.rux"),
            "<template><view><text>home</text></view></template>\n\
             <script>\nuse stores::probe;\nunmounted { probe.leave(); }\n</script>").unwrap();
        fs::write(dir.join("components/about.rux"),
            "<template><view><text>about</text></view></template>").unwrap();
        fs::write(dir.join("app.rux"),
            "<template><screen>\
               <router>\
                 <route path=\"/\" view=\"home\" />\
                 <route path=\"/about\" view=\"about\" />\
               </router>\
             </screen></template>\n\
             <script>\nuse components::home;\nuse components::about;\n\
             </script>").unwrap();
        let mut doc = Document::load(dir.join("app.rux")).expect("load");
        let _ = fs::remove_dir_all(&dir);
        assert!(doc.apply_handler("navigate(\"/about\")"));
        assert_eq!(text_of(&doc.root), vec!["about"]);
        assert_eq!(
            probe_value(&doc, "left"),
            "yes",
            "the view's own hook ran, so it was filed under its own tag"
        );
    }

    /// A swapping element keeps one identity while its siblings come and go.
    ///
    /// The animator names an unkeyed node by its position among its siblings, so
    /// a sibling appearing above a swapping element renames it, and a rename is
    /// a first sight: the track is dropped and a drag in progress jumps. Found
    /// in the window, where a drag behaved with a panel open above the card and
    /// reverted to the old jump with it closed.
    #[test]
    fn a_swapping_element_keeps_its_identity_when_a_sibling_leaves() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <text r-if=\"top\" class=\"top\">top</text>\
               <text r-if=\"card\" r-transition class=\"card\">card</text>\
             </screen></template>\n\
             <style>\n.card { opacity: 1; transition: opacity 200ms; }\n</style>\n\
             <script>\nlet top = signal(true);\nlet card = signal(true);\n</script>",
        )
        .expect("builds");
        let key_with = doc.root.children[1].key.clone();
        assert!(key_with.is_some(), "the swapping element is given an identity");

        // Drop the sibling above it: its index moves, its identity must not.
        assert!(doc.apply_handler("top = false"));
        assert_eq!(text_of(&doc.root), vec!["card"], "it is the only one left");
        assert_eq!(
            doc.root.children[0].key, key_with,
            "same identity at a different index, so the animator keeps its track"
        );
    }

    /// Without `r-transition` nothing is held: the old behaviour, exactly.
    #[test]
    fn an_unmarked_element_still_disappears_at_once() {
        let mut doc = Document::from_source(
            "<template><screen>\
               <text r-if=\"open\">hello</text>\
             </screen></template>\n\
             <script>\nlet open = signal(true);\n</script>",
        )
        .expect("builds");
        assert!(doc.apply_handler("open = false"));
        assert_eq!(text_of(&doc.root).join(""), "", "gone immediately");
        assert_eq!(doc.advance_swaps(0.0), None, "and nothing is in flight");
    }
}
