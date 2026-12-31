# 05. As Built (current state of the runtime)

**This is the authoritative description of what Rux actually does today.**

Docs [01–04](./README.md) describe the *design intent* and are still worth reading
for the *why*, but the implementation has diverged from them in places. Where
they disagree, **this document wins**. Divergences are called out below. For what
is *not* built yet and in what order, see [Roadmap](./06-roadmap.md).

This document says what each rule *does*. For how to build a particular piece of
an app, with the consequences of those rules worked through on a real file, see
the recipes at `/recipes/`: a message list, a tab bar and a modal.

---

## Starting a project

```bash
cargo install ruxlang
rux new my-app
cd my-app
rux run
```

`rux new` writes a project that runs as it stands, and shows where things go.
With no name given it asks for one at a terminal ("Project name:"); in a script
or CI job, where nobody can answer, it exits with an error instead. It refuses a
directory that already exists and is not empty.

At a terminal, `minimal` also asks `Include a router? [Y/n]` (Enter is yes);
`--router` or `--no-router` answers it. Where nobody can answer, the router is on.
With it, the project has a second page (`pages/about.rux`), a tab bar and a
fallback; without it, `app.rux` writes `<home />` and `pages/missing.rux` and
`about.rux` are not written. `tasks` is always routed, and `--no-router` with it
is refused.

```
rux new my-app                      # the minimal template, with native/
rux new my-app --template tasks     # a larger example
rux new my-app --no-native          # leave out the native/ Rust crate
rux new my-app --no-router          # one page, no router
```

The default template, `minimal`, is a frame, one page and one component, with
nothing to delete before the first line of the app's own:

```
my-app/
  app.rux                the frame and the routes
  rux.toml               name, id and version
  pages/
    home.rux             the home page, which shows the store's greeting
    about.rux            the second page (with the router)
    missing.rux          the fallback, for a path nothing matches (with the router)
  stores/
    greeter.rux          the app's rules: writes the greeting (calls Rust with native/)
  components/
    message-card.rux     a card that takes props
  native/                the app's Rust, beside rux.toml
    Cargo.toml
    src/lib.rs
    src/hello.rs         a function marked #[rux::export]
  assets/                images; `src` resolves relative to the .rux file
  .vscode/settings.json  points rust-analyzer at native/
  README.md
  .gitignore
```

`--template tasks` writes a small tasks app instead: routes, a `stores/todo.rux`
store, a form page, a detail page and a `task-row` component. `--no-native`
leaves out `native/` and `.vscode/`, and the home page then has no Rust call.
Nothing is compiled until the first `rux run`, which builds the `native/` crate
and takes several minutes.

`use components::message_card;` names `components/message-card.rux`, and an
`<image src="assets/logo.png">` resolves from the document's own directory
rather than from wherever `rux` was run. The scaffold checks clean and is
formatted the way `rux fmt` writes, so the first `rux fmt` changes nothing.

**A workspace is a directory containing `app.rux` or `index.rux`**, and that is
all `rux run` and `rux check` need. `rux build` needs more, because a build has
to say what the app is called and what an operating system files it under. It
reads a `rux.toml` beside the entry point or above it, which `rux new` writes
with `name`, `id` and `version` (`id` is reverse-DNS, like
`dev.example.myapp`, and changing it later makes the app a different app rather
than an update).

| `rux.toml` | |
|---|---|
| `[app] name`, `id`, `version` | required |
| `[app] entry` | the document to open; defaults to `app.rux`, then `index.rux` |
| `[app] icon`, `icon-background` | the launcher icon's foreground art and the colour behind it; one needs the other |
| `[app] splash-background` | the splash screen's colour; defaults to `icon-background`, and needs an `icon` |
| `[app] scheme` | a custom URL scheme: `myapp://settings` opens the app on `/settings` |
| `[app] link-hosts` | https domains whose links open the app on their path (Android; a build writes an `assetlinks.json` beside the APK) |
| `[signing] keystore`, `alias` | the key a release is signed with; the passwords come from `RUX_KEYSTORE_PASSWORD` and `RUX_KEY_PASSWORD` (which falls back to the first), never from the file |
| `[permissions.<name>] why` | what the app asks the platform for, one table each, `why` required: `location` (also `background = true`, or `approximate = true`), `notifications`, `camera`, `microphone`. Written into the Android manifest under that reason; nothing is inferred. `permissions` in script asks for what is declared (see `07-script`) |
| `[permissions] network`, `android` | `network = true` asks for `INTERNET` whatever the build finds (it already looks in the documents and in `native/`); `android = ["android.permission.NAME"]` lists platform names Rux has no word for |
| `[channels.<id>] name`, `importance` | a notification channel: `name` is what the person reads in the system settings (required), `importance` is `"high"`, `"default"` (the default), `"low"` or `"min"`. Needs `[permissions.notifications]`. `notifications.post` posts to one (Android, the web and Windows) |
| `[background] types`, `keep-awake` | the service that keeps the app's Rust running while it is not on screen: `types` (at least one of `location`, `dataSync`, `mediaPlayback`, `connectedDevice`, `remoteMessaging`, `camera`, `microphone`, `health`; Android 14 refuses a service that does not say what it is for), `keep-awake = true` holds a partial wake lock. Needs `[permissions.notifications]`, and `[permissions.location]` / `camera` / `microphone` for a service of that type. Writes the manifest's `<service>` and `FOREGROUND_SERVICE_*` permissions; `background.start` starts the service (Android; the desktop only tracks `active`, the web throws `unsupported`) |
| `[window] width`, `height`, `min-width`, `min-height`, `maximized`, `decorations`, `title-bar`, `remember` | the desktop window, in logical pixels, every key optional; `remember = true` keeps the main window's size, place and maximized state in `window.json` beside the app's `settings.json` when it closes and puts it back at the next start, keeping a place only if at least 100 physical px of the window would show on a screen that is there now (otherwise the size is kept and the system places it); a saved value wins over `width`, `height` and `maximized`; desktop only, off by default; the title is `name`; `decorations = false` drops the frame; `title-bar = "overlay"` keeps it and lets the page into the title row beside the window buttons (see `app-region` and the `window` module in `07-script`) |
| `[dev] watch` | commands kept running beside `rux run` (a Tailwind watcher, say) |
| `[build] before` | commands run to completion before a build and before `rux run` opens the window |
| `[fmt] imports` | `"use"` or `"import"`: the spelling `rux fmt` writes imports in |

### Building

```bash
rux build                       # a dev build: reads the project from disk, hot reload works
rux build --release             # embeds the documents: one self-contained artifact
rux build --target android      # desktop (default), android or web
rux build --release --locked    # exactly the versions in locks/<target>.lock
```

The artifact lands in `dist/`: an executable (`desktop`), an `.apk` (`android`)
or a `web/` directory to serve over HTTP, not from a `file://` path (`web`).
`ios` is named and refused. `rux build --rux-source <dir>` builds against a Rux checkout instead of
the published crates.

**`locks/<target>.lock` keeps the dependency versions** the build resolved, one
file per target, written on the first successful build. Commit `locks/`: the
next build, on any machine, starts from it. `--locked` is for CI: it builds
with exactly those versions and fails if they would change (add a dependency to
`native/`, or change the app's version, then build once without `--locked` and
commit the new file). `rux new` does not ignore `locks/`.

**A release is signed** with the `[signing]` key. Without that block it is
signed with the shared debug key, which installs and cannot be published, and
the build says so. Android needs the toolchain `rux doctor` checks; a debug
Android build embeds its documents too and hot reloads by having them sent
again (see `rux run --device`).

## Running it

Rux is on crates.io, so the shortest path needs no clone at all:

```bash
rux run                         # the workspace's app.rux or index.rux
rux run app.rux                 # or a named file
rux app.rux                     # the same, said shorter
```

`rux run` with no file looks for `app.rux`, then `index.rux`, in the current
directory and then in every parent, so it works from `components/` the way
`git` does. Only `app.rux` is generated; `index.rux` is accepted.

**Bare `rux` prints the usage**, the way `cargo` and `git` do. `rux run` with
nothing to run says what it looked for and how to make one.

Options of `rux run`:

| Option | |
|---|---|
| `--route <path>` | open on this route instead of `/`, the way a deep link arrives |
| `--preview <device>` | size the window to a device and answer as one (below) |
| `--device` | build an APK, install it on the attached device or running emulator, start it, and stay: every save hot reloads. Needs a `rux.toml`; `rux doctor` says what else |
| `--no-watch` | with `--device`: install, start and exit |
| `--serial <serial>` | with `--device`: which device, when several are attached (or set `ANDROID_SERIAL`); without either, `rux` asks |

From a checkout of this repo, with the examples to hand:

```bash
cargo run -- examples/battery.rux  # a bare `cargo run` prints the usage
cargo run -- examples/form.rux     # inputs + two-way binding + overflow-wrap
cargo run -- examples/list.rux     # a scrolling list (wheel, drag the bar, Tab)
cargo run -- examples/scroll.rux   # horizontal + both-axes scrolling, scrollbars
cargo run -- examples/selection.rux # drag-select, double-click, Ctrl+A/C/X/V
cargo run -- examples/gallery.rux  # images, opacity, flex-shrink, clipping
cargo run -- examples/dashboard.rux
```

Edit any `.rux` file (including imported components) and it **hot-reloads**: no
rebuild. Only changing the compiled Rust host requires `cargo run` again.

### Previewing a device, without one

```bash
rux run --preview phone         # 393 by 852 at 3x, notch above, home indicator below
rux run --preview phone-small   # 375 by 667 at 2x, a status bar and nothing else
rux run --preview phone-android # 412 by 915 at 2.625x, status bar and gesture bar
rux run --preview tablet        # 820 by 1180 at 2x
```

The window opens at the device's logical size and the environment answers for
the device: its density, and its **safe-area insets**, which is what makes
`env(safe-area-inset-*)` resolve to something other than zero on a desktop.
Naming a device that does not exist prints the ones that do.

Two things it deliberately does not do. The **viewport** is still the window's
own logical size, so `@media` keeps telling the truth and dragging the window
edge still reflows, which is most of what this is for. And a window that does
not fit the monitor is **capped to what does**, with a line saying so: a phone
is taller than a laptop screen in the units that matter, and 393 by 852 is 1278
physical pixels on a 1.5x display.

These profiles are **nominal**, not measurements of one handset: a notch that
takes a strip off the top, a home indicator that takes one off the bottom, a
display narrower than any window anyone drags. The point is to be *a* phone, not
*the* phone. A real device reports its own values down the same road.

Previews are portrait. A real device that rotates moves an inset from one edge
to another, and the runtime re-cascades when an inset moves.

### Where a frame's time goes

```bash
RUX_PROFILE=1 rux run app.rux      # a summary every 60 painted frames
RUX_PROFILE=each rux run app.rux   # one line per phase, every frame
```

The summary splits a frame into the script tier's own work (**compile**,
**merge** of the document's functions, **run**, and **diff**, the copy and
compare of every signal around a handler) and the pipeline after it
(**rebuild** or **patch**, **animate**, **layout**, **scene**, **gpu**). A
rebuild's figure includes the script it ran, and two lines say what else is
inside it: **css**, stylesheets parsed into rules, and **match**, selectors
matched against elements. The last line says how much of the measured frame
was script. An idle window paints nothing and prints
nothing.

**built again, and why** lists the rows and components an update built again
when they had been kept, with the reason and a count, most first:

```
100 x <view r-for="(it, at) in items">: `moved` changed
1 x <pane-b>: `view` changed
```

A name is a value the row or component read. The other reasons are that its
place in the list, an element around it, what it inherits, a component inside
it, or an interaction state moved.

### What a `:class` or `:style` costs when it changes

An element whose own `:class` or `:style` read what changed is styled again on
its own, and everything in it stays as it was: its components, their state, its
rows. This holds for a row of a list too, handlers or not, so a list of
positions held beside the rows can move them all without building one.

It is built with its contents instead when they could tell the difference: what
they inherit moved (a colour, a font, a custom property), its classes or
attributes moved (a rule may match below it), it has a `::before` or `::after`,
or an `r-if` or `r-for` inside it now chooses otherwise. Counts for the common
cases are held by `rux-runtime/tests/update_cost.rs`.

After such a change the first change to the list itself builds each of its rows
once.

### What a row or a component is compared on

A row or a component that reads one field of a record is kept when another
field moves. This holds for a prop and for a component's own value or computed,
read directly or through a `fn`: a row that calls `label()`, which reads
`tab.name`, is not built again when `tab.rows` moves.

The whole value is compared when it is used as one: given to another name
(`let t = tab`), handed whole to a `fn`, indexed (`tab["name"]`), or asked for
one of its own methods. Only the first field counts, so `tab.size.width` is
compared as `tab.size`.

**gpu** includes waiting for the display: at 60 Hz an idle frame shows about
16 ms there, which is vsync, not work. Measure with a release build; a debug
build of Rux itself is several times slower in every phase. (An app's debug
build, through `rux build` or `rux run` on a project with `native/`, compiles
Rux's own crates at `opt-level = 2` and the app's `native/` crate at 0, so the
app's code reads as written in a debugger.)

Android has no environment to pass, so there the variable is read when the
app is built: `RUX_PROFILE=1 rux build` bakes it in, and the summary goes to
`adb logcat -s rux`. The web build has no profile.

### An image's size is read once

An `<image>` lays out at the picture's own size, which is read from the file's
header. It is read once per path or URL and kept until the next load
(a hot reload reads it again): a patch builds a fresh tree and resolves every
image in it, so 64 map tiles under a box that moves were read from disk every
frame (`patch` 6.3 ms, now 1.8 ms). A file changed while the app runs keeps its
old size until the reload, as the painter keeps its old pixels.

### A frame that only scrolls

A frame that only scrolls lays nothing out again. The layout keeps the last
frame's boxes with what they were laid out from: the window's size, which
`content-visibility` boxes were shown, and the document's revision, a number
that moves whenever anything writes the tree. When all three are as they
were, only the walk that places the boxes at the scroll offsets runs again
(about 4x faster on a list of 1,000 rows).

A row the clips cut wholly away is passed over: nothing it would paint is
made, nor its tap and hover regions. What it still answers for, its place for
`query()` and `scrollIntoView()`, Tab, and what a screen reader reads, is
worked out once and moved with the scroll on later frames. A row whose
drawing can reach outside its box in a way not known without drawing it is
walked as before: one inside a `transform` or a `filter`, or holding a
`<path>`, an inline box with a shadow, or anything `sticky` or anchored. On
2,000 rows this is about 8x faster.

`content-visibility: auto` shows a box's contents when it comes within half
a window of the screen. When one first does, every box within a window and
a half is shown with it, and stays shown until the next one arrives, so the
document is laid out again about once a window of scrolling rather than on
nearly every frame (about 9x faster on 2,000 such rows).

Rux's own tests prove what it keeps: a debug build lays each kept layout out
again whole, builds each list built alone again with its document, and builds
each reused row again from nothing, and compares. Each of those is the whole
document again, so a window leaves them off. `RUX_SELF_CHECK=1 rux run
app.rux` turns them on.

**A window's GPU memory.** A Rux window of text and boxes holds about 60 MB
of GPU memory, which on an integrated GPU is system RAM. The renderer's
buffers are sized to what the scene draws, and the allocator takes small blocks
(see `vendor/README.md`). `RUX_GPU_REPORT=1` prints what a window's GPU memory
holds, by label, after its 30th frame.

What `overflow` cuts away cannot be tapped or hovered.

### List rows are reused

A change to a list builds the whole document and splices in the list that
changed. A keyed `r-for` row is kept from one build and reused by the next
when nothing it was built from has changed: its item and
the other loop variables, its ancestors, what it inherited, and the value of
every signal it read. A row that has moved is reused at its new place, with
its bindings rewritten to where it now is, including the place in its list
that an `r-model` writes through.

A handler (`@tap`, `@drag` and every other `@name`) does not carry its row's
values. It is a `rux_layout::Handler`: the code, and the scope it was written
in, which every handler of the row shares (`RowScope`, in `rux-style`). The
code reads the values when it runs, after the component's state and props and
`event`, so the innermost name wins. Keeping a row gives its scope the new
values and place, which reaches every copy of its handlers: the tree's, the hit
regions' and one held through a drag. A row in which only fields read by
handlers moved is therefore kept, and one in which only those and its own
`:style` moved is styled again. A row whose variable a `fn` finds by name is
built, because what the `fn` reads is not known.

Two handlers are equal when their code is and their scope is the same one, not
when the values are: a tree must not keep a handler whose scope nothing updates
any more. A loop variable named like the component's state is a separate name:
the handler sees the row's, a `fn` the state's, and only the state is written
back. A task goes on after an `await` with the row as it was when the handler
started it.

Some rows are always built, because reusing them would skip something:

- a row that expands a component, fills a `<slot>` or a `<router-view>`, or
  holds an `r-if` (its instances and swaps are touched by the build);
- a row whose build raised a warning, printed, emitted or failed a binding;
- a row the pointer is over or pressing, or that holds focus or a touched
  field;
- every row, when any rule has a `+` or `~` in it, or a form submission has
  been tried.

Unkeyed rows and rows under `r-transition` are never kept. Debug builds build
again without reusing anything whenever a row was reused, and panic if the two
differ, so the test suite checks every reuse it drives. Patching 300 rows when
one moves a frame is about 2x faster for it.

## Formatting

```bash
rux fmt                         # every .rux under the current directory, in place
rux fmt app.rux                 # or a named file or directory
rux fmt --check .               # change nothing; exit non-zero if a file would
rux fmt --indent 4 app.rux      # one indent level: spaces, or `tab` (default 2)
rux fmt --stdout app.rux        # write the result out instead of back to the file
rux fmt -                       # read stdin, write stdout (what an editor uses)
```

`<template>` and `<script>` are only **re-indented**: nothing on a line is
rewritten, wrapped or reordered, because rearranging someone's expressions is
not a formatter's business. The exceptions are spellings the language has
retired, which are rewritten to the current one (`#{ a: 1 }` becomes
`{ a: 1 }`, `null` becomes `none`), and imports: `use type` marks an imported
type, and `[fmt] imports = "use"` or `"import"` in `rux.toml` picks the one
spelling `rux fmt` writes. `<style>` *is* formatted, one space before `{`,
long rules broken one declaration per line, short ones (up to three) kept
inline. Line endings are preserved.

This is the one implementation: the VS Code extension shells out to `rux fmt`.

## Checking a file without opening a window

```bash
rux check                       # every .rux under the current directory
rux check examples              # or a named file or directory
rux check --deny-warnings .     # warnings fail too, which is what CI wants
rux check --format json .       # for an editor to turn into squiggles
rux check --format json --types app.rux   # and the types, for hover and completion
```

Output is `path:line:col: severity: message`, the shape every compiler emits and
every editor and CI log already parses. Exit codes: **0** clean, **1** problems
found, **2** the request itself was wrong (no such path, unknown flag).

It loads through the same code the window does, so it cannot disagree with the
runtime about what a valid file is. **Errors** are failures to load and carry a
line and column. **Warnings** are the things the dev overlay lists.

**Every event handler is compiled when the document loads**, and one that cannot
compile is a warning. Handlers in branches that are not currently rendered are
checked too, since a false `r-if` is where a broken handler hides longest. A
handler naming an `r-for` local or a component's own state is fine, because
those are runtime lookups rather than compile errors. The checker also reads
each script against its type annotations and each template against its script
(see [the script reference](./07-script.md)).

**CSS warnings carry a line**, in the file's own numbering rather than the
`<style>` block's. An unhonored property reports the line of the *declaration*,
so an expanded rule sends you to the property and not to its selector.
Selector-level warnings (an unknown pseudo-class) and unsupported `@media`
conditions report the line of the rule, which is where they are written.

There is no column. lightningcss locates a rule and gives the declarations
inside it no position of their own, so the declaration's line is recovered by
scanning the source forward from the rule, stopping at the closing brace. That
finds the line but not the offset within it.

A warning from a component's CSS carries the component's own file and line, in
that file's numbering. **Expression failures** (`{{ user.nmae }}`, a broken
`@tap`) carry the line of the template attribute or `{{ }}` span they came
from, as `a.rux:4: error: ...`.

### What gets checked, and through what

A bare `rux check` walks the project (the folder with `rux.toml`, found from
the current directory upward) and reads **every `.rux` file**, except `target/`,
`node_modules/`, `locks/`, `dist/` and `native/`. Each is checked in its own
context.

**A component is checked on its own**, the way Vue's tooling checks a
single-file component. What its `prop`s declare is what its template may use: a
declared prop is owed by a caller and says nothing (it keeps its declared type),
and any other name it reads is an error. A call to a `fn` it does not declare is
only a warning, because the engine shares a parent's functions into a component.
A `<slot>` or `<router-view />` in a component is not reported as stray, since
the caller fills it. What decides whether a file is a component is whether
something imports it, not its root tag.

**A store is a script with a scope**, and is checked whether or not anything
imports it. The same finding reached two ways (a component alone and through its
caller) is reported once, worded as the component's own read words it.

`rux check` owns the seam to `native/`: the module a `use native::x` names must
exist, calls match the exported signatures' arity and types, and `use type
native::...` must resolve. The Rust bodies are left to `rustc`.
`rux check --native` also runs `cargo check` on `native/`, off by default and
with a warning first that it can take several minutes.

**Pages are checked through the document that routes to them.** A router builds
the matching route and nothing else, so loading a document reaches exactly one
page, the one at `/`. The checker walks the rest: every `<route>`'s full
pattern is visited in turn, with `rux-check` standing in for each `:parameter`
and one visit to nowhere when there is a `fallback`. Each page is therefore
built with the app's signals and functions in scope, which is the only way it
can be built: those are shared into the engine by the document that declares
them.

That is also what naming a page does. `rux check pages/home.rux` checks
`app.rux`, says so, and reports what is wrong with the page and with the app,
not with the app's other pages. Read on its own a page reports every signal it
reads as undefined, which is a page of false failures about code that works.

A file that **nothing uses** is a document and is checked like one. There is
nobody to supply a name it never declares, so a name it never declares is
wrong. A component nobody has written a tag for yet is looked at the same way.

A route parameter is filled with `rux-check` rather than a real value, so a
page that assumes its parameter names something that exists reports it. That is
a finding and not an artefact: a deep link carries whatever was typed.

## Checking the machine, not the document

```bash
rux doctor                      # the Android toolchain: what is here, what is not
```

Nothing is built. It answers one question: could `rux build --target android`
or `rux run --device` work here, and if not, what exactly is missing. Exit 0 when everything is present, 1 when
something is not, so a setup script can use it and not only a person.

Eight things, each with what a build would do with it: the SDK root (from
`$ANDROID_HOME`, then `$ANDROID_SDK_ROOT`, then the platform's usual place),
the command-line tools (`sdkmanager`, which installs the rest), `build-tools`
(`aapt2`, `zipalign`, `apksigner`), a platform (`android.jar`),
`platform-tools` (`adb`), an NDK, a JDK, and the Rust target.

**Every finding carries where it was looked for and the one command that fixes
it.** A tool installed somewhere else and a tool not installed at all are not
the same problem, and the output tells them apart.

There is a third answer besides found and missing: **present and unusable**. A
platform older than API 26 is installed, correct, and no use, and its fix is a
different command from the one for having none.

**API 26 is the floor**, for Vulkan driver dependability under `wgpu`.

## Telling an editor what the runtime understands

```bash
rux vocab                       # elements, attributes, directives, honored CSS
```

JSON on stdout, for editors. The VS Code extension offers completions from it,
and the two lists that a crate already owns are read from that crate rather than
copied: the CSS properties are the same slice the unhonored-property warning
consults, and the void tags are the same one the formatter indents by. So the
guarantee is that **if the editor offers it, it works**, and a property honored
in a later release reaches completions without anyone remembering to update a
second list.

The extension also ships a generated copy, so completions work before
`cargo install ruxlang` has finished; `scripts/sync-vocabulary.sh --check`
regenerates it and is a release gate.

## Crates

| Crate | Job |
|---|---|
| `rux-parser` | SFC split + XML-ish template parser (ours) |
| `rux-style` | lightningcss → our cascade → `Style`; directives; component expansion |
| `rux-syntax` | Rux's own parser for the script language: tokens, AST |
| `rux-script` | Rux's type checker and interpreter (state + handlers), and native modules in the language |
| `rux-ir` | The typed IR between the checker and every backend: its verifier and printer |
| `rux-codegen` | Rust generated from the typed IR, for release builds |
| `rux-aot-tests` | Runs the corpus's scripts compiled by `rux-codegen` beside the interpreter, and compares |
| `rux-native` | What an app's Rust depends on (as `rux`): `#[rux::export]`, the boundary value, the registry |
| `rux-native-macros` | The attributes behind it: `#[rux::export]`, `#[rux::resource]`, `#[rux::init]` |
| `rux-bindgen` | Reads an app's `native/` crate for its exports, for the macros and the CLI |
| `rux-layout` | `Style` → taffy (flex/grid/block) → paint items, hit + focus regions |
| `rux-text` | parley 0.11 shaping/measure/wrapping + vello 0.9 glyph drawing |
| `rux-paint` | paint items → vello scene (fills, borders, clips, text) |
| `rux-icons` | Tabler's icons as path data, for `<icon>` |
| `rux-audio` | Decoding and a mixer for `<audio>` and `loadSound` (desktop and Android) |
| `rux-video` | The platform's own video decoder, read into RGBA frames, for `<video>` |
| `rux-runtime` | `Document`: load, resolve imports, build engine, rebuild tree |
| `rux-shell` | winit window, wgpu/vello, input, focus, clipboard, file watcher |
| `rux-web` | The runtime and shell compiled to WebAssembly, rendering to a canvas |
| `rux-fmt` | The formatter behind `rux fmt` |
| `rux-highlight` | A TextMate grammar interpreter, so `.rux` highlights from the editor's own grammar |
| `rux-cli` | `rux`: new, run, check, fmt, build, vocab, doctor |
| `rux-reactive` | just `Value`, the untyped value `rux-script` and `rux-style` pass around |

---

## What works

### Elements
Ten elements draw something: `<screen>` `<view>` `<text>` `<image>` `<icon>`
`<path>` `<button>` `<input>` `<audio>` `<video>`. Imported components are custom
tags. Four more render no box of their own: `<slot>` (a component's hole for the
caller's children) and `<router>`, `<route>` and `<router-view>` (see
[Routing](#routing)). `role=` is honored for **selectors and semantics**
(and matches **case-insensitively**: `role="Heading"` matches `[role="heading"]`).

**Words go in a `<text>`, except in a `<button>`.** `<button>Join</button>` is
read as `<button><text>Join</text></button>`, `{{ }}` included, so a button's
label can be written the way it would be in HTML. Anywhere else, bare text
draws nothing.

**Spaces in a `<text>` follow CSS's `white-space`.** Under the default,
`normal`, every run of spaces, tabs and newlines is one space, and spaces at
the start and end are gone, so a sentence can be written over several indented
lines and reads as one sentence. That applies to `{{ }}` values as well: a
value with line breaks in it is drawn on one line unless the text says
`white-space: pre-line` (keep the newlines, collapse the rest) or `pre-wrap`
(keep everything). `&nbsp;` is never collapsed, which is how to ask for two
spaces in a row. Text from data whose newlines should break lines needs
`white-space: pre-line`. Text fields are not affected: what is typed is kept as
typed.

**A `<text>` inside a `<text>` is part of the same sentence.** This is how a
word is made bold, a link is put in a line, or a value is coloured on its own:

```html
<text>Read the <text class="b">terms</text> before you
  <text class="link" @tap="open()">sign</text>.</text>
```

The whole sentence wraps as one paragraph, its runs moving with it, and spaces
collapse across them: the space before `<text class="b">` is the space between
two words. A run inherits the sentence's text style, as every element does
(see the CSS list), and the sentence's underline or strike-through is drawn
under its words too, as CSS draws a decoration through nested boxes. It has its own
`color`, `font-*`, `text-decoration` and spacing, and a solid `background` on
a run highlights its words, line by line. Each run is still an element: its own
`{{ }}`, `r-if`, `r-for`, `@tap` (found by a tap on its words, and a Tab stop),
`:class` and `query()`. `:hover` and `:active` match a run while the pointer
is over its words, so a link can change colour under it. Padding, borders and margins on a
run are not drawn. The words between tags are the sentence's
own and match no rule, not even `*`, as in CSS.

**`<image>` and `<path>` inside a `<text>` sit in the line** as a box the size
of their `width` and `height` (or their own size), wrapping with the words
around them. `vertical-align` places one: `baseline` (the default, CSS's)
stands it on the baseline, which leaves an icon as tall as the text sitting
high; `middle` centres it on the text, which is what an icon usually wants;
`text-top` and `text-bottom` line it up with the top or bottom of the text. A
taller box makes its line taller. Anything else inside a `<text>` (a `<view>`,
a `<button>`, a component) is an error: a box with its own layout in a line is
CSS's `inline-block`, which Rux does not have, so put the two side by side in a
`<view>` instead. Two `<text>` *siblings* still stack: they are two paragraphs.

**`<screen>` is the display, wherever it is written.** At the document root
the root is forced to the viewport, whatever its tag. Below the root it means
what the word says. A `<screen>` inside a 240x120 box with `overflow: hidden` still covers the window, because it
defaults to `position: fixed` with all four insets at zero, and the four edges
of the initial containing block are the display. Both are defaults: name a
`position` or an inset of your own and it is yours.

It is not a divergence under the rule below, because `<screen>` has no CSS
counterpart whose defaults it could follow. `<body>` is the
nearest analogue and it is an ordinary box in a scrolling document, which is
the one thing a screen on a phone is not.

**An element that holds nothing closes itself.** `<image>`, `<input>`,
`<icon>`, `<path>` and `<router-view>` take no children, so `<input type="text">` is
complete as written and there is no `</input>` for it to be missing. The slash
is still legal and is what `examples/` uses. Writing a closing tag for one is an
error that says so: *"`<input>` holds nothing, so it has no closing tag; delete
`</input>`"*.

`<image src="assets/logo.png">`: `src` resolves **relative to the .rux file**
(not the working directory), and `:src` binds an expression. With no CSS size it
lays out at the file's intrinsic pixel size; a `width`/`height` scales it to fit,
and one side alone keeps the picture's proportions. `alt` describes it to the
accessibility tree. Formats: PNG, JPEG, GIF, WebP, and SVG. A missing file logs to stderr and paints nothing.

**SVG**: told from its bytes, not its name, so a `data:` URL or a
server's answer works too. Its size is its `width` and `height`, or its
`viewBox`; it is drawn as vectors (`vello_svg`), so it stays sharp at any
size, in an `<image>` and in `background-image`, where Tailwind's form styles
put their checkmarks. Like a browser's `<img>`, it is a picture: its
`currentColor` is black, not the colour around it, and nothing in it can be
styled from outside. An SVG as `mask-image` is not supported (a mask needs
pixels), and a bitmap embedded inside an SVG is not drawn.

**From the network**: `src="https://…"` (or `http:`), and the same
in `background-image: url(…)`. The window does not wait: the box lays out with
no size until the bytes come, as a browser's does, then takes the picture's
size and paints it. Fetched on a thread with `ureq` (rustls, its own root
certificates) on the desktop and Android, and by the browser's `fetch` on the
web. Redirects are followed; a body over 32 MB is refused, and so is a picture
over the size limit below. At most 6 fetches run at once, the one asked for
last first (what is on screen now), and the rest wait their turn. An
Android release asks for `INTERNET` when a document or stylesheet names an
`http:` or `https:` address, and for nothing otherwise.

**What is kept, and how much.** Every picture used to be kept for the life of
the process, so a map panned for 40 s grew to 635 MB and never gave it back.
Now each store has a limit, and past it the entries used longest ago go:

| Store | Limit | What happens past it |
|---|---|---|
| Decoded pictures (the painter's) | 128 MB on the desktop, 64 MB on Android and the web | dropped unless the last frame drew it; decoded again when it comes back into view |
| Bytes from the network | 32 MB | fetched again (or read from disk) when asked for again |
| On disk, between runs | 100 MB | the files read longest ago are removed, down to 90 MB |

A failed fetch is kept, so a missing picture is asked for once. The disk copy
is in the system's cache folder for the app's id (`%LOCALAPPDATA%\<id>\cache\images`,
`~/Library/Caches/<id>/images`, `$XDG_CACHE_HOME/<id>/images`) or Android's
cache directory, which the system may empty. It follows `Cache-Control`:
`no-store`, `no-cache` and `max-age=0` are not kept, `max-age` says for how
long, and an answer that says nothing is kept 7 days. There is no
revalidation (`ETag`): a picture that changes at the same URL shows the old
one until it runs out. The web keeps nothing on disk itself; the browser's
cache does.

**`srcset` and `sizes`**, as in HTML: `srcset="logo.png 1x,
logo@2x.png 2x"` shows the candidate nearest above the screen's density (the
window's scale factor), or the densest when none is enough; widths
(`s.png 400w, l.png 1600w`) are read against the slot `sizes` gives
(`(max-width: 600px) 100vw, 300px`), the whole viewport without it. `src` is
what shows when `srcset` is absent. Picked when the tree is built, so a
resize that crosses no `@media` boundary, or a move to a screen of another
density, keeps the first pick until the next rebuild.

**`loading="lazy"`**: a network picture is fetched once its box
comes within 1250 px of the window (Chromium's distance on a fast connection),
asked for by the painter when it stops leaving that box out, so it costs no
pass of its own. Until then the box has no size and `@load` waits. Give a lazy
image a size, or the page moves when it arrives. A file on the disk is read
at load either way; `eager`, the default, starts the fetch at load.

**`data:` URLs**: a picture written into the document,
`src="data:image/png;base64,…"`, or percent-encoded without `;base64`, and the
same in `url(…)`. Read as a file is, at load, with nothing fetched.

**`@load` and `@error`**: once per `src`, when the picture is
there (`event.width`, `event.height`: its own size in pixels) or cannot be
(`event.message`). A file on the disk fires at the first frame, one from the
network when it comes, and a new `:src` fires again.
```rux
<image :src="avatarUrl" @load="ready = true" @error="avatarUrl = `assets/placeholder.png`" />
```

### `<icon>`: one of Tabler's icons
A name becomes a drawing, at the size you ask for.
```rux
<icon name="search" size="1em" />
<icon name="heart" variant="filled" size="32px" />
```
Rux bundles [Tabler](https://tabler.io/icons): 5,148 outline icons and 1,054
filled, MIT licensed. Nothing is downloaded and nothing is generated by the
author. The data ships with the tool, and a build embeds only the names a
project mentions.

**`size` is an attribute rather than CSS**, and that is forced rather than
preferred. The artwork is drawn on a 24-unit grid and has to be scaled to the
size asked for, which the element can only do if it knows that size while it is
building the node, before any stylesheet is resolved. It defaults to `16px`,
and `1em` is what puts an icon on the same footing as the text beside it.
`alt` describes an icon to the accessibility tree; without it the icon is
decoration and left out.

**Paint is CSS and inherits**, so an icon takes its colour from the text around
it with nothing written per icon. `color` written on the icon itself (a class,
a `style=`) recolours it, and `fill`, `stroke` and `stroke-width` override
both, so `stroke: #f38ba8` recolours the lines and `fill` paints inside an
outline icon. The stroke scales with the drawing, so one weight stays right at
every size.

**Solid and outline are different artwork, not a render mode**, and cannot be
derived from one another. Roughly four icons in five are outline only, which is
why `outline` is the default and why `variant="filled"` on a name that has none
draws nothing rather than quietly falling back.

**Paint is per path as well as per variant.** Around ninety outline icons carry
a path that is solid, or filled with no stroke: the dot on the head in
`accessible`, the slice in `percentage-25`. Those overrides survive into the
drawing, because without them the dot renders as a ring.

**`rux check` tells the three mistakes apart**, because all three draw nothing
and a gap in a row does not say which one you made:

```text
app.rux:4: error: there is no icon called `hart`
app.rux:5: error: `abacus` has no filled artwork, and variant="filled" does not fall back
app.rux:6: error: <icon> needs a `name`
```

A bound `:name` is not checked, since it is not known until the app runs. That
is also the one case a build cannot shake down, so it embeds every icon and
says why.

**Some icons morph into one another**, because paint and geometry are both CSS
here and `transition: d` already interpolates two paths that share a command
sequence:

```css
icon { transition: d 200ms ease-in-out; }
```

A bound `:name` that swaps `chevron-down` for `chevron-up` then animates rather
than jumps. **It is not general**, and should not be planned around: two icons
morph only when their artwork happens to be built the same way. The pairs known
to work are `chevron-down`/`chevron-up`, `chevron-right`/`chevron-left`,
`arrow-right`/`arrow-left` and `maximize`/`minimize`. Everything else swaps.

### `<path>`: vector geometry
A leaf that draws Bézier geometry, so a Rux app is not limited to boxes and
images.
```rux
<path class="wave" d="M 0 60 C 40 0, 80 120, 120 60" />
```
```css
.wave { stroke: #89b4fa; stroke-width: 4px; stroke-linecap: round; fill: none; }
```
**`d` is the full SVG path grammar**: `M L H V C S Q T A Z`, absolute or
relative, in the element's own coordinates. Path data pasted from a design tool
works, arcs included. `:d` binds an expression, which is what a chart drawn from
a signal uses.

**Geometry is an attribute and paint is CSS**, and the split is the design
rather than an accident. Paint belongs in the cascade because that is where
every other appearance in Rux is written, so `fill` gets `:hover`, `:class`,
`:enter-from` and `transition` for nothing. Geometry belongs in an attribute
because a data-driven path is computed per row, and the cascade is the wrong
place for a value that changes with the data.

| Property | |
|---|---|
| `fill` | the colour inside. Defaults to **opaque black**, as SVG does, so a path with geometry and no paint still draws. `fill: none` turns it off |
| `fill-rule` | `nonzero` (default) or `evenodd`, for a path that overlaps itself |
| `stroke` | the outline colour. Defaults to **none** |
| `stroke-width` | px. A width of `0` draws no outline, the way a zero-width border is no border |
| `stroke-linecap` | `butt` (default), `round`, `square` |
| `stroke-linejoin` | `miter` (default), `round`, `bevel` |
| `stroke-dasharray` | `none` (default, a solid line) or lengths for a dash, a gap, a dash and so on, repeated: `4 4`, `6px, 2px`. An odd count repeats as an even one would, up to eight lengths are kept, and a negative length or all zeros is a solid line. With `stroke-linecap: round` a `0` dash is a dot |
| `stroke-dashoffset` | px: how far along the pattern the line starts |

The fill is painted first and the stroke over it, which is SVG's order and the
one that looks right: a stroke is a border on the shape and belongs over its own
fill.

**With no CSS size a path lays out at the size of its own geometry**, so pasting
path data and seeing it needs no box to be written. Naming a `width` does not
rescale the drawing, it changes the box the drawing sits in; scaling is
`transform`, which every other element already uses for the same thing. There is
no `viewBox`: it is a second coordinate system to learn, and it can be added
later without breaking anything, which is not true in the other direction.

**Shapes morph.** `transition: d` animates the geometry itself, and the rule is
the one every other animatable value follows: **two paths with the same sequence
of commands interpolate, and anything else jumps**. That is why the parser
normalises everything to moves, cubics and closes, straight lines included: a
square written with four sides and a circle written with four arcs have the same
sequence, so one becomes the other. Nothing is resampled and no correspondence
is guessed, because guessing produces a fold as often as a morph, and writing
two shapes with matching commands is the discipline every morphing tool already
imposes. `fill`, `stroke` and `stroke-width` animate as the ordinary colours and
lengths they are.

`alt=` describes the drawing to the accessibility tree. **Without it a path is
treated as decoration** and left out, which is right far more often than
announcing an unnamed graphic.

Malformed path data keeps whatever parsed before the problem, which is what SVG
itself specifies and what shows an author where the typo is. An empty box shows
nothing at all.

Driven in `examples/chart.rux` and `examples/morph.rux`.

### `<audio>`: a sound, and its controls
```rux
<audio src="sounds/song.mp3" controls @ended="next()" />
```
The sound is read as `loadSound` reads one (see Sounds in the script
reference): a path from the project, built into a release, or a picked
`File`'s `url`, in WAV, MP3, AAC, FLAC or Ogg Vorbis (and anything a browser
plays, in a browser). `:src` binds an expression; a new value is a new sound,
from its start.

**Without `controls` it is nothing on screen**, as in a browser: no box, and
the sound still plays. **With `controls`** Rux draws them: play/pause, the
time (`1:05 / 3:40`), a seek bar to tap or drag, and mute, Tabler's icons in
the element's `color` and the bar in its `accent-color`. 300 by 40 unless CSS
says otherwise, and laid out as a flex row, so `gap` and `padding` on the
element space them. To the accessibility tree they are a group of a button, a
slider and a button.

| Attribute | |
|---|---|
| `controls` | draw the controls |
| `autoplay` | play once loaded, **only when `muted` or once the person has pressed something in the app** |
| `loop` | start again at the end, with no `@ended` |
| `muted` | the volume at nothing; the mute button turns it back on |
| `preload` | `none` reads nothing until the first play; `auto` and `metadata` (the default) read at once |

All but `preload` have a bound form (`:muted="quiet"`).

**`autoplay` follows the browser's rule on every platform.** A browser plays a
sound by itself only when it is muted, or after the person has used the page;
a desktop app that plays and the same app's web build that does not would be
the worse surprise, so Rux has the one rule everywhere. An `autoplay` that
waits says so, and does not start later on its own: the first tap is the
place to play it.

**In Edge and Brave a muted `autoplay` waits too.** Chromium lets muted
media play by itself only when it is a video: audio waits for a press
however quiet it is, so there the muted case plays nothing and the console
says the browser refused it. On the desktop and Android it plays at once,
and on Android a muted sound holds no audio focus, so it never pauses the
person's music.

**Events**: `@play` and `@pause` as it starts and stops, whatever started it
(its controls, `play()`, `autoplay`, a script); `@ended` after the `@pause` at
its end (not with `loop`); `@timeupdate` about four times a second while it
plays and on a seek, each with `event.currentTime` and `event.duration`
(`none` when not known); `@error` when it could not be loaded, with
`event.kind` (`"io"`, `"unsupported"`, `"decode"`) and `event.message`.
`query("audio")[0].play()` and `.pause()` reach it from a handler, as
`focus()` reaches an input.

A sound of unknown length has no end Rux can see, so it only pauses there.
What is written between `<audio>` and `</audio>` is never shown, as a
browser shows it only when it has no audio at all, and Rux says so.
`@loadedmetadata` fires once it is loaded, with `event.duration`.

### `<video>`: a video, and its controls
```rux
<video src="clips/intro.mp4" poster="clips/intro.png" controls />
```
`<audio>` with a picture: the same attributes (`src`, `controls`,
`autoplay`, `loop`, `muted`, `preload`), the same events, and the same reach
from script, plus `poster`, and `playsinline`, which is accepted and is what
Rux always does. `@loadedmetadata` gives `event.videoWidth` and
`event.videoHeight`.

**Sized as a browser sizes one**: by its picture when CSS gives no size, the
other side by the picture's shape when CSS gives one, 300 by 150 until the
picture's size is known. The picture is fitted by `object-fit` and
`object-position`, **`contain` unless set**, as a browser's own stylesheet
has it, so a video in a box of another shape is letterboxed on the box's
`background`. `poster` shows until the first play or seek; without one, the
first frame does. With `controls`, the `<audio>` controls lie in a dark band
along the bottom of the picture, in white, with a fullscreen button at the
end. **While it plays the band goes** three seconds after the pointer last
moved over the picture, pressed it, or a key reached one of its buttons, and
any of those bring it back; paused, it stays.

**Fullscreen** fills the screen with the video on black, letterboxed, over
everything on the page, and the window goes borderless across the monitor;
the button again, Escape, or Android's Back leave it, before any `@key` sees
the key. On Android the box covers the activity, which is the whole screen
already, and the system bars stay.

**Windows, Android and the web.** On Windows the picture is decoded by Media
Foundation, on the GPU where there is one: H.264 always, and VP9, HEVC and
AV1 when their store extensions are installed. On Android by the phone's
`MediaCodec`, in hardware where it has it, sound included. In a browser the browser
plays it, in whatever formats it plays, through a `<video>` of its own that
is never put in the page, and each frame its picture is copied onto the
canvas on the GPU. Anywhere else, or a format the machine has no decoder
for, `@error` fires with `kind` `"unsupported"` and the poster stays.

**Its sound plays, and the picture keeps to it.** The sound is decoded by
the same Media Foundation (AAC in an MP4, Opus or Vorbis in a WebM, whatever
the machine plays) and mixed with every other sound the app plays; `muted`,
the mute button and `volume` reach it. Each picture is shown when the sound
reaches it in what the speakers play, not in what has been mixed (on the dev
machine the output held about 40 ms), so lips and words stay together. A
sound the machine cannot decode leaves the video playing silent, with a
warning on the console; a video with no sound keeps time by the clock.
Taken away (the app put in the background, another app taking the sound,
the output unplugged), the sound pauses and the picture with it.

A picture the decoder delivers too late to be on time is passed over, as
every player does, so a slow machine shows fewer frames rather than falling
behind. A 1080p60 H.264 file with its sound passes over 0 to 3 frames in
300 on the dev machine. **Scrolled out of sight**, a video plays on, its
sound too, and its pictures stop being drawn until it is back.

### `<canvas>`: what the app's Rust draws on the GPU

```rux
<canvas :surface="view" label="A beating heart" class="organ" />
```
A box whose picture is a `rux::gpu::Surface` a native export returned
(Mava's MS-035; the script side is "Drawing with the GPU" in `07-script`). It
is a `<video>` without a decoder: the same texture road. One texture per
element in each window, `Rgba8Unorm` with an `Rgba8UnormSrgb` view and the
usage a renderer needs (`RENDER_ATTACHMENT`, `TEXTURE_BINDING`, `COPY_SRC`),
registered with vello (`register_texture`) on the window's own device, and
drawn by the painter as an `<image>` whose `src` is `rux-canvas:` and the
element's key (`rux_layout::CANVAS_FRAME`, one `is_frame` test beside the
video's). So the box clips, scrolls, rounds (the element clips its picture
to its radius), fades and layers as an image does, with no copy through the
CPU. `wgpu` is the version vello builds on (29.0.4 in `Cargo.lock`), so a
renderer on the same version shares the device.

`crates/rux-shell/src/canvas.rs` keeps the textures. Before each scene
(`prepare`, beside `video::upload`) every canvas the layout shows is drawn if a
frame is wanted: the first, a new size or scale (a new texture and a new
`Frame::target`), `Next::Again` from the last frame, or a `request_frame`
from any thread (it wakes the windows as a video's frame does). After the
scene (`after_scene`, which shares the painter's drawn set with the videos) a
box that was not drawn keeps what it wants and gets one frame as it comes
back; one the layout stops showing keeps its texture for 30 seconds, so
scrolling in and out is not a remake, then lets go. A panic in `draw` is
caught, the console says so once, and the surface draws no more. A panic in a browser
build cannot be caught (it is built with `panic = "abort"`) and ends the page. A
canvas in a remote view is not served (see the roadmap). In a browser a
`request_frame` from another thread has no event loop to wake, so it is drawn
when something else redraws the window: call it from a handler, and keep
asking with `Next::Again` for anything that must keep moving.

**What it costs** (release build, Windows, display scale 1.5, `RUX_PROFILE=1`,
probe `rux-harness/canvas-perf`, a surface that only clears itself, so the
app's own drawing is not in these figures): a page with a still canvas or none
used 0% CPU over 10 seconds idle. A page with one animating canvas, 300 by 150
or 630 by 700 (about 945 by 1050 physical pixels), held 60 frames a second in
both and used 16.6 to 16.7% of one core in both. Each 16.7 ms frame spent about
15.5 to 16 ms in the `gpu` phase, which is the wait for the display; layout
plus scene took about 0.1 ms. The working set went from 192 MB to 214 MB with
the small canvas and 248 MB with the large one. The probe cannot say what the
copy of the texture into vello's atlas costs on the GPU, because the frame is
held to the display's rate. A renderer that does real work (SVF) is the app's
cost, and an animating canvas makes the whole window redraw each frame, as any
animation does. A page with no canvas pays nothing for the element: `prepare`
returns before it reads the layout.

### Layout: **use `display: flex`**
> Docs 01–04 describe an inline/block-by-role model. Rux does not have one:
> the rules below are what applies.

- **Everything defaults to `display: block`.** Block containers make children fill.
- **Use `display: flex` for layout.** Flex cross-axis defaults to **`stretch`**,
  as in CSS: a child of a flex column fills its width, and a child of a row its
  height. A button or a badge that should hug says `align-self: flex-start`, or
  its parent says `align-items`.
- **Hug means `fit-content`**: a box with no `width` is clamped to its parent's
  inner width, so it can't burst out of a narrower parent. An explicit `width` (or
  `flex-shrink: 0`) is your call and *will* overflow, so clip it with `overflow: hidden`.
- `display: grid` works. `grid-template-columns` and `-rows` take lengths,
  percentages, `fr`, `auto`, `min-content`, `max-content`, `fit-content()`,
  `minmax()`, `repeat()` (a count, `auto-fill` or `auto-fit`) and `[line names]`;
  `grid-template-areas` names areas, and `grid-template` is the shorthand for
  all three. An item is placed by line, `span`, line name (`full-start`,
  `col 2`, `span col`) or area (`grid-area: main`).
- Two `<text>` siblings **stack**, as two paragraphs do. A `<text>` *inside* a
  `<text>` shares its line: see [Elements](#elements).
- **Lengths are logical pixels.** Layout and taps run in logical space and the
  scene is scaled to the display's DPI, so `16px` is the same physical size on a
  1x and a 2x screen.
- **`direction` runs a layout right to left.** `dir="rtl"` on an element (or
  `direction: rtl` in a rule, which wins over the attribute) is inherited by
  everything inside it. A flex row then starts from the right, grid columns
  count from the right, a block's children start on the right, and a text's
  lines start at its right edge, which is where `text-align: start` puts them;
  `text-align: left` and `right` stay the sides they name. Text of both
  directions in one paragraph is ordered by the Unicode bidirectional
  algorithm, against the paragraph's direction. `dir="auto"` leaves a text to
  its first letter with a direction, which is also what a text field does. The
  default is `ltr`, as in CSS: a text that starts with an Arabic or Hebrew
  letter in a left-to-right page is a left-to-right paragraph with right-to-left
  words in it, and needs `dir="rtl"` or `dir="auto"` to be a right-to-left one.
  The logical properties, `margin-inline-start` and `-end`, `margin-inline`,
  the same for `padding` and `inset`, and their `block` counterparts (always
  top and bottom), name a side by the direction, so one stylesheet serves both.
  A right-to-left scroller opens at its right end, its scrollbar thumb starts at
  the right, and the wheel, a finger, the arrow keys and the thumb all move it
  the way they move the content on screen. A text field follows what is typed
  into it (`dir="auto"`) unless `dir` or `direction` reaches it, in which case
  an empty one keeps its caret on that side; Left and Right step through
  right-to-left words the way they are drawn, as a browser's field does. A run
  of a sentence with a `dir` of its own (`dir` on a nested `<text>`, or
  `direction` in a rule) is set apart from the words around it, as HTML sets
  apart an inline element with `dir` (`unicode-bidi: isolate`): it is ordered
  in its own direction, `auto` taking its first letter's, and counts as one
  neutral piece to the sentence. That is what keeps `User <text
  dir="auto">{{ name }}</text> 5 replies` reading "5 replies" after a Hebrew
  name, where without it the 5 joins the name's right-to-left order. A run
  that only inherits a direction is not set apart.


### Where Rux differs from CSS

**Rux's CSS behaves the way real CSS does, defaults included, unless a
divergence is genuinely necessary.** An author arrives knowing CSS, and every
place Rux answers differently is something they learn by being surprised in the
window. So this list is short on purpose, and each entry says why it exists.

| Difference | Why |
|---|---|
| No `display: inline` or `inline-block`: two `<text>` siblings stack, and a line holds only words, nested `<text>`, `<image>` and `<path>` | inline flow is built for text (a `<text>` inside a `<text>`), not for boxes with their own layout |

Defaults are CSS's: `display` is `block`, `flex: 1` means `1 1 0%`, a flex
container's `align-items` is `stretch`, and `box-sizing` is `content-box`, so
`width: 100px` with `padding: 20px` is 140px wide. `<input>` and `<button>` are
`border-box` unless written otherwise, as browsers' own sheets make their
controls, and the root is the window's size whatever its padding. The examples
open with `* { box-sizing: border-box; }`, the reset web authors write.


### Honored CSS

The complete list, generated from the runtime so it cannot drift, is
[/reference/css-properties/](/reference/css-properties/): every property and
pseudo-class honored, its keywords, whether it animates, and what is known and
not built yet. What follows is how each behaves, kept by hand.

```
display (block|flex|grid|inline|none; inline-flex is flex, inline-grid grid,
                       inline-block, flow-root and -webkit-box block, as Rux has
                       no inline level for a box; any other value (contents,
                       table) warns and is block)
flex-direction, justify-content, align-items, gap, row-gap, column-gap
align-self, justify-self, justify-items, align-content
flex-grow, flex-shrink, flex-basis, flex-wrap, flex (shorthand), flex-flow (shorthand)
grid-template-columns, grid-template-rows   (repeat(), [names], minmax(), fit-content())
grid-template-areas, grid-template, grid-area
grid-column, grid-column-start, grid-column-end
grid-row, grid-row-start, grid-row-end   (1 / 3, span 2, -1, a line or area name)
grid-auto-flow, grid-auto-rows, grid-auto-columns
transform (translate/scale/rotate; visual only; hit regions aren't transformed)
transform-origin (keywords in either order, lengths, %; the default is the centre)
translate, rotate, scale (the properties: applied in that order, then `transform`,
                       as in CSS; a 3D value is read for its 2D part)
                      (a translation in % of the box's own size, Tailwind's
                       -translate-x-1/2, is read in the `translate` property and
                       in a translate() that leads a transform list; after a
                       rotate or scale it warns)
place-items, place-content, place-self (align then justify; one value is both)
position (static|relative|sticky|absolute|fixed), top, right, bottom, left
inset (1–4 values, as margin)
inset-inline, inset-inline-start, inset-inline-end,
inset-block, inset-block-start, inset-block-end   (logical: see `direction`)
z-index (auto|<integer>), isolation (auto|isolate)
will-change (a hint; naming transform, opacity, filter and the like makes the
                       box a stacking context, as in CSS)
anchor-name, position-anchor, anchor() in top/right/bottom/left, anchor-size() in width/height
position-try, position-try-fallbacks (flip-block, flip-inline, flip-start, @position-try names),
position-try-order
aspect-ratio
box-sizing (content-box, the default as in CSS, or border-box; <input> and
                       <button> are border-box unless it is written)
width, height, min-width, max-width, min-height, max-height
padding, padding-top, padding-right, padding-bottom, padding-left
margin, margin-top, margin-right, margin-bottom, margin-left
                       (each shorthand takes 1–4 values; a side written `auto`
                       takes the free space, as in CSS: `margin: 0 auto`
                       centres a box, `margin-left: auto` pushes it to the end
                       of a flex row)
border, border-width, border-color, border-style (and each side's -width and
                       -style; none, hidden, solid, dashed, dotted, double,
                       groove, ridge, inset, outset; with no style a border is
                       none and has no width, as in CSS; border-color takes
                       1–4 colours)
border-top, border-right, border-bottom, border-left
border-top-color, border-right-color, border-bottom-color, border-left-color
                      (a border whose sides differ is drawn side by side; the
                       per-side colours do not animate, `border-color` does)
border-top-width, border-right-width, border-bottom-width, border-left-width
border-top-style, border-right-style, border-bottom-style, border-left-style
background, background-color, background-image, opacity
  (colour, linear-/radial-gradient, or url(…) image; a comma list of layers, the
   first on top, the colour under them all; clipped to the corners. A gradient
   mixes in the space it names, `in oklab` and srgb, srgb-linear, oklch, lab,
   lch, hsl and hwb, with `longer`/`increasing`/`decreasing hue`; sRGB when it
   names none, as CSS does for ordinary colours)
background-size, background-position, background-position-x,
background-position-y, background-repeat,
background-clip, background-origin, background-attachment
                      (background-clip: text, Tailwind's bg-clip-text, draws the
                       background through the glyphs of a <text>, spread over
                       its box as it would have been, and not on the box; with
                       `color: transparent` that is gradient text)
                      (as CSS: cover, contain, lengths, % and auto; one to four
                       position values, `right 10px bottom 20px` included;
                       repeat, no-repeat, repeat-x/-y, space, round; border-,
                       padding- and content-box; scroll, fixed, local. A url()
                       image is its natural size, tiled from the padding box's
                       top left, as in CSS; cover-sized is `background-size:
                       cover`. Not yet: gradient stop positions in px, which
                       are placed as if they had none)
box-shadow (a comma list, the first on top; `inset` drawn inside the border, over
                       the background; an outer one is drawn only outside the
                       border box; no colour is currentColor; one corner
                       radius, the largest, for an outer shadow's blur)
outline, outline-width, outline-style, outline-color, outline-offset
  (none | solid | auto; drawn outside the border box, over the content, following
   border-radius; the colour defaults to the element's color; see below)
transition (property duration easing delay, comma-separated; see below)
animation, animation-name, animation-duration, animation-timing-function,
animation-delay, animation-iteration-count, animation-direction,
animation-fill-mode, animation-play-state, and @keyframes (see below)
transition-property, transition-duration, transition-timing-function,
transition-delay, transition-behavior
                      (lists, one transition per property, the others repeated
                       to match, as in CSS; transition-behavior is read and set
                       aside)
border-radius (1–4 diagonal shorthand; px/rem/em, and % against the box)
border-top-left-radius, border-top-right-radius
border-bottom-right-radius, border-bottom-left-radius
color, font-size, font-weight, font-family, font-style (italic), text-align
font (shorthand: `italic 600 1rem/1.5 Inter, sans-serif`; what is left out is
                       `normal`, as in CSS; system fonts are not read)
letter-spacing, word-spacing, line-height
white-space (normal|nowrap|pre|pre-wrap|pre-line)
tab-size (a number of spaces, 8 by default as in CSS, or a
                       length; the tab stops of a tab kept by pre or
                       pre-wrap. A tab runs to the next multiple of that
                       width from the start of the line, as in CSS, so
                       columns of tabs line up in any font; a stop less than half
                       a `0` away is passed over for the next; inherited)
resize (none|both|horizontal|vertical, and block and inline as
                       vertical and horizontal; on a scroller, as CSS has it
                       on a box whose overflow is not visible, which in Rux is
                       auto or scroll, not hidden. A grip in the corner drags
                       the box bigger or smaller with a mouse, the size kept
                       until the window closes. A textarea is `both` unless it
                       says, as in a browser. Not on Android, where a finger
                       does not resize and a phone's browser draws no grip)
text-wrap, text-wrap-mode, text-wrap-style (nowrap and wrap set whether lines
                       wrap, over white-space; balance evens out the lines,
                       as many as wrapping makes, set where text-align puts
                       them in a box that keeps its width (justify is left as
                       wrapped); pretty and stable wrap as wrap does; inherited)
vertical-align (baseline|middle|text-top|text-bottom; an <image> or <path> in a <text>)
direction (ltr|rtl; inherited, and set by the `dir` attribute too)
color-scheme (normal | light | dark | light dark; inherited; which side of
                       `light-dark()` a colour takes)
visibility (visible | hidden | collapse; inherited; a hidden box keeps its place,
                       draws nothing and takes no tap or focus, and a child can
                       be `visible` inside it; `collapse` is `hidden`)
margin-inline, margin-inline-start, margin-inline-end,
margin-block, margin-block-start, margin-block-end,
padding-inline, padding-inline-start, padding-inline-end,
padding-block, padding-block-start, padding-block-end   (logical)
text-shadow (a comma list of `x y blur? colour?`, the first on top; inherited;
                       no colour is the text's own; a blur is a real Gaussian,
                       drawn apart around the text, as filter: blur() is)
text-decoration, text-decoration-line (underline / overline / line-through; the
                       longhand wins where both are set)  (color: any CSS colour, see below)
text-decoration-color, text-decoration-style, text-decoration-thickness,
text-underline-offset (solid, double, dotted, dashed, wavy; no colour is the
                       text's; the shorthand takes all four in any order; not
                       inherited, but a run of a sentence takes its sentence's)
text-transform (uppercase, lowercase, capitalize; inherited; a letter whose
                       other case is not one letter, `ß` to `SS`, stays as
                       written, so carets and selections keep their places)
text-indent (a length or a %, with `hanging` and `each-line`; inherited)
user-select (none and auto are what Rux does already: text outside a field
                       cannot be selected yet, and a field's always can, as in
                       a browser; text and all warn)
line-clamp (a number of lines or none; the last kept ends in `…` and the text
                       is as tall as the lines kept. `-webkit-line-clamp` beside
                       `display: -webkit-box`, Tailwind's line-clamp-N, is read
                       too, and alone does nothing, as in a browser. On a <text>;
                       not yet for a sentence with runs)
text-overflow (clip, ellipsis: a line too long for a box that clips, with
                       `white-space: nowrap`, ends in `…`; a field being edited
                       shows all of it; not yet for a sentence with runs)
font-variant, font-variant-caps, font-variant-numeric, font-variant-ligatures,
font-variant-position, font-variant-east-asian, font-feature-settings,
font-variation-settings, font-stretch, font-width
                      (the font's own OpenType features and width axis, all
                       inherited; a font without the feature draws the text as
                       it is: small capitals are not made up, as a browser does)
caret-color (auto or a colour; inherited)
mix-blend-mode (every CSS mode: multiply, screen, overlay, darken, lighten,
                       color-dodge, color-burn, hard-light, soft-light, difference,
                       exclusion, hue, saturation, color, luminosity; the box and
                       its subtree blend as one layer, a stacking context, as in CSS)
clip-path (inset() with `round`, xywh(), rect(), circle() and ellipse() with
                       `at` and closest-side/farthest-side, polygon() and path()
                       with evenodd, and a box: margin-box, border-box (the
                       default), padding-box, content-box; the box, its shadow,
                       outline and subtree are all cut. Not yet: taps are not
                       cut, so a tap in a clipped-away corner still lands, and
                       url() to an SVG clipPath, which Rux does not have)
mask, mask-image, mask-mode (a gradient or url() over the border box; alpha,
                       or luminance; the box and its subtree show only where the
                       mask does, and nothing outside the box. Not yet:
                       mask-size, -position and -repeat: an image covers the
                       box, as background-image does)
filter, backdrop-filter (blur(), brightness(), contrast(), drop-shadow(),
                       grayscale(), hue-rotate(), invert(), opacity(), saturate(),
                       sepia(), in any order; a stacking context and a containing
                       block, as in CSS. The box and its subtree, or what is behind
                       the box, are drawn apart and run through the GPU; a
                       drop-shadow with no colour is currentColor. Not yet: url()
                       to an SVG filter)
overflow, overflow-x, overflow-y     (hidden|clip = clip; auto|scroll = scroll;
                                      each axis on its own; `overflow: x y`.
                                      A flex or grid item that clips or
                                      scrolls has an automatic minimum size
                                      of 0, as in CSS, so an ellipsised
                                      title shrinks beside a fixed column.
                                      `clip` gets it too, where CSS keeps the
                                      content's width: Rux has one clip)
overscroll-behavior, overscroll-behavior-x, overscroll-behavior-y
                       (auto | contain | none; contain and none alike)
scroll-behavior (auto | smooth: a scroll a script's `scrollIntoView()` or Tab
                       moving focus asks for glides there over 300ms; a wheel,
                       a finger and a fling never do, and one of them stops a
                       glide on the same scroller, as in CSS)
columns, column-count, column-width, column-fill, column-rule,
column-rule-width, column-rule-style, column-rule-color
                       (as in CSS: the count, the width or both
                       decide how many columns the box's width holds,
                       column-gap goes between them (`normal` is 1em), and
                       the children are set one after another down them, a
                       column ending where the next child would pass the
                       height that evens them out, or the box's own height
                       with `column-fill: auto`. The box is as tall as its
                       tallest column. A child is never split across two
                       columns, where CSS may break inside one, and a column
                       in a column is fitted to the outer box's width. The
                       rule is drawn down the middle of each gap in use, solid
                       whatever its style, which warns. Not yet: column-span)
scroll-snap-type, scroll-snap-align, scroll-snap-stop, scroll-padding,
scroll-padding-top, scroll-padding-right, scroll-padding-bottom,
scroll-padding-left, scroll-margin, scroll-margin-top, scroll-margin-right,
scroll-margin-bottom, scroll-margin-left (and the -block and -inline forms)
                       (as in CSS: a scroller with `x`, `y` or
                       `both` comes to rest with a box's start, centre or end
                       at the same place in its view, inset by scroll-padding
                       and grown by the box's scroll-margin. A finger lifted,
                       a fling (on the box nearest where it would have
                       stopped, gliding there instead of coasting), the wheel
                       after 150ms still, and `scrollIntoView()` (on the
                       nearest point that shows the whole element) all snap.
                       `mandatory` always does; `proximity`, the default, only
                       within 30% of the view. `scroll-snap-stop: always` is
                       not flung past. Not yet: dragging a scrollbar, the
                       keyboard, and staying on the same box when the layout
                       changes under it)
pointer-events (auto | none; inherited: a pointer goes through the box to what
                       is under it, `:hover` and `:active` do not take it, and a
                       `for=` label does not focus from it; the keyboard still
                       reaches it, and a text field under `none` is not
                       focused by a press)
object-fit, object-position (on `<image>`: fill, contain, cover, none,
                       scale-down; the picture is drawn in the content box,
                       inside the image's padding, and cut to it)
scrollbar-width (auto | thin | none), scrollbar-color (thumb track | auto)
content-visibility (visible | auto | hidden: a box off screen skips its contents,
                       clips them and is a stacking context and a containing
                       block), contain-intrinsic-size, contain-intrinsic-width,
                       contain-intrinsic-height, contain-intrinsic-inline-size,
                       contain-intrinsic-block-size (the size a skipped box
                       takes; `auto <length>` is that until it has been drawn,
                       then the size it was drawn at)
accent-color (a colour; a switch's track when on, a slider's fill and thumb,
                       an <audio> control's bar; see Inputs)
appearance (none | auto; `none` strips a checkbox, radio or switch down to a box
                       that still matches `:checked`; see Inputs)
content (on ::before and ::after only: strings, joined, and attr(name); `""` is an
                       empty box, `none` makes nothing; see Selection & clipboard)
overflow-wrap (break-word), word-wrap (the legacy alias for it), word-break (break-all)
cursor (every CSS keyword, on any box, inherited; `url()` skipped for the
                       keyword after it; `auto` is the arrow, also over text)
touch-action (auto | none | pan-x | pan-y; who wins between a @drag and a
                       scroller, settled at the drag threshold; touch only)
fill, fill-rule, stroke, stroke-width, stroke-linecap, stroke-linejoin,
stroke-dasharray, stroke-dashoffset
  (<path> only; see above)
```
**Percentages need a box, and most of these are resolved before there is one.**
`width`, `height`, `min`/`max-*` and the insets become a length that layout
resolves, so `width: 50%` works. So do `padding`, `margin` and `gap`/
`row-gap`/`column-gap`: their percentage is carried to the layout, a side
resolving against the containing block's **width** (the top and bottom too, as
in CSS) and a gap against the box's own content size on its axis. The border
widths, `font-size`, `letter-spacing` and `word-spacing` are resolved to plain
pixels during the cascade, where there is no box yet, so a percentage on one of
those is **ignored and says so**. An animated `padding`, `margin` or `gap`
walks the pixel value, so a side written as a percentage does not animate.

**A border needs a style, as in CSS.** `border-style` is `none` until one is
written, and a side whose style is `none` (or `hidden`) has no width, so
`border: 2px red` draws nothing and takes no room. A border given a width or a
colour and no style anywhere is said, quoting the declaration. A style with no
width is `medium`, 3px, and
`thin`, `medium` and `thick` are 1, 3 and 5px.

Every style is drawn. `dashed` is dashes three widths long with gaps as
long, and `dotted` round dots a width across, two widths apart; both follow
the corners when all four sides match. `double` is two lines a third of the
width each. `groove`, `ridge`, `inset` and `outset` are shaded from the
colour, a third darker on the side in shade; CSS leaves the shades to the
browser, and browsers differ. Every style follows `border-radius`; on a rounded
corner the shade changes on the diagonal, as it does in browsers.

**A border may differ per side.** `border-bottom: 2px solid #89b4fa` draws under
the box and nowhere else, which is the underlined-field shape most forms want.

Uniform borders are drawn as one stroke, which is what follows the corner
radius. Uneven ones are drawn as four filled edges, so where two different
non-zero widths meet the corner is square rather than mitred diagonally. That
difference is only visible on a box that sets two adjacent sides to different
widths.

**`border-radius` is the exception, and takes a percentage.** It is the one of
these that layout never reads: only paint does, and paint knows the box. So
`border-radius: 50%` is resolved against the laid-out box and a square comes out
a circle. It works on the corner longhands too, and a longhand in px after a
shorthand in `%` replaces that corner in both units.

A percentage is of the width across and of the height down, as in CSS, so `50%`
on a 160x60 box is an ellipse with radii 80 and 30. `border-radius: 10px / 20px`
and a longhand with two values (`border-top-left-radius: 30px 10px`) give each
corner its own horizontal and vertical radius. Not yet drawn exactly: a blurred
outer `box-shadow` on an elliptical corner uses the shorter radius (one with no
blur follows the corner), and `transition` of `border-radius` moves the
horizontal radii only.

`border-radius: 9999px` still works and still means "as round as it goes", since
a radius larger than the box is clamped to it. That is what the runtime itself
uses to draw a radio button.

**Selectors:** tag, `.class`, `#id`, attribute selectors, compounds, and all four
combinators: descendant (`.a .b`), child (`.a > .b`), next-sibling (`.a + .b`),
subsequent-sibling (`.a ~ .b`). The pseudo-elements are `::before`, `::after` and
`::selection` (all under Selection & clipboard), `::placeholder` (an
input's placeholder, which honours `color` and `opacity` only) and
`::file-selector-button` (a file input's button, under Field attributes and
events).

**Attribute selectors** are CSS's: `[type]`, `[type=checkbox]`,
`[class~=word]`, `[lang|=en]`, `[placeholder^=Sea]`, `[placeholder$=…]`,
`[placeholder*=…]`, with `i` for a case-blind match (`[type=TEXT i]`); `[role=…]`
matches case-insensitively. A bound
attribute is matched by its current value and restyles when it changes, so
`button[disabled]` follows `:disabled="busy"`; `false` and `null` leave it off,
as binding does in the DOM. A sibling seen through `+` or `~` is matched by what
it was written with, not its bound attributes. Rux elements take a fixed set of
attributes plus, as in HTML, any `data-*` and `aria-*`, written or bound
(`:data-state="state"`), so Tailwind's `data-[state=open]:` variants work.
Those names are the author's: nothing reads them but selectors, except
`aria-label`, which names the element for assistive technology as `label`
does. A selector for any other attribute an element cannot carry matches
nothing.

**Pseudo-classes:** `:hover`, `:focus`, `:focus-visible`, `:active`, `:checked`, `:current` (a
link whose `to` names the path you are on), `:dragging` (the elements carrying
what is being dragged) and `:drag-over` (the drop target the pointer is over; both
under Drag and drop in [Script](./07-script.md)), `:disabled` / `:enabled` (an
`<input>` or `<button>` with or without `disabled`; a plain box is neither, as in
CSS), `:valid` / `:invalid`, `:user-valid` / `:user-invalid` and `:required` /
`:optional` (an input's checks, under [Forms](#forms)), and `:enter-from` / `:leave-to`
(the two sides of an enter/leave swap, below). They stack
(`.btn:hover:active`), count as class-level specificity, and work anywhere in a
chain, `.card:hover .title` recolours the title while the pointer is over the
card. `:hover`/`:active` hold for the whole chain under the pointer, as in CSS;
`:active` is press-to-release and drops if you drag off the element; `:focus`
matches the focused element itself (a field, a select or a `@tap` box), not its
ancestors; `:focus-visible` matches it when the focus should show, which is
browsers' rule: a text field always, anything else only when the keyboard put
focus there. Driven in `examples/pseudo.rux`.

**Where an element sits, and what it is not:** `:first-child`,
`:last-child`, `:only-child`, `:nth-child(an+b)` and `:nth-last-child(an+b)`
(`odd`, `even`, `3`, `2n+1`, `-n+3`), and `:not(a, b)`. The place is counted
among the elements drawn there, from 1, so a row an `r-if` leaves out does not
count and a list restyles as rows come and go. **Counting from the end means
counting first**: a parent whose rules use `:last-child` and its kind evaluates
each `r-if` chain and each `r-for` collection once before building its
children, then again as it builds them, so the cost is paid only where such a
rule is written. A `<boundary>` is counted as what it shows: its children, or
its `<fallback>`'s once it has failed (`count_rendered` finds it by the same
key the build does). The build that finds a boundary failing has already
counted its siblings, so it flags it (`rux_style::take_counts_stale`) and the
runtime builds once more. The children of a `<boundary>` and the content of a
`<slot>` start from the siblings built before them, so they count their place
among them. A row held on screen while it animates out is not counted, so
for the length of a leave transition `:last-child` is the last of the rows
staying. `:not()` takes compound selectors (`.done`, `button:disabled`) and
counts as specific as the most specific of them, as in CSS. Not yet:
`:nth-child(… of S)` and a combinator inside `:not()` (`:not(.a .b)`); each
never matches, with a warning. A rule that reads a place stops a list from
reusing its built rows, as `+` and `~` already do. `query()` answers all of
them from the tree as built.

**Nesting**, as CSS has it: a rule inside a rule is read against
its parent, `&` standing for the parent (`.card { &:hover { … } }`), a selector
without one a descendant of it (`.card { .title { … } }`, `> .row` a child), and
a `@media` or `@supports` inside a rule holds declarations that are the rule's
own. A parent list of more than one selector stands in as `:is()`, which is
what CSS defines `&` to mean.

**`:is()`, `:where()` and `:root`.** `:is(a, b)` matches any of its
selectors, combinators included, so `.x:is(.group:hover *)` styles `.x` while
an ancestor `.group` is hovered, and counts as specific as its most specific
argument. `:where()` matches the same and adds nothing. Both are forgiving, as
in CSS: an argument that does not parse is dropped, not the rule. `:root` is the
screen's own element, so a theme's variables set there reach everything. So is
the type selector `html`, weighing as a type (so `:root` beats it), which is
where Tailwind's preflight puts its font and `line-height`. `body` matches
nothing. `:host`
matches nothing and says nothing, as in a document's sheet. Class and id names
read CSS escapes (`.md\:flex`, `.py-1\.5`, `.\31 0`), and a vendor's own
pseudo-element (`::-webkit-scrollbar`) passes quietly, as it does in every
other engine.

**`:dir(rtl)` and `:dir(ltr)`.** The direction the `dir` attribute
gives an element, its own or its nearest ancestor's, and `ltr` where none
says, which is what Tailwind's `rtl:` and `ltr:` variants compile to
(`:where(:dir(rtl), [dir="rtl"], [dir="rtl"] *)`). The attribute and not the
`direction` property, as in CSS. **Differs from CSS:** `dir="auto"` counts as
saying nothing, where a browser reads the text inside for its first strong
letter. `::rtl` and `:rtl` are not CSS, and their warning names `:dir()`.

**CSS-wide keywords.** `inherit`, `initial`, `unset`, `revert` and
`revert-layer` read as no declaration at all: a property that inherits takes
its parent's value, one that does not takes Rux's default, which is what
`initial` and `revert` come to with no user-agent sheet beyond the defaults.
Two answers are not CSS's and warn once: `initial` on an inheriting property
gives the parent's value, and `inherit` on a non-inheriting one gives the
default. A `-webkit-` or `-moz-` spelling of a property Rux honors is that
property (`-webkit-backdrop-filter`); another vendor's own property passes
quietly, except `-webkit-line-clamp` and `-webkit-box-orient`, whose effect
would be visible.

**The focus ring is an `outline`.** The default stylesheet is
`:focus-visible { outline: auto }`, as every browser's is, so the ring is
restyled and removed with ordinary CSS:

```css
.send:focus-visible { outline: 2px solid #f9e2af; outline-offset: 2px; }
.tab:focus-visible  { outline: none; background: #313244; }
.card               { outline-color: #f38ba8; }   /* recolours the ring only */
```

An author's `outline-style` (or the `outline` shorthand) on the focused element
replaces the ring; `outline-color`, `outline-width` or `outline-offset` alone
adjust it. `auto` is 2px in the ring's own blue, a little round even on a
square box. `outline` works on any element, focused or not, and takes no room
in the layout. It is painted over the element's content, outside the element's
own `overflow` clip and inside every ancestor's, so an outline on a row in a
scrolled list is clipped by the list, as in a browser. Its style is a border's:
`dashed`, `dotted`, `double` and the 3D styles are drawn as they are for
`border`.

Any *other* pseudo-class or pseudo-element (`:has()`, `:focus-within`,
`::first-line`, `::first-letter`) **never matches**, and says so once on stderr:
a rule that cannot be honored fails closed rather than applying unconditionally.

**Transitions:** `transition` walks a property to its new value instead of
jumping to it, whatever moved it: a signal, a `:class`, or a pseudo-class.
```css
.card { transition: background-color 200ms ease-out, transform 200ms ease-out; }
.card:hover { background: #45475a; transform: translateY(-4px); }

.panel { height: 0; opacity: 0; transition: all 250ms ease-in-out 50ms; }
.panel.open { height: 60px; opacity: 1; }
```
Each entry is a property, a duration, an easing and a delay, in any order after
the property. As in CSS the **first** time is the duration and the second is the
delay, `all` stands for every animatable property, and a bare `transition: 200ms`
means `all 200ms`. Easings: `linear`, `ease` (the default), `ease-in`,
`ease-out`, `ease-in-out`, `cubic-bezier(x1, y1, x2, y2)`, `steps(n)` with
`jump-start` (or `start`), `jump-end` (or `end`, the default), `jump-both` or
`jump-none`, and `step-start` and `step-end`. `linear()` with stops is not
read: the declaration is skipped and says so.

**Animatable:** `opacity`, `background-color`, `color`, `border-color`,
`border-width`, `border-radius`, `width`, `height`, `padding`, `margin`, `gap`,
`font-size`, `transform`, the insets (`top`/`right`/`bottom`/`left`, which
animate together), `box-shadow`, `outline-color`, `text-decoration-color`,
`filter`, `backdrop-filter` and `z-index`, and on a `<path>`: `fill`, `stroke`,
`stroke-width` and `d`, the geometry itself. `translate`, `rotate` and `scale`
animate with `transform`, and `outline` with `outline-color`. A shadow list is walked shadow by
shadow, the shorter padded with clear ones, so a hover that adds a shadow
fades it in; an inset shadow against an outer one jumps, as in CSS. A filter
list is walked step by step, padded with steps that change nothing; a step of
another kind in the same place jumps, and `hue-rotate()` passes through a
little grey on its way round. Naming anything else warns and lists what is animatable,
rather than leaving you with an element that silently never moves. A longhand of
an animatable shorthand (`padding-left`) is pointed at the shorthand: the four
sides animate as a unit.

Three limits, all of them deliberate:
- **A value that has no midpoint jumps.** `10px` → `50%` needs a layout to
  resolve, and a colour becoming a gradient has no halfway. Same-unit lengths
  interpolate; anything else lands at once.
- **Enter and leave are opt-in.** Unmarked, a node still arrives at its
  authored style and a node the build stops reaching is simply gone. Add
  `r-transition` to animate the way in and out; see below.
- **`transition` does not inherit**, exactly as in CSS. A parent's `color`
  change does not animate a child's text; put the transition on the element
  whose style is moving.

An app with no transitions running is still fully event-driven: it sleeps
waiting for real events and renders nothing. Frames are scheduled only while
something is actually in flight, and stop the frame it lands. Driven in
`examples/transition.rux`.

**Keyframe animation:** `@keyframes` and `animation`, as CSS has
them, so Tailwind's `animate-spin`, `animate-ping` and `animate-pulse` run.
```css
@keyframes spin { to { transform: rotate(360deg); } }
.spinner { animation: spin 1s linear infinite; }

@keyframes slide-in { from { opacity: 0; transform: translateX(-12px); } }
.toast { animation: slide-in 300ms ease-out both; }
```
An animation starts when its box first appears and keeps running while the
box keeps the name; a new name starts it again. A keyframe that leaves a
property out leaves it to the box, so `to` alone runs from the box's own
value. The easing runs from each keyframe to the next, the animation's or the
keyframe's own `animation-timing-function`. Each keyframe is worked out
against the box, so `var()`, `em` and `currentcolor` in it mean what they mean
on the box. A transform is walked function by function, so `rotate(0)` to
`rotate(360deg)` turns all the way round though the two are the same matrix;
lists whose functions differ walk their matrices. The keyframes animate the
properties `transition` can, listed above; any other in a keyframe warns and is left
as the box has it. An animation overrides a transition of the same property,
as in CSS, and `prefers-reduced-motion` stills it the way it stills a
transition: over before it starts. Not yet: `animation-composition`, scroll
timelines.

**Keeping what an `r-if` closes:** `r-keep` beside `r-if`, `r-elif` or
`r-else`.
```html
<styles r-if="tab == &quot;styles&quot;" r-keep />
```
The component instances inside stay while the branch is closed, with their
state, and are not mounted or unmounted as it closes and opens. Their effects
and computeds keep running. Nothing of them is laid out or drawn, and their
props are not evaluated until the branch opens, when what is unchanged in
their lists and nested components is taken as it was and the rest is built.
They are unmounted when what holds the `r-if` goes. A plain element has no
state to keep. It does nothing beside `r-for`, and says so.

**Enter and leave:** `r-transition` on an element with `r-if` (or on a keyed
`r-for` row) says that its arrival and departure are animated. What the two
sides look like is CSS, on `:enter-from` and `:leave-to`; how long the swap
lasts is the element's own `transition`.
```rux
<view class="panel" r-if="open" r-transition>…</view>
```
```css
.panel { opacity: 1; transform: translateY(0px);
         transition: opacity 300ms ease-out, transform 300ms ease-out; }
.panel:enter-from { opacity: 0; transform: translateY(-16px); }
.panel:leave-to   { opacity: 0; transform: translateY(-16px); }
```
The two sides are ordinary rules and the walk between them is the same
machinery a `:hover` uses. `:enter-from` is worn for one frame and dropped by
the next, which is what turns an arrival into an ordinary style change;
`:leave-to` is held from the moment the swap opens until it commits.

While a swap is pending **both branches are really there**: laid out, styled,
and still updating. That is why the condition changing back mid-swap reverses
the swap instead of stacking a second one, and why a departing component's
`unmounted` fires when the swap **commits** rather than when it starts. A
cancelled swap never fired one.

### `position`, and which box an out-of-flow one is measured against

All five of `static`, `relative`, `sticky`, `absolute` and `fixed` mean what CSS
says.

**`static` is the default and is the only value that is not a containing block.**
That is the rule that gives the other three their meaning: an `absolute` box is
measured against its nearest ancestor that is *not* static, so a wrapper with no
`position` of its own is passed straight over, and `position: relative` on the
box you actually mean is what claims it. Its `inset` is ignored, which is the
whole difference between `static` and `relative`.

**`fixed` is against the window**, whatever it is written inside, and it is
outside every scroller, so it does not move when one scrolls. A fixed box with
no inset named lands in the window's top-left corner and warns, since that is a
legal answer to what was written and never what was meant. A sticky box with no
inset warns for the same reason: it has no edge to stick to and will never
move.

**A `transform` makes a containing block**, whatever the box's own `position`
says, and for `fixed` descendants as well as absolute ones. This is CSS's rule
and the reason `position: fixed` stops being fixed inside a transformed parent.
It is not an oddity to work around: a transform moves the whole subtree, so
there is no way to hold a descendant still against the window while its ancestor
slides. A `filter`, a `backdrop-filter` and a `content-visibility` other than
`visible` do the same, as in CSS. `will-change` does not.

**`sticky` is in flow, and its insets are thresholds rather than offsets.** The
box sits where it was laid out until its scroller's edge reaches the threshold,
then rides that edge, and stops again when its own parent runs out from under
it. Inside a scroller the parent to stop at is the scroller's **content** box,
not the part of it on screen, which is itself sliding.

**Two sticky boxes never interact.** A list of sections looks as though an
arriving heading shoves the one at the top out of the way; neither can see the
other. Each is clamped to its own section, and one section's bottom edge is
exactly where the next section's heading begins, so "clamped to the end of my
section" and "pushed by the next heading" describe the same pixel. The
consequence is worth knowing before writing one: headings that are flat siblings
of the rows, with no box around each group, are all clamped to the scroller
instead, so they pin at the same edge and pile up on each other. The wrapper per
section is what makes the hand-over happen: a heading rides the top until the
next section arrives and pushes it off, rather than sitting over the wrong
rows. With no scroller above it, the window is what it sticks to.

Nothing else moves while it travels: a sticky box keeps its original space the
whole time, so its siblings do not reflow. It is resolved at paint time, because
it is a question about the scroll offset and the layout does not know one, and
its hit region and metrics move with it. A sticky box paints **over** the
in-flow content around it, as every positioned box does: see `z-index` below.

**An out-of-flow box that names no inset keeps its static position**, which is
where it would have sat in its parent's flow, so it stays with its parent rather
than travelling to a containing block. That is what `:leave-to { position:
absolute }` relies on, and it is why a departing element needs no coordinates.

The containing block is the ancestor's **padding box**, so padding on it does not
push an out-of-flow child inwards.

**Whether a departing element keeps its place is yours to say.** Left alone it
stays in the flow until the swap commits, so nothing below it moves while it is
still on screen. Giving `:leave-to` a `position: absolute` hands its space over
at the *start* of the swap instead, which is what a page swap wants, since the
arriving page should take that space rather than queue below it. A box taken out
of the flow and naming no inset keeps the place it would have had, so it needs
no coordinates and no wrapper to be measured against.

On a list, `r-transition` needs `r-key` on the same element and says so if it
is missing: without a key there is nothing to hold a departing row by, and a
removal and a reorder are the same picture. A row that leaves from the middle
of a list animates out **where it was**, not at the end.

**Driving a swap yourself:** `:r-transition="expr"` hands progress to the
author instead of the clock. The expression is re-read every build and yields
0 to 1: reaching 1 commits the swap and returning to 0 abandons it. That is
what binds a swap to a finger, and it is why both branches have to be live: a
swap that can change its mind cannot be a snapshot of a departed tree.
```rux
<view class="card" r-if="card" :r-transition="dismiss" @drag="onDrag(event)">…</view>
```
```rux
if event.phase == "start" { card = false; dismiss = 0; }
else if event.phase == "move" { dismiss = event.totalX / 240; }
else if dismiss > 0.45 { dismiss = 1; }        // commit
else { card = true; dismiss = none; }          // and settle back
```
Yielding **`none` hands the swap back to the clock**, which runs the rest of
the declared duration from wherever the drag let go. That is how a released
finger settles instead of snapping. Under a bound driver the declared duration
does not set the pace; it still says which properties take part, and it takes
over again on the handover.

The condition is yours throughout. Abandoning a swap does not put it back:
the release handler that decides to abandon is the same one that restores the
condition, so what is on screen and what the signal says never disagree.

**Route transitions** are the same feature again: `r-transition` on the
`<router>` animates a navigation, holding the page being left on screen beside
the page being entered.
```rux
<router r-transition>
  <route path="/" view="home-page" />
  <route path="/crew/:id" view="crew-detail" />
</router>
```
```css
.page:enter-from { opacity: 0; transform: translateX(28px); }
.page:leave-to   { opacity: 0; transform: translateX(-28px); }
```
The identity is **which route matched, not which path**. Two paths matching the
same route (`/crew/grace` and `/crew/kim`) are one page showing different data,
so they update in place rather than crossing over, the same way a router reuses
a component. The outgoing page's `unmounted` runs when the transition
**commits**, so a navigation that reverses mid-swap never fires one.

Driven in `examples/enter-leave.rux` and `examples/router.rux`.

**Computed values:** `computed name = expr;` in `<script>` declares derived
state, written once and readable anywhere a signal is:
```rux
let qty = signal(2);
let price = signal(12);
computed subtotal = qty * price;
computed total = subtotal + subtotal / 10;   // may read the one above it
```
A computed *is* a signal: the line is rewritten to a plain `let`, so `{{ total }}`
tracks it like any other, and it re-evaluates when what it reads changes. Only a
real change propagates, so a computed landing on the same answer patches nothing.

Refreshing is **one pass in declaration order**, so a computed may read
computeds declared above it and not below. That is a deliberate limit rather
than a fixpoint loop, which would turn a circular typo into a hang.

**Effects:** `effect { … }` runs statements when what they read changes, **and
once on load**, so an effect can establish something rather than only react to a
later edit:
```rux
effect {
  status = if total > 100 { "over budget" } else { "ok" };
}
```
An effect subscribes to what it actually read on its last run, so a signal it
never touched does not wake it, and a conditional branch changes what it
watches.

**An effect is never woken by its own writes.** A signal it only writes
(`pick = 0`) is not among what it listens to, so a handler changing `pick`
does not wake it. A signal it reads and also writes stays: the effect is not
woken by its own write, but is by anyone else's. One that drains a list it
reads (`let batch = inbox; inbox = [];`) hears every push. Effects that feed
*each other* still cycle; that is stopped after 8 rounds and reported in the
overlay rather than hung on.

A component declares its own `computed` and `effect` lines too, one set per
instance (see [Script](./07-script.md)). Driven in `examples/computed.rux`.

**The index, and filtering rows:** `r-for="(item, i) in items"`
binds the row's index too, an `int` from 0, as a script's `for (item, i) in items`
does. An `r-if` on the same element is read once a row, with both in scope,
and leaves out the rows it is false for; the index still counts every row of
the collection. This is Vue 2's order, not Vue 3's (which reads `v-if` before
the loop, where the item does not exist yet). `r-elif`, `r-else` and `r-show`
beside `r-for` still do nothing and warn.
```html
<view r-for="(item, i) in navItems" r-if="i != navItems.length - 1"> … </view>
```

**`r-if` on a component's root** hides the component: an empty box with
`display: none` stands in its place, taking no space. The instance stays, with
its state and hooks, and nothing inside the root is built. A selector that
counts siblings still counts that box.

**Keyed lists:** `r-key` on the same element as `r-for` says what a row *is*,
rather than where it sits:
```html
<view r-for="item in items" r-key="item.id"> … </view>
```
The key is evaluated once per row with that row's loop variable in scope.
Duplicate keys warn (two rows claiming one identity is worse than none), and so
does an `r-key` on an element with no `r-for`.

**Without `r-key`, a row is identified by its position**, as Vue patches an
unkeyed list in place. An input in row two is not the input in row three, so
focusing one puts a caret in that row alone. Position is not
identity, though: remove the first item and the second row's text field, with
its caret and anything half typed, now belongs to what was the third item. So
an unkeyed `r-for` whose rows hold state of their own warns, naming what it
found: an `<input>`, an `r-model`, a `<video>` or `<audio>`, or a component
holding any of those. A list of plain text does not warn, since position
identifies it well enough. The positional identity is not the row's key:
reconciling and row reuse still treat the list as unkeyed.

**A key is what makes an input inside a list work at all.** An `r-model` is
stored **as written**, so every row of a list carries the same one, and an
identity taken from it alone cannot tell two rows apart. Everything that
addresses an input is now `(model, row key)`: the caret and selection, `:focus`
matching, and the value the shell reads and writes.

The value is read and written **in the row's own scope**, using the loop
variables captured where the input was built, so a model may mention the loop
variable:
```html
<input r-for="item in items" r-key="item.id"
       r-model="items[item.at.trunc()].note" />
```
Writing goes through an assignment rather than setting a scope variable, so an
`r-model` that is a path (`user.name`, `items[0].note`) writes through to the
real target, in or out of a list.

**The loop variable writes through, too.** `r-model="item.name"` inside
`r-for="item in items"` writes `items[2].name`, the real row, and so does a
checkbox's `item.done` and a slider's value. `item` is a copy of its row, so
the write is routed to the row's place. Each row carries its place in its list as a hidden
local (`_rux_at_item = "items[2]"`, see `rux_style::model_target`), a list
nested in a row is placed through that row, and a computed collection
(`items.filter(…)`) has no place, so its rows still cannot be written to.
Under test in `crates/rux-runtime/tests/list_rows.rs`.

Two consequences worth knowing. Numbers are f64, so an index needs `trunc()`.
And the caret follows its row across a reorder with nothing to remap, because
the identity *is* the row; tapping a button to reorder still moves keyboard
focus to that button, as any tap on a button does.

**A keyed row slides when it moves.** A row of a keyed `r-for` whose
`transition` names `transform` is drawn travelling from where it was to where
the list has put it, whenever the tree changes and it lands somewhere else: a
button that moves it, a sort, a filter, a drag. Nothing is declared but the
key and the transition, so `transition: transform 150ms ease` on the row is the
whole feature. The row opts in itself: `transition: all` does not (it would
make every row beside an animating box slide). A row is matched by its key
across the whole document, so one moved to another list slides too; a key that
appears twice is left out, since there is no telling which moved. A window
resized under the list is not the list moving, and neither is a scroll. The row
is laid out in its new place and drawn away from it
(`LayoutState::set_nudges`), so its hit region follows it and nothing around it
reflows. Rows entering and leaving are `r-transition`'s, not this.

**Still keyed by model alone:** `type="select"`. A `<select>` inside an `r-for`
has the same ambiguity inputs had. Driven in `examples/keyed-list.rux`.

**A document's rules reach its components.** A `<style>` block styles its own
markup *and* the components the document uses, so a look is written once at the
top instead of imported into every component file:

```xml
<!-- app.rux -->
<style>
  .chip { padding: 0.75rem; border-radius: 8px; background: #a6e3a1; }
</style>
```
```xml
<!-- components/chip.rux: no <style> at all, and still green -->
<template><view class="chip"><text>{{ label }}</text></view></template>
```

A component's own rules are applied **after** the ones it inherits, so it wins a
tie without needing a more specific selector, which is CSS's own order.

`<style scoped>` opts out, and means the same thing from either side:

- On a **component**: "I own my appearance." Nothing from outside styles it.
- On a **document**: "my rules stay in my markup." They reach no component.

If a component and its caller happen to use the same class name and isolation
is wanted, that is what `scoped` is for.

**Custom properties** defined on the document are readable as `var(--brand)`
inside a component, because variables inherit down the tree rather than being
matched by a selector.

**External stylesheets:** `<style src="…">` pulls in one or more `.css` files,
so a palette can be shared instead of pasted into every document:
```html
<style src="palette.css, cards.css">
  .app { background: var(--bg); }   /* the document's own rules, as before */
</style>
```
Paths are relative to the **file that names them**, the same rule as `use`
imports and `<image src>`, so a component's include is relative to the
component. Comma-separated, in the order written.

Included sheets cascade **before** the `<style>` body, so a rule in the
document beats a rule of the same specificity in the include. That is what
makes including a palette useful: you pull one in to override part of it, and
needing `!important` to do so would mean the include had been layered on top
instead of underneath.

A stylesheet that is not there **fails the load**, like a missing component,
and the overlay names the path. A document that quietly renders unstyled reads
as a layout bug, which is a much longer walk back to a typo. Editing an
included `.css` hot-reloads the window, same as editing the `.rux`.

The playground is the exception: it has source text and no file, so there is
nothing for a path to be relative to and nothing to read. An include there is
ignored, with a warning saying exactly that. Driven in
`examples/shared-style.rux`, which shares `examples/palette.css`.

**Tailwind's directives in a `<style>` block**, as Vite does it. A file's `<style>` that uses `@apply`, `@reference`, `@utility`, `@variant`,
`@custom-variant`, `@theme`, `@source`, `@plugin`, `@config` or `@tailwind` is
handed to the `tailwindcss` CLI on PATH, run in the file's folder, and the CSS
it writes back is used in the block's place, after the includes. A block with
none never reaches the CLI.
```html
<style scoped>
  @reference "../assets/app.css";
  .bar { @apply px-4 bg-green-500 hover:bg-green-700; }
</style>
```
- **Cached** in `.rux-build/tailwind/<hash>.css` under the project root,
  hashed over the block's text and the contents of the files it names by a
  relative path (`@reference`, `@import`, `@plugin`, `@config`). A file those
  import in turn, and the CLI's version, are not in the hash: editing one keeps
  the old result until the block or the named file changes.
- **Carried by `rux build`** and by `rux run --device`'s hot reload, which
  compile every block on the machine and send the cache files with the
  documents. The app finds them under the same path through its embedded
  source, so a phone or a browser never runs Tailwind.
- **A failure fails the load**, as a missing stylesheet does: Tailwind's
  message (`Cannot apply unknown utility class `bg-gren-500``) on the line
  of the class it names, and a missing CLI on the line of the first
  directive.
- **Lines inside a compiled block are lost.** A warning from its CSS names the
  file and no line, since the rules Rux reads are the CLI's layout of them.
- **The playground and a document loaded from source** compile nothing: the
  directive warns, and says to move the rule into Tailwind's input file.

**Custom properties + `var()`:** `--name: value` declarations **inherit** down the
tree (like `color`), so a palette declared once is readable anywhere below:
```css
.app        { --brand: #89b4fa; --radius: 10px; }
.btn        { background: var(--brand); border-radius: var(--radius); }
.app.light  { --brand: #1e66f5; }   /* same sheet, different values */
```
Substitution happens after the cascade *and* inline styles merge, so `var()` works
in every property, in `style=` and in `:style`. Supported: fallbacks
(`var(--x, 12px)`, including fallbacks with their own parens), variables defined
in terms of other variables, and overriding a variable on any element to retheme
its subtree. A cycle terminates rather than hanging.

An **undefined** variable with no fallback makes the declaration invalid, so it is
dropped (as in CSS) and warned about once. Driven in `examples/theme.rux`, which
swaps a whole palette with one `:class`.

**`env()`: the strip of the display the device has already taken.**
```css
.bar  { padding-top: env(safe-area-inset-top); }      /* under a notch */
.dock { padding-bottom: env(safe-area-inset-bottom); } /* above a home indicator */
.app  { --gutter: env(safe-area-inset-left, 0px); }    /* a fallback, as in CSS */
```
Four names, `safe-area-inset-top`, `-right`, `-bottom` and `-left`, resolving to
a length. **On a desktop window every one of them is zero**, and zero is an
answer rather than a placeholder: a window that owns its whole surface has no
unsafe edges, so the same stylesheet is correct in both places and the phone
simply has more to avoid. **In a browser they are the browser's own**, which
are zero unless the page draws under the notch with `viewport-fit=cover`; the
page `rux build --target web` writes does.

It resolves wherever `var()` does, a custom property's own value included, so
`--gutter: env(safe-area-inset-bottom)` is the way to write it once. A fallback
covers a name Rux cannot answer, **not** a known name answering zero:
`env(safe-area-inset-top, 20px)` on a desktop is 0, not 20, which is what CSS
does and is the only reading that lets a fallback mean "you are somewhere that
has no such thing". An unknown name with no fallback makes the declaration
invalid and is warned about once, the same as an undefined variable.

`titlebar-area-x`, `-y`, `-width` and `-height` are the part of the title row
the window buttons leave free, and exist only in a window with
`[window] title-bar = "overlay"` (Windows and macOS). Anywhere else they are
undefined: a fallback is used, and with none the declaration is dropped with the
usual "not a length" warning, so write one. The other `env()` name in CSS
(`viewport-segment-*`) names a surface Rux does not have, so it is unknown here;
answering for it would be inventing a number rather than reporting one.

To see a non-zero inset on a desktop, see `rux run --preview` below.

**`@media` queries:** evaluated against the window's **logical** size.
```css
@media (max-width: 600px) { .row { flex-direction: column; } }
@media screen and (min-width: 400px) and (max-width: 600px) { … }
@media (max-width: 400px), (min-width: 1000px) { … }   /* alternatives */
@media (orientation: portrait) { … }
@media (prefers-color-scheme: dark) { .app { background: #11111b; } }
@media (prefers-reduced-motion: reduce) { … }
@media (min-resolution: 2dppx) { .logo { background-image: url(logo@2x.png); } }
```
Supported features: `min-`/`max-width`, `min-`/`max-height` (and the range
spelling, `(width >= 600px)`, `(400px <= width < 600px)`), `orientation`,
`resolution` (`dppx`, `x`, `dpi`, `dpcm`), `prefers-color-scheme`,
`prefers-reduced-motion`, `hover`, `any-hover`, `pointer` and `any-pointer`
(fine with hover on a desktop; coarse with none on Android, in a phone preview
and in a touch browser, so Tailwind's `hover:` utilities stay off a phone), the
`screen`/`all` types, `and` chains and comma alternatives. A block adds **no
specificity**: rules inside it cascade by ordinary source order, so a later
`@media` rule beats an earlier plain one, and `#id` still beats a `.class` in a
media block. Anything else (`not …`, `aspect-ratio`, `prefers-contrast`)
warns once and never applies.

**Cascade layers, `!important`, `@supports` and `@property`**, as in CSS. `@layer` blocks and `@layer a, b;` statements order the layers; a later
layer beats an earlier one before specificity is asked, and a rule in no layer
beats every layered one. `!important` beats every normal declaration and turns
the layer order round, so an important rule in the first layer wins. `@supports`
asks whether Rux honors the property, or with `selector()` the pseudo-class, and
takes `not`, `and` and `or`. `@property --x { initial-value: 0; inherits: false; }`
gives a custom property its starting value, and with `inherits: false` a child
starts again from it instead of taking its parent's. `@keyframes` and
`@position-try` are read (see Keyframe animation, above, and Anchor
positioning, below). Any other at-rule (`@container`, `@font-face`, `@import`,
`@page`, `@scope`, `@starting-style`) warns and does nothing. A rule nested
inside a rule is read: see Nesting, under the selectors.

**`orientation` and `resolution` are answered by the device**, and both were
driven on one: rotating a phone re-cascades live, and a Pixel 6 reports 2.625,
so `min-resolution: 2dppx` matches there and `3dppx` does not.

Resizing re-cascades **only when a query changes answer**: dragging a window
edge within a breakpoint costs nothing, and a document with no `@media` never
re-cascades at all. Driven in `examples/responsive.rux`.

**The two preference queries are asked of the operating system, not guessed.**
`prefers-color-scheme` comes from the window's own theme, which every platform
that has a notion of one answers, and a change made while the app is running
arrives as an event, so flipping the system between light and dark repaints
within a frame. `prefers-reduced-motion` is asked of Windows directly, since
winit exposes nothing for it, and of the browser's own media query on the web
(macOS, Linux and Android do not ask, and read "no preference"). It is re-read when the environment is next
rebuilt, which is at startup and on a resize: turning that setting off
mid-session is not noticed until then. A stylesheet that never mentions reduced
motion is stilled anyway, because honoring only the written query would leave
almost every app animating at someone who asked it not to.

`flex: 1` means `1 1 0%` (CSS's shorthand defaults), not `1 1 auto`.
`opacity` fades the node **and its subtree** as one layer.
`background`/`border` work on `<text>` nodes, not just containers.
**Units:** `px`, `%`, `rem` (=16px), `em`, the viewport units `vw`, `vh`,
`vmin`, `vmax`, `vi` and `vb` (with their `sv*`, `lv*` and `dv*` forms, which
are all one here: no browser chrome comes and goes over a Rux window), the
absolute `pt`, `pc`, `in`, `cm`, `mm` and `Q`, and the font units `ch`, `ex`,
`cap`, `ic`, `lh` and `rlh`. Rux cannot ask a font for the width of its `0` or
the height of its `x` at cascade time, so `ch` and `ex` are half an em, `cap`
0.7 em and `lh` 1.2 em, which is CSS's own answer when the font cannot be
asked.

A viewport unit in a size or an inset (`width`, `height`, their `min`/`max`,
`top`, `right`, `bottom`, `left`, `flex-basis`) is resolved by the layout
against the window every frame. Anywhere else (`padding: 2vw`,
`font-size: 4vmin`, `gap`, a `translate()`) it is put in pixels during the
cascade, and a document that does so is cascaded again when the window is
resized, as it is when a breakpoint is crossed.

**Maths:** `calc()`, `min()`, `max()`, `clamp()`, `round()` (with `nearest`,
`up`, `down` or `to-zero`), `mod()`, `rem()`, `abs()` and `sign()`, nested in
one another as deep as needed, in any property that takes a length or a
number, written out or arriving through `var()`. They are worked out in the
cascade: `padding: calc(1rem + 2px)`, `gap: calc(4px * 2)`,
`opacity: calc(var(--o) / 2)`, `font-size: clamp(1rem, 2.5vw, 2rem)` (a
percentage in `font-size` is of the inherited size, as in CSS), and
`width: clamp(100px, 20vw, 300px)`, whose viewport units are put in pixels and
cascaded again on a resize.

Maths with a **percentage** of the box it sits in, `width: calc(100% - 20px)`
or `top: calc(50% - 10px)`, is worked out by the layout once it knows that
box's size, in `width`, `height`, their `min-` and `max-`, the insets and
`flex-basis`. A parent sized by its content takes the size it comes to
without the percentage, and the child's percentage is of that, as in CSS, so
nothing shrinks round and round. Elsewhere (`padding: calc(10% + 2px)`) a
percentage in maths is not worked out yet: the declaration is ignored and
the warning says so. The layout engine, Taffy, resolves these itself through
a hook its stock tree answers with 0; Rux builds against a copy with that
hook opened up (`vendor/README.md`).

`em` is relative to the element's own resolved `font-size`, and on `font-size`
itself it is relative to the inherited one, which is what it means in CSS. It is
resolved in a pass before the properties are interpreted, the same way `var()`
is, so it works anywhere a length does.

`%` is honored only where the list above says so; it is not a unit every
box-model property takes.

`font-family` takes a CSS list (`font-family: "Inter", sans-serif`), and parley
parses it and does name-matching + fallback; the generic families (`serif`,
`sans-serif`, `monospace`, …) always resolve. Every list ends with the
system's symbol and emoji fonts (Segoe UI Emoji, Segoe UI Symbol and Cambria
Math on Windows; Apple Color Emoji and Apple Symbols, Noto Color Emoji, Noto
Sans Symbols 2 and DejaVu Sans elsewhere, whichever are installed), as a
browser falls back to them, so ✕ ▾ ▸ ⌫ draw where the chosen font has no such
glyph instead of a box. It **inherits**, like `color` and
`font-size`. **The text properties inherit, as in CSS**: `color`, `font-size`,
`font-family`, `font-weight`, `font-style`, `letter-spacing`, `word-spacing`,
`line-height`, `text-align`, `white-space` and `direction`, so `font-weight: 700`
on a card makes every text in it bold. A bare `line-height` (`1.5`) is
inherited as the number and multiplied by each text's own size; a length is
inherited as its pixels. A text field takes the weight, size and family around
it and keeps its own alignment.

A font is drawn from its **outlines**, as a browser draws it, even when it also
carries black-and-white bitmaps for small sizes (`EBLC`/`EBDT`, in Windows' Calibri
and Cambria). vello takes any font with a
bitmap strike down its emoji path and drops every glyph whose bitmap it cannot
read. Such a font is handed to vello with those two tables hidden.
Colour bitmaps (emoji) are drawn as they were.

Anything else is **parsed but not honored**, and never *silently*: the runtime
prints one line per unhonored property, once each. It says which of three things
happened, because they are not the same problem:

| You wrote | It says |
|---|---|
| `float: left` | ``CSS property `float` is real CSS that Rux does not honor yet, so it will have no effect`` |
| `paddding: 8px` | ``` `paddding` is not a CSS property Rux knows, so it will have no effect. Did you mean `padding`? ``` |
| `florble: 3` | ``` `florble` is not a CSS property Rux knows, so it will have no effect ``` |

The middle case is the one worth having: a typo is told apart from a feature
that is not built.

**An invalid value is thrown away before the cascade, as a browser throws it
away.** The declaration is dropped from its rule, or from `style` / `:style`,
so whatever an earlier rule said still applies (`grid-template-rows: minmax 1fr`
does not replace an earlier `grid-template-rows: 1fr 1fr`), and it warns:

| You wrote | It says |
|---|---|
| `grid-template-rows: minmax 1fr` | ``` `grid-template-rows: minmax 1fr` is not a value `grid-template-rows` takes, so this declaration is skipped and any earlier rule for `grid-template-rows` still applies. `minmax` is a function and takes its arguments in brackets, like `minmax(…)` ``` |
| `style="width: wide"` | ``` `width: wide` is not a value `width` takes, so this declaration is skipped … ``` |

lightningcss gives the verdict for the properties it has a parser for; the
rest (`touch-action`, `scrollbar-width`, `scroll-snap-type`, `column-count`,
`anchor-name` and the others in `crates/rux-style/src/validity.rs`) are checked
against their CSS grammar there. The grammar is CSS's, not Rux's: a valid
keyword Rux does nothing with is kept. A few valid values lightningcss cannot
parse (`inherit`, `text-shadow: none`, `anchor()`, `color-mix()`, a 3-value
`transform-origin`) are listed as valid there; they were found by running
every sheet in the test suites through it. Open-ended properties (`content`,
`font-feature-settings`, `will-change`) are not judged.

A value with `var()` or `env()` cannot be judged until it is substituted. If
it is invalid then, the property is left at its initial value, which is what
CSS does with a value invalid at computed-value time. The grid readers answer
that way too: a track list or placement is taken whole or not at all
(`minmax()` needs two arguments and a minimum that is not an `fr`), and one
Rux cannot use says so and leaves the initial value instead of an `auto`
standing in for the word it did not know.

Real CSS Rux has not built: `float`, `clear`, `order`, `writing-mode`,
`hyphens`, `hyphenate-character`, `perspective`, `perspective-origin` and
`column-span` (each warns as pending), `:has()`, `:focus-within`,
`::first-letter` and `::first-line`, `display: contents` and `table`, `contain`,
container queries (`@container`, `container-type`), `@font-face`, `@import`,
`position-area` and `anchor-center`, and the `aspect-ratio` and `prefers-contrast`
media features.

**CSS for things Rux has none of passes quietly:** the table
properties (`border-collapse`, `border-spacing`, `table-layout`,
`caption-side`, `empty-cells`), the list properties (`list-style` and its
longhands) and `::backdrop` (a modal dialog's or a fullscreen box's). They are
real, and there is nothing in Rux for them to act on, as there is nothing on a
page without a table for `border-collapse` to act on. Every reset sheet sets
them, Tailwind's among them. If Rux grows one of these things, its CSS is built
and is no longer quiet.

Colours accept `#hex` (3/6/8-digit), the full CSS named-colour list (`red`,
`rebeccapurple`, …), `transparent`, `currentColor`, and every CSS colour
function: `rgb()`, `hsl()`, `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`,
`color()` (`srgb`, `srgb-linear`, `display-p3`, `a98-rgb`, `prophoto-rgb`,
`rec2020`, `xyz`, `xyz-d50`, `xyz-d65`), `color-mix()` in any of those spaces
with any hue interpolation, and `light-dark()`. Both the comma form
(`hsl(120, 50%, 50%)`) and the space form (`hsl(120 50% 50% / .5)`) parse, and
so does `none` for a component. The named list matters because lightningcss
*minifies* hex to keywords (`#ff0000` → `red`), so without it a plain
`color: #ff0000` would fall back to the default.

The window is sRGB, so a colour outside it (a vivid `oklch()`, a `display-p3`
red) is brought inside the way CSS Color 4 tells a browser to: its chroma is
lowered at the same lightness and hue until what is left fits, so it stays
the colour it was asked to be, only less vivid. `currentColor` is the
element's own `color` (on `color` itself, the inherited one), and a border
with no colour of its own is drawn in it, as in CSS.

`light-dark(<light>, <dark>)` takes a side by the element's `color-scheme`,
which inherits: `light dark` follows the system's setting and is resolved
again when it changes, `dark` is always dark, and with no `color-scheme` at
all it is **light**, whatever the system says. That is CSS's rule: write
`:root`'s equivalent, `screen { color-scheme: light dark; }`, to opt in.

**The default colours are CSS's.** The window
is white and text is black, as a browser's page is. The root's `color-scheme`
picks both, as CSS's `Canvas` and `CanvasText`: `:root { color-scheme: dark; }`
is white text on `#121212`, Chrome's dark canvas, and `light dark` follows the
system. A root `background` colour is what the window shows behind and around
everything, as CSS propagates it to the canvas, and Rux's own dropdown and
selection toolbar are drawn in the root's scheme. The examples are designed
dark, so they say `:root { color-scheme: dark; }`.

### `z-index`, and what is drawn over what

Paint order is CSS's (CSS 2, appendix E), and so is what a tap finds, since the
topmost box is the one drawn last. Inside a **stacking context** the order is:
the context's own box, then boxes with a **negative** `z-index`, then the
**in-flow** content, then **positioned** boxes with `z-index: auto` or `0` in
document order, then the **positive** ones from lowest up. Equal values keep
document order.

A stacking context is drawn whole: nothing inside it can be sorted above or
below something outside it, however large its `z-index`. These make one:

- the root (the `<screen>`)
- a positioned box (anything but `static`) with a `z-index` other than `auto`
- a flex or grid item with a `z-index`, whatever its `position`
- `position: fixed` and `position: sticky`
- `opacity` below 1
- `transform`
- `filter`, `backdrop-filter`, `mix-blend-mode`, `clip-path` and `mask`
- `content-visibility` other than `visible`
- `isolation: isolate`, which does nothing else
- `will-change` naming a property that makes one of the above

`z-index` on a `static` box that is not a flex or grid item does nothing, as in
a browser.

Three consequences that surprise people, all of them CSS:

- **A positioned box is drawn over all the in-flow content of its context**, not
  only over its siblings. A `position: relative` card inside an ordinary wrapper
  is drawn over in-flow content that comes after the wrapper.
- **`position: fixed` is not automatically on top.** A fixed header with no
  `z-index` is covered by a positioned box later in the document. Give it
  `z-index: 1` (or more).
- **`z-index: -1` inside a positioned box with no `z-index` goes under that box's
  own background**, because the box is not a stacking context and the layer
  belongs to the one outside it. Give the box `z-index: 0` or `isolation:
  isolate` to keep the layer inside it.

A box drawn out of tree order is still clipped by every `overflow` box it sits
in, so a positioned row inside a scroller stays inside the scroller. Escaping an
ancestor's `overflow: hidden`, the dropdown inside a scrolling panel, is what
`position: fixed` is for, placed with anchor positioning (below) so it does not
have to be measured by hand.

**Tab order and the accessibility tree do not follow paint order.** They stay in
document order, whatever is drawn over what.

`transition: z-index` steps through the whole numbers between the two values, as
CSS does. A change to or from `auto` lands at once.

### Anchor positioning: a box placed against another

CSS anchor positioning, the way a dropdown, a tooltip or a popover is placed
against what opened it. One box is named, and another is placed against it:

```css
.more { anchor-name: --row-menu; }
.menu {
  position: fixed;
  position-anchor: --row-menu;
  top: anchor(bottom);
  left: anchor(left);
  width: anchor-size(width);
}
```

- **`anchor-name: --x`** names a box. Names are **document-wide**, so a menu
  component can anchor to a button anywhere on the screen. Rules still do not
  cascade into components; only the name is shared.
- **`position-anchor: --x`** is the anchor an `anchor()` naming none measures
  to, on an `absolute` or `fixed` box. On any other box `anchor()` means
  nothing, as in CSS.
- **`anchor(side)`** in `top`, `right`, `bottom` or `left` is a position on the
  anchor: `top`, `bottom`, `left`, `right`, `center` or a percentage along it.
  `top: anchor(bottom)` puts this box's top edge on the anchor's bottom edge;
  `bottom: anchor(top)` puts this box's bottom edge on the anchor's top edge.
  It can name its own anchor, `anchor(--other bottom)`, and carry a fallback,
  `anchor(bottom, 8px)`, used when there is no such anchor on screen. `top`
  and `bottom` take the vertical sides and `left` and `right` the horizontal
  ones; the other way round is said, and ignored.
- **`anchor-size(width)`** or `anchor-size(height)` in `width` or `height`
  makes the box as wide or as tall as its anchor. Both insets on one axis
  against one anchor (`left: anchor(left); right: anchor(right)`) size the
  box too.

**It is placed at paint time, against where the anchor is drawn**, the way
`sticky` is: scrolled, stuck and all. So a menu follows its button when the
panel under it scrolls, and a tap finds the menu where it is drawn. Its size is
the layout's, found in a second layout pass once the anchor has one, so text
inside it wraps at the right width. A `transform` on the anchor is ignored, as
in a browser: what counts is where its box was laid out.

**`fixed` is what escapes the clip.** An `absolute` anchored box is still cut by
the `overflow` boxes it sits in, as CSS says; a `fixed` one is outside all of
them, which is how a dropdown gets out of a scrolling panel.

**When there is no anchor**, because nothing has the name or the box that has
it is hidden (`r-show="false"`, `display: none`, an `r-if` that is false),
each `anchor()` uses its fallback, or without one that inset is left where the
layout put it. The runtime says so once per name: ``` `--x` names nothing on
screen ```.

**When the anchor is scrolled out of view**, entirely clipped away, the
anchored box is not drawn and cannot be tapped. That is CSS's default
`position-visibility: anchors-visible`: a menu does not float on alone after
its button has left the panel.

**Two boxes with one name**: the later one in the document is the anchor, as in
CSS. A list whose every row has a menu button gives each row its own name,
and the menu the open row's:

```rux
<view class="more" r-for="item in items" r-key="item.id" :style="`anchor-name: --row-${item.id}`" @tap="open = item.id">…</view>
<view class="menu" r-if="open != none" :style="`position-anchor: --row-${open}`">…</view>
```

**When there is no room, `position-try` finds another place.** A menu under a
button near the foot of the window goes above it instead:

```css
.menu {
  position: fixed;
  position-anchor: --row-menu;
  top: anchor(bottom);
  right: anchor(right);
  margin-top: 4px;
  position-try-fallbacks: flip-block;   /* or a rule of your own: */
  /* position-try-fallbacks: --above; */
}
@position-try --above { top: auto; bottom: anchor(top); margin-top: 0; margin-bottom: 4px; }
```

- **`position-try-fallbacks`** is a comma-separated list of places to try, in
  order, when the box's own does not fit. Each is a `@position-try` name, any of
  the flips, or a name followed by flips (`--above flip-inline`).
- **`flip-block`** trades top for bottom: the insets, the margins and the
  anchor edges they measure to, so `top: anchor(bottom); margin-top: 4px`
  becomes `bottom: anchor(top); margin-bottom: 4px`. **`flip-inline`** trades
  left for right, and **`flip-start`** top for left and bottom for right.
- **`@position-try --name { … }`** replaces only the sides it names, and takes
  the insets (`top`, `right`, `bottom`, `left`), the margins and
  `position-anchor`. It may sit anywhere in the sheet, before or after the
  rule that uses it, and in an included sheet.
- **`position-try-order`** (`normal`, `most-width`, `most-height`, and their
  `most-inline-size` and `most-block-size` spellings) tries the places with
  the most room on that axis first. **`position-try`** is the shorthand: an
  order, then the list.

**Fitting** means the box's margin box stays inside the room its insets leave
it: from the anchor edge it is placed against to the far side of its
containing block (the window, for `fixed`). The box's own place wins when it
fits; otherwise the first fallback that does; with none, its own place. As in
CSS, **a fallback that fitted is tried first next frame**, so a menu that
flipped above its button stays there while the panel scrolls and it still
fits, rather than jumping back the moment there is room below again. Anchored
to another box, it starts again from its own place.

**A margin on an anchored side counts.** `top: anchor(bottom); margin-top: 4px`
leaves 4px between the button and the menu.

A fallback moves the box and does not resize it: `width`, `height` and the
other sizes in a `@position-try` rule warn and are not honored yet, and neither
are `position-area` values in the list (`position-try-fallbacks: top`), which
warn and are skipped. A name with no `@position-try` rule is skipped, and
said. Not built: `position-area`, `anchor-center`, `anchor-scope`, and
animating an `anchor()`.

### Reactivity & script

> **[Script](./07-script.md) is the reference for this section.** What follows is
> the tour; that is the whole surface in depth, including every way Rux's script
> differs from stock rhai and from JavaScript.

- `<script>` runs on Rux's own interpreter, with a syntax close to rhai's and to JavaScript's. `let x = signal(v)` declares state (numbers coerce to float).
- `{{ expr }}` interpolation; `r-if` / `r-elif` / `r-else`, `r-for="x in list"` or `r-for="(x, i) in list"`, `r-show`.
- `@tap="…"` handlers.
- `use native::m;` then `m.fn()` calls the app's own compiled Rust, exported with `#[rux::export]` from its `native/` crate. See [Script, Native code](./07-script.md#native-code).
- `{ key: value }` is a map, as in JavaScript, so `:class="{ active: on }"` and
  `rows.map(r => { id: r.id })` mean what they say. The older `#{ key: value }`
  spelling still works, and `rux fmt` rewrites it.
  `{}` is an empty map as a value and an empty block at the start of a statement,
  so `() => {}` is still a no-op. No shorthand: `{ a: a }`, never `{ a }`.

> **A function reads and writes the state around it.**
>
> ```
> let level = signal(82);
> fn drain() { level-- }        // works
> fn is_low() { level < 20 }    // works
> ```
>
> `@tap="drain()"` is a handler like any other, and the write is tracked, so the
> screen updates. Many examples in this document write handlers inline, which is
> shorter but not required.
>
> Two things to know:
> - **A method call does not see the surrounding scope.** `thing.helper()`
>   cannot reach `level`; `helper(thing)` can. Method dispatch passes its
>   receiver by reference and the scope cannot be borrowed at the same time.
> - **Anything heavy still belongs in Rust**, as a native module. Script is for
>   describing what the UI does, not for doing work.

**`query(selector)` reads the tree from a handler.** It takes a CSS selector,
the same one the stylesheet takes (tags, ids, classes, `role`, and the `>`, `+`
and `~` combinators), and returns the matching elements in document order. It is
the stylesheet's own matcher, so the two always agree about the same document.

```rux
@tap="count = query('.card').length"
```

Each result carries `tag`, `id` and `classes`, the geometry below, and, on a
text field, `selection`. `id` is absent rather than empty when the element has
none, so `el.id ?? "none"` reads the way it does anywhere else.

Three rules, all of which are the design rather than temporary limits:

- **It matches the tree, not the template.** A `<view r-if="open">` that is
  closed is not there to be found, because it is not on screen.
- **It works in a handler and nowhere else.** In a `{{ }}` binding, a `:style`
  or an `r-if` it raises and the overlay says why. A binding that read the tree
  would have to invalidate whenever layout changed, and invalidating it rebuilds
  and relayouts, which never settles.
- **A selector that does not parse is an error**, not an empty result, so a typo
  cannot look like "nothing matched".

**Geometry reads back as `x`, `y`, `width` and `height`**, in absolute window
pixels, from the frame currently on screen. That makes it **one frame stale**,
exactly as `getBoundingClientRect` is in a browser: a handler runs before the
next layout, so it reads what the last one produced.

```rux
fn measure() {
  let card = query(".card")[0];
  report = card.width + " x " + card.height;
}
```

Geometry is **absent rather than zero** when there is no frame to read: nothing
has been laid out yet, or the node is hidden by `r-show="false"` and so has no
box. `card.width ?? "unknown"` is how to handle it. Under `rux check` it is
always absent, since checking runs with no window and no GPU on purpose.

**Actions, which are not tree edits:** `el.focus()`, `blur()`,
`el.scrollIntoView()`, and on a text field `el.setSelectionRange(start, end)`,
`el.insertText(text)` and `el.clearHistory()` (with `el.selection` to read the
selection; see [Script](./07-script.md#acting-on-an-element)). They change host
state (what holds the caret, where a scroller sits, what is selected), so the next build produces the same tree it would have anyway.
Each records an intent that is applied once the handler has finished, so a
handler that focuses something and then writes a signal does not race the
rebuild its own write causes. `blur()` is free-standing rather than a method,
because there is only one focused element. Only a text input can take focus,
since focus is keyed by `r-model`; asking anything else says so.

**`focus()` is not a tap.** It puts the caret in an input and nothing more: it
runs no `@tap` handler, follows no `to=` link and toggles no checkbox.

**`el.tap()` is the whole gesture.** It presses the element as a finger would,
at the centre of its box, through the same dispatch a real pointer goes through.
So it runs the `@tap` handler, follows a `to=` link, toggles a checkbox or
radio, opens a `type="select"` dropdown, moves keyboard focus and puts the caret
in a text input, in each case because that is what a press already does. It is
not a wrapper that calls the handler.

Two consequences of it being a real press rather than an imitation:

- **It hit-tests.** The topmost element at that point wins, so tapping something
  covered by an open dropdown taps the dropdown, exactly as a finger would,
  and tapping a button under a backdrop taps the backdrop.
- **An element with no box cannot be tapped.** Hidden by `r-show="false"`, or
  never laid out, means there is nothing to press, and it says so.

A tap runs a handler, and that handler can tap something else. The chain is cut
off after eight rounds, the same bound and the same reasoning as an `emit`
chain, so a button that taps itself stops rather than hanging the window.

Watch the quoting: `'x'` is a single **character** in a script, not a string, so
a selector needs `"…"`. Inside a `@tap="…"` attribute there is no room for
those, which is the practical reason to name the handler and call it.

**There is no way to mutate the tree from script, deliberately.** No setting a
property, no adding or removing children. A state change regenerates the
affected tree from the template, so any such edit would be overwritten by the
next patch, reconcile or rebuild, silently, at a moment decided by an unrelated
handler. The tree is a function of state, and state is how it changes.

`examples/element-query.rux` demonstrates all of it.

### Inputs

**`r-model` is not optional.** It is the whole of an input's identity: the
layout gives a focus region only to an input that carries one, the shell tracks
the caret by the model text, and the value the field shows is read back out of
that signal. An `<input placeholder="…" />` with nothing bound would paint its
box and take no tap, no caret and no keystroke, so it is an error naming the
line:

```
this `<input>` has no `r-model`, so nothing can be typed into it: the caret,
the keystrokes and the value it shows are all addressed by the signal it binds
```

`<input r-model="sig" placeholder="…">`: tap to focus, type to edit. The `type`
is one of `text` (the default), `textarea`, `password`, `search`, `number`,
`date`, `datetime-local`, `time`, `select`, `checkbox`, `switch`, `slider`, `radio` and `file`; `password`
shows bullets, refuses Copy and Cut and asks a phone's keyboard not to learn
what is typed, and `search` is a one-line field that puts a Search key on a
phone. There is a real **caret**: tapping puts it where you tapped, ←/→ move it, Home/End jump,
Backspace/Delete cut either side of it, and typing inserts at it. Esc unfocuses.
Every edit writes the signal, so `{{ }}` updates live. Placeholder shows when
empty. The caret survives the rebuild that follows each keystroke.

Inputs **fill their slot** (default `width: 100%`) rather than hug their text, so
a field doesn't shrink as you type, and single-line inputs **never wrap**. They
clip overflow and scroll sideways to keep the caret in view (see
[Selection & clipboard](#selection--clipboard)).

`<input type="textarea" r-model="sig">` is the same, but **Enter inserts a
newline** (in a single-line input it commits the field, below), the value wraps across lines,
**Up/Down move the caret between lines**, and it **scrolls vertically**: the
wheel scrolls it and typing keeps the caret in view.

`<input type="select" r-model="sig" :options="list">` shows the bound value and,
on tap, opens a **dropdown** of the `:options` (evaluated to strings), a floating
panel with a shadow, the current value picked out as a pill, and separators.
Tapping a row writes it back to the signal; any other tap closes it. The open
state lives in the shell and survives rebuilds (like scroll offsets). The list
opens below when every option fits there, else above, else on the side with more
room, and scrolls inside its panel when it is longer than the window. While it
is open the wheel scrolls it, the arrows, Home and End move an outlined pick,
Enter or Space takes it, and Escape or Tab closes it.

**An option can be a map, `{ value, label, disabled }`.** The model holds the
`value`, the field and the list show the `label` (the value's text when there is
none), and a `disabled: true` row is drawn dim, skipped by the arrows and takes a
tap without closing the list. When every `value` is a number, a pick writes a
number to the model and `@change`'s `event.value` is one too, so a signal that
holds `60` stays an `int`. A list of plain text is as it was, and a list that
mixes the two shows the maps' labels and writes text.

**On Android the platform's own picker opens instead**, a Material dialog with
the current value already selected. A drawn dropdown is the right answer on a
desktop and a browser emulation on a phone: it does not fling, does not dismiss
on Back, and is not announced as a picker by a screen reader. Dismissing the
dialog, by Back or by tapping outside, leaves the value alone. `:options` and
`r-model` are the same either way, so a document never knows which it got.
**A phone's browser opens its own picker too**, from a hidden `<select>` laid
over the field, and a browser with a mouse keeps the drawn dropdown.

**Keyboard focus:** **Tab** / **Shift+Tab** move focus through every
interactive element (text/textarea/select inputs, buttons, checkboxes, radios) in
document order, and the focused one shows the ring; tapping one also moves focus
there, and only a text field shows the ring after a tap (see `:focus-visible`
above). A focused text input edits;
a focused **button/checkbox/radio** activates on **Space/Enter** (running the same
handler as a tap, with the `event` of a tap in the middle of the element and the
modifiers held); a focused **select** opens on Space/Enter.

`<input type="checkbox" r-model="flag">` and
`<input type="radio" r-model="choice" value="pro">` toggle on a tap, or on
Space or Enter when tabbed to. They write the bound signal through the ordinary
handler path (`flag = !flag`, `choice = "pro"`), so an authored `@tap`
overrides them.

A ticked box matches **`:checked`**:
```css
.box          { background: #313244; border: 2px #45475a solid; color: #cdd6f4; }
.box:checked  { background: #a6e3a1; color: #ffffff; }   /* white tick on green */
```
A ticked box also carries a synthetic `checked` class, kept for stylesheets
written against `.box.checked`; it is deprecated, write `:checked`.
The mark is drawn in the box's own `color`: a **stroked checkmark** for a checkbox
(a path, not a ✓ glyph, since a glyph is whatever the system font ships and reads as a
letter), a dot for a radio. Keep the checked `border` a shade apart from the
checked `background`, or the ring dissolves into the fill. A radio is **round** unless you give it a `border-radius` (and a
huge radius like `9999px` is clamped to a circle, so that's how you re-round one
that inherited a radius from another class).

**`appearance: none`**, as in CSS, takes the control's own drawing
away: a checkbox loses its tick, a radio its dot and its round shape, a switch
its thumb, its size and its colours. What is left is a box that still toggles
and still matches `:checked`, for the author to draw. `-webkit-appearance` is
the same property, and any other value (`auto`, Tailwind's `button`) leaves
the control as Rux draws it. A slider and a select are drawn either way: a
browser draws a range's thumb as a pseudo-element, which Rux does not have.

### Numbers, switches and sliders

`<input type="number" r-model="qty">` is a one-line field whose signal **always
holds a number**, never the text of one, so `qty + 1` is arithmetic. While what
is typed is not a number yet (`-`, `1.`, an emptied field) the signal keeps the
last number it had and the field shows the typing, the same way a composition
lives in the field before it is committed. Nothing typed is refused: a letter
stays in the field and changes nothing. Leaving the field shows the number
again.

**The decimal point is the person's own**, read from the device's language
(Android's locale, Windows' regional setting, the browser's language; a dot
elsewhere). The other of comma and dot is a thousands separator and is
dropped, as are spaces, but only before the point:

| Typed | English (`.`) | German (`,`) |
|---|---|---|
| `24,000` | 24000 | 24 |
| `2,5` | 25 | 2.5 |
| `1.234,5` | not a number yet | 1234.5 |

That is more forgiving than HTML and Android, which both refuse `24,000` in a
number field, and it keeps the rule that nothing typed is refused. `@input` fires when the *number*
changes, and every event hands over the number as `event.value`. A phone raises
a number keyboard with a minus sign and a decimal point; an `inputmode` still
wins, so `inputmode="numeric"` gives a digits-only pad.

`<input type="switch" r-model="wifi">` is a checkbox in all but looks: a pill
track with a round thumb at the end the value points to, announced to a screen
reader as a switch. `:checked` matches it on, and `@change` fires on each flip.
Unstyled it is 44 by 24 with a grey track that turns blue when on; `width`,
`height`, `padding`, `background` and `color` (the thumb) override each part,
and `accent-color` sets the "on" track alone:

```css
.wifi         { accent-color: #a6e3a1; }
.wifi:checked { background: #40a02b; }   /* or style the on track directly */
```

`<input type="slider" r-model="volume" min="0" max="11" step="1">` holds a
number between `min` and `max` (0 and 100 when left off), moving in steps of
`step` (1; `step="any"` for none). The value is rounded to as many decimal
places as the step is written with, so ten steps of `0.1` read `1`. A **tap**
puts the thumb where it lands and a **sideways drag** moves it. The drag is an
ordinary `@drag` on the element, so the axis claim applies: a vertical swipe
that starts on a slider inside a scrolling page scrolls the page. `@input`
fires as the value moves and `@change` when the finger lifts, as HTML has them
for a range. `accent-color` colours the fill and the thumb; the element's own
`height` (32 unstyled) is the touch target, and the bar is drawn centred in it.
A `min`, `max` or `step` that is not a number, or a `max` not above `min`, is an
error naming the line.

A slider's range may be data: `:min`, `:max` and `:step` take expressions, as in
`<input type="slider" :min="it.min" :max="it.max" :step="it.step" r-model="it.value" />`
in an `r-for`. They are read again when what they read changes, so a tap works
on the current range. A bound value that is not a number is left off, which is
the default. A range that moves away from the value leaves the signal as it is
and draws the thumb at the end it is past; the next move of the thumb writes a
value inside the range. Only a slider reads a bound range: `:min`, `:max` and
`:step` on another input are an error, since they would be thrown away.

`<input type="datetime-local" r-model="when" min="2026-11-24T08:00" max="2026-12-08T18:00">`
holds a day and a time as `YYYY-MM-DDTHH:mm` (local time, no seconds, no zone),
and `<input type="time" r-model="at" min="08:00" max="18:00">` a time as `HH:mm`,
24-hour, each the format HTML's input holds, or an empty string. On Android a tap
opens the platform's date dialog and then its time dialog (a time alone for
`time`); the date dialog offers the days between the date parts of `min` and
`max`, and a time that falls outside them is refused when it arrives, leaving the
field as it was. A phone's browser opens its own picker. Elsewhere they are typed
into like a date: only a whole value inside the range reaches the signal
(`2026-11-24T9:30` is written back as `2026-11-24T09:30`).

`<input type="date" r-model="due" min="2026-01-01" max="2026-12-31">` holds a
day as `YYYY-MM-DD`, the format HTML's date input holds, or an empty string.
**On Android, and in a phone's browser, a tap opens the platform's date
picker**, starting on the day the
field holds (today when empty) and offering only the days between `min` and
`max`. Choosing commits at once and fires `@change`, as a select does;
dismissing leaves the day alone. A read-only date offers no picker. Elsewhere
the field is typed into with the rule a number
follows: only a real day inside the range reaches the signal (`2026-9-3` is
written back as `2026-09-03`), and anything short of one stays in the field. A
`min` or `max` that is not a date is an error.

`<input type="file" r-model="photo" accept="image/*">` holds a **`File`**, or
`none` before anything is chosen; with `multiple` it holds a `File[]`, empty
until then. It draws as a browser draws one: a "Choose file" button, then the
chosen file's name ("No file chosen" before, "3 files" for several). **A tap,
or Enter or Space when it is focused, opens the platform's own picker**; the
window keeps painting while it is open. Choosing writes the value and fires
`@change` with it as `event.value`; closing the picker with nothing chosen
fires `@cancel` and leaves the value as it was, as a browser keeps the file it
had. `required` is not met by `none` or an empty list.

- `accept` is HTML's: extensions (`.png`), media types (`application/pdf`) and
  families (`image/*`, `video/*`, `audio/*`), comma-separated. A desktop picker
  filters by extension, so media types reach it through a table of the common
  ones. The dialog opens on that filter, named as a browser names it
  ("Images" for `image/*`), with "All files" beside it: a hint, as in HTML,
  and `File.type` says what was really picked.
- `capture` (`environment` or `user`) asks a phone for its camera or recorder
  instead of the picker. Read and kept; the desktop ignores it, as a desktop
  browser does.
- **The button is `::file-selector-button`.** Unstyled it is a bordered grey
  button in the input's colour scheme (`light-dark()` colours); a
  `::file-selector-button` rule on the input restyles it, so Tailwind's `file:`
  utilities do what they do in a browser.
- **`File`** is a built-in record every script can name without a `use`:
  `name`, `size` (bytes, an `int`), `type` (the media type, `""` when unknown),
  `url` and `path`, plus `await file.text()`, the whole file as text (UTF-8,
  with what is not UTF-8 replaced, as a browser's `File.text()` does). `url` is
  what `<image :src>` shows: a `file:` URL on the desktop. `path` is the
  desktop's alone. A script's own `type File` replaces the built-in one.

**On the web** the tap opens the browser's own picker, through a hidden
`<input type="file">` clicked inside the tap itself, since a browser opens a
picker only during a person's gesture. `accept`, `multiple` and `capture` are
handed to it as written. The `File` has no `path` (a browser never tells a
page one); its `url` is an object URL (`blob:`), drawn by `<image :src>` from
the bytes read when an image is picked, and `text()` is the browser's own.
Object URLs are kept for the page's life: a `File` can be copied anywhere,
so nothing says when the last one goes.

**On Android** the tap opens the system's document picker
(`ACTION_OPEN_DOCUMENT`), which needs no storage permission for a file the
person chose; `accept` becomes its media types, and an extension the table
does not know asks for any file rather than hiding the one wanted. The `File`
has no `path`; its `url` is the picker's `content://` URI, good for this run
of the app, as a browser's `blob:` is for the page (no lasting permission is
taken). `text()` and `<image :src>` read it through the `ContentResolver`.
With `capture`, `image/*` opens the camera and `video/*` the video camera,
writing into the app's cache through a provider of Rux's own, and `audio/*` a
sound recorder, or the picker on a phone without one, as Chrome does. A camera
is what Android makes room for by killing the app, so which input asked is
kept with the rest of the saved state, and the photo is delivered to the app
as it comes back. `capture="user"` asks for the front camera through the
extras most camera apps read; the rest open on their own choice.

Dropping a file onto the input is not built. `pickFile` and `pickFiles` give the
same `File` on every platform, through the same picker on the web and
Android (see `docs/07-script.md`).

Not built: arrow keys on a focused slider, a thumb that slides rather than jumps
between the switch's two ends, and a drawn date picker on desktop or in a
browser with a mouse.

### Field attributes and events

The attributes are HTML's, named and valued as HTML names them, and they mean
what HTML means by them.

| Attribute | On | What it does |
|---|---|---|
| `disabled` | `<input>`, `<button>` | No tap, no link, no gesture, no focus, and nothing for Tab or a label's `for=` to reach. The value still shows. Matched by `:disabled` |
| `readonly` | text inputs | Focusable, selectable and copyable. Every edit is refused, the toolbar offers only Copy and Select all, and no keyboard opens |
| `maxlength` | text inputs | The most text the field takes, in UTF-16 units as HTML counts. Typing past it is refused; a paste is cut short. The *inserted* text is what gets cut, so typing into the middle of a full field does not eat its end. Not applied mid-composition, where the commit is cut instead |
| `inputmode` | text inputs | Which keyboard a phone raises: `text`, `numeric`, `decimal`, `tel`, `email`, `url`, `search`, or `none` for no on-screen keyboard at all |
| `enterkeyhint` | text inputs | What the action key says: `enter`, `done`, `go`, `next`, `previous`, `search`, `send` |
| `autocapitalize` | text inputs | Whether the keyboard starts letters in capitals, as HTML has it: `off` (or `none`), `sentences` (or `on`), `words`, `characters`. A hint to the keyboard, not a change to the text; a password, email or URL field takes none |
| `autofocus` | text inputs | Takes focus when it first appears, if nothing has focus |
| `accept` | `type="file"` | Which files the picker offers, as HTML's: extensions, media types, `image/*`-style families |
| `multiple` | `type="file"` | More than one file; the model holds a `File[]` |
| `capture` | `type="file"` | `environment` or `user`: a phone's camera or recorder instead of the picker. Ignored on the desktop |

`disabled` and `readonly` are **boolean attributes**: written means on, whatever
they say, so `disabled="false"` is disabled, exactly as in HTML, and warns.
`:disabled="expr"` and `:readonly="expr"` are the bound forms, and a change to
what they read restyles the element in place. An unknown `inputmode`,
`enterkeyhint` or `autocapitalize`, or a `maxlength` that is not a whole number, is an error naming
the line, because each would otherwise give an ordinary field in silence.

**`inputmode` is a keyboard, not a type.** `email`, `tel` and `url` are text
fields that want different keys, so they are hints and not `type=` values. A PIN,
a card number or a phone number is a digit *string*: `inputmode="numeric"`,
never a number. On a password field only `numeric` changes the keyboard (to a
PIN pad that still learns nothing), because trading the password variation for
an email layout would give up the no-learning guarantee.

**Enter in a one-line field commits it.** It fires `@change` if the value
changed, then does what `enterkeyhint` says the field can do by itself: `next`
and `previous` move focus as Tab and Shift+Tab do, `done` drops focus and the
keyboard. `go`, `search` and `send` name what the *app* will do: in a
[form](#forms) they submit it, and outside one the app answers with `@change`.
Left off, the key is worked out: `next` on a form's typing fields and `go` on
its last, and outside a form `done` on a phone. That is the phone's action
key. A keyboard's Enter in a form's field submits the form from any field, as
HTML's does, and Tab is what moves between fields.

Rux draws no default look for a disabled control, the same way it draws no
default look for a button. Style `:disabled`:
```css
.field:disabled { color: #6c7086; border-color: #313244; }
button:disabled { opacity: 0.5; }
```

**Events.** Four on every input, each handed `event.value`, one more on a text
field and one on a file input:

| Event | When |
|---|---|
| `@input` | After every change to the text, however it was made: a key, a paste, a cut, a phone's keyboard |
| `@change` | A changed value is committed: the field is left, or Enter is pressed in a one-line field. A select fires it on choosing a different option, a checkbox or radio on every toggle |
| `@focus` | The field gained focus |
| `@blur` | The field lost focus, after its `@change` when both fire |
| `@select` | A text field's caret or selection came to a new place, the field being entered included. `event.start`, `event.end` and `event.caret`, in characters |
| `@cancel` | `type="file"` only: the picker closed with nothing chosen. The value is kept |

```xml
<input r-model="query" enterkeyhint="search" @change="run_search(event.value)" />
<input r-model="code" inputmode="numeric" maxlength="6" autofocus />
<button :disabled="code.length < 6" @tap="verify()">Verify</button>
```

**Marks.** `:marks` on a text field draws runs of its text styled by a class,
for a code editor's keywords or a problem underlined in place:

```xml
<input type="textarea" r-model="query" :marks="marks(query)" />
```

```css
.kw { color: #0055ff; }
.bad { text-decoration: underline wavy #e00000; }
```

It binds an array of `{ start, end, class }`, the range in characters of the
value. Each range is drawn as a `<text>` with that class inside the field would
be, so a rule like `.editor .kw` reaches it. A mark changes how the text is
drawn and never what is typed, and the caret stays where the text is: `color`,
`background` and `text-decoration` count, and anything else (a size, a weight)
is said once and left out. Where two marks overlap, the later one in the array
wins. A password and a placeholder are drawn without marks. When the marks are
worked out from the field's own value, as above, they follow every keystroke;
marks that read something else and no longer fit the text are dropped until
they are worked out again. A change to what `:marks` reads restyles the field
as a `:class` does.

**`@input` says what kind of edit it was.** Its event is an `InputEvent`:
`event.value`, and `event.kind`, one of `"type"`, `"undo"`, `"redo"`, `"paste"`,
`"cut"`, `"insert"`, `"drop"` or `"autofill"`, and `event.data`, the text the
edit put in (found as what lies between the text kept at the start and the end;
empty for a deletion). `@input` of one key press runs before the `@key` of the
next, so a burst of keys arrives in press order. A text field has its own undo
and redo (Ctrl+Z, and Ctrl+Y or Ctrl+Shift+Z), and `@key` on the field or
around it sees a key first; both are described in [Script](./07-script.md#keys).

Handlers run **after** the edit or the focus change that caused them is
complete, never from inside it, so a handler that writes the field's own
signal, focuses another field or blurs this one sees the field as the person
does. A `@blur` that focuses the field it left, answered by a `@focus` that
blurs it, is stopped after 64 handlers with a warning. A handler written in a
component runs in that instance, and one in an `r-for` row sees the row.

**Autofill.** `autocomplete` says what a field holds, in HTML's field names
(`username`, `current-password`, `new-password`, `email`, `tel`, `name`,
`given-name`, `family-name`, `street-address`, `postal-code`, `country-name`,
`cc-number`, `cc-exp`, `cc-csc`, `bday`, `one-time-code`, and a few more).
Section and address-kind tokens (`section-a`, `shipping`, `billing`, `home`)
are accepted and change nothing; an unknown token warns. `autocomplete="off"`
keeps the field away from autofill. With no `autocomplete`, a password, an
`inputmode="email"` and an `inputmode="tel"` field are recognised anyway.

```xml
<view role="form" @submit="sign_in(event.values)">
  <input r-model="user" autocomplete="username" inputmode="email" />
  <input r-model="pass" type="password" autocomplete="current-password" />
  <button type="submit">Sign in</button>
</view>
```

On Android the phone's autofill service (Google Password Manager, or whatever
the person chose) sees the fields of the **focused field's form** only, so a
sign-in address is never poured into a sign-up form further down the page. It
offers its suggestions under the field or in the keyboard's strip, a choice
fills every field it has a value for, and the caret menu offers Autofill. A
fill is `@input` then `@change`, as a browser fires them. When a form's
`@submit` runs, the service may ask to save what was typed, which is where
"Save password?" comes from. In a browser, the hidden input the keyboard types
into carries the focused field's `autocomplete`, and is a `type="password"`
input while a password field has focus, so the keyboard neither suggests nor
learns it. A browser's password manager is not offered a form to save, because
there is no `<form>` for it to see submitted.

### Forms

A form is a `<view role="form">`. The role groups the fields inside it; it
draws nothing and lays nothing out. A field belongs to the nearest form around
it, so a form inside another sends only its own fields.

```xml
<view role="form" class="signup" @submit="join(event.values)" @invalid="errors = event.errors">
  <input r-model="email" name="email" inputmode="email" required />
  <input r-model="code" name="code" inputmode="numeric" minlength="4" pattern="\d+" />
  <input type="checkbox" r-model="terms" name="terms" required />
  <button type="submit">Join</button>
</view>
```

**Submitting.** Three things submit a form: a `<button type="submit">` inside
it, after the button's own `@tap` has run, a keyboard's Enter in any of its
one-line fields, and a phone's action key in its last typing field, in an app or in a
phone's browser alike. Every field is checked first, and the outcome is one of two events on the
form:

| Event | When | `event` carries |
|---|---|---|
| `@submit` | Every field passed | `values`: each field's value under its `name`, or under its `r-model` when it has no name |
| `@invalid` | A field failed | `errors`: each failing field's name mapped to a sentence saying why. `values` as above |

A failed submission is **refused**, as HTML refuses one: `@submit` does not run,
the first field that failed takes the caret (a checkbox cannot, so the keyboard
goes down instead), and every field of the form matches `:user-invalid` from
then on. A disabled field is neither checked nor sent. A readonly one is sent
and not checked, since nobody could fix it, and so is a field hidden by
`r-show`. A name that appears in every row of a list sends every row's value,
as an array under that name. A radio group sends its one value.

**The checks.** HTML's, with HTML's rule that an empty field fails only
`required`:

| Attribute | Fails when |
|---|---|
| `required` | Empty, or a checkbox or switch that is off. `:required="expr"` binds it |
| `minlength` | Shorter than this, counted like `maxlength` |
| `pattern` | The *whole* value does not match this regular expression: `\d{4}` takes `1906` and refuses `19064` |
| `min`, `max` on `type="number"` | The number is outside them. A slider's range is its travel and a date's is its picker, so neither is a check |
| `inputmode="email"` | Not an address, by HTML's own definition of one |
| `inputmode="url"` | Not an absolute URL, `scheme:` and something after it |

A `pattern` that is not a regular expression, a `minlength` that is not a whole
number, a `<button type="submit">` with no form around it and `@submit` on
anything but a form are errors, because each would otherwise do nothing in
silence.

**The pseudo-classes.** `:invalid` and `:valid` match from the start, as in CSS,
so an empty required field is `:invalid` before anyone has touched it.
`:user-invalid` and `:user-valid` wait for the person: they match once the field
was changed and left, or once its form's submission was tried. Error styling
belongs on `:user-invalid`. A disabled or readonly field matches neither pair.
`:required` and `:optional` match any input.

```css
.field:user-invalid { border-color: #f38ba8; }
.field:focus:user-invalid { outline: 2px solid #f38ba8; }
```

**The action key.** On a phone, a form's typing fields say Next and its last
says Go, unless `enterkeyhint` says otherwise. Next moves among the form's own typing fields,
passing over buttons, toggles, selects and dates, as a phone's Next does. Go
(or any key but Next, Previous and Done) submits. A textarea keeps its Enter.

**A field the keyboard covers.** When the window shrinks under a focused field,
which is what a phone's keyboard opening does to it, the scroller holding the
field is moved to bring it back into view.

### Text input and composition
Typing is not only key presses. Anything past unaccented Latin is *composed*:
a dead key and a vowel make one accented character, and a CJK keyboard spells a
character out of several keystrokes, showing the half-finished result as it goes.
The shell asks the platform for those events with `set_ime_allowed` whenever a
text field is focused, and parks the candidate window under the caret with
`set_ime_cursor_area` so the list of characters to choose from does not cover the
text it is being chosen for.

Composed text is written straight into the bound signal as it is typed, which is
what a browser does to an `<input>`'s value mid-composition, so it renders
through the ordinary text path. `Focus` carries the byte range that is still
provisional and the painter underlines it. A composition can be abandoned as
well as committed: clicking away, tabbing off, or the input method detaching all
put the field back exactly as it was before composing started. While one is
running the input method owns the keyboard, and raw key presses are ignored, or
every letter would be typed twice.

On the web none of that applies, because a browser will not raise a phone's
on-screen keyboard for a `<canvas>`. There the shell keeps a real `<input>` laid
over the field it is editing, invisible and `pointer-events: none` so taps still
reach the canvas and still move the caret, focused only in response to the tap
that focused the field. It holds the real text rather than acting as an event
sink, which hands composition, autocorrect, dictation and the keyboard's own
backspace to the browser; the shell copies the value back into the signal. This
happens only on touch devices, because focusing it takes DOM focus off the canvas
where winit listens for keys.

The sharp edge there is that a browser counts a caret in UTF-16 code units and
Rux indexes strings by bytes. They agree only on ASCII, an emoji being 4 bytes
and 2 code units, so the conversion is done explicitly and tested rather than
assumed.

### Touch
A finger takes the same path as the mouse: it taps buttons and toggles, focuses
inputs, drags a scrollbar thumb, drags out a text selection, and scrolls content
directly when it grabs something that is none of those. A drag that stays inside
the tap slop is still a tap.

In a browser the canvas needs `touch-action: none`, or the page claims the
gesture and the runtime never sees a drag.

**Kinetic scrolling.** A finger that leaves the screen while
still moving throws the scroller it was dragging, and the content coasts to a
stop. Touch only, and only on a box that was actually scrolled: a lift that
moved nothing has nothing to throw, and a tap never flings.

- **Velocity is measured over the last 100 ms of the finger's path**, not from
  the final pair of events. Measuring the last move alone throws a list that the
  hand had already brought to a stop, because the closing delta can be a stale
  jump over a tiny interval. A window reports roughly zero for a finger that
  had stopped, which is the answer that matters.
- **The decay is time-based, not per-frame.** Velocity falls by `1/e` every 325
  ms, and each step travels the integral of that curve rather than
  `velocity * elapsed`. A per-frame multiplier is the usual shortcut and it ties
  how far a list is thrown to the refresh rate, which phones vary while running.
- **A new finger stops it**, which is how a long throw is caught.
- **It stops at the ends rather than bouncing.** Rux draws no overscroll effect.
- **A scroller with snap points** (`scroll-snap-type`) glides to the box nearest
  where the throw would have stopped instead of coasting.

**Not built:** pinch zoom, rotate and rubber-banding. Multi-touch is *reported*
(see the pointer vocabulary below, where `touches` lists every finger down) but
nothing in the runtime interprets a second finger.

**A debug build under-flings, and it looks exactly like a broken fling.** The
lift velocity is timed by when the shell *processes* each move, because winit
carries no timestamp on a touch event. An app that cannot keep up spreads a
100 ms flick across a second of wall clock and concludes the finger was ten
times slower than it was. On the same phone and the same gesture, a debug build
coasted about one row and a release build ran the list to its end. **Judge the
feel of a fling in a release build**, and see `docs/08-user-tests.md`.

**The Android surface is not the app's to keep.** Leaving the app destroys the
activity's surface, and returning gives it a **different** one, in the same
process with the activity never recreated. So `RenderState` (the window, the
surface and the scene) is dropped in `suspended` and rebuilt by `resumed`, which
is the pattern winit asks for. Nothing the person sees is lost, because the
document, the signals and the scroll offsets live on `App` rather than in the
render state, and the app returns to the row it was left on.

**The renderer is kept across the suspend.** Building one compiles shaders,
which showed as up to three seconds of black on every return. A renderer is built
from the **device**, not from the surface, and the device survives, so it is set
aside on suspend and picked back up on resume if the device still matches. On
Android `resumed` fires on every return, so it must not assume a first start.

### The pointer vocabulary

Beyond `@tap`, five attributes report what a finger or button is doing:
`@press`, `@release`, `@longpress`, `@swipe` and `@drag`. `@tap` is deliberately
not one of them: it is the finished gesture, it is what a keyboard activation
produces and what `tap()` from script synthesises, and none of those has a
pointer at all. So an element with only `@drag` is not keyboard-activatable,
and a tap on it goes on to its nearest ancestor with a `@tap`.

**Every box takes the pointer, handler or not**, as in CSS: a tap goes to the
topmost box under it, then runs that box's `@tap` or its nearest ancestor's,
as a click bubbles. So a tap on the text inside a button is the button's, and
a backdrop with no handler drawn over a button keeps the tap from it, as does
a box drawn over a text field. `pointer-events: none` is how a box lets taps
through.

Every handler, `@tap` included, is handed an `event`:

| Field | What it is |
|---|---|
| `x`, `y` | the pointer, relative to the element the handler is on |
| `pageX`, `pageY` | the same point, relative to the window |
| `width`, `height` | the element's own size, so `event.x / event.width` is how far across it the pointer is |
| `button` | which button: 0 primary, 1 middle, 2 secondary; a finger is 0 |
| `ctrl`, `shift`, `alt`, `meta`, `primary` | the modifier keys held at the moment of the event, as `@key` has them (`primary` is Ctrl, or Cmd on macOS), so a click can extend a selection with Shift or toggle with Ctrl |
| `touches` | every finger down, each with `id`, `x`, `y` |

`@contextmenu` (a secondary click, a held touch, the Menu key or Shift+F10)
and `@doubletap` are finished events like `@tap`: each goes to the nearest
element that wrote it and takes nothing from a `@press` or `@drag` around it.
The middle and secondary buttons fire `@press` and `@release` only.

`@wheel` is a third finished event, handed a `WheelEvent`: the pointer fields
and `deltaX`, `deltaY` (logical px, positive down and right). It goes to the
nearest element above the pointer that wrote it, before any scrolling, and a
handler that answers `false` takes the wheel so nothing scrolls under it; the
rule is `@key`'s. A turn with an open select dropdown goes to the dropdown.

`touches` is **a list even when there is one finger**, and a mouse counts as one
finger with `id` 0.

`@swipe` adds `direction`, chosen by the dominant axis. `@drag` adds `phase`
(`start`, `move`, `end`). Both add two distances, named so neither can be read
as the other: `totalX` / `totalY` from where the press landed, and `moveX` /
`moveY` from the previous event. Following a finger wants the first; velocity
and flick detection want the second.

**A drag that ends as a flick also fires `@swipe`.** They are not rivals: a page
that follows the finger still has to be told, at the end, whether the hand meant
to throw it, which is how a reversible transition decides whether to commit.
A long press stays exclusive, because a press that moved is not resting.

**The axis claim.** A `@drag` does not take every finger that lands on it, in any
direction: that would make a draggable row inside a scrolling list a **dead
zone**, where a thumb that happened to start on the wrong element could not
scroll the page at all.

**The winner is decided by direction, once.** At the moment the finger passes
`TAP_SLOP`, the dominant axis is compared against what a scroller under the press
can actually travel on. If some scroller can move on that axis, it takes the
gesture and `@drag` never starts for that press. Otherwise the element keeps it.
The answer is never revisited: a gesture that changes owner under the hand is
visibly wrong, and no platform does it. iOS arbitrates its pan recognizers on the
initial translation, Android intercepts at the slop crossing, and the web decides
ahead of time from `touch-action`.

Nothing is taken back mid-gesture: the decision happens at the slop crossing, on
direction rather than on time.

**"Can travel" is stricter than "is a scroller".** A box whose content fits has
no room on that axis, so it does not take the gesture: winning a finger and then
doing nothing with it is the worst of both answers. This is also what makes a
horizontal carousel inside a vertical page work with **no CSS at all**, since
nothing can scroll sideways there and the drag keeps the axis it needs.

**`touch-action` overrides it**, with CSS's own values: `none` gives the element
the finger outright, `pan-x` and `pan-y` reserve one axis for the scroller, and
the default `auto` is the rule above. The default is deliberately not "the
element wins", because that was the behaviour that produced the dead zone.

**It is touch only.** A mouse scrolls by wheel and never by dragging, so the
mouse path has no drag-scroll to hand a gesture to; letting a scroller win there
would stop drags working on the desktop for nothing gained.

**A laptop touchpad reaches the app as a mouse**, so it reports one finger
however many are on the pad. Only a touchscreen, or a browser's touch emulation
against the wasm build, exercises the list.

**Touch text has its own gestures.** A finger dragged across text does not
select, as it would under a mouse, which is the desktop model and not what a
phone does:

- **drag** on text moves the caret along the path;
- **long press** (500 ms) selects the word under the finger;
- **long press then drag** extends the selection from that word.

The long press is therefore the only gesture that selects, which is what frees a
drag to mean something else. The decision is one-way: a press that moves before
the timer is a caret drag and cannot become a selection however long the finger
then rests, so a drag never turns into a selection halfway through. A resting
finger raises no events, so the press deadline is a second clock in
`about_to_wait` beside the caret blink. The mouse is unchanged and still
drag-selects.

### Selection & clipboard
A focused input has a **selection**, not just a caret: `Focus` carries a `caret`
and an `anchor`, and the range between them is selected (`anchor == caret` means
nothing is). Both are re-applied after every rebuild, like the caret.

- **Drag** across text to select; **double-click** selects a word and
  **triple-click** the line: the whole value in a one-line field, the
  paragraph up to the line break in a textarea, as a browser's does. Dragging
  on after a double or triple click grows the selection a whole word, or
  paragraph, at a time, and keeps what the clicks took.
- **Ctrl+Left / Ctrl+Right** (Option on macOS) move a word at a time, the way
  the words are drawn, so in right-to-left text they go the other way through
  it. **Ctrl+Backspace / Ctrl+Delete** (Option on macOS) delete to the start
  or end of the word; on Windows and Linux Ctrl+Delete takes the spaces after
  it too, as the platform's own fields do. A password moves and deletes whole,
  having no words to show.
- **Home / End** go to the start or end of the line the caret is on, which in
  a one-line field is the whole value and in a textarea is the line as it is
  wrapped (End stays on that line rather than after the space it wraps at).
  **Ctrl+Home / Ctrl+End** go to the ends of the whole text; on macOS
  Cmd+Left/Right are the line and Cmd+Up/Down the whole text. Alt+Left/Right
  are still Back and Forward, except on macOS in a field, where Option+arrow
  is the word move.
- **Shift** + a movement (arrows, words, Home/End, Up/Down in a textarea)
  extends from the anchor; the same movement without Shift collapses the
  selection.
- **Drag a selection** to move it: press inside it and drag, and a caret
  shows where it will land, in the same field or another text field in the
  window. Let go and the text moves there and is left selected; hold **Ctrl**
  (Option on macOS) as you let go to copy it instead. Whole words move as
  words, as a browser moves them: the space they leave closes up, and they
  land with a space either side. A move inside one field is one edit, so one
  Ctrl+Z puts it back; between two fields it is an edit of each. A click
  inside the selection without dragging just puts the caret there. Nothing
  is dragged out of a password, and a read-only or disabled field, a
  password, a number and a date take no drop. The toolbar is put away while
  a selection is dragged. Not yet: dragging text out of the window, into it
  from another program, or out of selectable text that is not a field.
- Typing, pasting, Backspace and Delete **replace** the selection.
- **Ctrl+A** select all · **Ctrl+C** copy · **Ctrl+X** cut · **Ctrl+V** paste
  (via `arboard`, the real system clipboard). Pasting several lines into a
  single-line input keeps only the first.

**A single-line input scrolls horizontally to keep its caret in view.** The
offset moves only when the caret would otherwise fall outside, so the text
does not slide under a caret that is already visible, and it is clamped so the
field never scrolls past the start nor leaves a gap after the end. Hit testing
applies the same offset, or a tap in a scrolled field would land a character out
by exactly the scroll distance.

The highlight is painted behind the glyphs. Its colour is the author's
`::selection` background when one applies, the platform's own highlight on
Android (the theme's `textColorHighlight`), and the focus-ring blue elsewhere.
Its rectangles come from
parley, but only their *horizontal* extent: the vertical position is recomputed
from our own leading-trimmed line stepping, since parley's line pitch isn't ours
(see `rux-text::selection_rects`).

**`::selection`** honours `background-color` (or the colour in `background`)
and `color`, the two properties a browser applies to a highlight. Anything else
written there warns. The rule's selector picks the element, and its colours
reach every field below it, so `::selection { background: gold }` on its own
styles every field in the app, and a nearer rule overrides one property at a
time. `color` is drawn by painting the glyphs a second time, clipped to the
highlight, so a glyph cut by the selection's edge is two colours as it is in a
browser. `::selection` anywhere but the end of a selector matches nothing.
Under test in `crates/rux-runtime/tests/selection_style.rs`.

**`::before` and `::after`** generate a box inside the element,
first and last, from the declarations of the rules that end in them (CSS 2's
`:before` and `:after` too). Only with a `content` that is not `none`:
strings, joined, CSS escapes read (`"\2022"` is a bullet), and `attr(name)` as
the element's attribute; `content: ""` makes an empty box, the decorative bar
or badge, and `var()` reads custom properties set in the same rule, as
Tailwind's `content: var(--tw-content)` does. Quotes and counters are not
built and say so. The box inherits from its element and nothing written for
`<text>` or `<view>` reaches it, as in CSS. Inside a `<text>` it is a run of
the sentence, the text's own words between the two (`.required::after {
content: " *"; color: red; }`); in any other element it is a box among the
children, where Rux has no inline flow for boxes, so beside a `<text>` it
stacks as a block would rather than sharing its line. An empty one inside a
`<text>` is not drawn. It is not an element: no `query()` finds it, no
`:nth-child` counts it, and a tap on it is its element's.

**`::placeholder`** colours an empty input's placeholder:
`color`, with `var()` and `currentcolor` read as the input reads them, and
`opacity`, which fades it. Anything else written there warns. Only the input's
own rules count, as in CSS: a placeholder is part of its input, so a rule on an
ancestor does not reach it the way `::selection` does. With no rule it is Rux's
own dim grey.

**Selection handles.** A finger that selects gets Android's teardrops: one
hanging left of the selection's start, one right of its end, drawn by Rux on
every platform, because the platform's belong to `TextView` and are offered to
no other view. Dragging one moves that end and keeps the other; the ends may
cross and may not meet. A mouse press puts them away. Their colour is the
field's own `accent-color` (CSS defines it as the accent of the controls an
element generates), else the platform accent (`colorControlActivated`), else
the focus-ring blue.

**The caret handle comes only from a long press on empty space**: past the end
of a line, after the last word, or on the spaces between words. That press puts
the caret where the finger is, with its handle and the menu of what a caret can
do: Paste (only when the clipboard holds something, as in any Android field),
Select text (the word at the caret, or the one before it when the caret is
after it; the label is the phone's own) and Select all, and Autofill (see
[Autofill](#field-attributes-and-events)). Both go after five seconds with
nothing touching them;
dragging the handle or tapping it resets the clock, and a tap on it toggles the
menu. A plain tap places a caret and shows nothing. A selection has no clock. A
long press *on* a word takes the word, and a finger that then moves keeps the
whole word and extends from its far end.

**Android uses the platform's text menu, not the drawn toolbar.** A floating
`ActionMode` started on the input view: the same menu `TextView` shows, in its
order (Cut, Copy, Paste, Share, Select all), with its ids and strings, its
overflow, and after them every app registered for `PROCESS_TEXT` (Translate,
Gemini, a dictionary). A chosen app gets the selected text and, unless the field
is read-only, its answer replaces the selection. Seeing those apps at all needs
the manifest's `<queries>` entry for `PROCESS_TEXT`: since Android 11 another
app is invisible without it, and the list is simply empty. The menu is held back
while a finger is on the glass and returns on lift. Copy lets go of the selection
as Android's fields do; Share closes the menu; Back with a selection lets go of
it rather than closing the app. A password offers no Copy, Cut, Share or apps,
and Select all is left out when everything is already selected. **A long press
on a password takes all of it**, as Android's own password fields do: split at
its spaces, the selection showed where the spaces were. A long press past the
bullets is empty space, as in any other field. The shell
computes the whole menu state each frame and calls Java only when it changed
(`App::sync_text_menu`).

**A selection toolbar** appears above the focused field when a finger has
selected something (below it when there is no room above), offering **Copy**,
**Cut**, **Paste** and **Select all**. It runs the same four actions the Ctrl
shortcuts do, not a second copy of them. It comes with the selection handles:
a touch selection, a long press, a tapped caret handle. A selection made with
the mouse, the keyboard or a script raises nothing over the page, as in a
desktop program, and is copied with Ctrl+C.

It exists because on a phone there is no Ctrl+C, and in a browser `arboard` (a
desktop-only dependency) is not there. The browser's *own*
copy bubble cannot be used either, whatever the selection says. The hidden
`<input>` is `pointer-events: none`, `opacity: 0` and one pixel square, so the
browser never sees a selection gesture on it, and setting the range from code
does not raise native selection UI.

On the web the toolbar goes through `navigator.clipboard`. Writing is fired and
forgotten. Reading cannot be: the API is a promise and may prompt for
permission, so a paste is *started* by the tap and applied later, when the read
resolves. A refused prompt is silent, since declining is a decision rather than
a fault. A press on the toolbar is refused by the text press handler, or moving
the caret would collapse the selection the button is about to act on.

The selection is also kept in step with the hidden input in both directions: a
drag on the canvas is written out, and a range set in the input is read back,
including which end the caret is at (`selectionStart`/`End` are ordered, so
`selectionDirection` carries it).

A script reads a text field's selection as `el.selection` and sets it with
`el.setSelectionRange(start, end)`; `@select` fires when it moves (see
[Field attributes and events](#field-attributes-and-events) and
[Script](./07-script.md#acting-on-an-element)). A text field's undo (Ctrl+Z,
Ctrl+Y) is in [Script](./07-script.md#keys).

Not built: middle-click paste on X11.

### Scrolling
`overflow: auto | scroll` makes a box scroll **on whichever axis its content
overflows**: vertical, horizontal, or both. It scrolls by:

- **wheel** (Shift+wheel, or a horizontal wheel, scrolls sideways),
- **dragging a scrollbar thumb**,
- **touch**: a finger drags the content itself,
- **keyboard**: arrows, PageUp/PageDown, Home/End scroll the box **under the
  pointer**, when no input has focus.

**Scrollbars** are an overlay on the box's trailing edge: they appear only on an
axis that actually has travel, the thumb is the box's fraction of the content (to
a grabbable floor), and when both axes scroll the tracks stop short of the corner.
They are drawn *over* the content, because a scroller clips its children so they can't
be part of the subtree, and drawn from the same geometry the drag hit-tests, so
they can't disagree.

**Scroll-into-view** runs on Tab: focusing something below the fold scrolls its
box far enough to show it (typing in a textarea does the same for the caret).

Offsets live in the shell keyed by the scroller's index in tree order, so they
survive the whole-tree rebuild, so tapping a row doesn't scroll the list to the top.
A press on a thumb never becomes a tap on the content beneath it.

**Each axis on its own.** `overflow-x` and `overflow-y` may differ,
and `overflow` takes one value for both or two, `x y`. `overflow-x: hidden;
overflow-y: auto` scrolls up and down and clips what is wider. As CSS computes
it, `visible` beside an axis that is `hidden`, `auto` or `scroll` acts as
`auto`, so `overflow-y: hidden` alone can scroll sideways when the content is
wider. A longhand beside the shorthand wins, whichever was written first (the
cascade has lost the order by then; the longhand is the one written to narrow
the other). **One divergence, written down:** `clip` on one axis beside
`visible` on the other clips both in Rux, since a clip here is the whole box.

**Scroll chaining.** What a scroller cannot take passes to the scroller
it sits in, as in a browser: a list at its end lets the page go on scrolling,
by the wheel or a finger. `overscroll-behavior: contain` (or `none`, which is
the same here: Rux draws no end-of-scroll effect for them to differ on) keeps
it, per axis with `overscroll-behavior-x` / `overscroll-behavior-y` or
`overscroll-behavior: x y`. A fling keeps to the scroller it started in, and
so does a run of wheel notches: until the wheel rests for 300ms or the pointer
moves, the notches go to the scroller the run began on, so a list that slides
under the pointer as the page scrolls does not take over half way.

**Scrollbars come and go**, as Windows 11, macOS and Android draw them.
A scroller's bars show while it scrolls or the pointer moves over it, stay for
a second after, and fade. A bar is thin at rest and wide, with its track
showing, under the pointer, in a 10px lane along the box's edge. **A press on
the track** pages toward it (seven eighths of the box), and held, pages on
until the thumb reaches the pointer. `scrollbar-width: thin` draws it thinner,
`none` draws none (the box still scrolls, and its edge is no longer a lane to
press). `scrollbar-color: <thumb> <track>` colours it; the default is a grey
that shows on a light page and a dark one.

**A touch drag ends in a fling**, described under [Touch](#touch). There is no
bounce at the ends.

**Snapping and smooth scrolling.** `scroll-snap-type`, `scroll-snap-align`,
`scroll-snap-stop`, `scroll-padding` and `scroll-margin` bring a scroller to rest
on a box (a lifted finger, a fling, the wheel once it rests and
`scrollIntoView()` all snap), and `scroll-behavior: smooth` animates a Tab or
`scrollIntoView()` scroll. Both are described under [Honored CSS](#honored-css).

**Long lists: `content-visibility`.** A list of two thousand rows is
built whole. CSS's answer to laying all of it out every frame is
to let a row that is far from the screen skip its contents:

```css
.row { content-visibility: auto; contain-intrinsic-size: auto 40px; }
```

- **`content-visibility: auto`** lays out and draws a box's contents only
  while the box is near the screen: on screen, inside every clip it sits in,
  or within half the window's size of it. When a box first comes that near,
  every box within a window and a half is shown along with it, and they stay
  shown until the next one does, so what is shown changes about once a window
  of scrolling rather than on every frame. Further away, the box is laid out
  with no children, its own background and border drawn, its texts never
  measured. `hidden` skips them always; `visible` is the default.
- **`contain-intrinsic-size`** is the size a skipped box takes in place of its
  contents, plus its own padding and border, so the list keeps its length and
  its scrollbar its size. One value is both axes, two are width then height;
  `none` is zero. **`auto 40px`** is 40px until the box has been drawn, and the
  size it was last drawn at after that, so a row that scrolls away keeps its
  place exactly. `contain-intrinsic-width`, `contain-intrinsic-height`,
  `contain-intrinsic-inline-size` and `contain-intrinsic-block-size` set one axis. Without it a skipped box collapses to its
  padding, as in CSS.
- **Within the frame.** Which boxes are near is decided against where the
  last frame drew them; a box found skipped and on screen (a fast fling, the
  first frame) has its frame laid out again before it is drawn, so a row never
  shows up empty. The first frame lays every row out as its stand-in, finds
  the ones on screen, and lays those out properly.
- **Containment comes with it**, as in CSS: a box with `content-visibility`
  other than `visible` clips what is inside it, is a stacking context, and is
  the containing block for its `absolute` and `fixed` descendants.

A frame that only scrolls lays nothing out again (see "A frame that only
scrolls"), so on a desktop `content-visibility` does not make scrolling faster.
What it saves is the first frame (2,000 rows of three texts: 127 ms of layout
down to 18.8 ms, 6.7x faster), and the work of laying out rows whose contents
change while they are far away.

Building the rows is the same either way: every row is still styled and
stays in the document, so `query()`, `r-model` and a handler reach it.

**`scrollIntoView()` on an element inside a skipped box** scrolls to the box
standing in for it; its contents are there the next frame. Not yet, against
CSS: **Tab and assistive technology do not reach inside a skipped box**, which
in a browser they do, and a handler reading the box of an element inside one
gets none, as for an element not on screen.

### Components
```rust
<script> use components::stat; </script>       // → components/stat.rux
```
```xml
<stat :label="title" :value="level" />         // props evaluated in caller scope
```
```rust
<script>                                        // in components/stat.rux
  prop label;                                   // the caller must pass it
  prop value = 0;                               // the caller may leave it off
</script>
```
Component instances are isolated: a component sees its props, its own state,
what it imports and what the runtime provides every file (`route`, `params`,
`query`, `can_go_back`, `can_go_forward`), and not the document's signals or
functions. Their CSS styles their own subtree. Editing a component hot-reloads.

**A component declares its props with `prop`.** `prop label;` is one the caller
must pass, `prop value = 0;` one it may leave off, and `prop a, b;` declares two.
A prop is an input, not state: it is not a `let`, and a handler inside the
component cannot write it. A default is an expression, evaluated where the
document's names are visible and the caller's `r-for` variables are not, since
it was written in the component.

A prop is passed as `:name="expr"`, evaluated in the caller's scope, or as a
plain `name="text"`, which passes the text as HTML would. A two-word prop is
written the tag's way or the script's, so `:id-of` and `:id_of` both reach
`prop id_of;`: tags are kebab and scripts are snake, and the attribute follows
the tag.

**What a component tag takes, and nothing else:** its declared props, `@event`
listeners, and the directives `r-if`, `r-elif`, `r-else`, `r-keep`, `r-for`,
`r-key` and `r-transition`. Any other attribute is an error at the tag, with the props the
component does declare and the nearest one if it looks like a misspelling. That
includes `class`, `style`, `id`, `to`, `role` and `r-show`: a component tag is
not an element, so there is nothing for them to land on. Put them on an element inside the
component, wrap the tag in a `<view>`, or declare a prop of that name, in which
case it is simply a prop. A declared prop without a default that the tag does
not pass is an error at the tag too.

A `<route>` stands in for its view's tag. Its bound attributes are the view's
props (`<route path="/crew" view="crew-list" :crew="crew" />`), checked the same
way, and a path segment `:id` passes `id`, so a view needing a prop that neither
the path captures nor the route passes is an error on the `<route>`. A route's
plain attributes (`path`, `name`, `guard`) are its own and never reach the view.

A file that declares a prop is a component whoever opens it. Checked on its own,
its declared props are owed by a caller and say nothing, and a name it reads
without declaring is a warning rather than an error, since the document that
uses it is not loaded.

**Rux's own elements take a fixed set of attributes too.** Each element accepts
the attributes Rux reads on it (the globals `class`, `id`, `style`, `role`,
`label`, `to`, `dir` and the `r-` directives, plus its own, such as `src` on
`<image>`; `data-*` and `aria-*` are open on every element), and a bound `:name`
form only where one is honored: `:class`, `:style`, `:to` and `:r-transition`
everywhere, `:src` on `<image>`, `:d` on `<path>`, `:name`, `:size` and
`:variant` on `<icon>`, `:options`, `:disabled`, `:readonly`, `:required` and
`:marks` on `<input>`, `:disabled` on `<button>`, and on `<audio>` and `<video>`
`:src`, `:controls`, `:autoplay`, `:loop` and `:muted` (`:poster` too on
`<video>`). Anything else is an error: an invented attribute, a near miss like
`:clas`, and a bound form that does not exist, like `:id` or `:placeholder`.
`key` and `v-if` are named as the
Vue habits they are, with `r-key` and `r-if` offered in their place.

**One component, two spellings, and the template takes either.**
`use components::crew_detail;` names the file `components/crew_detail.rux` and
contributes the tag `<crew-detail>`. The `use` **has** to be snake, because it
is a path and `crew-detail` is not a path segment anyone can write; the tag
**has** to be kebab, because that is what a custom element looks like. Both are
forced, at opposite ends of the same file. So in a `<template>`, as a tag and
as a `<route view="…">` alike, `crew_detail` and `crew-detail` are the same
component and both resolve. In `<script>` the `use` path stays strict: it is
naming a file.

Nothing is ambiguous, because the import maps `_` to `-` and no import can
contribute a tag with an underscore in it. Whichever spelling is written, the
component is filed under its **canonical** kebab name, so one component written
both ways in one file is one instance with one set of state.

**The file may be named either way too.** `use new_task;` finds `new_task.rux`,
and failing that `new-task.rux`, exact spelling first at both bases.

**A component may use a component, and a tag is a local name.** Every file's
`use` lines are read, not just the document's, and each file's markup may write
only the tags that file imported. So `components/task.rux` can `use` its own
`components/avatar.rux` without the document knowing, and two pages may each
`use` a different `task.rux` and each write `<task>` meaning their own.

Imports are followed as a worklist rather than by recursion, so **two files
importing each other terminates** rather than overflowing a stack: a file already
loaded contributes its tag to the importing file's namespace and is not walked
again. Functions are not shared: a component's `fn`s are its own, and two
components may each declare one of the same name. State two files share lives in
a store (below).

**A tag that names nothing is an error.**
```
there is no element or component called `<netask>`. Rux's own elements are
<screen> <view> <text> <image> <icon> <path> <button> <input> <audio> <video>
<slot> <router> <route> <router-view>; anything else is a component, and needs
a `use` for it in this file's <script>
```
It can never render anything, which is the same test `view=` uses.

**A route's `view` is a name in the file that wrote the `<router>`.** Not in
whatever component the `<router-view />` sits in, which by the time a nested
route renders is usually several files away from the one that named it.

**A `use` path with a `-` in it is an error.** `-` is the minus operator in
script, so no name in it has one, and a `use` path is no exception: `use
new-task;` fails to load, at its line, and the message names `use new_task;`,
which finds the same file whether it is named `new_task.rux` or
`new-task.rux`. A name that would be subtraction anywhere else in the section is
not a name here either.

**A `<template>` takes exactly one root element**, in a document and in a
component alike. Wrap siblings in a `<view>`. Writing several is reported, with
the line of the second.

**An import is looked for beside the file first, then from the project root.**
`use components::stat;` in `pages/home.rux` tries `pages/components/stat.rux`,
and if nothing is there, `components/stat.rux` next to the project's `app.rux`
or `index.rux`. So a page in a subdirectory can share the components at the root
rather than keeping a copy of each one beside it.

Beside-first is deliberate: a component that resolves today goes on meaning the
same file, and the root is only ever a fallback. Outside a project, where no
`app.rux` or `index.rux` marks the top, there is no root and only the relative
form applies.

There is still no `super::` and no `..`. The root fallback covers what those
were being reached for, and a path that can climb is a path that can escape the
project.

**Components on the web.** `use components::stat;` names a file. A web app
built with `rux build --target web` embeds every document, so components,
pages and routes work as on the desktop. The browser playground runs one
document from its editor with no files beside it: there a component has
nothing to import, so its tag and every `<route>` view are reported as not
imported.

**Slots.** A `<slot />` in a component's template renders whatever the caller
wrote between the tags, so a component can wrap markup it has never seen:
```xml
<!-- components/panel.rux -->
<view class="panel">
  <text>{{ title }}</text>
  <slot><text>nothing here yet</text></slot>   <!-- children = the default -->
</view>
```
```xml
<panel :title="&quot;stats&quot;">
  <text class="stat">{{ count }}</text>        <!-- this file's signal, this file's CSS -->
</panel>
```
Slot content belongs to the **caller**: it reads the caller's signals (the
component cannot see the caller's own instance state), is styled by the
caller's stylesheet, and its handlers run in the caller's scope. Only its
position comes from the component. An unfilled slot falls back to its own
children, as in HTML. A `<slot>` emits no box of its own, so a component adds
no wrapper nobody wrote. Driven in `examples/slots.rux`.

**Error boundaries.** `<boundary>` shows its children, and its last child
`<fallback>` instead once something inside fails; `error` and `retry()` are in
scope in the fallback. It leaves no box of its own. The build runs the children
inside a failure frame (`rux_script::push_boundary` / `pop_boundary`); on a
failure it cuts back what they registered (`BindingRegistry::cut_to`), the
instances they made and their pending mounts, and builds the fallback. The
`Engine` keeps which boundaries are showing a fallback (`fail_boundary`,
`retry_boundary`). A component instance records the boundary it was expanded
in (`Instance::boundary`); a failure of its handler, effect, timer or `async fn`
(counted by `rux_script::faults`) fails that boundary and the document
rebuilds (`Document::attribute_fault`, `settle_boundaries`). Every patchable binding
(`TextBinding`, `ValueBinding`, `ShowBinding`, `AttrBinding`) and every
`StructuralParent` records the boundary it was built inside (`boundary`);
`patch_values` and `reconcile_lists` run each in its own failure frame and
fail that boundary (`Engine::boundary_open`, `Document::fail_caught`), so
only a binding that really failed one triggers the rebuild, and a failing
binding outside every boundary only reports (`Document::whole_builds` counts
whole builds for the tests). An `async fn` remembers the boundary its handler was written
in (`Document::task_catchers`, read back when the task goes on), so a failure
after an `await` reaches it, a page's included. A run that fails its own
instance away leaves nothing behind: `apply_timer_requests` and `own_tasks`
skip a timer and drop a task of an instance that is no longer in the tree
(`Document::is_gone`). `retry()` counts in a sink the runtime takes after a handler;
the boundary is read from the scope the fallback's handler carries
(`rux_style::boundary_of_handler`). The scope of a handler written in a
boundary's children has that boundary's key
(`rux_style::catcher_of_handler`), which wins over its instance's boundary, so
a page's own handler fails the boundary around it. `rux check` builds each
fallback once with a stand-in error (`rux_style::check_hidden_fallbacks`) and
cuts it back; `drop_missing_fields_since` removes "no field" findings from that
build, and `stray_retry` (`rux-cli/src/permission_check.rs`) warns on a
`retry()` in a template outside every `<fallback>`. Reference: `07-script`,
"Error boundaries".

**Fetched documents.** `rux_runtime::fetch` (native only): `check_url` (https,
or http for loopback; no user name, no spaces), `fetch_text` (an `ureq` agent
with `max_redirects(0)`, up to three redirects followed by hand, each re-checked
and held to the first host; a non-2xx is an error; the body read to
`max_source_bytes`; UTF-8) and `fetch_document` (refuses a `use` of a non-native
file at its line, then `Document::from_source_sandboxed`). `rux_shell::run_fetched`
builds the event loop first, since that is what installs Rux's own native
modules (`install_rux_modules`) that loading reads, then fetches and shows the
document with `App::with_document`; the settings id is `fetched.<host>`.
`rux run <url>` in `rux-cli` calls it with `Sandbox::new()` or the
`--sandbox=` grants, and sets them as the process default so a window it opens
is sandboxed too.

`window.openRemote(url, options)` (`rux-shell/src/window_module.rs`
`open_remote`) checks the address (`check_url`, kind `address`) and the options,
works the terms out (`rux_runtime::window_open::remote_terms`: known grants,
never `settings` or `secrets`, no more than a sandboxed opener holds, read from
`rux_runtime::current_sandbox()`, and the opener's limits), queues
`Request::OpenRemote` and returns a `Window` at once. The shell
(`Shell::fetch_remote`) fetches the text on a worker thread with `fetch_text` and
sends `RuxEvent::Fetched` through the proxy; `Shell::finish_remote` builds the
document on the UI thread (`document_from_fetched`; a `Document` cannot cross
threads) and ends in `seat_child`, the tail it shares with `open_child`. A
failure calls `WindowHandle::fail` (`isOpen` false, `Window.error` set), warns on
the opener's panel and runs `onError`. `App::fetched` stops a reload of a
document that has no file. `rux check` reads the call in `window_open::check`
(`remote_findings`). `fetch.rs` compiles everywhere now, `check_url` being text
alone; the fetching half is native only.

**Remote views** (`<view r-remote>`; `rux-runtime/src/remote_view.rs` and
`remote_graft.rs`). The build marks the view's box (`rux_layout::RemoteMark` in
`Rare`) and records a `rux_style::RemoteSpec` (address, grants, props, listeners,
boundary); `Document::sync_remotes` keeps one child `Document` per marked box
(`remotes`: waiting, shown, failed; at most `MAX_LIVE` shown, held by a `Live`
guard). The shell calls `take_remote_fetches` after each event
(`Shell::start_remote_fetches`: a worker thread on desktop and Android, the
browser's `fetch` on the web) and hands the text back with `remote_fetched`
(`RuxEvent::RemoteFetched`). A load failure fails the recorded boundary or runs
`@error`. **One tree, one script per view:** after every build, restyle, arrival
and routed call, `graft_remotes` copies the child's `root` into the box as its
only child, rewritten by `rewrite`: each handler is the document's text behind a
tag (`\u{1}r<key>\u{1}`, not valid script) and each instance carries the same
tag (the page has no such instance, so `instance_gone` turns an unrouted field
read or write into a no-op), paths are the page's, and drag and drop, media,
non-remote or ungranted images and nested remote marks are removed. Calls the
shell makes for a grafted node (`apply_handler_*`, `dispatch_key`,
`apply_value_in`, `value_in`, `typed_value_in`) find the child by the tag
(`remote_route`, `in_remote`) and run it with its own terms current. Focus,
draft, interaction state and metrics are forwarded in the child's own paths;
timers, tasks, native signals, transitions and image arrival are stepped with
the page's; the document's viewport is its view's box (`forward_metrics` calls
`set_environment` with the box's size and the page's other answers, as an
`<iframe>` does), so its `@media` and viewport units follow the view and not
the window; the `take_*` queues come back in the page's paths. A top-level
`emit` goes to `emitted_out` and `after_remote` runs the page's `@name`
listener. `patch_values` skips a binding written in the loading children of a
shown view (`behind_remote`).

Drag and drop in a shown document (`rewrite`): handlers and `drag-data` are
the document's text behind the tag, `eval_literal` routes a tagged literal to
the document (the page evaluating it would run the document's code as its own),
and `group` and `accepts` carry the tag, so a page's source and a document's
target never match; `state_for` forwards `dragging` and `drag_over`, and a drag
event's `group` is untagged on its way in.

**Fetched bundles and their cache** (`bundle.rs`, `doc_cache.rs`, `fetch.rs`).
`bundle::Gatherer` reads the `use` lines and `<style src>` of each file
(`needs_of`: beside the file, then the entry's folder, exact spelling before
the hyphenated one) and says which address to ask for next; a 404 goes on to
the next place and is left to the load to report. Limits: 32 files, 4 MiB, each
file the sandbox's `max_source_bytes`, 10 s in all. `fetch::fetch_bundle` (a
thread; the web's `fetch_bundle_web`) drives it, and `Document::from_bundle`
loads the entry as `document.rux` from a `MemorySource` the document keeps
(`bundle_source`, put in by `make_current`, the page's put back by
`in_remote_with`), so no read of a fetched document reaches the app's folder.
`doc_cache::fetch_cached` is the freshness rule (see "Remote views" in
`07-script`); an entry holds each file's text, validators and a checksum under
`<cache>/documents/`, 50 MB, the least recently used going first.

**The sandbox.** A document that is not the app's own is opened under a
`rux_script::Sandbox` (`sandbox.rs`): `Limits` and the set of granted module
names. `Builder::sandbox` takes it; with none a document is trusted. At build
it refuses a file past `max_source_bytes` or `max_nesting`
(`rux_syntax::nests_deeper_than`, read before the lexer, skipping strings and
comments), sets `max_ops` from `steps_per_run`, and leaves compiled code out.
`native::builtin_aliases` takes the sandbox: a built-in the code uses and was
not granted is an error at its first use, and `window` and `app`, normally
always in scope, are left out unless granted. Markup reads them where the
scan cannot see, so the build also records each ungranted built-in name in
the thread-local `WITHHELD`, and `rux_phrasing` turns a "not defined" (or a
missing `pickFile`) for one into `sandbox::not_granted`. Explicit imports are checked at
their line (`Sandbox::allows`: anything of the module granted). A grant is a
string, `module`, `module.function` or, for `links.open` and `images`,
`...@host` (`Grant`, `check_grant`, `host_of`, `url_on` in `sandbox.rs`).
`Interp::native` asks again for every native call, the one place all of them
pass (sync, a method found by value, an awaited call), with the call's first
argument: `Sandbox::allows_call`. An image is asked by its URL
(`rux_runtime::remote_image_allowed`, `Sandbox::allows_image`). A host grant
matches the host or a subdomain of an `http(s)` address read as a browser does
(userinfo, port, case, a trailing dot; a backslash, a space, an IP literal or
another scheme never matches). `rux check` asks the same before the run:
`Engine::linked_context` copies the document's sandbox into
`check::Context::sandbox`, and `Checker::check_granted` calls
`Sandbox::could_call` for each linked native call, with the first argument
when it is written out (a computed one is left to the run). Memory is checked before the work: `Interp::grow_text` and
`grow_items` (no-ops without a sandbox) refuse past the text and item limits
and charge what a run builds to `run_alloc_bytes` (reset where the step count
resets); they sit in `binary`, a template, `+=` on a list and `method`'s
`guard_method` (`push`, `insert`, `unshift`, `concat`, `repeat`, the pads,
`replace`, `replaceAll`, map `set`), and a copy of a kilobyte costs a step.
`JSON.parse` takes a depth and an entry limit; a trusted document reads to
`json::TRUSTED_MAX_DEPTH` (512) deep, with no entry limit. After the outermost tracked run
`Interp::end_track` measures the globals it changed (`V::estimate_bytes`,
shared values once, an explicit stack) and, past `state_bytes`, puts them
back and reports it. In `rux-runtime`, `Document::from_source_sandboxed`,
`load_sandboxed` and `set_default_sandbox` set a thread-local the build reads
(`CURRENT_SANDBOX`, with the row limit and the engine's withheld built-ins); a
`Document` keeps its own terms (`terms`), and a process that holds several calls
`Document::make_current` before it builds, runs or paints one: the shell does at
`App::window_event`, `App::user_event`, `Shell::each` and `ask_close`. A load
leaves its own document current, so one document needs nothing. A window a
document opens loads under its opener's terms (`Document::load_window_from`,
also on a reload). A missed `make_current` falls back to the document loaded
last. Each file is refused before parsing when it is too big or its elements nest too
deep (`rux_parser::element_nesting_exceeds`); `rux_style::set_row_limit` cuts
the rows an `r-for` expands per whole build; `image_bytes` refuses a network
image without `images`. The playground (`start_web`, `set_web_source`,
`diagnose_web_source`) sets `Sandbox::playground()`. Reference: `07-script`,
"Security".

**A component has its own state.** Its `<script>`'s top-level `let`s run **once
per instance**, so three `<counter>` elements are three counts:
```rux
<!-- components/counter.rux -->
<view @tap="count = count + step"><text>{{ count }}</text></view>
<script> let count = signal(0); </script>   <!-- private to each instance -->
```
**A component's names are its own.** Its `<script>` runs in a scope of its own,
so its `let`s are private to the instance, and its template, handlers,
functions, `computed`s, `effect`s and lifecycle blocks see only its state, its
props, what it imports and what the runtime provides (`route`, `params`,
`query`, `can_go_back`, `can_go_forward`). A document signal is not among them:
a component that reads `theme` without declaring it is an error. The
same name declared on both sides is two different variables, and two components
may each declare a `fn` of one name. Anything a component means to be told comes
in as a **prop**, anything it means to report goes out as an **event**, and
state that several files share lives in a **store**: a `.rux` file with no
template that exports signals and the functions that change them, imported with
`use stores::cart;` ([Script](./07-script.md#modules)).

A handler carries its instance from the cascade to the shell, so the identical
handler text in two instances still writes to the right one. Props are
re-derived from the caller on every build and are **not** writable from inside.

A change to instance state is patched in place: the bindings that read it are
re-evaluated, and the document is not rebuilt, except where a prop carries the
state into a child component. Driven in `examples/component-state.rux`.

**An instance lives as long as it is on screen.** A component closed over by an
`r-if`, or a row that leaves an `r-for`, loses its state, and shows up new if it
comes back. This is the same rule a route view follows. Anything meant to
outlive being hidden belongs in a store.

**Events.** A component tells its caller that something happened with `emit`,
and the caller listens with `@event` on the tag:
```rux
<!-- components/stepper.rux -->
<view @tap="count = count + 1; emit(&quot;change&quot;, 1)"><text>{{ count }}</text></view>
<script> let count = signal(0); </script>
```
```xml
<stepper @change="total = total + event" />    <!-- payload arrives as `event` -->
```
The body of a listener is the **caller's** code and runs in the caller's scope,
the same rule slot content follows: a component with its own `total` cannot be
written to by mistake. `emit` with no payload leaves `event` undeclared rather
than defining it empty. An event nobody listens to is ignored, so a component
can offer more events than any one caller wants. An `emit` outside a component
has no caller and warns.

A listener is carried as text and never evaluated at build time, which is why it
is `@event` and not a prop: a prop is evaluated on every build, and a statement
that ran once per build would be the opposite of an event. A payload is read
where `emit` is written, so `emit("change", 0 - count); count = 0` reports the
count it had. A chain of components emitting at each other is stopped after 8
rounds with a warning.

Together with props this closes the loop: state can stay in the component that
owns it instead of being hoisted into the document so the document can see it
change. Driven in `examples/events.rux`.

`computed` and `effect` work inside a component, per instance and in that
instance's own scope. A computed re-reads when what it read moves (its own
state, its props or a store's signal), and is current when read after a write in
the same handler. One that reads a prop is worked out as the instance takes the
new prop, before anything is built from it, and not at all when only fields it
does not read moved. An effect re-runs on the same terms, is never woken by its own
writes, and a component's effect hears a change to its own state. Both are
dropped when the instance is.

`mounted` and `unmounted` run per instance in that instance's own scope. The
build is the only place that knows an instance has appeared or gone, and the
wrong place to act on it, so it reports both and the runtime runs the bodies
after the tree is in place. An instance dropped before either hook was reached
runs neither, and when one build swaps two components the leaver's `unmounted`
runs before the arriver's `mounted`. When the app closes, every instance still on
screen runs its `unmounted`. Driven in `examples/lifecycle.rux`.

Everything an instance starts belongs to it: a `setInterval`, and an `async fn`
a component's function calls, which stops at its `await` when the instance goes
and writes nothing afterwards. A component can import a native module (`use
native::people;`) and call it like the document does, and follow a `rux::Signal` Rust sets. `now()`,
`cancel(handle)` and the rest of the script's built-ins are available inside a
component as anywhere ([Script](./07-script.md)).

### Routing

A `<router>` renders the one `<route>` whose path matches, and a route maps a
path to a component, so a page is a component like any other:
```xml
<router>
  <route path="/"          view="home-page" />
  <route path="/crew"      view="crew-list" :crew="crew" />
  <route path="/crew/:id"  view="crew-detail" :crew="crew" />
  <route fallback          view="lost-page" />
</router>
```
Like `<slot>`, a router leaves **no box of its own** behind: the matched view
expands in its place. Routes are tried in the order written and the first match
wins, so a `fallback` can sit anywhere among them. A path nothing matches and no
fallback catches renders nothing, and warns.

**Every route's `view` is checked at load, not on arrival.** Whether a name is
imported is a fact about the file rather than about which page is showing, so a
`view` naming nothing is an **error** on every page, and `rux check` exits
non-zero.

**A `to=` that matches no route is reported too.** Tapping a dead link leaves the
router with nothing to render, so the address written in the markup is compared
with the routes written beside it before anyone taps. Only the written-out `to=`
is checked: `:to` is built from a row's own data, and a path that exists for row
3 and not for row 4 is a data problem rather than a markup one. The check runs through the router's own matcher, so `<route fallback>`
answers for everything and a document with no `<router>` says nothing at all
(which is what a component holding links needs).

**The path is an ordinary signal called `route`.** That is the whole design:
`{{ route }}`, `r-if="route == \"/about\""` and `:class` already understand
navigation, and a route change reconciles the router's subtree rather than
rebuilding the document.

**Parameters.** A `:name` segment matches anything and is handed to the view as
a prop, so `/crew/grace` reaches `crew-detail` with `id` set to `"grace"`. A
match must account for the whole path, not just its front, or `/` would match
everything. A trailing slash is not a difference.

**Nested routes.** A `<route>` may contain `<route>` children, and the parent's
view places a `<router-view />` where they render:
```xml
<router>
  <route path="/" view="home-page" />
  <route path="/crew" view="crew-list">
    <route path=""            view="crew-empty" />
    <route name="crew-detail" path=":id" view="crew-detail" />
  </route>
  <route fallback view="lost-page" />
</router>
```
A child path is **relative** unless it begins with `/`, so a section can be moved
by editing one line. `path=""` is the index route: it fills the outlet at the
parent's own path, and without one `/crew` renders the list with an empty outlet
rather than an error. `<router-view />` leaves no box of its own, like `<slot>`.

The parent **stays mounted** while the child changes under it, so a list keeps
its state and its scroll position as you move between the things it lists.

Parameters are **merged down the chain**: a child view sees what its parent
captured, and the `params` signal outside the router sees what a child captured.
A name resolves to its **full** path, built from its ancestors, so
`pathFor("crew-detail", { id: "grace" })` returns `/crew/grace` from a name
written on the child.

A path that matches a parent but nothing under it is not a half match: the whole
branch fails and the next sibling is tried, ending at the fallback. That is why
`/crew/grace/extra` lands on `lost-page` rather than on the crew list.

Two mistakes are reported rather than rendered as silence: a route with children
whose view never places a `<router-view />`, and a `<router-view />` in something
that is not a route's view.

**Links.** `to="/path"` makes an element tap to that path, announce as a link
rather than a button, and match `:current` when it names the path you are on,
which is how a nav bar shows where you are:
```css
.tab:current { background: #89b4fa; color: #11111b; }
```
`:to="…"` is the computed form, for a list whose every row links somewhere
different (`:to="&quot;/crew/&quot; + member.id"`). An explicit `@tap` wins over
both, so a link can still do something else on the way.

**Parameters are also readable from outside the matched view**, as `params`:
```xml
<text r-if="params.id != ()">viewing: {{ params.id }}</text>
```
The view gets them as props, which is enough for the view. It is not enough for
a title bar or a breadcrumb, which sit in the document's own layout and are not
the matched view. `params` empties when a route captures nothing, rather than
keeping the last page's answer.

**History.** `navigate("/path")`, `replace("/path")`, `back()` and `forward()`
are callable from any handler. History is one list with a cursor, so going back
and then somewhere new drops what was ahead. Navigating to where you already are
is not a visit, or tapping the current tab would fill the history with repeats.
On the desktop, **Alt+Left / Alt+Right** and the mouse's side buttons walk it,
and on Android the Back button goes back, then asks the `<screen>`'s `@close`
when there is no page left.

`replace` goes somewhere *instead of* where you are, overwriting the current
entry, and it is what a redirect needs rather than a nicety. Redirect with
`navigate` and the redirecting page stays in the history, so Back lands on it
and is redirected forward again: the Back button appears broken and nothing in
userland can fix it.

**`can_go_back` and `can_go_forward`** are signals, so a history button can grey
itself out:
```xml
<view class="step" :class="{ dead: !can_go_back }" @tap="back()">
```
Signals rather than functions because what they are for is disabling a control,
and disabling a control is a class, and a class reads signals.

**Query strings** are read through a `query` map, and are not part of the path:
```xml
<text>looking for {{ query.q }}</text>   <!-- /search?q=dark+mode -->
```
`route` stays `/search`, so every `route == "/search"` already written keeps
meaning what it says. A query is an argument to a page rather than a different
page, so it takes no part in matching either. The history stores the whole
address, so going back to a search restores what was being searched for. `+` is
a space and `%xx` is decoded; a key with no `=` is present and empty; a repeated
key keeps the first.

**Named routes.** A path is written into every link that leads to it, so a URL
scheme that can never be changed afterwards is not much of a scheme. Name a
route and build its path with `pathFor`:
```xml
<route name="crew-detail" path="/crew/:id" view="crew-detail" />
...
<view :to="pathFor(&quot;crew-detail&quot;, { id: member.id })">
```
It returns a **string**, so it composes with `to`, `:to`, `navigate` and
`replace` rather than needing a second form of each. Values matching a `:name`
segment fill it; whatever is left over becomes a query string, which is what
makes `pathFor("search", { q: "rust" })` work for a route with no parameters
at all. Values are escaped on the way in and unescaped on the way out, so an id
containing a `/` survives the round trip. A missing parameter or an unknown name
warns, and produces a path that visibly does not work: landing on the fallback
page is a bug you can see, and landing on the wrong record is not.

`route`, `params`, `query`, `can_go_back` and `can_go_forward` are all provided,
and all reserved: a script declaring one is warned rather than quietly
overwritten.

**A route's view starts fresh when you return to it.** Instance state is keyed by
template position, so *keeping* it across a visit is what would happen by
accident; anything meant to outlive a visit belongs in a store. Driven in
`examples/router.rux`.

**An app can open on a page other than its first one**, which is what a link
someone shared arrives as. On the desktop that is a flag:
```text
rux run app.rux --route /crew/grace
```
The arrival page is the *first* page, not the second: there is no `/` behind it,
because no one visited one, so Back has nowhere to go. Saving the file while a
page other than `/` is showing reloads onto that page instead of jumping home,
so an edit to a page three taps in can be seen.

**A link from outside the app** arrives the same way. On Android, `[app] scheme`
(`myapp://settings` opens the app on `/settings`) and `[app] link-hosts` (https
links to those domains) in `rux.toml` make the app a target for such links, and
`rux run --device --route` sends one for real. A running app navigates to the
link's path, a closed one opens on it, and a route guard sees `linked` (below).

**On the web the URL bar is the app's address bar**, if the page hands it over:
```js
start(canvas, source, "/");     // served at the root of a domain
start(canvas, source, "/app/"); // served from a subdirectory
start(canvas, source);          // leave the URL alone
```
The base is subtracted from the URL, so an app is written the same way wherever
it is deployed: the route is `/crew`, the URL is `/app/crew`. With a base given,
opening a URL opens that route, navigating adds a history entry, and the
browser's own Back and Forward walk the app, including a long-press that jumps
several entries at once. Each entry carries its position in the history, which
is what makes a multi-entry jump one move rather than a guess about direction.

Passing no base leaves the URL untouched, and that is the default on purpose:
the playground runs documents written by whoever is typing into them, and one of
them containing a `<router>` must not be able to rewrite the address of the page
hosting it.

A web app built with `rux build --target web` passes the base `/` itself, so its
routes are in the URL bar, and it carries its components, so a `<router>`
renders its views. The playground has no files: a `<router>` there can only use
`route` in `r-if` and `:class`, as in `r-if="route == &quot;/about&quot;"`.

**Scroll restoration** is on, and `<router restore-scroll="false">` turns it off.
The flag means **remember**, not *always restore*: a page you open starts at the
top, and a page you go **back** to comes back where you left it. Which of the
two you get is decided by how you arrived rather than by a preference, which is
what every platform does. A flag meaning "always restore" would drop you into
the middle of a page you had just opened for the first time, which reads as a
bug. Turned off, every arrival is the top. A redirect through `replace` is an
arrival, not a return, so it lands at the top too.

Offsets are stored on the **history entry**, not on the route. A scroll region
is identified by its position among the scrolling boxes in tree order, so those
ids only line up when the tree has the same shape, and an entry is always one
route: by the time the offsets are read back, the shape is the one they were
recorded against.

**After Android kills the app.** Android ends a backgrounded app whenever it
wants the memory, and a phone of ordinary size wants it within seconds of Home.
The activity keeps the whole history, each entry with its offsets, and the
focused field with its text and caret, and puts them back before the first
frame, so coming back looks like the app never left. Every other field keeps
its text too, and a select its choice, if that is still one of its options. The page on screen gets
its scroll back even with `restore-scroll="false"`: that flag is about Back and
Forward, and here the person never left the page. The guards are asked again
about that page, because the new process has only the first values of its
signals, and one that refuses or redirects sends the app there as an arrival,
with the rest of the old history dropped. A password field comes back focused
and empty, and so does a card number, a security code, a one-time code, or
any field its author marked `autocomplete="off"`, which is what that attribute
asks of a browser's history too: the platform keeps saved state on disk. **Signals are not kept**: an app's data is its own to save.
**No handler runs while the page is put back**: not a field's `@input`, not a
select's `@change`, not the `@focus` of the field that gets focus again, as a
browser runs none when it refills a form. The person did none of those things,
and replaying them ran them out of order (a select's `@change` that wrote into
another field put back an older value than the one left there).

**After a phone's browser discards the tab.** A browser does to a background
tab what Android does to a background app, and brings it back by loading the
page again. A web app that owns its address (`start` was given a `base`, as a
built app's page is) keeps the same state in the tab's session storage, and
puts it back when the page is reloaded, walked back or forward to, or restored
after a discard. A link followed or an address typed is a new visit and starts
fresh, and so does a page whose URL no longer names the route that was on
screen. The playground keeps nothing, since it runs whatever is typed into it.

**Route guards.** `guard="expr"` on a `<router>` runs on every navigation; on a
`<route>` it runs whenever that route is part of what matched, so a guard on a
section covers every page inside it without being written on each one. Outermost
first: a section's guard is the coarser question, and answering it second would
mean running the finer one for a place you were never going to reach.

The answers are vue-router's: **`false` cancels**, **a string redirects to that
path**, and **anything else allows**. Anything else includes `()`, which is what
a guard body with no explicit answer evaluates to, so the usual shape is object
or say nothing:

```rux
<route path="/sent" view="outbox" guard="gate()" />
```
```rux
fn gate() {
  if !signed_in {
    return "/login";
  }
}
```

`to` and `from` are in scope, along with whatever parameters the guard's own
level captured, so a guard on `/crew/:id` can read `id` and decide about that
member rather than only about the section.

**`linked` says whether something outside the app started the navigation**: a
deep link or App Link on Android, a URL opened or typed in a browser, or
`rux run --route`, which stands in for one. A route is input any app on the
phone or any web page can send, so `myapp://delete?id=4` arrives exactly as an
in-app tap on that link would. A page that acts on arrival is the mistake; a
guard is the place to catch it, and without `linked` it could not tell the two
apart:

```xml
<route path="/delete" view="delete-page" guard='if linked { "/confirm" }' />
```

**A guard runs before the history moves**, which is the whole reason it is here
rather than in a page: a refused navigation leaves no entry behind and opens no
route transition, and by the time a page could refuse to render itself both have
already happened. It follows that **Back, Forward and a deep link go through
guards too**. A guard written on `navigate` alone would protect nothing, since
Back reaches the same page without passing it, and Back is how anyone leaves a
login screen.

A guard that redirects to the path it was asked about has allowed it. A circle of
redirects is cut off after eight and reported, the same bound and the same reason
as an `emit` chain.

**A guard that fails to evaluate refuses**, and this is the one place in Rux
where a failing expression does not fall back to something harmless. Everywhere
else the document carries on with a benign default: an `r-if` goes false, a
`{{ }}` goes empty. A guard has no benign default, because its two answers are
"let them in" and "do not", and the reason anyone writes one is the second.
`guard="user.is_admin"` with `user` still loading is syntactically fine, so the
load-time check passes. The route is unreachable until the guard is fixed, and
the overlay names the expression and the reason.

**Guards are synchronous.** A guard is an expression, and an expression cannot
`await`, so a guard cannot wait for a network answer; it decides from state that
is already there. Fetch first, then navigate.

A guard is compiled at load, on the same terms as a `@tap` handler, so a syntax
error in one is reported without anyone having to navigate. It hides longer than
a handler otherwise would: nobody taps a guard, so a broken one is found by
whoever navigates, and what they see is a link that does nothing.

### Accessibility

On the desktop, Rux publishes a real accessibility tree through **accesskit**, so
a screen reader (Narrator/UI Automation on Windows, AT-SPI on Linux,
NSAccessibility on macOS) can enumerate and describe the UI. Android and the web
publish no tree. Roles are resolved during the build, where the tag and `type=`
are still known:

| Markup | Role |
|---|---|
| `<text>` | Label (`role="heading"` → Heading) |
| `<view @tap>` / `<button>` | Button, **named by the text inside it** |
| `to="/path"` on anything | Link, so navigating is announced as going somewhere |
| `<input>` | TextInput · `type="textarea"` → MultilineTextInput · `type="select"` → ComboBox · `type="date"` → DateInput · `type="file"` → Button, its value the chosen name |
| `<input type="checkbox">` / `="radio"` / `="switch"` | CheckBox / RadioButton / Switch, with live **checked** state |
| `<input type="slider">` | Slider, its value the number |
| `<image alt="…">` | Image |
| `<audio controls>` | Group named "Audio"; its seek bar is a Slider named "Seek" |
| `<video>` | Image named "Video" (Group with `controls`) |
| a scrolling box | ScrollView |
| `role="…"` on anything | that role, overriding the implicit one: `heading`, `button`, `label` (`text`, `paragraph`), `link`, `checkbox`, `radio`, `textbox`, `combobox` (`listbox`, `select`) and `image` (`img`) are known, any other value is a plain group |

**The accessible name** comes from, in order: an authored `label="…"` (or
`aria-label`, or `alt=` on an image), then a `<text for="…">` pointing at the element's `id`, then, for
inputs only, the `placeholder` as a last resort. A hint never outranks a real
label. Controls also expose their **value**, and the platform's focus follows the
focused input.

```xml
<text for="email">Email address</text>
<input id="email" r-model="email" placeholder="you@example.com" />
<!-- announces as: "Email address, edit" -->
```

Plain layout boxes are **not** exposed, a tree full of anonymous groups is worse
than a short one. `r-show="false"` elements are absent from the accessibility
tree, not merely invisible (in the layout they keep their space). The whole tree is rebuilt per frame but only published while assistive
technology is actually attached, so it costs nothing otherwise.

**Not built:** accesskit *action requests* (a screen reader asking to click or
focus an element) are received and dropped, not dispatched into the app; there
is no nesting or landmark structure (the tree is flat under the window); and
nothing announces a change, so a toast, a validation message or a list that
finished loading is silent to a screen reader (no live regions).

### Errors & the dev overlay

Mistakes are shown **in the window**, not only on a stderr nobody running a GUI
app is watching.

- **A file that won't load** opens the window with a red panel naming the file and
  the failure. Parse errors carry a **line and column**, numbered against the whole
  `.rux` file (not the `<template>` section), so they line up with the editor
  gutter: `parse error at line 6, column 16: mismatched closing tag: expected
  </view>, found </vieww>`.
- **A hot-reload that fails keeps the last good UI on screen** and says so
  (*"showing the last version that loaded"*), so a typo mid-edit neither blanks
  the window nor passes unnoticed. Fixing the file clears the overlay; the window
  keeps its size and pointer state across the reload.
- **A document that builds but has dead CSS or a failing expression** gets a
  quieter amber panel listing what does nothing: unhonored properties, unknown
  pseudo-classes, undefined `var()`s, unsupported `@media` conditions, and
  **expressions that failed**, such as ``expression `dubble(2)` failed: there is
  no function `dubble` taking 1 argument``. Long lists are capped at six with a
  count of the rest; everything still goes to stderr. The panel is red when
  anything in it is an error.
- **Every finding carries its line**, numbered against the whole `.rux` file:
  a handler on its own attribute's line, an `r-if` or `r-for` on the directive,
  a `{{ }}` on its text run, a CSS warning on its rule. `rux check --format json`
  and the editor gutter place them the same way.
- **A finding raised inside an imported component names that component's file**
  and its own line, not the document that imported it.
- **Some of these are errors, even though the document built.** A load either
  works or does not; that is separate from whether what loaded is *right*. An
  expression that cannot resolve, a missing property (`{{ user.nmae }}`), a type
  that does not fit, an `@event` the runtime never dispatches and a value on a
  valueless directive are all definitely wrong, so `rux check` exits non-zero
  for them. The window still runs the app: blanking it over a typo mid-edit
  would be worse than useless. Type findings are described in [Types](./07-script.md#types);
  every page and every component is checked in its own file and scope, and a
  script that does not parse fails its load at its line.

  **Reading an undefined name is an error in the app's document and a warning
  in a component opened on its own.** The document has no caller, so a name it
  does not declare can come from nowhere, and neither can one in a component it
  builds. A component opened by itself (`rux check components/stat.rux`) may be
  handed names by a caller: one it declares with `prop` is owed and is not
  reported at all, and any other stays a warning. Declaring a `prop` makes a file
  a component whoever opens it.
- **Load-time findings stay listed.** The import, prop and attribute checks read
  the whole template once, at load, and are kept on the document and put back
  after each rebuild, so a bogus `@frob` on a page with a `mounted` block is
  still reported.
- **Tapping the panel dismisses it**, and it says so. The dismissal is remembered
  against *those* diagnostics, so it lasts exactly as long as the document's
  problems are the same ones: fix a warning, or introduce an error, and the
  panel comes straight back. A press landing on the panel does not reach the app
  under it either.
- **`print(x)` output waits in a corner badge.** Prints show as one line in the
  bottom right ("3 printed: …") that a tap opens into the panel, below the
  findings; a print never brings back a panel dismissed for warnings.
- **A tap that fails is listed when it fails**, on the desktop, the web and
  Android alike: a handler that throws, a loop stopped for taking too long, a
  limit a sandboxed document reached. It stays listed until a later tap fails
  differently or the file reloads, as the last print stays, and a failure a
  `<boundary>` caught is listed too. A timer's failure is listed at the next
  build. (Until 2026-11-27 it reached only stderr, which the web does not
  have: a tap keeps what it raised in `tap_warnings`, held as each run ends,
  and every build puts it back beside the load checks.)

- **A handler or a `fn` that calls something which cannot exist** is reported
  at load, before anything is tapped, with the line of the call. Every `@event`,
  every route `guard` and every `fn` body in `<script>` is checked, including the
  ones behind a false `r-if` and the ones nothing calls yet.

  **Names, not argument counts.** A name that is registered nowhere, defined by
  no `fn` and built into nothing can never resolve under any state, so saying so
  cannot be a false alarm. A call with the wrong number of arguments to a `fn`
  is reported too, naming how many it takes.

  One case is reported by shape rather than by name: **`signal.set(x)` and
  `signal.get()`**, the old signal API, which ordinary assignment replaced.
  `tasks.set(0, "x")` on an array signal is legitimate and stays silent, while
  `searching.set(true)` is reported with the assignment to write instead.

Every shipped example is checked to load **warning-free**, so a noisy overlay in
`examples/` is a test failure.

**The browser playground shows the same diagnostics**, in the page rather than
only on the canvas. `rux-web`'s `diagnose(source)` sets the document and returns
the error (with line and column) and every warning (with its line) as JSON; the
page lists them under the editor and each one that knows its line is a button
that selects that line. It runs on load as well as on Run, since a shared link
carries its source in the URL hash.

---

## Gotchas (these will bite)

1. **A string literal inside a double-quoted attribute** is written with
   `&quot;`, as in HTML: `r-if="city != &quot;&quot;"`, or the attribute is
   single-quoted, `@tap='name = ""'`. Entities are decoded in attributes and
   in text alike, `{{ }}` included, so `Tom &amp; Jerry` shows `Tom & Jerry`.
   `'x'` in a script is a string of one character, equal to `"x"`.
2. **A component cannot see the document's signals.** It sees its props, its
   own state, its imports and `route`, `params` and `query`. Pass a value in as
   a prop, report out with `emit`, and share state through a store (see
   Components).
3. **A component tag takes only its declared props**, listeners and `r-`
   directives. `class`, `style`, `id` and `to` on one are errors: put them on an
   element inside the component, or wrap the tag in a `<view>`.
4. **`text-align` needs a box wider than the text** (set a width, or the element
   must fill), or there's nothing to align within.
5. **A scroll container needs a bounded height** (`height`, `max-height`, or a
   `flex-grow` slot). Without one it just grows and there is nothing to scroll.
6. **Rows inside a scrolling flex column need `flex-shrink: 0`.** Otherwise the
   column squeezes them all in to fit and, again, nothing scrolls. CSS does this
   too. It is the single most common "why won't it scroll" trap.
7. **A word longer than its box overflows** unless you set `overflow-wrap:
   break-word`, since nothing can shrink below min-content. CSS does this too.

---

## Known gaps / backlog

What is not built, or not yet verified. The roadmap ([06](./06-roadmap.md)) has
the order and the reasons.

- **Physics.** Kinetic scrolling is built; momentum beyond it, rubber-banding and
  spring easing are not.
- **Live regions.** Nothing announces a change to a screen reader. The same
  section has two related gaps: accesskit action requests are dropped, and the
  tree is flat with no landmarks.
- **Accessibility off the desktop.** Android and the web publish no accessibility
  tree.
- **Pinch and rotate.** Touch reporting carries every finger, but nothing turns
  two fingers into a pinch or a rotate.
- **`hyphens: auto`.** It needs a hyphenation dictionary per language and a
  `lang` attribute, and a soft hyphen draws no hyphen where a line breaks at it.
- **Video on macOS and Linux.** `<video>` plays on Windows, Android and the web;
  elsewhere `@error` fires with `kind` `"unsupported"`.
- **iOS.** `rux build --target ios` is named and refused.
- **Real-phone checks.** Cases in [User tests](./08-user-tests.md) marked
  "unverified ... no phone" (selection handles, action keys, autofill, the soft
  keyboard physically rising) were driven on the Android emulator or under
  browser touch emulation, not on hardware. `rux doctor` reports the toolchain,
  not the attached device.
- **A capability model for native code.** A native module has full trust.
  The sandbox for untrusted documents is built; what is left of it is listed
  in the roadmap, v0.10 item 2.
- **Dropping files from the system.** A file dragged onto the window from the
  desktop or a file manager is not received; drag and drop between elements is
  built (see `07-script`, "Drag and drop").
- **Multiple windows on Android and the web.** `window.open` is desktop only
  (`window.canOpen`); see `07-script`.
- **CSS left out:** table properties, `writing-mode`, `column-span`, and
  `user-select` on static text outside a field.

---

## Where the design docs are still right

The [rationale](./01-rationale.md)'s laws still guide changes and the code
follows them: **layout lives in CSS, not markup** (no `<Padding>` or `<Center>`
widgets), **an element has a fixed set of events** the author binds to, **meaning
beyond the element set is a `role`**, and **reuse mature crates** (lightningcss,
taffy, parley, vello, winit, accesskit). Two details in it are out of date: the
element count (there are fourteen, not six: `<screen>`, `<view>`, `<text>`,
`<image>`, `<icon>`, `<path>`, `<button>`, `<input>`, `<audio>`, `<video>`,
`<slot>`, `<router>`, `<route>` and `<router-view>`), and the script, which is
Rux's own language and not rhai.

The [architecture](./04-architecture.md) is current: the pipeline (parse,
cascade, reactive graph, layout, paint and present, with a file watcher), the
crate layout and the reused-crates table describe what is built.

The [spec](./02-spec.md) is the v0.1 design surface and the [guide](./03-guide.md)
a tutorial written before the runtime existed. Both are history, and parts of
each are false. The script reference is [Script](./07-script.md): the language, its types, and the
calls the runtime gives a script.
