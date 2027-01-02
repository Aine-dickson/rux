# Field report: Mava Studio 2

Mava Studio 2 (`github.com/Mava-labs/mava_studio_2`, private) is a course authoring studio whose whole interface is written in Rux, with its domain in Rust behind a `native/` crate. It is the first application of this size built on Rux outside this repository. Every limit it hits is recorded here as it is found, and mirrored in Mava's own `docs/upstream-limits.md` under the same number.

Each entry says what Mava needed, what happened, how to reproduce it, what Mava does meanwhile, and its status here.

## MS-001 `rux build` from a `-dev` CLI names unpublished crate versions

- **Found:** 2026-10-12, Mava feature F01 (workspace and crate layout), `build/v0.8` at `cb7e026` (CLI installed from the checkout).
- **Mava record:** L-001.
- **Limit:** for an app with a `native/` crate outside this repository, `rux run` builds against the checkout the CLI was built from (`native::run` passes `default_rux_source()`), but `rux build` does not: `build_command` starts with `rux_source: None`, so the wrapper manifest names `rux-shell = "0.8.0-dev"` and `rux-runtime = "0.8.0-dev"` from crates.io, which never has a `-dev` version. The build fails with `no matching package named rux-native found`.
- **Reproduction:** any project with a `native/` crate depending on `rux = { package = "rux-native", version = "0.8.0-dev" }`, outside this repository; run `rux build` in it.
- **Mava workaround:** `rux build --rux-source "C:/Users/USER/Mobile/UI research"`.
- **Suggested fix:** let `build_command` default `rux_source` to `default_rux_source()` as `rux run` does, so both commands agree on where the Rux crates come from.
- **Status:** fixed 2026-10-12, as suggested. `rux run --device` had the same gap and takes the same default. A released `rux` still names published versions, and `--rux-source` still overrides. The Mava workaround can go.

## MS-002 The window title and initial size cannot be set by the app

- **Found:** 2026-10-12, Mava feature F01, same build.
- **Mava record:** L-002.
- **Limit:** the desktop shell always titles the window `Rux · <entry file name>` and opens it at 420 × 640 logical pixels (`rux-shell/src/lib.rs`, where the window attributes are built). `[app] name` in `rux.toml` is not used for the title, and there is no way to ask for a desktop-sized, resizable-from-larger, minimum-size or maximised window. A desktop authoring application needs its own name in the title bar and a window sized for a canvas, panels and an inspector.
- **Reproduction:** `rux build` any app whose `rux.toml` sets `[app] name = "Mava Studio"`; run it. The title reads `Rux · app.rux` and the window is phone-sized.
- **Mava workaround:** none yet; the author resizes the window by hand. Needed by Mava feature F05 (Studio shell).
- **Suggested fix:** take the title from `[app] name` (falling back to today's title for a bare `rux run file.rux`), and accept window settings in `rux.toml`, for example `[window] width`, `height`, `min_width`, `min_height`, `maximized`.
- **Status:** fixed 2026-10-12. The title is `[app] name` whenever a `rux.toml` is found, under `rux run` and in a build alike. A `[window]` table takes `width`, `height`, `min-width`, `min-height` and `maximized`, every one optional. The keys use dashes like the rest of the manifest, and the underscore spelling is refused by name. `--preview` still sizes the window as its device. A file with no manifest keeps `Rux · <file>` at 420 × 640. Documented under "The desktop window" in `site/content/tooling/build.md`. One behaviour change: `rux run` now reads the `rux.toml` above the file it runs, so a broken one stops `rux run` as it already stopped `rux build`.

## MS-003 Native code cannot push a change to the Rux side

- **Found:** 2026-10-13, Mava feature F05 (Studio shell, core bridge), `build/v0.8` at `812f71e`.
- **Mava record:** L-003.
- **Limit:** a native module is call and return only. Rust can answer a call a document makes, but has no handle with which to set a signal, send an event or wake a handler later. Mava's domain announces every change as an event, and the Studio's panels are meant to follow those events. That works only while every change starts with a Rux call. It breaks for a background save that finishes or fails, a file changed on disk, and, from Mava F11, a Prismal simulation producing frames at frame rate, which has to reach the screen without being asked each frame.
- **Reproduction:** a `#[rux::resource]` whose state changes on another thread (or from an `async` export that keeps running) has no way to make the screen show the change until the document next calls in.
- **Mava workaround:** temporary. Every call that can change what the Studio shows returns a whole view record, and the document assigns its signals from it. Polling from `setInterval` was rejected as costly and laggy.
- **Suggested fix:** a channel from native code into a document, for example an exported `rux::Sender<T>` (or a callback value) that Rust holds and that delivers `T` to a handler, or writes a signal, on the UI thread. Mava needs it by its F11 at the latest.
- **Status:** fixed 2026-10-13 on `build/v0.9`, as a signal. `#[rux::export] pub static FRAME: rux::Signal<Frame> = rux::Signal::new();` is `frame` in its module, typed `Frame?`; Rust calls `FRAME.set(frame)` from any thread, the window wakes, and every binding and `effect` that read it updates on the UI thread. The latest value wins, so frames at frame rate are drawn once per paint with the newest. There is no ordered event queue yet: a signal holding a revision number or a status covers "something changed, read again", and a queue can come if Mava needs every event in order. Documented under "Signals from Rust" in `docs/07-script.md`.

## MS-004 No application keyboard shortcuts

- **Found:** 2026-10-13, Mava F05, same build.
- **Mava record:** L-004.
- **Limit:** keys reach only a focused text field, where the shell handles Ctrl+A, C, X and V itself (`edit_focused`, `text_shortcut` in `rux-shell`). A document cannot bind a key or chord to a handler, so a desktop app cannot give Save, Undo and Redo their platform shortcuts (Ctrl+S, Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z, and Cmd on macOS). Ctrl+Z inside a text field is also not undo there.
- **Reproduction:** in the Studio, make a change, click outside the title field, press Ctrl+Z: nothing happens.
- **Mava workaround:** toolbar buttons. The keyboard half of Mava's F05 done line waits on this.
- **Suggested fix:** document-level key handlers, for example `@key` on `<screen>` (and on any element, firing for focus inside it) with `event.key`, `ctrl`, `shift`, `alt`, `meta` and a way to stop the shell's own handling; or a declared shortcut table. Text fields should keep their own editing keys unless a handler claims them.
- **Status:** fixed 2026-10-13 on `build/v0.9`, as suggested. `@key` on any element and on the `<screen>`, with `event.key`, `ctrl`, `shift`, `alt`, `meta`, `primary` (Ctrl, or Cmd on macOS) and `repeat`; answering `false` takes the key. A focused text field handles the keys it uses before the `@key`s around it, so Ctrl+Z in the title field is the field's own undo and outside it reaches the Studio's. Text fields now have undo and redo (Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z), grouped as a browser groups typing. Documented under "Keys" in `docs/07-script.md`.

## MS-005 No file dialogs

- **Found:** 2026-10-13, Mava F05, same build.
- **Mava record:** L-005.
- **Limit:** there is no way to ask the person for a file to open or a place to save. Mava's Studio opens and saves `.mava` projects, and imports images from Mava F10.
- **Reproduction:** none; there is no API.
- **Mava workaround:** the app's native crate opens the system dialogs itself with the `rfd` crate. It works on Windows, blocks the UI thread while the dialog is open, and pulls GTK 3 into a Linux build.
- **Suggested fix:** built-in open and save dialogs (filters, a suggested name, multiple selection), awaited from script, with the platform's own picker on Android and the browser's on the web.
- **Status:** fixed 2026-10-13 on `build/v0.9` for the desktop. `await pickFile(options)`, `pickFiles(options)` and `pickSaveFile(options)`, with `title`, `filters`, `folder` and `name`, give paths (or `none`, `[]` when cancelled). The window keeps painting while the dialog is open, and Linux uses the desktop portal, so no GTK. The web and Android throw `unsupported` until their pickers are built, since neither gives a path. The `rfd` dependency in Mava's native crate can go. Documented under "File dialogs" in `docs/07-script.md`.
- **Changed 2026-10-23 (breaks Mava's call sites):** `pickFile` gives a `File?` and `pickFiles` a `File[]`, the value an `<input type="file">` binds, so one way to pick a file works on every platform once the web's and Android's are built. **Where Mava used the result as a path, write `.path`** (`project.open(p)` becomes `project.open(p.path)`); `rux check` points at each place. A `File` also has `name`, `size`, `type`, `url` (what `<image :src>` shows, for an imported image) and `await file.text()`. `pickSaveFile` still gives a path.

## MS-006 Closing the window cannot be intercepted

- **Found:** 2026-10-13, Mava F05, same build.
- **Mava record:** L-006.
- **Limit:** `WindowEvent::CloseRequested => event_loop.exit()` in `rux-shell`: the window closes and the process exits at once. An app cannot ask "save changes?", cannot refuse the close, and gets no hook to flush state (it is not clear that `unmounted` runs).
- **Reproduction:** start a project in the Studio without saving it, close the window: it is gone without a question.
- **Mava workaround:** projects with a file are saved after every change, so only a never-saved project can be lost.
- **Suggested fix:** a close request a document can answer, for example `@closerequest` on `<screen>` with `event.preventDefault()` (or an awaited handler returning whether to close), and `unmounted` guaranteed to run on a normal close.
- **Status:** fixed 2026-10-13 on `build/v0.9`, desktop and Android. `@close` on the `<screen>` answers as a route guard does (`false` keeps the app open); `close()` closes without asking again; a save that waits is `@close` answering `false`, then `await` the save, then `close()`. `unmounted` now runs on every close, every component's first, then the document's: it never ran before, on a close or a hot reload, which answers the "not clear that `unmounted` runs". The web does not ask `@close` yet and says so in the console. Documented under "Closing the app" in `docs/07-script.md`.

## MS-007 No storage for an application's own settings

- **Found:** 2026-10-13, Mava F05, same build.
- **Mava record:** L-007.
- **Limit:** a desktop app has no Rux-provided place for small per-user state (Mava's recent projects list). The web build has session storage; the desktop shell has nothing.
- **Reproduction:** none; there is no API.
- **Mava workaround:** a file in the user's data folder, located with the `dirs` crate from the native crate.
- **Suggested fix:** a small key-value store per app id (`[app] id` in `rux.toml`), the same API on every target. Low priority for the Studio, higher for Mava's learner runtime, which may run on the web.
- **Status:** fixed 2026-10-13 on `build/v0.9`, as suggested. `settings.get(key)`, `settings.set(key, value)` and `settings.remove(key)`, with nothing to import, kept per `[app] id` in the platform's app-data folder (`%APPDATA%\<id>\settings.json` on Windows), the app's files on Android and `localStorage` on the web, each `set` written at once and safely. The `dirs`-based file in Mava's native crate can go. Documented under "Settings" in `docs/07-script.md`.

## MS-008 A script function takes over a native resource method of the same name

- **Found:** 2026-10-14, moving Mava's Studio to `build/v0.9` at `f2bde76`.
- **Mava record:** L-009.
- **Limit:** a document with a script `fn save()` and a native resource `studio` whose methods include `save` cannot call `studio.save()`. `rux check` takes the method call for the script function and refuses it: `a <script> function calls save with 1 argument, and save takes 0 arguments, so the call fails the moment it runs`. A store's `box.save()` and a built-in method such as `parts.join("-")` beside a script `fn join()` are not affected, so it is specific to methods on a native value. An app's own actions and its resource's methods are naturally the same words (save, open, close, undo), so this will recur in every app with a native resource.
- **Reproduction:** in Mava's `studio/app.rux`, rename the script's `saveProject` to `save` and its callers to match, then `rux check studio`. Whether the call also fails in the window was not driven.
- **Mava workaround:** the script functions are named `saveProject` and `saveProjectAs`.
- **Suggested fix:** resolve `value.name(...)` on a native value to the value's method before any script function, in the checker and the runtime alike; if a script function of that name is meant, it is called as `name(value, ...)`.
- **Status:** fixed 2026-10-14 on `build/v0.9`, as suggested. The type checker and the runtime already took the native method; the refusal came from `rux check`'s name-only arity check, which took `studio.save()` for a call to the script's `fn save()` (and counted the receiver as an argument). That check now leaves a method call alone when its receiver is a native value: a global by what it holds, anything else when some native type has a method of that name, which the type checker then holds to its Rust signature. Driven in a window: the native-shop example with a script `fn total()` beside `till.total()`, both answering their own. A second case was found at run time and fixed the same day: where the receiver's type is only known when it runs (a handler's own expressions), a script `fn` whose parameters fit the receiver plus the arguments was tried before the native method, so `studio.save(path)` beside `fn save(s, p)` called the script. The native method is now tried first there too. `saveProject` can go back to `save`. Documented in `docs/07-script.md` beside `#[rux::resource]`.

## MS-009 `<icon>` exists only on an unmerged branch

- **Found:** 2026-11-06, Mava F06 (learning navigator), `build/v0.9` at `f2bde76`.
- **Mava record:** L-013.
- **Limit:** `<icon name="..." size="1em" />` (Tabler, outline and filled, only the icons an app names are built in) is on `origin/build/v0.9-icons` (`8826335`, `395fe70`, `5585800`, `e524d8b`, `78431e1`, 2026-09-20), which is 7 commits ahead of and 365 behind `origin/build/v0.9`. `build/v0.9` has no `<icon>` and `docs/06-roadmap.md` still lists icons as decided and unscheduled. An application cannot use icons on the line Mava Studio 2 is pinned to.
- **Reproduction:** `git grep 'name: "icon"' origin/build/v0.9 -- crates/rux-cli/src/vocab.rs` gives no match; the same on `origin/build/v0.9-icons` gives one.
- **Mava workaround:** none. Text labels stand in until the pin carries `<icon>`; icons are not drawn by hand from `<path>`.
- **Suggested fix:** merge or rebase `build/v0.9-icons` into `build/v0.9` and move the roadmap entry from unscheduled to done.
- **Status:** fixed 2026-11-06, as suggested. `build/v0.9-icons` is merged into `build/v0.9` (`20939f2`); `<icon>`, `rux-icons` and the build's icon tree-shaking are in, and the roadmap lists icons as built. Mava's pin needs to move to a commit at or after `20939f2`.

## MS-010 No drag and drop between containers

- **Found:** 2026-11-06, Mava F06 (learning navigator), `build/v0.9` at `f2bde76`.
- **Mava record:** L-014.
- **Limit:** reordering and re-parenting rows of a tree by dragging needs: a drag started from a handle on a row; a copy of the row that follows the pointer; a drop target that knows which container and slot the pointer is over; the other rows moving apart as it travels; one end event with the source container, target container, old index and new index. Rux has `@drag` (phase, totals, deltas) and layout rectangles readable from script, but no drop target, no cross-container drag and no drag copy. The behaviour wanted is SortableJS as used in the ilovestem outline (`ils/src/components/lesson/SidebarOutline.vue`): handle-only drag, a ghost left in the slot, a floating copy with a shadow, 150 ms sibling animation, a shared group so items pull from one list and put into another, an empty list accepting a drop.
- **Reproduction:** none; there is no API.
- **Mava workaround:** none. Move up, move down, indent and outdent commands until Rux has it; no drag built from `@drag` and hit-testing.
- **Suggested fix:** a drag-source and drop-container pair of attributes with a shared group name, an event at the end carrying source, target, old index and new index, a drag copy owned by the shell, and sibling reflow through the existing `transition` on `transform`. The shape of SortableJS's `onEnd` is a good model.
- **Status:** fixed 2026-11-06 on `build/v0.9`, as primitives rather than the suggested effects: Rux answers which element a press picks up, which target the pointer is over and which slot it is at, and the author writes the rest. `drag-data`, `drag-group` and `drag-handle` make a source (a handle-only pickup, and a long press on a finger without one); `drop-group` and `@dragenter`, `@dragover`, `@dragleave` and `@drop` make a target; `@dragstart`, `@dragmove` and `@dragend` run on the source; all seven hand over a `DropEvent` with `data`, `index` (counted without the dragged item), `before` and `dropped`. `:dragging` and `:drag-over` style the row and the target. Escape lets go. There is no drag copy, gap or auto-scroll from Rux: the copy is a `position: fixed` box the app places from `@dragmove`, and a keyed row with `transition: transform` slides aside when the list changes (built for this, and general). Nested targets work (the deepest accepting one wins, never one inside the dragged source), and an empty list takes a drop. Documented under "Drag and drop" in `docs/07-script.md` and driven in `examples/sortable.rux` on Windows (see `docs/08-user-tests.md`); touch, the web, macOS, Linux and Android are not. `el.scrollBy(dx, dy)` is there for scrolling a list from `@dragmove` near its edge.

## MS-011 No right-click and no double-click event

- **Found:** 2026-11-06, Mava F06 (learning navigator), `build/v0.9` at `0e43a16`.
- **Mava record:** L-015.
- **Limit:** a desktop app cannot tell which pointer button went down, and cannot hear a double-click or double-tap. `@press` carries `x`, `y`, `pageX`, `pageY`, `width`, `height` and `touches`; `@tap` and `@longpress` carry no button either. A context menu on a row (right-click) and "double-click to open or rename" cannot be written. Anchored popups exist (`position: fixed`, `anchor-name`, `position-anchor`), so only the trigger is missing.
- **Reproduction:** none; there is no API.
- **Mava workaround:** none for the trigger. The menu opens from a button and every operation has a key.
- **Suggested fix:** `event.button` on `@press` and `@release` (0 primary, 1 middle, 2 secondary), an `@contextmenu` that also fires on a long press on touch, and `@dbltap` (or `event.count` on `@tap`) with the platform's double-click interval. `@contextmenu` should be able to take the event (`false`) so the platform's own menu does not show.
- **Status:** fixed 2026-11-06 on `build/v0.9`, with two changes from the suggestion. The double-tap is `@doubletap` (named like `@longpress`), and there is no `false` answer on `@contextmenu`: a desktop window has no platform menu to hide, and declaring the event is enough (the web has not been driven yet, and is the one place it could matter). `event.button` (0 primary, 1 middle, 2 secondary) is on every pointer event, and the middle and secondary buttons fire `@press` and `@release` only, so `@tap`, `@drag`, `@swipe` and `@longpress` stay the primary button's. `@contextmenu` fires on a secondary click (on the release on Windows, the press elsewhere), on a touch press held for half a second after `@longpress`, and on the Menu key or Shift+F10 with focus on the element, where it reports the middle of that element. Each of `@contextmenu` and `@doubletap` goes to the nearest element that wrote it, and takes nothing from a `@press` or `@drag` around it. Documented under "Buttons, menus and double taps" in `docs/07-script.md`. Driven on Windows; the touch long press, the web and macOS and Linux are not (see `docs/08-user-tests.md`).

## MS-012 No custom title bar

- **Found:** 2026-11-06, Mava F06 (chrome), `build/v0.9` at `0e43a16`.
- **Mava record:** L-016.
- **Limit:** an editor-style window (menus, a search field and the window buttons in one title row, an activity rail below) cannot be written. `[window]` has no option to drop the native decorations; script cannot minimize, maximize, restore or toggle the window; there is no drag region and a borderless window has no resize edges or snap behaviour; `env(titlebar-area-*)` is not supported.
- **Reproduction:** none; there is no API.
- **Mava workaround:** none for the title bar. The menu bar sits under the native one.
- **Suggested fix:** `[window] decorations = false` (or `titlebar = "custom"`), `window.minimize()`, `window.toggleMaximize()` and `window.close()` from script, an `app-region: drag` style (or `@windowdrag`) for the title row, system resize edges and snap kept for the borderless window, and `env(titlebar-area-*)` for the space the platform buttons would take. The window buttons themselves can stay the app's own boxes.
- **Status:** fixed 2026-11-06 on `build/v0.9`, as suggested except for `env(titlebar-area-*)` and `window.close()`. `[window] decorations = false` opens a window with no title bar or border. `app-region: drag` (inherited; `no-drag` and any box with a `@tap`, a gesture or a field are controls) makes a box move the window, and a second press on it maximizes or restores it. `window.minimize()`, `maximize()`, `restore()`, `toggleMaximize()` and `window.maximized` (a value that follows the window) need no import; closing stays `close()`, so there is one way to do it. winit gives an undecorated Windows window no resize border, so the shell draws a six pixel band round the edge with the right cursors. On Windows the system's own rounded corners and drop shadow are asked for. `env(titlebar-area-*)` is not built, since a frameless window keeps no platform buttons; it belongs to the other model, a native frame with the app's content extended into the title row (the way VS Code's title row sits beside the system's own buttons), which is not built and is noted in the roadmap. Documented under "The desktop window" in `docs/07-script.md` and in `site/content/tooling/build.md`. Driven on Windows (see `docs/08-user-tests.md`); snap, macOS, Linux, the web and Android are not.

## MS-013 A percent border radius cannot draw an ellipse

- **Found:** 2026-11-06, Mava F08 (page canvas), `build/v0.9` at `0e43a16`.
- **Mava record:** L-017.
- **Limit:** an ellipse node is a box with `border-radius: 50%`. Rux resolves a percent radius against the shorter side and draws one radius per corner, so a box of 200 by 100 is drawn as a pill, not an ellipse. The as-built document records this as a deliberate difference from CSS; it still leaves no way to draw an ellipse that is not a circle without drawing a `<path>`.
- **Reproduction:** `<view style="width: 200px; height: 100px; border-radius: 50%; background: #ccc"></view>`
- **Mava workaround:** none; the pill is accepted until Rux changes.
- **Suggested fix:** elliptical corner radii (`border-radius: 50% / 50%` resolving each axis against its own side), or a shape primitive (`<ellipse>`) that takes the box.
- **Status:** fixed on `build/v0.9` (2026-11-06). A percent radius is now per axis, and `border-radius: a / b` and two-value longhands work. `50%` on a 200 by 100 box is an ellipse. Boxes that relied on the pill must use `9999px`.

## MS-014 `<icon>` draws nothing in a desktop dev build

- **Found:** 2026-11-06, Mava, `build/v0.9` at `8c5480d`.
- **Mava record:** L-018.
- **Limit:** in a project with a native crate, `rux build` and `rux run` make a dev build that reads the project from disk. Its generated `main.rs` calls `run_windowed` and never `rux_runtime::set_icons`, because `embed_icons` runs only from `embed`, which a desktop dev build skips (`crates/rux-cli/src/build.rs`, the desktop branch near line 836). Every `<icon>` is blank, and nothing says why. The same document draws its icons under `rux run app.rux` (no project) and in a `--release` build.
- **Reproduction:** a project with `rux.toml` and a `native/` crate and `<icon name="plus" size="16px" />`; `rux build`, run the exe: blank. `rux build --release`: drawn.
- **Mava workaround:** none; icons are checked in a `--release` build, which takes minutes.
- **Suggested fix:** a dev build installs the icon set too: embed the names the project names at generation time (as `embed_files` already does for Android dev builds) or, since a dev build hot reloads, the full set, with the cost said in the build output.
- **Status:** fixed on `build/v0.9` (2026-11-06). A dev build embeds the full icon set and says so in the build output, since a hot reload can name any icon; `--release` still embeds only the ones used. Covered by a wrapper test, and driven: a project with `native/` and `<icon name="heart">`, `rux build`, the exe draws it (the cold build took 10 minutes).

## MS-015 A component's local alias of a native resource loses its native methods

- **Found:** 2026-12-08, Mava, `build/v0.9` at `e8fdcdd`.
- **Mava record:** L-019.
- **Limit:** in a component, `let studio = session.studio;` (a native resource exported by a store) then `studio.setEditing("compact")` fails at run time: "there is no function `setEditing` taking 2 arguments". The receiver is counted, so the call is looked up as a script function; the alias is not treated as the native value. `rux check` passes. The same alias at document level and `const studio = session.studio;` in a store work, and `session.studio.setEditing("compact")` works in the component. This looks like the MS-008 receiver rule not covering a component-local alias.
- **Reproduction:** a native resource with `set_editing(&self, name: String)` exported by a store; a component aliasing it with `let` and calling the method from `@tap`.
- **Mava workaround:** components write `session.studio.x(...)` and keep no alias.
- **Suggested fix:** resolve a call on a local that holds a native value the way a document-level or store-level one is resolved; or have `rux check` refuse the alias.
- **Status:** fixed on `build/v0.10` (2026-12-09, `7908be6`). The cause was not the receiver rule: a component's state is kept as the runtime's `Value`, which had no place for a resource, so `let studio = session.studio;` stored the text `Studio(..)` and the call went to the script's functions with a string. `Value::Opaque` now carries the resource through a component's state and back whole. Test: `crates/rux-runtime/tests/component_native_alias.rs` (a `let` alias read in `mounted` and in a `fn`).

## MS-016 `rux check` does not see a prop type whose nested named types are not imported

- **Found:** 2026-12-08, Mava, `build/v0.9` at `e8fdcdd`.
- **Mava record:** L-020.
- **Limit:** `prop view: View;` with only `use type native::mava::View;` passes `rux check`, but at run time the value is refused ("was given a map for `:view`, which is not the `View` `prop view` takes") because the nested named types inside `View` (`Row`, `Layer`, ...) are not known to the component. The message does not name the missing type.
- **Reproduction:** a native record with a field of another native record type; import only the outer type in a component; pass a value.
- **Mava workaround:** every component importing `View` also imports every type it contains.
- **Suggested fix:** resolve a type's nested names from where it was declared, or have `rux check` report the missing import, and name the type in the run-time message.
- **Status:** fixed on `build/v0.10` (observed by Mava 2026-12-08 at `152d068`: a component importing only `View` takes the value; most likely `5b9d13b`). Mava's extra imports are gone.

## MS-017 Pointer events carry no modifier keys, and a key handler sees no key release

- **Found:** 2026-12-09, Mava, `build/v0.10` at `152d068`.
- **Mava record:** L-021.
- **Limit:** the `event` of `@tap`, `@press` and `@drag` has no `shift`, `ctrl`, `alt` or `meta` field. `@key` has `shift` and `primary`, but only when a key goes down; no event reports a release, so an app cannot track "Shift is held" itself. A canvas cannot extend a selection with Shift-click or Ctrl-click, toggle with Ctrl-click, or constrain a drag to an axis with Shift.
- **Reproduction:** `@tap="show(event.shift)"` on a view.
- **Mava workaround:** none. Mava holds a multi-selection in its core and reaches it by Ctrl+A and by paste; click-to-extend waits.
- **Suggested fix:** modifier flags (`shift`, `ctrl`, `alt`, `meta`, with `primary` as on `@key`) on every pointer event, read at the moment of the event. A key-release event would also help but is not needed for this.
- **Status:** fixed on `build/v0.10` (2026-12-09, `7908be6`). Every pointer event (`@tap`, `@press`, `@release`, `@longpress`, `@drag`, `@swipe`, `@contextmenu`, `@doubletap`, the gesture and drop events) has `ctrl`, `shift`, `alt`, `meta` and `primary`, read when the event is made, typed `bool` in every event type. No key-release event was added. Test: `a_pointer_event_has_the_modifier_keys` (typing); the shell fills them in `pointer_event`, **not driven in a window** (Shift-click on a held key).

## MS-018 `stroke-dasharray` is not a `<path>` property

- **Found:** 2026-12-09, Mava, `build/v0.10` at `152d068`.
- **Mava record:** L-023.
- **Limit:** a `<path>` cannot be dashed. The documented paint properties are `fill`, `fill-rule`, `stroke`, `stroke-width`, `stroke-linecap` and `stroke-linejoin`. `stroke-dasharray` in a path's `style` is accepted without a warning and the line is drawn solid. Mava draws Prismal simulations as paths, and Prismal expresses traces, dashed and dotted lines and invalid states as dash patterns.
- **Reproduction:** `<path d="M 0 0 L 100 0" style="stroke: #000; stroke-width: 2px; stroke-dasharray: 4 4" />`.
- **Mava workaround:** none; the pattern is passed through and draws solid.
- **Suggested fix:** `stroke-dasharray` and `stroke-dashoffset` on `<path>`, or at least a warning for a stroke property Rux does not draw.
- **Status:** fixed on `build/v0.10` (2026-12-09, `7908be6`). `stroke-dasharray` (`none`, or up to eight lengths, commas or spaces; an odd count repeats as in SVG; a negative length or all zeros is solid) and `stroke-dashoffset` on `<path>`, drawn with the stroke's dashes. A value that is not a length warns as any bad declaration does. Tests: `dashed_path_tests` in `rux-style`. **Not driven in a window**: the dash is handed to Vello's stroke, not looked at. Like the other stroke properties, it is not inherited by children.

## MS-019 An element cannot receive wheel events

- **Found:** 2026-12-09, Mava, `build/v0.10` at `152d068`.
- **Mava record:** L-024.
- **Limit:** there is no wheel handler. A canvas that zooms about the pointer (Prismal's spatial views do, and so would a page canvas) cannot hear a wheel step unless the element scrolls, and then only as `@scroll`, which reports an offset and no pointer position.
- **Reproduction:** `@wheel="zoom(event)"` on a view.
- **Mava workaround:** none; wheel zoom of a simulation waits.
- **Suggested fix:** `@wheel` with `x`, `y` (relative to the element, as other pointer events), `deltaX`, `deltaY`, and a way to say the element handled it so the page does not also scroll.
- **Status:** fixed on `build/v0.10` (2026-12-09, `7908be6`). `@wheel` hands a `WheelEvent`: the pointer fields and `deltaX`, `deltaY` (logical px, positive down and right). It goes to the nearest element above the pointer that wrote it; a handler that answers `false` takes the wheel and the page does not also scroll (the `@key` rule), any other answer lets it scroll too. Tests: `wheel_has_its_own_owner_and_starts_no_press` (`rux-layout`), `wheel_is_an_event_with_a_delta` (`rux-runtime`). **Not driven in a window**, and not on Android or the web; a held key, a line-based wheel and a touchpad's pixel deltas are all turned into px.

## MS-020 A slider's `min`, `max` and `step` cannot be bound

- **Found:** 2026-12-09, Mava, `build/v0.10` at `152d068`.
- **Mava record:** L-026.
- **Limit:** `min`, `max` and `step` of `<input type="slider">` are read once, as written, and `rux check` refuses a bound form (`:min`). A slider whose range is data (a Slider node of a document, one per node, drawn from a list) cannot be built.
- **Reproduction:** `<input type="slider" :min="it.min" :max="it.max" r-model="it.value" />` in an `r-for`.
- **Mava workaround:** a fixed 0 to 1 slider, with the host mapping the fraction to the real range and step.
- **Suggested fix:** bound `min`, `max` and `step`, re-read when they change, the value clamped to the new range.
- **Status:** fixed on `build/v0.10` (2026-12-09, `7908be6`). `:min`, `:max` and `:step` on `<input type="slider">` take expressions and are read again when what they read changes; on any other input they are refused. Where the range moves away from the value, the signal is left as it is and the thumb is drawn at the end it is past (the suggestion to clamp the value was not taken: a build must not write a signal). Tests in `new_controls.rs`. Not driven in a window.

## MS-021 A slider bound with `r-model` to a loop variable fails when it is used

- **Found:** 2026-12-09, Mava (the F12 preview window), `build/v0.10` at `152d068`.
- **Mava record:** L-027.
- **Limit:** a slider inside `r-for`, `r-model="it.fraction"`, draws and passes `rux check`, but any tap or drag on it raises "expression `if event?.x != none { let __before = it.fraction; ...` failed: `it` is not defined". The generated handler of the slider's own `r-model` write-through lacks the loop variable. `05-as-built.md` ("The loop variable writes through, too") says a slider's value is among the things that work. A checkbox may be fine; the slider is the one with a drag handler.
- **Reproduction:** `<view r-for="it in items" r-key="it.id"><input type="slider" min="0" max="1" step="any" r-model="it.v" /></view>` with `let items = signal([{ id: "a", v: 0.5 }])`; tap the track.
- **Mava workaround:** none; with `:value` unbound (MS-020) the sliders of a list cannot be moved.
- **Suggested fix:** give the slider's write-through handler the row's place, as the checkbox's has.
- **Status:** fixed on `build/v0.10` (2026-12-09, `7908be6`). The tap's and the drag's handlers read and wrote the model as written (`it.v`) in three places and only the assignment went through the row's place; all four now use it (`model_target`). Test: `a_slider_in_a_row_writes_through_the_loop_variable` (two rows, each with its own bound `:max`). Not driven in a window.

## MS-022 A window's size and position cannot be read or set

- **Found:** 2026-12-09, Mava (keeping UI state between runs), `build/v0.10` at `7908be6`.
- **Mava record:** L-028.
- **Limit:** a desktop app that reopens as it was left cannot keep its window geometry. `[window]` is read once; the script has `window.maximized` and the maximize, restore and minimize calls, and nothing that reads the size or position, sets them, or reports a resize or move. A window opened with `window.open` is the same: `width` and `height` are taken once.
- **Reproduction:** resize and move the window, close the app, start it again: the size is the `rux.toml` one, the place the system's default.
- **Mava workaround:** none; the layout inside the window is kept in `settings`, the window's geometry is not.
- **Suggested fix:** a `window.size` and `window.position` (signals, logical px, following the window as `window.maximized` does) and `window.resizeTo(w, h)` and `window.moveTo(x, y)`; or a `[window] remember = true` that keeps the geometry per app id with the settings and clamps it to the screens that exist.
- **Status:** fixed on `build/v0.10` (2026-12-10, uncommitted), as the first suggestion (owner chose). `window.size` (`{ width, height }`) and `window.position` (`{ x, y }`) are signals in logical px that follow the window (resize and move), `none` before the window exists; `window.resizeTo(w, h)` and `window.moveTo(x, y)` set them, and a call made before the window exists (in `mounted` of the first document) waits and is applied when it attaches. Rux does not clamp the corner to a screen: the app does. Not added: `[window] remember`. Tests: `window_geometry.rs` (checks) and `a_size_and_a_place_are_numbers_of_pixels`; **driven in a window** (probe `rux-harness/ms022`). Desktop only; Android and the web read `none` and throw `unsupported` from the calls.


## MS-023 A text field's caret drifts from its text when `line-height` is not set

- **Found:** 2026-12-10, Mava (the F14 source editor), `build/v0.10` at `7908be6`.
- **Mava record:** L-030.
- **Limit:** in a textarea with no `line-height`, `rux-text` draws each line `ascent + descent` tall (`lines` and `line_box`), but `caret_geometry` takes the caret from parley's `Cursor::geometry`, whose lines use parley's default line height. The difference is per line, so the caret drifts below the text as the line number grows (a screenful at line 169 of a 200-line program), and its height is the parley line height, not the glyph height.
- **Reproduction:** a `type="textarea"`, `font-family: monospace; font-size: 13px`, no `line-height`, 100+ lines; click in the last line and type.
- **Mava workaround:** an explicit `line-height: 20px` on the field, so the drawn lines and parley agree.
- **Suggested fix:** take the caret and the selection rectangles from the same `LineBox` list `draw` uses, or push the leading-trim height into parley as `LineHeight::Absolute` when the style has none. A test with 100 lines checking that the caret `y` equals the sum of the drawn line heights.
- **Status:** fixed on `build/v0.10` (2026-12-10, uncommitted). The cause was as read: the test with 150 lines put the caret 40px above where the drawn line is (line 149). `caret_geometry` now takes `x` and the line from parley and the line's top and height from the lines as drawn, as `selection_rects` does, so the caret is a drawn line tall. Test: `the_caret_follows_the_drawn_lines_down_a_long_text`. Not driven in a window.

## MS-024 Rux has no primitives for a code editor (line numbers, folding, virtualized text)

- **Found:** 2026-12-10, Mava (the F14 source editor), `build/v0.10` at `7908be6`.
- **Mava record:** L-031.
- **Need:** a general code editor for the Studio: line numbers, block folding, a caret that follows the text, large files, later find, bracket matching and token colouring.
- **Limit:** a textarea shapes its whole string as one layout and offers `:marks` only. Missing: a gutter; hidden ranges; the scroll offset and visible line range as readable values; per-line geometry; drawing the text a line at a time. A gutter or fold beside the field cannot stay aligned (MS-023), and the cost of a keystroke grows with the file, not with the viewport. Monaco does not depend on a textarea either: it draws its own lines from a fixed line height, keeps a hidden textarea only for key, IME and clipboard input, and keeps folds as hidden ranges in a document-line to display-line map that the text, gutter, caret and scrollbar all read.
- **Needed (smallest first):**
  1. Shape and draw one line of styled text at a position, with the app caching what it keeps.
  2. Per-line geometry and hit testing: top and height of a line, wrapped rows included; pixel to character and back.
  3. A scroll surface that reports its offset and visible range, so the app supplies only the visible lines.
  4. App-drawn layers (gutter, caret, selection, squiggles, minimap) in the same scene and coordinate space.
  5. A text-input capture mode (IME, clipboard, key events, accessibility text) for a control that draws nothing itself.
  6. Optionally, a code-editor control built on these.
- **Mava workaround:** none. The model (rope, fold map, decorations, Prismal diagnostics) would live in Mava's native crate.
- **Status:** in progress on `build/v0.10` (2026-12-10, uncommitted). Owner's decision: no code-editor control (item 6 declined); items 1, 4 and 5 are met by what exists (visible-range `r-for` of absolutely placed `<text>` rows, `<path>` layers, and a transparent focused textarea for input: driven, keys and `@input` arrive); item 3 built as `clientWidth`/`clientHeight` on `@scroll` plus an initial and a resize `@scroll`; item 2 built as `el.indexAt`, `el.rectsOf`, `el.caretAt` on a `<text>` handle (characters, from the element's corner, wrapped rows and tabs included; read from the frame on screen, so not in `mounted`), driven on desktop, the web and the Android emulator. IME and paste through the hidden field not yet driven.

## MS-025 `window.resizeTo` in `mounted` grows the window by the title row's height under `title-bar = "overlay"`

- **Found:** 2026-12-10, Mava (keeping the main window's geometry, following MS-022), `build/v0.10` at `ce16de4`, Windows.
- **Mava record:** L-032.
- **Limit:** the app writes `window.size` to `settings` when it closes and calls `window.resizeTo(w, h)` with it in `mounted` of the first document. The window comes back `h` plus the height of the title row taller (30 logical px here), so each restart grows it by that amount. Cause read from the code, not confirmed by a test: a call in `mounted` is held in `PENDING` and applied in `window_module::attach` with `request_inner_size`, and `caption::attach` then grows the window by the caption height "so the app has the size it asked for, below the row", which adds the row on top of the size just requested. Width and position are right.
- **Reproduction:** `[window] title-bar = "overlay"`; `mounted { window.resizeTo(1085, 659); }`; close the app after reading `window.size` into `settings`, start it again: `window.size.height` reads 689, and 719 on the next run.
- **Mava workaround:** none (owner rule: no workaround for a Rux limit). The Studio's restore code is written and held on `feat/window-geometry`, not merged.
- **Suggested fix:** make `size` and `resizeTo` mean the same height under the overlay: either the size requested before `caption::attach` is the size of the client area below the row afterwards, or the pending size is applied after `attach`. A test that `resizeTo(w, h)` in `mounted` leaves `window.size` equal to `{ width: w, height: h }` with and without the overlay.
- **Status:** fixed on `build/v0.10` (2026-12-10, uncommitted until the commit that carries this line). The pending size is now applied (`window_module::apply_pending_size`) before `caption::attach`, which keeps the client area at the size it finds. Driven on Windows at 1.5x with `resizeTo(900, 500)` in `mounted`: the client area measured 1350 by 750 physical px with and without `title-bar = "overlay"`. No automated test: the size is the OS window's, so only a real window shows it.

## MS-026 An app cannot ask which screens exist, so it cannot keep a restored window on one

- **Found:** 2026-12-10, Mava (keeping the main window's geometry), `build/v0.10` at `ce16de4`.
- **Mava record:** L-033.
- **Limit:** `window.position` and `moveTo` take desktop coordinates, and the guide leaves the clamp to the app ("Rux does not clamp the corner to a screen: the app does"). The script has no value that lists the screens, their size, position or scale, or says which one the window is on. After a display is unplugged or the scale changes, a saved position may be off every screen.
- **Mava workaround:** a conservative test only: the place is restored when the corner is not above the desktop and not more than the width of the window to the left of it, and below fixed upper bounds; otherwise the system places the window. This accepts a place on a screen that is gone and rejects a legitimate one on a monitor to the left or above the main one.
- **Suggested fix:** `window.screens` (a list of `{ x, y, width, height, scale, primary }` in logical px) and `window.screen` for the one the window is on; or `[window] remember = true`, which Rux would clamp itself (the second suggestion of MS-022).
- **Status:** built on `build/v0.10` (2026-12-10), both suggestions (owner: "I go with 3"). `window.screens` (`{ x, y, width, height, scale, primary }` in logical px at the window's scale, so in the space `window.position` is in; the whole screen, no taskbar taken out) and `window.screen` (the one the window's middle is on); the web and Android give one screen. `[window] remember = true` keeps the main window's size, place and maximized state in `window.json` and restores it, dropping a place that would show under 100 physical px on a screen that is there (size kept, system places it). Driven on Windows at 1.5x with two monitors known: a window moved and resized restored to the same logical size and place; a saved place at x = 9000 opened at the system's place with the size kept; a saved maximized state restored maximized and kept the earlier ordinary size on close. Unit-tested: the screen and reachability tests, the plan, the file round trip, the manifest key. Not driven: a second monitor unplugged (the logic is tested, the display change is not), macOS, Linux, a different scale on restart. Mava can delete its restore code on `feat/window-geometry`.

## MS-027 `tab-size` is a fixed width per tab, not a tab stop as in CSS

- **Found:** 2026-12-10, Mava (the code editor spike), `build/v0.10` at `ce16de4`, Windows.
- **Mava record:** L-034.
- **Limit:** in a `<text>` with `white-space: pre` and `tab-size: 4`, a tab is drawn as four cell widths wherever it stands. CSS advances to the next multiple of the tab size, so the column after a tab depends on how many characters came before it. Seen with lines `line 0<tab>let` and `line 10<tab>let`: `let` starts at column 10 and column 11, where CSS gives 8 and 8. A code editor that maps a character column to a place on screen with the cell width and the tab stops of every other editor is off by up to three cells on a line with a tab.
- **Reproduction:** a `<text>` with `font-family: monospace; white-space: pre; tab-size: 4` holding `a\tb` and `abc\tb`; the `b` should stand in the same column.
- **Mava workaround:** none needed: the editor expands tabs to spaces in the rows it draws (a column map in Rust), so it does not depend on `tab-size`. Recorded because the behaviour differs from CSS and `el.caretAt` follows it.
- **Suggested fix:** advance to the next multiple of `tab-size` cells from the start of the line (the CSS rule), or document the fixed width in the reference.
- **Status:** fixed on `build/v0.10` (2026-12-10). A tab runs to the next multiple of `tab-size` from the start of the line, as in CSS: the text is laid out once to find where each tab stands, then again with each tab's own width (`rux-text`). Unit-tested for one and two tabs, a wider letter before the tab, a tab on a stop, and a length. Not driven in a window; a centred or right-aligned text counts stops from the text's own origin; `text-indent` is not counted.

## MS-028 A text field's `@input` carries the whole value, and a typed character can arrive after the next key

- **Found:** 2026-12-10, Mava (the code editor, input through a transparent focused field), `build/v0.10` at `ce16de4`, Windows.
- **Mava record:** L-035.
- **Limit:** the code editor takes typing from a focused `<input type="text">` bound with `r-model`, as the spike planned. Two things make that unreliable in a burst:
  1. `@input` hands over `event.value`, the whole text of the field, not the characters just inserted. The handler clears the bound value, but the clear reaches the field a frame later, so a key typed in that frame arrives with the old text still in `event.value` (typing `HELLO` fast gave `HELLLO`: the second `L` event carried `LL`).
  2. A typed character's `@input` can arrive after the `@key` of the key pressed next. `HELLO{ENTER}  world` typed with SendKeys put the Enter before the `O` (`HELL`, new line, `O  world`), because `@key` is delivered at key-down and `@input` a little later.
  At human speed one key a few hundred milliseconds apart is correct; the faults appear when keys are a few milliseconds apart (SendKeys, key repeat, a fast typist, a paste followed at once by a key).
- **Reproduction:** a focused text field with `r-model="v"`, `@key` logging and `@input` logging and clearing `v = ""`; send `HELLO{ENTER}` with a few ms between keys.
- **Mava workaround:** none (owner decision 2026-12-10: wait for Rux). The editor inserts `event.value` and clears the field; a burst of keys can repeat or reorder characters.
- **Suggested fix:** `InputEvent` gets `data`, the text the edit inserted (as the browser's `InputEvent.data`), and `@key` and `@input` of one key press are delivered in press order (key, then its input, before the next key).
- **Status:** built on `build/v0.10` (2026-12-10). `InputEvent` has `data`, the text the edit put in (what lies between the start and the end the old and new text share; empty for a deletion), unit-tested. The shell runs the pending `@input` before it runs the next key's `@key`, so keys arrive in press order. **Not driven in a window:** the agent environment cannot give the Rux window the foreground, so SendKeys bursts (`HELLO{ENTER}  world`) were not run. Please re-run Mava's burst; probe in `rux-harness/ms028`.

## MS-029 A `white-space: pre` text with leading spaces wraps after them when its absolute parent has no width

- **Found:** 2026-12-10, Mava (the code editor's rows), `build/v0.10` at `ce16de4`, Windows.
- **Mava record:** L-036.
- **Limit:** a row of the editor is an absolutely placed `<view>` with no `width`, holding an absolutely placed `<text>` with `white-space: pre` and `left` set. A text that starts with spaces (`"  param {"`) is drawn on two lines: the leading spaces alone, then the rest one space short. The row appears blank and its text shows one row lower. A text with no leading spaces in the same place does not wrap. `pre` should keep the line whole whatever the box.
- **Reproduction:** `<view style="position:absolute; top:0"><text style="position:absolute; left:40px; white-space:pre; font-family:monospace">  param {</text></view>`.
- **Mava workaround:** none needed beyond a definite `width` on the row (the editor sets it from the longest line), which is how a code row is sized anyway. Recorded because `pre` should not wrap.
- **Suggested fix:** do not offer a break opportunity inside a `pre` text; or measure an absolute box with no width by its content.
- **Status:** fixed on `build/v0.10` (2026-12-11). Reproduced in the text engine, not in layout: with a width of 0, which an absolute box with no width gives, parley's no-wrap mode still broke after leading spaces (`"  param {"` measured two lines, `"param {"` one). A text that does not wrap (`white-space: pre` or `nowrap`, `text-wrap: nowrap`) is now broken with no width at all (`rux-text`). Test: `a_text_that_never_wraps_is_one_line_with_leading_spaces`. Not driven in a window; the editor's own `width` on a row stays the right way to size it.

## MS-030 A tap inside a scrolled container reports `y` relative to the visible area, not to the element

- **Found:** 2026-12-11, Mava (the code editor, driven in a window), `build/v0.10` at `0459af4`, Windows.
- **Mava record:** L-037.
- **Limit:** a `<view>` much taller than its scroller (`ce-sizer`, `height` = lines x 20 px) sits inside a scrolling `<view>`; `@tap` is on the tall view and the handler reads `event.y`. With the scroller at the top, `y` is the position in the tall view. With the scroller moved down, `y` is the position in the visible area, without the scroll offset: a tap on content that is 107 px down the tall view and 405 px down the visible area reported about 270 px, and with the scroller far down a tap near the top of the visible area reported a value near the top of the tall view. The documentation says `x` and `y` are relative to the element, which for a scrolled child would include the offset.
- **Reproduction:** a scroller 300 px high holding a 3000 px view with `@tap="log(event.y)"`; scroll to 1000 px and tap 50 px below the scroller's top: expect about 1050, get about 50.
- **Mava workaround:** none; adding `scrollTop` in the handler would work around it and hide the fault, against the owner's rule.
- **Suggested fix:** compute `x` and `y` against the element's laid-out position including the scroll offsets of its scrolling ancestors (the same position `el.caretAt` uses), or add `pageX` and `pageY` that are correct and say which to use.
- **Status:** fixed on `build/v0.10` (2026-12-11, uncommitted). The cause was as the report guessed, in a different place: a hit region is cut to the part of the box a scroller shows, and the event took its origin from the cut corner. `HitRegion` now keeps the box as laid out (`frame`) and every pointer event (`@tap`, drag, `@contextmenu`, `@doubletap`, pinch) measures `x`, `y`, `width` and `height` from it, so a tap on a tall element is the place in the element, scrolled or not. `pageX` and `pageY` are unchanged. Test: `a_hit_in_a_scrolled_element_is_measured_from_the_element` (`rux-layout`). **Not driven in a window.** An element wholly inside the scroller's view is unchanged.

## MS-031 `@keyframes` does not animate in the Mava Studio window, though it does in a bare document

- **Found:** 2026-12-11, Mava (the code editor caret), `build/v0.10` at `0459af4`, Windows.
- **Mava record:** L-038.
- **Limit:** `animation: ce-blink 0.6s ease-in-out infinite alternate` with `@keyframes ce-blink { from { opacity: 1; } to { opacity: 0; } }` on an absolutely positioned 2 px box in a component's `<style>` never runs in the Mava Studio window (full opacity for every sampled frame, no warning, other declarations of the same rule apply). The same rule on a box in a scroller in a document run with `rux run` animates. Windows animation effects are on. Not a hot-reload effect (checked after a restart). Separately, a one-line `@keyframes n { 0% { .. } 50% { .. } 50.1% { .. } 100% { .. } }` warned that the name had no `@keyframes`, and parsed once written over several lines with whole-number percentages; which of the two mattered was not isolated.
- **Mava workaround:** a `setInterval` toggles a signal.
- **Not yet known:** what in the Mava app stops the animator (a native module, `title-bar = "overlay"`, the shell's idle redraw, a component's style scope).
- **Status:** fixed on `build/v0.10` (2026-12-12). Cause: `register_properties` read `@keyframes` only from the document's own sheets (its doc comment said a component's own `@property` was not read, and keyframes shared that path). A component's `@keyframes` was never registered, so the animation named nothing and the box stayed at full opacity; the "no `@keyframes`" warning is printed once, so it is easy to miss. Components' `@keyframes` are now read at the start of a whole build (`register_component_keyframes`); a document's win on a clashing name. Test: `a_components_own_keyframes_animate_its_box`. **Not driven in a window.** The one-line `@keyframes n { 0% {..} 50% {..} 50.1% {..} 100% {..} }` warning was not reproduced or isolated; if it recurs after this fix, send the exact text.

## MS-032 Closing the window while it is maximized loses the size and place it had before

- **Found:** 2026-12-11, Mava (driving `[window] remember = true`), `build/v0.10` at `7d9b9fc`, Windows at 150%.
- **Mava record:** L-039.
- **Limit:** a run that started at an ordinary size (1700 x 983 physical pixels at 150%, place 150,80) was maximized with the title-row button and closed. `window.json` then held `{"height":720,"maximized":true,"width":1280,"x":-11,"y":-11}`: the maximized rectangle, not the ordinary one. The next run came up maximized (correct), and restoring from maximized gave 1750 x 1028 at -11,-11 instead of the 1700 x 983 at 150,80 the window had before. The size and place are what `[window] remember` promises to keep.
- **Reproduction:** `[window] remember = true`; start, move and resize, click maximize, close; read `window.json`; start, click restore.
- **Mava workaround:** none.
- **Not yet known:** whether `open.normal` is updated by the resize event that maximizing causes, before `is_maximized` reads true (see `window_module::remembered`). A maximized close after a maximized start kept the maximized rectangle too.
- **Status:** fixed on `build/v0.10` (2026-12-12), cause inferred, not observed. winit sets its maximized flag in the system's size message, after the move and resize to the screen have been reported, so `follow` saw a screen-sized rectangle with `is_maximized()` still false and kept it as the ordinary place (also at start, when a window is created maximized). A place is now trusted as the ordinary one only after it has held 250 ms (`window_memory::Ordinary`), and seeing the window maximized drops the one still waiting. Test: `the_places_a_maximize_passes_through_are_not_the_ordinary_one`. A close within 250 ms of a move or resize keeps the place before it. **Not driven in a window:** please re-run the maximize, close, start, restore sequence.

## MS-033 The first click into a text field after a click on another element does not give it the keyboard

- **Found:** 2026-12-11, Mava (the code editor, driven in a window), `build/v0.10` at `7d9b9fc`, Windows.
- **Mava record:** L-040.
- **Limit:** the editor's tap handler calls `query("#ce-cap")[0].focus()` on a hidden `<input r-model>` that follows the caret. After a tap on a different element (a fold chevron, the maximize button of the dock) the next tap on the text calls `focus()` and the runtime warns "focus() was called on an element that is not a text input, so nothing was focused"; typed keys then go nowhere. A second tap on the text works, and so does every tap after it, until another element is tapped.
- **Reproduction:** in the Mava Studio code editor, tap a fold chevron, tap a line, type: nothing is typed. Tap the line again, type: it is typed. Seen on four of four first taps after a chevron or maximize tap, and on none after a tap on the text.
- **Mava workaround:** none.
- **Not yet known:** whether the `path` `query()` returns is stale after the earlier tap changed the tree (rows added or removed, the dock resized), so `node_at(path)` finds another node with no model.
- **Status:** fixed on `build/v0.10` (2026-12-12), reproduced in a unit test, not driven in a window. The guess about a stale path was right in kind: `query()` hands out a path as the tree stood when the handler began, and `focus()` is applied after the handler, so any write in the same handler that adds or removes nodes before the field (the tap handler also moves the caret and the current-line marks, which a tap after a chevron or maximize changes) leaves the path pointing at another node, with no model. A text field now carries what it is known by (`r-model`, row, instance) in its handle, and `focus()` finds it again by that (`ElementFacts.field`, `ElementAction::Focus`). Tests: `focus_after_a_write_that_moves_the_field_in_the_same_handler`, and a guard that a tap which changed the tree earlier is fine. **Left:** `scrollIntoView`, `scrollBy`, `scrollTo` and `tap` on a handle still use the path and have the same flaw if a handler moves the element after finding it. Please re-run the chevron, tap a line, type sequence.

## MS-034 Restoring from a maximized start brings the window back 30 logical px taller

- **Found:** 2026-12-12, Mava (re-driving MS-032), `build/v0.10` at `4a36719`, Windows at 150%.
- **Mava record:** L-041.
- **Limit:** with `[window] remember = true` and a saved normal rectangle of 1118.67 x 648 logical at 150,80 plus `maximized: true`, the window starts maximized. Restoring it gives 150,80 and the right width, but a height 30 logical px (the caption row of `title-bar = "overlay"`) too tall: 678 saved on the next close. A normal start after that comes up at 648 again.
- **Reproduction:** start, move and resize (150,80, 1700 x 983 px), maximize, close; start (maximized), click restore, read the size, close and read `window.json`.
- **Mava workaround:** none.
- **Not yet known:** whether the saved size is applied to the normal rectangle after the window is maximized, past the fix of MS-025 which covers a normal start.
- **Status:** fixed on `build/v0.10` (2026-12-12), not driven in a window and not unit-tested (it is a Win32 call on a live window). The answer to the open question is yes, in a way: `caption::attach` (MS-025) shortens a window by the caption's height so the client keeps the size asked for, but only when the window is not maximized (`IsZoomed`). A window that opens maximized keeps the rectangle it was asked for as its restore rectangle, and once restored its client area is the caption's height taller. `caption::settle_restore` now shortens that restore rectangle by the same amount (`AdjustWindowRectExForDpi`, `SetWindowPlacement`), once the window is shown. Please re-run: start maximized from a saved 1118.67 x 648, restore, and read the size.

## MS-035 No element hosts GPU content drawn by the application (needed for SVF structures)

- **Found:** 2026-12-12, Mava (designing F14c, showing an SVF item in a page), `build/v0.10` at `3bc6161`.
- **Mava record:** L-044.
- **Kind:** a missing capability, not a defect. Nothing is broken today; Mava cannot show 3D content until this exists.
- **Why Mava needs it:** a course page must show an interactive 3D structure (an organ, a molecule, a circuit) next to Rux elements, scrolling and clipping with them. The structure is drawn by SVF (`svf-render`, a wgpu renderer that draws into a texture on a device the host supplies; `docs/embedding.md` in the SVF repository). SVF is on wgpu 29.0.4, the version Rux reaches through vello 0.9. Two wgpu versions cannot share a device or a texture, so the content has to be drawn on Rux's own device. SVF's embedding contract already names this as "the Rux element that owns a `Player`, gives it Rux's device, registers the texture as Rux does for video and forwards pointer events and time", and says it belongs in Rux.
- **Wanted, as behaviour (the shape of the API is Rux's to choose):**
  1. **An element a native module can fill.** A Rux element (for example `<gpu-view>`) whose pixels are produced by Rust code in the application, registered the way a native module is today. It takes part in layout like any box (size from CSS, flow or free position), and in clipping, scrolling, `border-radius`, `opacity` and z-order, as `<video>` does.
  2. **Rux's device and queue.** The application code receives the `wgpu::Device` and `wgpu::Queue` the window renders with (or an equivalent handle), and the physical pixel size and scale factor of the element's box. Rux composes the resulting texture.
  3. **A texture per element, in a stated format.** Rux owns or lends the texture; the format is documented. SVF's shaders assume an sRGB target (`Bgra8UnormSrgb` or `Rgba8UnormSrgb`); if Rux composes in a plain format, the view must be reinterpreted. The size follows the box and is reallocated on resize and on a scale change.
  4. **Frame requests.** A callback per frame while the element is visible, with a way to ask for the next frame (continuous while playing, none while paused and idle, so a paused structure costs no frames). An element scrolled out of view or in a hidden tab gets no callbacks.
  5. **Input forwarded to the element.** Pointer press, move, release and wheel in the element's own coordinates (physical or logical, stated), the button, modifiers, and pointer capture while a drag leaves the box. Touch with several fingers (SVF's controller does one-finger orbit and two-finger pinch and pan). Keyboard focus and keys are wanted but secondary.
  6. **Time and data in.** The element is driven by the application's own state: Mava passes the lesson clock and a few named numbers each frame through the native module, so no special channel is needed if the callback can read application state. Say so if that is not true.
  7. **Lifecycle.** Created and dropped with the element; the application is told when the device is lost or recreated, and when the window is closed. It works in any window of the app (Mava has a main window and a preview window with the same content).
  8. **Accessibility.** The element carries a role and a text label from `aria-label` or equivalent, so a screen reader finds a described image. Detailed 3D accessibility is not asked for.
  9. **Platforms.** Windows first. Android and the browser (WebGPU only) follow Rux's own targets; SVF has compiled for Android and run in the browser, never on a device.
- **Reproduction:** none; there is no way to draw into a Rux page from application code except `<canvas>` or `<video>` with CPU pixels, and copying 3D frames through the CPU at 60 Hz is not an answer Mava wants (owner rule: no substitutes for Rux limits).
- **Mava workaround:** none. Mava builds the node kind, its ports and a placeholder first and waits for this element before showing a structure.
- **Not yet known:** whether Rux's renderer (vello) lets application code hold a texture on the same device and compose it in the scene, or composes video frames from CPU buffers only. The video path above reads frames into RGBA, which suggests the second; an element backed by a GPU texture may be a new path.
- **Status:** built on `build/v0.10` (2026-12-12), driven on the desktop, the Android emulator and a browser; not pushed, so Mava's pin is the commit that holds the steps below. It is `<canvas :surface="view" />`, named so those from the web find it, and meant to grow a 2D context on the same element later (roadmap v0.10 item 0). What Mava wires:
  1. **Rust.** In the app's `native/` crate, depend on `rux-native` with `features = ["gpu"]` (as `rux`). `rux::gpu` re-exports `wgpu` (29.0.4, the version vello and SVF use, so the device is shared). Implement `rux::gpu::Draw`: `draw(&mut self, &Frame) -> Next` and `released(&mut self, target: u64)`. `Frame` carries `device`, `queue`, `texture`, `view`, `width` and `height` (physical pixels), `scale`, `time` (seconds, the same for every surface in a frame) and `target`. `Surface::new(draw)` is returned from a `#[rux::export]` function (type `Surface`, nameable in script without a `use`), is `Clone`, and has `request_frame()` for any thread.
  2. **The texture** (answers 2 and 3 of the wanted list): `Rgba8Unorm`, unpremultiplied alpha, usage `RENDER_ATTACHMENT | TEXTURE_BINDING | COPY_SRC`, with an `Rgba8UnormSrgb` view in `Frame::view` for SVF's shaders. Sized to the box times the scale factor, at most the device's `max_texture_dimension_2d`; a new texture (and a new `target`) when either changes.
  3. **Frames** (4): drawn when first shown, after a size or scale change, after `Next::Again`, and after `request_frame()`. A box out of sight (scrolled away, off the window) is not drawn, keeps its texture for 30 seconds, and is drawn once as it returns. A still surface spends no frames.
  4. **Input** (5) is the element's own script events, not a new channel: `@press`, `@release`, `@drag` (it keeps the pointer past the edge), `@wheel`, `@gesturestart`/`@gesturechange`/`@gestureend` (the two-finger pinch, rotate and pan) and `@key`, each with the position in the element. The handler calls an export that takes the `Surface` (`orbit(view, event.totalX)`). Keyboard focus follows the element's `@key` as for any element.
  5. **State in** (6): the draw callback runs on the document's thread and may read anything the app's Rust holds (statics, an `Arc`); an export changes it and calls `request_frame()`. Nothing special crosses.
  6. **Lifecycle** (7): `released(target)` when the element leaves the page, its window closes, or it gets a new texture. A panic in `draw` is caught: one warning on the console, and that surface draws no more. Works in any window; the same surface in two places has two textures.
  7. **Accessibility** (8): `label` or `aria-label` names it, role image.
  8. **Platforms** (9): driven on Windows, the Android emulator and a browser (WebGPU, Brave). Two web limits: a panic in `draw` ends the page (`panic = "abort"`), and `request_frame` from another thread does not wake the window, so on the web keep `Next::Again` going or call it from a handler. No physical phone. A canvas inside a remote view is not served. There is no recovery from a lost device (the roadmap names it).
  The reference is "Drawing with the GPU" in `docs/07-script.md`; the driven checks are in `docs/08-user-tests.md`. The answer to the open question: yes, vello composes a texture the application holds on the same device (`register_texture`), which is what `<video>` already did. Please re-run with SVF and say what a real renderer finds.
- **Driven by Mava (2026-12-12, pin `7d46f97`, Windows at 150%):** the real SVF renderer (`svf-render` 0.1.0 at `e9ec6c9`, wgpu 29.0.4, one wgpu in the lock) draws the heartbeat item (a 3D heart with labels, a colour key and a caption) into the texture `<canvas :surface>` gives it, in the main window and in the preview window from one `Surface` (two textures). Play and Pause move it; a slider bound to the item's cycle position changes the picture (blood particles and the key appear mid-cycle); the canvas clips with its box and a sibling `<view>` with `z-index` shows over it. A headless test draws a frame into a texture built the way `Frame` describes (`Rgba8Unorm` with an `Rgba8UnormSrgb` view) and reads back more than 1000 non-transparent pixels. Nothing in Rux got in the way. **Not driven:** `@drag`, `@wheel` and gestures on the canvas (orbit and zoom come next), a resize or scale change with SVF's renderer (a renderer is made again when the texture size changes), a lost device. **Mava record:** L-044, fixed upstream, wired and driven.

## MS-036 `@drag` is primary-button only; middle-button pan cannot be built

- **Found:** 2026-12-12, Mava feature F14c (pick-and-pan on a structure node), `build/v0.10` at `3bc6161`.
- **Mava record:** L-045.
- **Limit:** `@drag` fires for the left (primary) button only. The middle button fires `@press` and `@release` but not `@drag`, and there is no raw mouse-move event a handler can use to track position while a non-primary button is held. Mava needs middle-button pan (press-move-release with the middle button) for the structure canvas, which is a common 3D navigation convention. Without position tracking on middle-button down, the gesture cannot be built.
- **Reproduction:** add `@press="log(event.button)"` and `@drag="log(event.button)"` to any element, then click with the middle button: `@press` fires with `button = 1`, `@drag` never fires even as the pointer moves.
- **Mava workaround:** none; the orbit button puts a primary-button capture layer. Middle-button pan is not provided.
- **Suggested fix:** fire `@drag` for any button whose `@press` was handled, with `event.button` matching, so the app can distinguish primary and middle drags. Alternatively expose a low-level `@pointermove` with `event.button` and `event.buttons` (like the web's `PointerEvent`).
- **Status:** built 2026-12-15 as `@pointermove` (owner chose one event for MS-036 and MS-038): any element, `event.buttons`, `event.button` is -1. Not yet re-run by Mava.

## MS-037 `@gesturechange` requires a touchscreen; trackpad pinch does not fire it

- **Found:** 2026-12-12, Mava feature F14c (pick-and-pan on a structure node), `build/v0.10` at `3bc6161`.
- **Mava record:** L-046.
- **Limit:** `@gesturestart`, `@gesturechange` and `@gestureend` fire only when two physical touch contacts are on a touchscreen simultaneously. The macOS trackpad sends a separate "magnify" event (not touch contacts), and the Windows Precision Touchpad sends pointer gestures, neither of which Rux translates to `@gesturechange`. Mava needs two-finger pinch to zoom a 3D structure, which is the natural gesture on a laptop trackpad. The `docs/07-script.md` entry for the events already says "Not built: a trackpad's pinch on macOS (the platform reports it as its own event) and a mouse standing in for two fingers."
- **Reproduction:** open the Studio on a laptop with a Precision Touchpad; two-finger pinch over a structure canvas: `@gesturechange` does not fire.
- **Mava workaround:** none; the wheel scroll (`@wheel`, which fires for two-finger vertical scroll) already zooms the structure on a trackpad. Pinch-to-zoom is not provided.
- **Suggested fix:** on macOS, translate `NSMagnificationGestureRecognizer` events to `@gesturechange` with `event.scale`. On Windows, translate `WM_POINTER` pinch gesture messages. This fills the gap the note in the docs already names.
- **Status:** built 2026-12-15 (`build/v0.10`) in part. macOS: the trackpad's pinch (winit's `PinchGesture`) runs `@gesturestart`, `@gesturechange` and `@gestureend` at the pointer with `scale` and `deltaScale`; written, not run on a Mac. Windows: winit 0.30 reports no pinch at all, and the precision touchpad sends a pinch as a wheel turn with Ctrl held, as it does a browser, so it arrives as `@wheel` with `event.ctrl` true and `event.deltaY` (negative zooms in); that cannot be told from a real Ctrl and wheel, and it needs no new code (documented in 07, Pinch and rotate).

## MS-038 `<canvas :surface>` has no pointer-move event (and Rux has no hover event on any element)

- **Found:** 2026-12-12, Mava feature F14c (hover-pick on a structure node), `build/v0.10` at `3bc6161`.
- **Mava record:** L-047.
- **Limit:** The `<canvas :surface>` element's declared input set (`docs/07-script.md`, "Drawing with the GPU") is `@press`, `@release`, `@drag`, `@wheel`, `@gesturechange` and `@key`. No event fires as the cursor moves over the canvas without a button held. This is not specific to the canvas: no element in Rux has a hover or pointer-move event (`@hover`, `@mouseenter`, `@pointermove`). Only the `:hover` style state exists, and it restyles a box without telling the app. The SVF Explorer updates the displayed part name on every `CursorMoved` platform event (hover tracking). Mava cannot replicate that: pick is only available on `@tap`, which requires a full press-and-release cycle.
- **Reproduction:** add `@pointermove="log(event)"` (or `@hover`) to a `<canvas :surface>` element: the attribute is not in the vocabulary. Then move the pointer over it without pressing any button: no event fires.
- **Mava workaround:** none; tap-to-pick is provided. Hover-pick is not.
- **Suggested fix:** a general `@pointermove` event on any element, firing with `x` and `y` in element coordinates plus `event.button` and `event.buttons`, as the web's `PointerEvent` does. It would also answer MS-036. This is a new event, so it goes to the owner first (checked against the code 2026-12-15: only the `:hover` style state exists today).
- **Status:** built 2026-12-15 as `@pointermove` (owner chose one event for MS-036 and MS-038): any element, `event.buttons`, `event.button` is -1. Not yet re-run by Mava.

## MS-039 `rux::gpu::Draw` requires `Send`; a browser build cannot meet it for a renderer that keeps wgpu resources

- **Found:** 2026-12-15, Mava day-1 web spike (SVF in the player), `build/v0.10` at `5291d0b`.
- **Mava record:** L-048.
- **Limit:** `pub trait Draw: Send + 'static` (`crates/rux-native/src/gpu.rs`). On `wasm32-unknown-unknown` wgpu 29's WebGPU backend holds `Rc` handles, so `wgpu::Buffer`, `Texture` and the rest are `!Send`. A `Draw` that keeps them between frames (SVF's `SceneRenderer`) fails with `Rc<...> cannot be sent between threads safely`. The browser page is one thread, so the bound has no use there. The canvas element itself works on the web since `5291d0b` (before it, `canvas::prepare` was not called on wasm32 and a canvas stayed empty).
- **Reproduction:** `cargo check --target wasm32-unknown-unknown` on a crate whose `Draw` impl holds a `wgpu::Texture`.
- **Mava workaround:** experiment only: an `unsafe impl Send` wrapper on branch `spike/player-svf-web`. With it, SVF's 3D circuit draws in Edge over WebGPU: labels, caption, a lit lamp, the story clock advancing, 16 draws in the first seconds, a 12.4 MB module. Not kept in `main`.
- **Suggested fix:** on wasm32 relax the bound to `'static` (a `cfg`-split trait), with the draw held without `Send` there.
- **Status:** built 2026-12-15: `Draw` is `MaybeSend` (`Send` everywhere but `wasm32`), and `Surface`'s inner is asserted `Send + Sync` on `wasm32`, where a page has one thread. A compile check holds an `Rc` in a `Draw` for `wasm32`. Not yet re-run by Mava with SVF in the player.

## MS-040 A `computed` built from a prop is one update behind when a template `r-for` reads it

- **Found:** 2026-12-15, Mava dock tab add and delete, `build/v0.10` at `5291d0b`.
- **Mava record:** L-049.
- **Limit:** a component declares `prop view: View;` and `computed items: AssetEntry[] = view.assets.filter(a => a.kind == "item");`, and the template has `<view r-for="p in items" r-key="p.id">`. When the parent passes a new `view` (an asset added or removed), the list renders the previous value of `items`: it is always one update behind. Another component that loops `r-for="a in view.assets"` over the same prop is current.
- **Reproduction:** as above. Remove two assets one after another: after the first removal the row stays, after the second the first row goes and the second stays. Replacing the loop with `r-for="p in view.assets"` and moving the filter into the `r-if` makes it exact.
- **Mava workaround:** none kept; the inline loop was a diagnostic only.
- **Suggested fix:** a computed read during a template pass should recompute when a prop it reads has changed in the same pass.
- **Status:** built 2026-12-15 (`build/v0.10`), by test, not driven in a window. The cause: a component's computeds were worked out before the build that handed the instance its new prop, so they read the old one. A rebuild or an in-place splice that gives a kept instance a changed prop now works its computeds that read it out again, and builds once more if one moved. Test `a_computed_built_from_a_prop_is_current_in_an_r_for` (`crates/rux-runtime/tests/prop_updates.rs`, failed first). Please re-run the dock removal.

## MS-041 A component's `effect` is not woken when a prop changes after mount

- **Found:** 2026-12-15, Mava dock code editor, `build/v0.10` at `5291d0b`.
- **Mava record:** L-050.
- **Limit:** `05-as-built.md` ("`computed` and `effect` work inside a component") says an effect re-runs when what it read moves, including its props. A component `code-editor` with `prop source: string; prop asset: string;` holds `effect { let s = source; let a = asset; if a != opened { opened = a; ed.open(s); ... } }`. The parent changes both props when another file is chosen. The component's template follows (`{{ asset }}` shows the new id), the effect does not run again. A reduced probe, `effect { let pa = asset; probe = pa; }`, also stays on the value from mount. Choosing A, B, A leaves it on A each time, so it is not one step late. In the parent component, effects reading the same signals re-run normally.
- **Reproduction:** parent with `let id = signal("a");` and `<child :asset="id" />`; child with `prop asset: string; let probe = signal(""); effect { let pa = asset; probe = pa; }` and `{{ asset }} {{ probe }}`; a button in the parent sets `id = "b"`. Expected `b b`, seen `b a`. Not yet run as a standalone example: seen in the Studio.
- **Mava workaround:** none; the code editor stays on the first file opened in the dock.
- **Seen again 2026-12-15 (Mava architecture 18, batch 3):** the dock's Actions and Scripts tabs choose the text by card or script. Choosing another card, or switching between those two tabs, keeps the editor on the old text (the label and model are right); only a switch to a non-code tab and back shows the right text. Typing in the stale editor would store the old text in the newly chosen item.
- **Seen again 2026-12-16 (Mava architecture 18, batch 4):** the same stale editor when the host itself changes the open text: a helper appended a line to the open action and a rename rewrote a name in it. The stored text was right (the card showed it, and the editor showed it after a switch to another tab and back), the editor kept the old text, and typing into it would store the old text over the change. Build was on the Mava pin `5291d0b`.
- **Suggested fix:** wake a component's effects when a prop they read is set by the parent. See MS-040 for the `computed` case.
- **Status:** built 2026-12-15 (`build/v0.10`), by test, not driven in a window. Two causes: an effect's recorded reads dropped a prop's name (only the page's signals and the instance's own state were kept, on the guess that the caller's signal woke it, which fails when the caller's expression is not a signal the effect read), and nothing woke an instance whose prop moved. Props are now kept in its reads and a changed prop wakes it (shared with MS-040). Test `a_components_effect_runs_again_when_the_parent_changes_a_prop` (`prop_updates.rs`, failed first). Please re-run choosing A, B, A in the dock editor. **Re-run 2026-12-16 (Mava, built against `ff85e7a`, driven in the window): the first fix did not cover the dock.** Choosing another card still left the editor on the old text. The dock's `loaded` and `asset` are the dock component's own signals, written by its own effect, and handed on as props. That write reaches the child through `patch_instance`, which reconciled the child's props without telling `note_moved_props`, so the child's effect was never woken (the child saw `asset` move but kept the old `source`, or nothing at all). Fix: `patch_instance` notes the moved props, and `apply_change_depth` and `wake_for_props` wake the effects of props that moved while they ran, a bounded number of rounds. Test `ms041_props_written_by_the_callers_own_effect_reach_the_child` (`prop_updates.rs`, failed first, reduced from the dock). Driven in the Mava Studio window after the fix: choosing another card, and a helper appending a line to the open action, both show the right text in the editor at once.
- **Seen again 2026-12-18 (Mava Styles step 4, `4d321d0`):** `8df7eb7` does not cover a prop that reaches the component three levels down as a template expression, nor one the caller's own effect writes when the caller is itself reached through props: a child's `effect { let v = value; draft = v; }` ran at mount only, while template parts bound to the same prop followed. Driven: select another node and the colour swatch changes but the `r-model` input keeps the first node's text. Mava now fills the input's signal in the tap handler instead (see L-050). Also: `rux check` reports "`value` is not defined" inside a child's template when the caller's expression reads a prop that has no default. **Fixed 2026-12-18 (`build/v0.10`), by test, not driven in a window:** the three-level and the caller-effect-in-a-chain shapes already worked in a test; the failing one was a prop **absent at mount** (nothing selected yet, so the caller's expression failed). The component's effect then failed its first run, read nothing, and so had no dependency a later prop could wake. An effect that has not run cleanly (`Effect::unsettled`) is now woken by any move of its instance's state or props. Test `ms041_a_prop_absent_at_mount_wakes_the_effect_when_it_arrives` (`prop_updates.rs`, failed first, with Mava's symptom: the template followed, the effect did not); the other two shapes are kept as guards. The `rux check` message is fixed too: a component read on its own, whose expression for a prop of the one below fails for want of a caller, now gives that prop a value of its declared type, so the one below no longer reports it undefined (`a_prop_passed_on_from_one_read_alone_is_not_reported_undefined_below`, `check.rs`). Please re-run: select node A, then B, then A.

## MS-042 A component cannot be shared between apps: `use` reaches only the app's own folder

- **Found:** 2026-12-16, Mava player library (architecture 19, section 1b), `build/v0.10` at `8df7eb7`.
- **Mava record:** L-051.
- **Limit:** Mava wants one component, `<mava-player>`, that a host (a test app, the Mava LMS, the Studio's preview) places on a screen, with the logic behind a Rust trait. A `.rux` component can only be imported from the app's own folder: `use components::x;` is tried beside the importing file, then in `components/` next to `app.rux` (`05-as-built.md`, "An import is looked for beside the file first, then from the project root"). `use` has no `..`, no `super::`, no crate path, and `rux.toml` has no key that adds a folder to search. So a component in a library crate, or in a folder two apps share, cannot be imported by either. Native modules do share (a library crate's `#[rux::export]` items reach any app that links it), so the Rust half can be one library while the template and style must be copied into each app.
- **Reproduction:** `lib/components/course_view.rux` beside an app folder `app/`. In `app/app.rux`: `use components::course_view;` gives "no file for `components::course_view`: looked in `.\components\course_view.rux`"; `use ../lib/components/course_view;` gives "expecting a name, found `..`"; `use mava_player::components::course_view;` gives "no file for `mava_player::components::course_view`". Checked with `rux check .` on `build/v0.10` at `8df7eb7`.
- **Mava workaround:** none. Each Rux host draws the player's frame in its own `app.rux`.
- **Suggested fix:** a way for an app to name a component library: for example a `[components]` table in `rux.toml` mapping a name to a folder (`mava_player = "../crates/mava-player/ui"`) so that `use mava_player::course_view;` resolves there, with the library's own styles and its native imports kept with it; or a crate-level export of `.rux` components beside native modules.
- **Status:** open.

## MS-043 A tap on a non-positioned panel under a scroll area reaches a positioned child scrolled out of sight

- **Found:** 2026-12-16, driving the Mava Studio dock, `build/v0.10` at `8df7eb7`.
- **Mava record:** L-052.
- **Limit:** a page canvas is an `overflow: auto` box with `position: absolute` children; the dock is its next sibling, below it, with no `position`. A child taller than the visible canvas extends, scrolled out of sight, to the dock's place. Drawing clips it, so nothing shows over the dock. A tap on the dock's tab strip still reached the child (it was selected; the tab did not switch). Hover on the same tab did show, so hover and tap find their target differently. Icon buttons in the dock were not affected.
- **Reproduction:** `<view class="scroll" style="overflow: auto; height: 350px"><view style="position: absolute; top: 0; height: 450px" @tap="hit()"></view></view>` followed by a sibling `<view class="dock" @tap="tab()">` (no `position`) laid out below it; tap the dock at a point that lies under the tall child's extent. `hit()` runs, `tab()` does not.
- **Mava workaround:** `position: relative; z-index: 10` on the dock root. Taps then reach the dock. The workaround can go.
- **Expected:** a point outside an ancestor's clip box is not a hit for a descendant of that ancestor, and a later sibling that paints over a point receives the tap there, as in a browser.
- **Status:** fixed `build/v0.10`. During `build`, any `position: static; overflow: auto/hidden/clip/scroll` container that a hoisted absolute child passes through on its way to its containing block is now recorded in `Built::hoisted_clips`. In `collect`, when that absolute child is deferred, its `d.clips` is extended with those recorded clip rects (looked up in `Walk::overflow_boxes`, which is populated as clips are pushed). The clip-cutting pass in `collect` and `drain` then correctly removes any hit region that falls outside the scroll container's visible area. Three unit tests added to `ms043_tests` in `crates/rux-layout/src/lib.rs`. **Follow-up 2026-12-18:** the first version also cut a `position: fixed` box by the clips of the containers it passed, which broke `a_fixed_menu_is_not_cut_by_the_button_s_panel` (`anchor.rs`); a fixed box is now left out of the extra clips.

## MS-044 `rux check` cannot see custom properties that a root `:style` sets at run time

- **Found:** 2026-12-18, Mava Styles step 1, `build/v0.10` at `8df7eb7`.
- **Mava record:** L-053.
- **Limit:** a host sets its palette as custom properties in a bound `:style` on the root `<screen>` (`:style="frame.theme"`, text such as `--mava-text: #101a14; --mava-accent: #1f6f4a`), and the document's `<style>` reads them with `var(--mava-text)`. In the window this draws correctly. `rux check` warns for every use that the property "is not defined, the declaration ... is ignored (give it a fallback)", and for `background: var(--x)` adds "`var(--x)` is not an image Rux draws in a background". While the bound value is still empty (before the first frame), the dev window shows these warnings in its overlay.
- **Reproduction:** `<screen :style="vars">` with `let vars: string = signal("--brand: #1f6f4a;");` and `.b { background: var(--brand); }`; `rux check .`.
- **Mava workaround:** none; a fallback on every `var()` would restore the fixed colours the theme replaces.
- **Suggested fix:** treat a custom property that a `:style` binding on an ancestor can set as possibly defined (no warning), or accept a `rux.toml` list of names defined at run time; do not report `var()` in `background` as an image when it holds a colour.
- **Status:** fixed `build/v0.10` (partly), by test. While a bound `:style` has set no custom property yet (the text is empty before the first frame), an undefined `var()` is not warned about, and an unresolved `var()` in `background` is not called an image; once the text holds custom properties, a name it does not define is warned about again. Test `a_root_style_that_will_set_custom_properties_is_not_warned_about` (`new_controls.rs`, failed first). Not done: the `rux.toml` list of names, and a component checked on its own, which cannot see its host's `:style` and still warns.

## MS-045 A slider's `r-model` inside a nested component is evaluated in the page scope

- **Found:** 2026-12-18, Mava Styles step 2, `build/v0.10` at `4d321d0`.
- **Mava record:** L-054.
- **Limit:** a component `slider_field` owns `let sliderPos: float = signal(0)` and has `<input type="slider" :min=".." :max=".." r-model="sliderPos">`. It is placed in another component (`properties`), which `app.rux` uses. Dragging or tapping the slider raises "rux: 1 error(s) in app.rux: expression `if event?.x != none { let __before = sliderPos; if event.width > 2...` failed: `sliderPos` is not defined". The slider's generated handler is evaluated in the page scope instead of the owning component's. A text or select input with `r-model`, and `@tap` handlers calling the component's own `fn`s, in the same nesting work.
- **Reproduction:** `components/slider_field.rux` as above; `components/pane.rux` using `<slider-field ...>`; `app.rux` using `<pane>`; drag the slider.
- **Mava workaround:** none.
- **Suggested fix:** evaluate the slider's `r-model` handler in the scope of the component that declares the binding, as for other inputs.
- **Also (MS-043 follow-up):** a leak of taps from a positioned page node into a sibling pane, in a shape the MS-043 fix does not cover; see L-052 (2026-12-18 note): the node's containing block (`.page`, `position: relative`) lies inside the scroll container (`overflow: auto`), and the pane is a later sibling with no `position`. Taps in the pane at the node's extent selected the node. A `position: relative; z-index: 10` on the pane avoids it. **Checked 2026-12-18:** the shape as written (a positioned node in a `position: relative` page inside an `overflow: auto` box, a later unpositioned sibling pane) does not leak in a layout test (`a_positioned_node_in_a_scroller_does_not_take_taps_in_the_pane_below`, kept as a guard). The same shape with `transform` on the page does leak: hit regions under a transform are not cut by clips outside it (see the comment in `collect`), because the clip is in other coordinates. Mava: does the page have a `transform` (a zoom)? If so this is that case, which needs a design (clip in the transformed space) and is open. The tap-leak is not fixed.
- **Answer from Mava (2026-12-18), MS-043 follow-up: the page has no transform, every node has one.** In `studio/components/stage.rux` (line 21) each positioned page node is written with `transform: rotate(${it.rotation}deg) scale(${it.zoom})`, always, also at `rotate(0deg) scale(1)`. So the leaking box is itself under a transform, which is the case named above ("hit regions under a transform are not cut by clips outside it"). Reproduction: your layout test `a_positioned_node_in_a_scroller_does_not_take_taps_in_the_pane_below`, with `transform: rotate(0deg) scale(1)` added to the positioned node (not the page). Expected: a tap in the pane below the scroll area reaches the pane. Actual (Mava, `build/v0.10` at `4d321d0` and `b762d98`): it selects the node. Mava keeps `position: relative; z-index: 10` on the pane (L-052) and has not changed the transform: writing it only for rotated or scaled nodes would hide the fault in one app. Request: clip hit regions under a transform in the transformed space (the design the note above says is needed), or tell Mava if an identity transform is meant to be left out of this case. Reply to Mava with the commit when done. **Fixed `build/v0.10` (2026-12-18), by test, not driven in a window.** Mava's repro as written (a childless transformed node) did not leak; a transformed node with a child did, because clips outside a transform were not applied to hit regions inside it. Each clip now records the transform space it was made in; a hit region keeps the clips from other spaces and tests the tap against them in theirs. Test `a_transformed_positioned_node_in_a_scroller_does_not_take_taps_in_the_pane_below` (`new_controls.rs`, failed first). Hover (state) regions are not changed.
- **Status:** fixed `build/v0.10`, by test, not driven in a window. The slider node never carried its component instance (`node.instance`), so its tap and drag handlers ran in the page scope; the other controls set it. Test `a_slider_in_a_nested_component_writes_that_components_signal` (`new_controls.rs`, failed first). The tap-leak follow-up is fixed, see its note.

## MS-046 A component tag that begins with `style` is read as the `<style>` section

- **Found:** 2026-12-18, Mava Styles step 4, `build/v0.10` at `4d321d0`.
- **Mava record:** L-055.
- **Limit:** `<styles-tab :view="view" />` in a component's template makes `rux check` fail with "<style> is opened here and never closed: add `</style>`. The section is not missing, it has no end", pointing at the tag. The section reader seems to compare the start of the tag name with `style`, not the whole name, so a custom element named `styles-tab` or `style-label` is taken for the style section.
- **Reproduction:** `components/styles_tab.rux` (any content), `<styles-tab />` in another component's template; `rux check .`.
- **Mava workaround:** the components were renamed (`appearance-tab`, `changed-label`).
- **Suggested fix:** match the section tags by their whole name; or say in the error that the tag name starts with a section name.
- **Status:** fixed `build/v0.10`. A section tag is now matched by its whole name (`names_whole_tag` in `rux-parser`): `<style` must be followed by whitespace, `>` or `/`. Test `a_tag_that_begins_with_style_is_not_the_style_section` (`rux-parser`); the repro project gave the error before the change and checks clean after, with the CLI built from this tree. The same applies to `<template` and `<script`.

## MS-047 `border-radius: var(--name)` is reported as "not a length" when a root `:style` sets the variable at run time

- **Found:** 2026-12-18, Mava (`rux check`), `build/v0.10` at `b762d98`.
- **Mava record:** L-056.
- **Limit:** `studio/windows/preview.rux:6` and `player/app.rux:11` write `border-radius: var(--mava-radius-sm)`, the variable set by the root `:style` at run time. `rux check` said "is not a length Rux understands, so the declaration is ignored", though the radius is drawn once the variable is set.
- **Reproduction:** a root `:style` bound to a signal that holds `--r: 4px;` (empty at first) and `.b { border-radius: var(--r); }`; `rux check .`.
- **Mava workaround:** none needed; the warning was wrong.
- **Status:** fixed `build/v0.10`, by test. The length check ran on a `var()` that had no value yet (MS-044 hid the undefined-variable warning, not this one); it now leaves an unresolved `var()` alone. Test `a_radius_from_a_run_time_variable_is_not_reported_as_not_a_length` (`new_controls.rs`, failed first); it also checks the radius is drawn once the variable is set (it is, as 12px). A variable set to a bad length is still reported as that length.

## MS-048 Studio controls and panels fail in the current build

- **Found:** 2026-12-20, while hand-testing Mava after its component decomposition, Rux `perf/ui-speed` at `f670a73`.
- **Mava record:** L-058.
- **Limit:** the build using local Rux `f670a73` has icon nodes in its accessibility tree but no icon artwork and a black paint artifact around the dock. File and course-add menus appear in the accessibility tree but are not painted. The generated desktop crate patches Rux crates to the local checkout, even though Mava's workspace lock lists `50b4192`.
- **Comparison:** a fresh isolated dev build from the same Mava source and local Rux checkout reproduced the rendering and popup failure. A separate fresh-identity dev build from pinned Rux `50b4192` rendered the icons, visibly opened File and course-add menus, and showed the course tree, Properties, Styles, Actions and Timeline panels after creating a temporary course, unit, lesson and page. The original executable was not replaced. Since both test builds had fresh app identities, persisted UI settings are not the cause.
- **Reproduction:** build Mava Studio with the Rux CLI from the local `perf/ui-speed` checkout, launch `studio/dist/mava-studio.exe`, then click File or the course add control. `rux check .` passes, so template checking does not catch the runtime failure. The separate pinned build did not reproduce it.
- **Expected:** icons, popups and workspace panels remain visible and interactive after state changes.
- **Root cause:** the retained-scene optimization splits paint output into 16-paint scenes. When a clip or opacity layer crossed a run boundary, `pop_layer()` in the later scene could not close the layer because that scene had no matching push. Vello therefore left the combined scene in the wrong layer state, which can hide later controls, icons and popup content.
- **Fix:** isolated branch `fix/ui-speed-paint-context`, based on `perf/ui-speed` at `f670a73`, only caches runs whose visible paints begin and end outside layer context. Runs that cross clip or opacity boundaries are drawn into the surrounding scene; balanced runs retain the scene-cache optimization.
- **Verification:** regression `a_layer_spanning_runs_keeps_its_context` failed before the change and covers clip and opacity layers on both the first and retained frames. `balanced_layer_runs_are_still_cached` checks cache reuse remains active for balanced layers. `cargo test -p rux-paint` and `cargo test --release -p rux-paint --test kept` pass. A fresh Mava copy built and launched against the fix branch using the local-only L-043 SVF patch; its landing screen rendered. Mava hand-tested the fix in a populated course on 2026-12-21; icons, File and course-add menus, and workspace panels render correctly.
- **Status:** fixed and hand-tested on `fix/ui-speed-paint-context`; speed optimizations for balanced runs remain active. The original executable and settings remain untouched.

## MS-049 Whole-View props make unrelated component instances recheck large values

- **Found:** 2026-12-21, tracing slow selection and pane changes in Mava Studio, Rux `perf/ui-speed` at `8165ae0`.
- **Mava record:** L-059.
- **Limit:** Mava publishes a fresh exported `View` after native operations. The exported struct converts to a map of all fields, including the project projection, outline, page items, selection, fields, styles, assets and actions. `app.rux` passes that full value to six top-level components, and many nested components also declare `prop view: View`. Rux tracks component dependencies at the signal name, not at nested fields read by each template. When the signal changes, every dependent component instance is reconsidered. Its whole prop is compared structurally before Rux can keep or rebuild it. A large nested map/list value therefore incurs repeated work for components that may use only a small part of the view.
- **Evidence:** `Studio::answer` calls `VIEW.set(self.project(...))`; the `mava.view` effect in `app.rux` assigns the full value to local `view`, which is passed through the component tree. `Value::Map` equality is structural, `component_props` evaluates each prop, and `rebuild_one` compares the complete prop list. A no-preview capture includes multi-second stage interpreter frames and repeated patch/rebuild frames over 1.3 seconds during pane switching. Scope profiling does not isolate deep comparison from template evaluation or subtree rebuilding.
- **Reproduction:** open a small project without a preview, add a page element, select and clear selection, and switch between Properties and Styles. Capture with `MAVA_PROFILE=1` and `RUX_PROFILE=scopes`; compare patch/rebuild and stage-scope reports.
- **Expected:** templates that read only selected fields of an exported record do not require repeatedly comparing or rebuilding against unrelated fields.
- **Mava workaround:** none implemented. Narrower view models or component props may reduce unrelated updates, but require a design and verification in Mava.
- **Suggested fix:** consider field-level dependencies for exported record props, or another opt-in mechanism that lets component boundaries compare only the fields they consume. Preserve whole-value behavior where a template reads or passes the complete record.
- **Status:** open. The whole-value behavior is correct for a whole-value prop, but Rux does not currently expose field-level dependency tracking for exported record props. Mava's broad `View` prop also amplifies the cost.
- **Status (2026-12-22):** partly addressed on `perf/ui-speed`. `1b300e3` keeps an instance whose props moved only in fields its template and script do not read (fields read by name, tags it hands the prop on to whole); `337eba7` and `6603b6d` cut the rest of the whole-view cost. Headless Mava, instructions for two rounds: to Styles 0.83G to 0.69G, back to Properties 0.43G to 0.17G, select on Properties 0.77G to 0.71G, select on Styles 1.03G to 0.65G. Stays open until Mava times the same actions in a release window build.
- **Status (2026-12-29):** measured on typing, still open. With MS-063 and MS-064 fixed, an update costs about 60 ms in a debug build (13 ms a key over a burst). Copying scopes is about 4% of the update, so sharing maps would gain little. Most of the time is one pane expanded whole because it does read the field that moved (`fields`, for one row). A component built alone builds every row and nested component again, where a whole build reuses the unchanged ones (`RowCache`): reusing them there too is the next gain.
- **Status (2026-12-30):** partly addressed on `perf/pane-updates`, still open. A kept row is no longer built for an interaction state above it that no rule could test there (the pointer entering a pane rebuilt every row in it); a whole build no longer drops the rows of the instances it keeps; and a kept row compares its component's props with `Value::same`, not `==`. What is left is the cost of the value itself: each reused row copies the whole view into each of its bindings (`Value::Map` is not shared), about 5 ms for 83 rows.
- **Status (2026-12-30, later):** further addressed on `perf/shared-maps` `7723687`, still open. Timing by step first showed the estimate above to be far short: the row cache comparing the whole view prop cost 51 to 83 ms on a select or a switch to Styles, and converting and copying it came next. `Value::Map` is now shared behind an `Rc`, maps and records are remembered across the `Value` and `V` conversion, and a value a native signal hands over takes its unchanged parts from the last one. Release, 80 text elements, two runs each against `8d40e84`: select 104 to 66 ms, switch to Styles 193-203 to 121-123, back to Properties 67-71 to 52-53. What is left has not been timed by step on the new code.
- **Status (2026-12-30, evening):** timing by self time on `7723687` found two places still rebuilding an unchanged value. A map converted to `V` and back was a new copy, so it was converted and type-checked again; a kept row held its own copy of an equal value and compared the whole of it at every build (in 4,424 of 4,452 slow comparisons the two were equal). Both fixed on `perf/kept-values` `7ff8469`. Release, 80 text elements, two runs each against `7723687`: rename key 69-71 to 56-57 ms, switch to Styles 125-128 to 101, select 68-71 to 63-66 and Properties 53-54 to 50-55 (both within the noise). Still open: about 11 ms of a rename is the whole view read from Rust again before patching starts, and layout and GPU take about 9.

## MS-050 RUX_PROFILE adds idle timer wake-ups to the next painted frame

- **Found:** 2026-12-22, driving Mava Studio in a window on `perf/ui-speed` at `1b300e3`.
- **Mava record:** L-060.
- **Limit:** a document with a running `setInterval` wakes the shell for each tick. The handler runs and, if it changes nothing, no frame is painted, but the script time and run counts go into the profiler's totals and appear in the next painted frame. After 40 s idle with a 33 ms interval the first frame reports about 1,290 runs and 612 ms in that component's scope.
- **Evidence:** `fire_own_timers` reschedules from now and runs each due timer once per wake, so there is no catch-up burst; the run count tracks the idle time divided by the period.
- **Expected:** a frame's report holds only what ran to produce that frame, or idle timer ticks get their own line.
- **Mava workaround:** none; Mava misread these frames as click latency for a day.
- **Status:** open.

## MS-051 A class that sets display keeps an r-show="false" box in the layout

- **Found:** 2026-12-22, Mava Studio's editor dock, `perf/ui-speed` at `1b300e3`.
- **Mava record:** L-061.
- **Limit:** a `<view>` with `r-show` false and a class that sets `display: flex; flex-grow: 1; flex-basis: 0` still took its share of a flex row, so the visible sibling was half as wide and pushed right. Hiding by `r-if` fixed it.
- **Expected:** `r-show="false"` removes the box whatever the class says (05-as-built: absent from the tree, not merely hidden).
- **Reproduction:** a flex row with two children, the first `r-show="false"` with a class of `display: flex; flex-grow: 1`; the second `flex-grow: 1`. Not yet reduced to a bare document.
- **Mava workaround:** `r-if`.
- **Status:** not a defect, by the current design: `r-show="false"` keeps the box's space in the layout with or without a class (`02-spec`, `metrics.rs`); only the accessibility tree leaves it out. Use `r-if` to give the space up. Changing `r-show` to work as `display: none` is the owner's call.

## MS-041 seen again (2026-12-22): a component effect keyed on a counter prop never ran

- **Found:** Mava Studio's editor dock, `perf/ui-speed` at `1b300e3`. Mava record: L-050.
- **Case:** `:addSeq="n"` on a component whose `effect { let a = addSeq; if a != seen { ... } }` should create a variable when the parent adds one to `n`. The effect did not run after mount, so the + button did nothing. The same holds for a computed over a prop used in an `r-if` in the same handler that changed the selection (L-049): the editor did not open on the tap that selected the row.
- **Mava change:** the parent does the work and shared state moved to a store; no Rux workaround.
- **Status:** fixed on `perf/ui-speed` (2026-12-28). A parent component whose handler changed only its own state (`n += 1`, handed on as a prop) patched the child, noted the moved prop and never ran the woken effects. Test `ms041_a_counter_prop_from_the_parents_own_state_wakes_the_effect` (`prop_updates.rs`, failed first). Driven in a window on Windows with a probe. The computed in an `r-if` passes a test of the same shape and did not reproduce on its own. Please re-run the + button.

## MS-052 A component's root element ignores its own r-if

- **Found:** 2026-12-22, Mava Studio's editor dock, `perf/ui-speed` at `1b300e3`. Mava record: L-062.
- **Limit:** a component whose template root is `<view class="x" r-if="<false expression>">` still draws that root. The same expression on the component's tag in the parent hides it.
- **Expected:** a false `r-if` on the root hides it, or the checker says the root's `r-if` is not applied.
- **Reproduction:** a component with one root `<view style="width:100px;height:20px;background:red" r-if="false">`, used from a document; a red box shows. Not yet run as a bare document.
- **Status:** fixed on `perf/ui-speed` (2026-12-28). A false `r-if` on a component's root leaves an empty `display: none` box in its place; the instance keeps its state. Tests `crates/rux-runtime/tests/component_root.rs` (failed first); driven in a window on Windows.

## MS-053 `rux check` says an r-key evaluated to nothing on a list that is keyed correctly at run time

- **Found:** 2026-12-22, Mava Studio's help window (`windows/help.rux`), `perf/ui-speed` at `1b300e3`.
- **Mava record:** L-063.
- **Limit:** `let shown: HelpPage[] = signal([help.page(id)])` with `<view r-for="doc in shown" r-key="doc.title">` gives the check warning "`r-key` evaluated to nothing on one row", for `doc.id` as well. In the running window the rows are keyed (a change of topic builds a new row, with a fresh scroll area). A sibling list of another exported struct, keyed by `e.id`, does not warn.
- **Expected:** no warning when the key resolves at run time, or a message that says what sample the check used.
- **Reproduction:** not yet reduced to a bare document; the case above is in `studio/windows/help.rux`.
- **Status:** open.

## MS-054 One save reloads the whole window once per file event

- **Found:** 2026-12-28, Mava Studio under `rux run` with a Tailwind watcher, `perf/ui-speed` at `52eb62a`.
- **Mava record:** L-064.
- **Limit:** the watcher sent `RuxEvent::Reload` for every modify or create event on a `.rux` or `.css` file. One `class` edit gives four events (the save twice, the `tw.css` rewrite twice), and each reload loads the whole document, about 1.9 s for the Studio with a project open. The window was frozen about 7.5 s.
- **Reproduction:** run an app whose `[dev] watch` rewrites an included stylesheet, then edit a `class` in a component.
- **Fix:** `coalesce` in `crates/rux-shell/src/lib.rs` sends one reload after the folder has been quiet for 400 ms. Test `hot_reload_tests::a_burst_of_saves_reloads_once_and_a_later_save_again`; `cargo test -p rux-shell` passes. Driven in Mava: one reload per edit.
- **Left:** a single reload still takes about 1.5 s for a document of this size.
- **Status:** fixed in the working tree, not committed.

## MS-055 A spread shadow fills a transparent box

- **Found:** 2026-12-28, Mava Studio, `perf/ui-speed`.
- **Mava record:** L-065.
- **Limit:** an outer `box-shadow` is painted under the whole border box, so with no background the box shows the shadow colour. CSS clips an outer shadow to outside the box.
- **Reproduction:** `<view style="padding: 12px; box-shadow: 0 0 0 2px #1f6f4a"><text>no background</text></view>` on a white screen: a solid green block.
- **Expected:** a 2 px green ring around a white box.
- **Status:** fixed on `perf/ui-speed` (2026-12-28). An outer shadow is now drawn only outside the border box, as in CSS. A shadow with no blur also follows each corner's own radius, so a ring lies evenly round an ellipse or a box rounded on two corners. Driven in a window on Windows (before and after); `rux-layout`, `rux-paint` and `rux-shell` tests pass.

## MS-056 A scroller measures a transformed child at its untransformed size

- **Found:** 2026-12-28, Mava Studio's stage, `perf/ui-speed` at `380f175`.
- **Mava record:** L-066.
- **Status:** fixed 2026-12-28, not committed. A scroller with a `transform` inside it now measures boxes where they are drawn (`drawn_scroll_extent` in `rux-layout`), matching `scrollWidth` and `scrollHeight` in Chromium: an in-flow direct child still counts its layout box and the end padding, anything deeper counts only its transformed bounds. Four tests in `rux-layout/tests/scroll.rs`; reproduction and Mava's stage checked in a window.

The scrollable area of an `overflow: auto` box is taken from the layout boxes, so `transform` on a child does not change it (`scroll_extent` in `rux-layout`, from Taffy's content size). In CSS the scrollable overflow rectangle uses each box's transformed bounds (css-overflow-3). Mava draws a page at its real size under `transform: scale(...)`: scaled down to fit, the stage still scrolls into empty space, and a sideways offset kept from the unscaled view leaves the left of the page cut off.

Reproduction, confirmed in a window on Windows (Shift and the wheel scroll 300 px; nothing should move):

```rux
<template>
  <view class="stage"><view class="frame"><view class="page"><text>left edge</text></view></view></view>
</template>

<style>
  .stage { width: 400px; height: 300px; overflow: auto; background: #ddd; margin: 20px; }
  .frame { width: 350px; height: 200px; }
  .page { width: 700px; height: 400px; transform-origin: 0 0; transform: scale(0.5); background: #fff; }
</style>
```

## MS-057 A Ctrl chord a field does not use types its letter

- **Found:** 2026-12-28, Mava Studio text input study, `perf/ui-speed` at `de6a590`.
- **Mava record:** L-067.
- **Status:** fixed 2026-12-28 on `fix/field-ctrl-chords`: a field types nothing while Ctrl (without Alt) or the Windows or Command key is held. AltGr is unaffected (winit reports it with neither held). Unit test in `rux-shell`.

A focused field, a `Key::Character` with Ctrl held that `field_uses` refuses: after the outer `@key`s, `on_key` hands it to `edit_focused`, which types it. Reproduction: an `<input>`, Ctrl+L writes `l`. Seen in a Mava window on Windows. A browser writes nothing. Check AltGr (Ctrl with Alt on Windows) when fixing, so AltGr characters still type.

## MS-058 Up and Down in a textarea lose the column

- **Found:** 2026-12-28, Mava Studio text input study, `perf/ui-speed` at `de6a590`.
- **Mava record:** L-068.
- **Status:** open.

`edit_focused` takes the x of the current caret for each vertical move, so a short line resets the column. A native textarea keeps a goal x until a horizontal move, a click or an edit. Seen in a Mava window.

## MS-059 PageUp, PageDown and the Insert chords are not handled in fields

- **Found:** 2026-12-28, Mava Studio text input study, `perf/ui-speed` at `de6a590`.
- **Mava record:** L-069.
- **Status:** open.

A textarea does nothing for PageUp and PageDown (a browser moves the caret by a page), Ctrl+Insert, Shift+Insert or Shift+Delete. PageUp and Shift+Insert seen in a Mava window; the rest read from the code.

## MS-060 A paste into a one-line input drops all but the first line

- **Found:** 2026-12-28, Mava Studio text input study, `perf/ui-speed` at `de6a590`.
- **Mava record:** L-070.
- **Status:** open.

`apply_paste` and `commit_text` keep `lines().next()`. A browser strips the line breaks and keeps the rest. Seen in a Mava window.

## MS-062 A script's `focus()` keeps the previous field's kind

- **Found:** 2026-12-28, Mava Studio, fixing multi-line paste, `perf/ui-speed` at `de6a590`.
- **Mava record:** L-072.
- **Status:** fixed 2026-12-28 on `fix/field-ctrl-chords`: the kind is taken from the field whenever focus is set, and again when a key arrives (for a field focused before its first layout). Checked in a Mava window; no unit test, as it needs a running shell.

`focused_kind` was set by a tap, Tab or autofocus, not by `set_focus_range`. A textarea focused by `el.focus()` pasted as a one-line input.

## MS-061 `flex: 1 1 150px` is ignored

- **Found:** 2026-12-28, Mava Studio variable view, `perf/ui-speed` at `de6a590`.
- **Mava record:** L-071.
- **Status:** open.

Two items with `flex: 1 1 150px` in a wrapping row stay at their content width; `flex: 1` and the `flex-grow` / `flex-basis` pair work. Seen in a window. Cause not verified: lightningcss probably prints the value as `150px`, which `interpret_flex_shorthand` drops because the first part is not a number.

## MS-063 A component root's `r-if` rebuilds the document whenever what it reads changes

- **Found:** 2026-12-28, profiling typing in Mava Studio, `perf/ui-speed` at `5ffbda9`.
- **Mava record:** L-073.
- **Status:** fixed 2026-12-29 on `perf/typing-latency` (`7b6c4da`), in `build/v0.10` at `12a75be`. The condition is kept with the component binding (`RootIf`) and asked again when something it read moves; only a changed answer expands that component. Tests in `component_root.rs`. In Mava, 150 keys in the rich text field: no whole build.

The MS-052 fix puts the condition's dependencies in `registry.structural` (`rux-style`, component expansion), so `patch` gives up whenever one of them moves, even if the condition's value does not. Mava's `page_settings.rux` has `r-if="view.pageOpen"` on its root, so every change to `view` rebuilds (about 55 ms a keystroke). Note that the stored locals hold the old props, so re-evaluating the condition in place is not enough by itself.

## MS-064 Every queued key updates the tree before the next is handled

- **Found:** 2026-12-28, profiling typing in Mava Studio, `perf/ui-speed` at `5ffbda9`.
- **Mava record:** L-074.
- **Status:** fixed 2026-12-29 on `perf/typing-latency` (`b10d46c`), in `build/v0.10` at `12a75be`. A typing key moves the values at once and the tree is updated once a paint (`Document::hold_typing_in`, `flush_held`; `App::type_key`, `catch_up`, `paint_if_due`). Mava, debug, 150 keys: the rich text field settles 0.1 s after the last key (was 8.2 s), the code editor 0.3 s (was 0.75 s). Not held: a field written directly in an `r-for`, and a field in a remote view.

150 characters sent at once: after the first, 149 are handled in one frame of 10.9 s, each followed by a rebuild of about 53 ms (about 42 ms of patching where nothing forces a rebuild). Handlers alone are about 22 ms a key. Bringing the tree up to date once per frame, after the queued keys' handlers, would remove the backlog. Open questions: effects, and what a handler reads of the tree straight after a write (MS-028).

## MS-065 A selection set from `@key` lands after the keys already queued

- **Found:** 2026-12-29, typing fast in Mava Studio's rich text field with Ctrl+B in the burst, `perf/ui-speed` at `5ffbda9` and `12a75be`.
- **Mava record:** L-075.
- **Status:** fixed 2026-12-29 on `perf/ui-speed`: `run_key` picks up what the handler asked of elements (`adopt_element_requests`), as every other handler's caller does. Checked in a Mava window; no unit test, as it needs a running shell.

The request waited for the next paint. With keys queued, the `@input` of the first key after the chord picked it up, so that one key was typed at the new caret and the caret then went back in front of it: `one ^bbold^b after` became `one oldafter b`.

## MS-066 An embedded stylesheet path with `..` is not found

- **Found:** 2026-12-29, measuring typing latency at `3886589`.
- **Mava record:** L-076.

In a release build `window.open` of `windows/preview.rux`, which has `<style src="../tw.css">`, fails: reading stylesheet .\windows\../tw.css: No such file or directory. The same project works under `rux run`.

- **Cause:** a release build reads from `MemorySource`, whose keys kept `..` segments, so `windows/../tw.css` did not match `tw.css`.
- **Status:** fixed on `fix/mava-limits` (`5fb05c0`). A `..` now takes away the segment before it; one with nothing to take away stays. A release Studio built with it opens the Preview window.

## MS-067 Fast typing in a single-line field gained nothing from held updates

- **Found:** 2026-12-29, measuring typing latency at `3886589`.
- **Mava record:** L-077.

150 characters 31 ms apart into a one-line `<input>`: 7.0 s behind after MS-063 and MS-064, 6.4 s before (debug); 7.5 and 8.0 s in release.

- **Correction (same day):** those figures are wrong. The scorer counted 1-level antialiasing differences (5 pixels) between blink frames as text changes. Counting only pixels that move by more than 24 of 255, the field is 0.10 s behind in release, both before and after the changes of `fix/mava-limits`. **Status:** not a typing lag.
- **What remains:** the first key typed into the field stalls the screen for 0.8 to 1.1 s (one update; 484 ms patch and 368 ms expand in the release log of the first measurement, the MS-049 family). Later keys patch in under 1 ms. Open.

## MS-068 A large page is still seconds behind in a textarea

- **Found:** 2026-12-29, measuring typing latency at `3886589`.
- **Mava record:** L-078.

A page with 80 text elements, 150 characters 31 ms apart: 6.4 s behind (debug), 5.9 s (release); 25 and 23 s before. Related: MS-049.

- **Re-measured (same day):** the release build at `3886589` is 2.40 s behind, and 2.33 and 2.38 s with `fix/mava-limits`. The machine was slower at the first measurement (the same binary's handler took 39 ms a key then, 22 ms now).
- **Cause:** each update of this page spends about 40 ms patching and 32 ms expanding (29 updates for 150 keys), beside 22 ms a key in the app's own `@input` work. The app's part alone would keep up with a key every 31 ms; the two together do not. Which constructs are expanded has not been profiled (`RUX_PROFILE=scopes`).
- **Profiled (2026-12-29):** each key moves the app's `view`, so the stage, properties, editor dock and explorer are each rebuilt alone, and a lone rebuild ran with the row cache off: 80 stage rows (28 ms, 15 of it 80 `rich-text` instances), up to 32 property field rows and, when the outline moves, 147 explorer rows.
- **Status:** partly fixed on `perf/reuse-alone` (`d721ea3`, `a09a011`), not merged. A lone rebuild takes unchanged rows and instances from the cache; a moved prop refuses one only where its subtree reads what moved. Release builds, same day, two runs each:

| | before | after |
|---|---|---|
| large page, behind | 2.39 and 2.34 s | 2.20 and 2.25 s |
| large page, longest freeze | 0.78 and 0.75 s | 0.68 and 0.65 s |
| large page, patch and expand per run | 1.19 and 0.95 s | 1.01 and 0.71 s |
| name field, longest freeze | 0.74 and 0.76 s | 0.61 and 0.68 s |
| small page textarea, screen changes | 68 and 67 | 79 and 78 |

- **Still open:** the large page stays seconds behind. The app's own handler takes 3.2 s of the 4.65 s of typing (21 ms a key), and Rux still spends about 1 s patching. What the remaining expansion time goes on has not been profiled.

## MS-069 No paint during a typing burst while a second window is open

- **Found:** 2026-12-29, measuring typing latency at `3886589`.
- **Mava record:** L-079.

With the Preview window open, a textarea showed no change for 4.7 s of typing, then all of it (two runs, debug). Without it, 35 changes. The log holds about 5,400 profile reports against 53, so a window draws continually.

- **Cause:** the second window's timer wakes the loop about every 33 ms, and each wake runs `tick`, which calls `catch_up` on every window. `catch_up` cleared `held_since` without painting, so `paint_if_due` (100 ms) never fired; Windows delivered no paint while keys kept arriving.
- **Status:** fixed on `fix/mava-limits` (`c8c6e6d`): only a rendered frame clears `held_since`. Longest stretch with no screen change, debug, Preview open: 4.68 to 4.71 s before (1 change), 0.39 to 0.40 s after (18 changes). Without the Preview: 0.16 s. No unit test: the shell has no windowless `App` to drive.

## MS-070 A kept row loses the focus of a field in a component's own list

- **Found:** 2026-12-29, by the debug self-check, typing on a page with 80 text elements.
- **Mava record:** L-080.

A row of an `r-for` holds a component which has a keyed list of its own with a field in it. The focused row is the inner key, so the outer row does not count as holding focus, and a copy kept from before the focus was replayed without `:focus` styles. Present at `dfa48c5` in the whole-build cache.

- **Status:** fixed on `perf/reuse-alone` (`a09a011`): a kept row or instance is refused when an instance inside it holds the focused or a left field. Test: `a_row_holding_focus_in_a_child_component_is_built`.

## MS-071 The debug self-check fails while typing in two Studio screens

- **Found:** 2026-12-29, debug builds with `RUX_SELF_CHECK=1`.
- **Mava record:** L-081.

Two checks of lone rebuilds against whole builds stop the app:

- Typing in the name field of the properties pane: the drawn tree matches, but a few bindings recorded an older `fieldDraft`. Present at `dfa48c5`.
- Typing in the code editor: the live tree lacks the last letter typed and its diagnostic, which the whole build shows. Fails the same way with reuse switched off in lone rebuilds. At `dfa48c5` this screen stops earlier, at MS-070.

- **Cause:** not established. Both may be the check comparing against updates a patch or a held update has not yet made.
- **Status:** open. With the older check silenced and each lone rebuild compared with and without reuse instead, 47 updates on these screens and the large page matched (1,067 rows and 528 instances kept).

## MS-072 A field written in an r-for is not painted while keys keep coming

- **Found:** 2026-12-30, typing in the Name field of the properties pane, where each letter renames the element.
- **Mava record:** L-082.

A field inside an `r-for` is not held, so each key updates the tree at once. Windows delivers no paint while keys are queued, and `paint_if_due` only timed held updates, so once an update and its handler cost more than the gap between keys nothing was painted until the queue drained: 0.64 to 0.76 s in release.

- **Status:** fixed on `perf/typing-paint`. Every key that types starts the timer. Where the update is not held, only the drawing counts towards the spacing of the next paint, since the catch-up is the last key's own update. The shortest interval is 50 ms, from 100 ms. No unit test: the shell has no windowless `App` to drive.

## MS-073 A rename redoes most of the properties pane

- **Found:** 2026-12-30, `RUX_PROFILE=scopes` on the same field, a page with a few elements.
- **Mava record:** L-083.

One key that renames an element costs about 36 ms of patching, 27 ms of it expanding, with 322 script runs in the properties pane's component. The Studio publishes one signal holding the whole view, so every list that reads any part of it is stale, and rows that read the signal directly are built again although the part they read did not change.

- **Status:** open. Tracking reads by member path rather than by signal would keep those rows.
- **Status (2026-12-30):** partly addressed on `perf/pane-updates`, still open. A row is no longer built because a value of its component's own (state or computed) changed that it never names, directly or through a `fn`. That was every field row of the properties pane, for a `computed` naming the selected layer. Tracking reads by member path is still not done and is the remaining cost.
- **Status (2026-12-30, later):** with the sharing of MS-049 (`7723687`), one rename key in a release build went from 98-99 to 69-70 ms on 80 text elements. Member-path tracking is still not done. Whether it is the remaining cost is not established: rebuilding components is most of a rename's patch time, and it is only partly broken down.
- **Status (2026-12-30, night):** on `perf/fine-updates`, still open. A row is compared on the prop fields that the `fn`s it calls read (`6426662`). Less work per update (`66c07a1`): rules are passed over by the tag, id or classes of their last compound, kept instances are brought up to date in one pass, the made components are kept between lone builds, the prop type check passes over shared parts, and a native signal read by a handler's call is not read twice. Release, headless, 80 text elements: one rename key 47 to 29 ms. Member-path tracking and patching without expanding a component are not done. Seen: components whose build does something a replay cannot repeat are never kept (the wrappers of Mava's right pane); the cause was not isolated.
- **Status (2026-12-30, `r-keep`):** `81910d2` adds `r-keep`, so a closed pane keeps its components: Mava's repeat switch to Styles went from 50 to 9 ms and back to Properties from 24 to 5 (headless). Updating a component without expanding it was measured and not built: the changed lists alone were 57% of the cost of the components holding them.
- **Status (2026-12-31):** on `perf/member-paths`, still open. A row is compared on the fields it reads of its component's own values, as of its props (Mava's 83 timeline rows and their 84 bars read the name of a computed that also holds the rows), and a component whose computed reads a changed prop is expanded once, not twice. Mava's window, release, 84 elements, Timeline tab open, two runs of each build: one rename key 114-119 to 85 ms, patching 80-83 to 51. 
- **Status (2026-12-31, later):** on `perf/pane-copies`, still open. An expanded component is no longer copied into the cache when its last copies were never taken, and bringing one kept row up to date looks nothing up: 85 to 80-82 ms a key, two runs, patching 51 to 46-47. The copy had been put at 12 ms by subtraction, which was wrong: it was about 3. Own time of each function (temporary probe, one key, about 40 ms of expanding with the probe in): copying kept rows out of the cache 5.8 ms over 347 calls, bringing them up to date 5.2 before the change above, putting the new bindings in the registry 4.2 over 4 calls, and nothing else above 3.2. What is left is spread thin; the one larger step would be to move a kept row over from the live tree when a component is expanded alone, as a build of one list does (`adopt_row`), instead of copying it.

## MS-074 One changed `:style` in a list builds the window again

- **Found:** 2026-12-30, Mava's preview window with a timeline moving 80 small elements, release build at `0767e3d`.
- **Mava record:** L-084.

Each tick changes the position in every row of a keyed `r-for`. `:style` has no in-place patch, so the list is reconciled: the document is built and the list spliced in. A row whose values moved was built whole, contents included (a row that did not move is kept, whatever it holds; the first version of this entry said otherwise). Measured with `RUX_PROFILE=each` on 84 rows:

| rows hold | patch ms |
|---|---|
| a box only | 9 |
| a box and a component with no props (3 nodes) | 19 |
| a box and the element's contents, in a component | 23 |
| a box and the element's contents, inline | 25 |

The frame is 39 to 43 ms in all, over the 33 ms of 30 frames a second.

- **Status:** done (branch `perf/restyle-rows`). A kept row that differs only in fields of its loop variable that nothing but its own element's `:style` reads has that one element styled again, and keeps everything under it (`restyle_row` in `rux-style`; `Document::rows_restyled` counts them; tests in `rux-runtime/tests/row_restyle.rs`). A kept row also takes the list its signal holds now where it equals the one it read: 84 rows were each comparing a list of 84 item by item against an older copy, 8 ms of a frame.
- **Measured:** the same page, release, two runs each back to back: 29.7 ms a frame against 38.8 and 39.7; patch 14.5 ms against 23.6 and 24.5.
- **Builds the row as before when:** the loop variable is read or passed whole, a changed field is read elsewhere in the row, the row has its own handler that reads the loop variable, a value the element hands its children would differ, the style warns, the element's role changes, the row element is not a plain box, or a `::before`/`::after` rule applies to it.

## MS-075 A `:class` inside an instance expanded in the same update stops the app

- **Found:** 2026-12-31, Mava's Timeline tab: switching to the text view with a bar chosen. Release build at `2f8e108`.
- **Mava record:** L-085.

One change both expands a component instance again and reaches a `:class` inside it that reads a store, not the instance's own names. `reconcile_components` rebuilt that element afterwards from the context of the build before. Where the element had left with the change (here inside a nested component behind an `r-if`), the rebuild was refused and the runtime stopped at `unreachable!("elements that could be built alone were refused")`.

- **Status:** fixed on `fix/stale-restyle`: elements inside anything just expanded are not restyled again. Test in `rux-runtime/tests/restyle_inside_expanded.rs`; without the fix it stops with the same panic.

## MS-076 A row with a handler is built again when an outer signal its `:style` reads changes

- **Found:** 2026-12-31, scrubbing Mava's timeline on a page of 84 elements, release build at `3d3dfdc`.
- **Mava record:** L-086.

A canvas row is a keyed `r-for` row with `@tap` and `@drag` naming the loop variable, and its `:style` reads a list held outside the row by its place (`${movedBy(at)}`). When only that list changes, no local of the row moves. The row is still built whole: `row_unchanged` fails on the signal read, and `restylable` refuses a baked row and considers only fields of the loop variable. About 43 ms of patching in a 64 ms frame.

Correction (2026-12-31): the list is component state set by an effect, not a signal. It makes no difference to the cause. The step that cost most was one before the row cache: an element with a component inside it could not be styled on its own, so the whole document was built and each row refused in it.

- **Status:** fixed on `perf/own-style` and measured in Mava's window. 84 elements, release, the same drag along the ruler, two starts of each build and two drags a start: 95th percentile frame 150 to 350 ms before and 38 to 40 ms after, patching 115 to 290 ms before and 15 ms after, and about 175 frames painted where there were 53 to 108 (that drag moved faster than the one the 64 ms came from). Scrubbing, tapping, dragging to reorder and renaming ended in the same picture in both builds. The row's own box is styled again and its contents stay (`rux_style::restyle_alone`). In `rux-runtime/tests/update_cost.rs`, 100 such rows went from 100 built and one whole build to none of either. The first change to the list after that built each row once, since the kept rows still held what they read before. Fixed on `perf/after-restyle`: styling a box alone brings the kept row's values and style up to date, when nothing else in the row reads what moved (`keep_restyled` in `rux-style`).
- **Status, later:** a handler reads its row when it runs (`perf/live-handlers`), so a row with a handler is also kept when only a field its handlers read moves. 84 elements, release, two starts of each build, alternated, against `cd06300`: scrubbing 95th percentile 37.6 to 38.4 ms before and 36.6 to 38.0 after, one rename key 75 to 76 ms in both. The press that starts a drag straight after a scrub took 123 ms before and 110 after, its drop 152 and 141 (one run each).

## MS-077 A `@tap` run from the keyboard has no `event`

- **Found:** 2026-12-31, pressing Enter on a focused row of Mava's outline, whose handler is `ui.pickNode(l.id, event.shift, event.primary)`. The same at `cd06300` and on `perf/live-handlers`.
- **Mava record:** L-087.

A pointer tap runs `@tap` with an `event`. Enter or Space on a focused element runs it through `activate_focused` (`rux-shell`), which calls `apply_handler_in` and hands over none, so a handler that names `event` fails with "`event` is not defined" and does nothing. An element that works with the mouse is then dead from the keyboard, and `rux check` does not say so.

- **Wanted:** the same `event` shape from the keyboard, with the element's own box for the place and the modifiers held.
- **Status:** fixed on `perf/live-handlers`: Enter and Space hand the handler the `event` of a tap in the middle of the element, with the modifiers held. A screen reader's own click request is still not acted on (`docs/05-as-built.md`, Not built).

## MS-078 The caret stays a letter behind while typing

- **Found:** 2026-12-31, tuning Mava's Studio. Typing at the end of the title, course or any other field: the caret sits before the last letter typed.
- **Mava record:** L-088.

`type_key` holds the tree while keys are waiting (`hold_typing_in`), so the text on screen is still the old one when `set_focus` places the caret, and the caret is cut to the old length. `flush_held` patched the text and did not place the caret again.

- **Status:** fixed on `fix/text-fields`: `flush_held` applies the focus again. Test `a_held_key_leaves_the_caret_after_it`.

## MS-079 A text field shows the arrow, not the I-beam

- **Found:** 2026-12-31, tuning Mava's Studio. Pointing at an `<input>` or textarea with no `cursor` rule.
- **Mava record:** L-089.

`cursor: auto` is the arrow everywhere in Rux, fields included. A browser shows the I-beam over a text field.

- **Status:** fixed on `fix/text-fields`: a text field with no `cursor` of its own or inherited gets `text`, disabled ones excepted.

## MS-080 A field taller than its line holds the text at the top

- **Found:** 2026-12-31, tuning Mava's Studio. An `<input>` with `height: 20px` (Mava's rename fields): more room under the text than over it.
- **Mava record:** L-090.

The input's text is a block child at the top of the box. A browser centres a single line.

- **Status:** fixed on `fix/text-fields`: a single-line input centres its text unless its own `display` or `justify-content` says otherwise.

## MS-081 A field with a side margin sticks out of its container

- **Found:** 2026-12-31, tuning Mava's Studio. `<input class="mx-1">` in a column: it runs past the right edge.
- **Mava record:** L-091.

An input with no width is given `100%`, which the margin is added to.

- **Status:** fixed on `fix/text-fields`: the default width takes the field's own side margins off (`calc(100% - Npx)`). A margin in percent is not counted.

## MS-082 `rux check` passes an expression the runtime cannot compile

- **Found:** 2026-12-31, Mava: `:note="noScripts() ? '' : 'No script selected'"` on a component.
- **Mava record:** L-092.

`rux check` reported no errors over the whole project. The running app showed "`?` is not an operator" for that attribute.

- **Wanted:** the same error from `rux check`, at the line of the attribute.
- **Status:** open.

## MS-083 `alt` on `<icon>` cannot be bound

- **Found:** 2026-12-31, Mava: a segmented control and a field that take their icon's name as a prop.
- **Mava record:** L-093.

`<icon :name="icon" :alt="label" />` is an error: `alt` has no bound form. An icon chosen at run time cannot be described to the accessibility tree.

- **Wanted:** `:alt`, read as `:class` is.
- **Status:** open.

## MS-084 `rux check` reports an operator error on a computed value

- **Found:** 2026-12-31, Mava: a zoom percentage made from a computed zoom.
- **Mava record:** L-094.

`computed zoom: float = fitZoom(...)`, then `computed p: float = Math.round(zoom * 100.0)`: `rux check` says there is no function `*` taking 2 arguments. The running app computes it. At check time the first computed has no value (its arguments come from a store and a prop), and arithmetic on it is reported.

- **Wanted:** no error for a value the check cannot evaluate, given its declared type.
- **Status:** open.

## MS-085 No way to read a colour from the screen

- **Found:** 2026-12-31, Mava: building a colour popover.
- **Mava record:** L-095.

A colour picker usually has an eyedropper. No script or native call lets the user point at a pixel, in the window or elsewhere, and returns its colour.

- **Wanted:** an async call that starts a pick and returns `#rrggbb`, or nothing when cancelled.
- **Status:** open.

## MS-086 Local state written beside an `emit` is not drawn

- **Found:** 2026-12-31, Mava: a colour picker component.
- **Mava record:** L-096.

A handler does `h = ...` (a component signal bound in `:style`), then `emit("pick", ...)`. The parent calls a native method that publishes a new view. The new prop reaches the component (a sibling field bound to it updates), but the boxes bound to `h` are drawn with the old value until the component is mounted again. The tree involved: component inside `r-if`, inside a component under `r-keep`. Not reduced to a small case.

- **Wanted:** a signal written in a handler is drawn whatever else the handler does.
- **Status:** open.

## MS-087 No tooltip for a control

- **Found:** 2026-12-31, Mava: hover hints for icon-only controls.
- **Mava record:** L-097.

There is no `title` attribute, and an icon's `alt` shows nothing on hover. Mava builds one from `:hover`, `animation-delay` and anchor positioning, naming the anchor only on the hovered control. It works, and each control has to carry a component and a class for it.

- **Wanted:** `title` on any element, drawn by the runtime after a delay.
- **Status:** open.

## MS-088 A bound function call stays stale after a view is published

- **Found:** 2026-12-31, Mava: the corner size row.
- **Mava record:** L-098.

A prop bound to a component function, `:current="cornerSize()"`, kept its old answer after a native call published a new view. The function returns early on one condition and reads further fields of the view only past it. A sibling prop bound to the same condition did update. Binding a `computed` of the same function is right. Not reduced to a small case.

- **Wanted:** a bound call is drawn again whenever anything it read changes.
- **Status:** open.

## MS-089 An opacity layer under a scale is clipped to part of the box

- **Found:** 2027-01-01, Mava: hidden elements drawn faintly on the zoomed canvas.
- **Mava record:** L-099.

A box with `opacity: 0.2` inside a parent with `transform: scale(0.34)` is painted only across about a third of its drawn width; its sibling without `opacity` is whole. Seen on Windows at 150% display scale, with two boxes 1152px wide in parents of the same width. The layer's bounds look scaled twice.

- **Wanted:** the opacity layer covers what the box paints, whatever its ancestors' transforms.
- **Status:** open.

## MS-090 `rux check` passes an expression that fails to compile

- **Found:** 2027-01-01, Mava: guide lines drawn during a canvas drag.
- **Mava record:** L-100.

`:style="`width: ${l.width > 0 ? l.width : 1}px`"` on an element inside an `r-for` over an empty list passes `rux check`. The running app reports "`?` is not an operator" when the first element is drawn.

- **Wanted:** `rux check` compiles every bound expression and reports what the runtime would.
- **Status:** open.

## MS-091 `rux check` warns on a style built from computed values

- **Found:** 2027-01-01, Mava: a bar placed over the canvas selection.
- **Mava record:** L-101.

A component with `computed left: float` over its props and `:style="`left: ${left}px`"` gets the warning "`left: px` is not a value `left` takes, so this declaration is skipped" from `rux check`, which reads the component with no props. The running app applies the declaration.

- **Wanted:** no warning for a value the check cannot know.
- **Status:** open.

## MS-092 `return false` in a handler does not answer `false`

- **Found:** 2027-01-01, Mava: a scrolling section on the canvas.
- **Mava record:** L-102.

`@wheel="return !studio.stageWheel(...)"` runs the call, and the page scrolls as well even when the expression is `false`. `Document::dispatch_key` wraps the body as `__rux_answer({ body })`, and a `return` in the body leaves the handler before `__rux_answer` is called. The bare expression takes the wheel as documented.

- **Wanted:** `return false` answers `false`, or `rux check` rejects `return` in a handler whose answer is read.
- **Status:** open.

## MS-093 A class in an `r-for` row does not follow a prop changed from outside

- **Found:** 2027-01-01, Mava: a segmented control whose value another control changed.
- **Mava record:** L-103.

A component with `prop current: string` draws rows with `r-for`, `r-key="it.label"` and `:class="{ active: it.value == current }"`. A tap on a row, which leads the parent to change `current`, moves the class. A change of `current` caused elsewhere leaves the old row with the class, and a later change back can leave two rows with it. The text the change came with did update on the canvas, so the view was published.

- **Wanted:** the class follows `current` however it changed.
- **Status:** open.

## MS-094 Native code cannot measure text

- **Found:** 2027-01-01, Mava: a paragraph given two lines of height for one line of text.
- **Mava record:** L-104.

An app that lays out its own page from Rust needs the size a text will be drawn at, with the font Rux will use. `rux_text` has `measure`, but `rux-native` offers no way to call it, so Mava estimates widths from the characters and keeps a margin, which leaves extra space where the estimate is long.

- **Wanted:** a measure call for native code: text, style and width in, size out, matching what is drawn.
- **Status:** open.

## MS-095 Inputs under a CSS scale are hit at their unscaled places

- **Found:** 2027-01-02, Mava: answer fields and a dropdown in a lesson page scaled to fit its window (`transform: scale(0.82)`, origin top left).
- **Mava record:** L-105.

A text `<input>` inside a scaled box is drawn scaled, but a click reaches it where it would be without the scale: of three fields stacked down the page, a click on the third focuses the second, and a click between two unscaled places focuses nothing. A `type="select"` does not open on a click; focused with Tab and opened with Enter, its list is placed and sized without the scale. `@tap` boxes in the same tree answer where they are drawn. The cause is not established; field and select regions appear to be recorded in layout coordinates.

- **Reproduction:** three `<input type="text">` stacked inside `<view style="transform-origin: 0 0; transform: scale(0.8)">`, then click the third.
- **Wanted:** clicks, carets and the list follow the drawn box.
- **Status:** open.

## MS-096 Drag ignores CSS transforms, and `:dragging` stays after a drop

- **Found:** 2027-01-02, Mava: match, sort and order questions in a lesson page scaled to fit its window.
- **Mava record:** L-106.

Under `transform: scale(0.82)` a `@tap` answers where its box is drawn, but a drag picks its drop target from the unscaled layout: dropping on a drawn target places nothing or hits another one. At 100% all drags work. Separately, a source that stays where it is in its list after a drop keeps its `:dragging` style.

- **Reproduction:** a `drag-data` row and a `drop-group` target inside a scaled box; drag one onto the other. Give the row `:dragging { opacity: 0.4 }` and have the drop leave the row in place.
- **Wanted:** drag hit testing follows transforms as tap hit testing does, and `:dragging` clears when the drag ends.
- **Status:** open.

## MS-097 `:alt` on an image has no bound form

- **Found:** 2027-01-02, Mava: a question picture chosen and described by a course author.
- **Mava record:** L-107.

`rux check` refuses `<image :src="url" :alt="text" />`: "`alt` has no bound form and is read once, as written". `:src` is bound, so the description of the same picture has to be given another way. Mava uses `:aria-label`.

- **Reproduction:** the line above.
- **Wanted:** `:alt` bound like `:src`, or the error naming `:aria-label` as the bound form.
- **Status:** open.

## MS-098 Sound does not play in a window the app opened

- **Found:** 2027-01-02, Mava: an audio element in the course preview, which is a `window.open` window.
- **Mava record:** L-108.

An `<audio>` in a child window never loads: no metadata, and play does nothing, whether or not the main window has audio. `media::SOUNDS` in `rux-shell/src/media.rs` is one table for the process, and `sync`, called from each window's tick with that window's tree, removes entries whose element is not in it. Each window therefore drops the sounds of the others. A single window plays. Video goes through the same kind of table and was not tried.

- **Reproduction:** a button that opens a second window holding `<audio :src="url" controls />`, then press play in that window.
- **Wanted:** media kept per window, or `sync` removing only entries belonging to the window it is called for.
- **Status:** fixed 2027-01-02. Each window lets go only its own sounds and videos, a closing window stops its own, and the media keys of a `window.open` document start with the window's number. Videos are drawn and taken to fullscreen by their own window.

## MS-099 The built-in seek bar calls the retired `min` and `max`

- **Found:** 2027-01-02, Mava: the seek bar of `<audio controls>`.
- **Mava record:** L-109.

The tap handler built for the seek bar in `rux-style/src/lib.rs` contains `max(0.0, min(1.0, event.x / event.width))`. A tap raises "`min` is retired: write `Math.min(a, b)`" and nothing seeks. The same line is in `build/v0.10` at `3f8ce79` and `6efe0f4`.

- **Reproduction:** `<audio src="sound.wav" controls />`, then tap the bar.
- **Wanted:** `Math.max` and `Math.min` in the generated handler, with a test that runs it.
- **Status:** fixed 2027-01-02. The handler calls `Math.max` and `Math.min`, and a test taps the bar. Driving it showed that a tap on a scaled page landed short, because `event.x` ignored the transform the tap was hit-tested through: pointer events now undo it (drag and drop's own events do not yet, as in MS-096).

## MS-100 Audio controls inside `r-for` are not redrawn

- **Found:** 2027-01-02, Mava: the audio element, drawn as one row of the page's element list.
- **Mava record:** L-110.

With `<audio controls>` inside an `r-for`, the bar is not drawn again when the sound loads or starts on its own: the duration is missing, and with `autoplay` the sound is heard while the bar shows play and 0:00, until the first press. `@loadedmetadata` and `@play` on the element do fire. The same element outside `r-for` updates.

- **Reproduction:** a list filled by a button, drawn as `<view r-for="it in items" r-key="it.id"><audio :src="it.src" controls :autoplay="it.autoplay" /></view>`.
- **Wanted:** media state changes redraw the controls wherever the element is.
- **Status:** fixed 2027-01-02. The cause was wider than `<audio>`: a row's record of what it read kept only the document's signals, so a read of a native property was dropped and the row was kept. A row or component that read one is no longer kept. With `r-key`, the debug self-check reproduces it.

## MS-101 "cannot read image" prints the whole `data:` URL

- **Found:** 2027-01-02, Mava: a sound given to `<image>` by mistake.
- **Mava record:** L-111.

The error includes the source in full. With a `data:` URL of some megabytes it was printed repeatedly and wrote hundreds of megabytes to stderr.

- **Reproduction:** `<image :src="url" />` with a large `data:audio/wav;base64,...` URL.
- **Wanted:** the source cut short in the message (scheme, media type and length), reported once.
- **Status:** fixed 2027-01-02. The message names a `data:` URL by its type and length. It is still said at each build that fails.


## MS-102 A fullscreen video fills a transformed ancestor, not the window

- **Found:** 2027-01-02, Mava: the video element on a page drawn with `transform: scale(...)`.
- **Mava record:** L-112.

The fullscreen button put the window borderless over the monitor, and the video stayed inside the scaled page: a fullscreen `<video>` takes `position: fixed`, which a transformed, filtered or contained ancestor holds. A browser's fullscreen element is in the top layer and is held by none of them.

- **Reproduction:** `<view style="transform: scale(0.8)"><video src="clip.mp4" controls /></view>`, then the fullscreen button.
- **Wanted:** the video fills the window wherever it is written.
- **Status:** fixed 2027-01-02. A fullscreen box is marked as in the top layer, and layout hands such a box to the root past every transform, filter and containment. A layout test covers a transformed ancestor. Driven on Windows in Mava's player and its Preview window. A modal `<dialog>` was not looked at.

## MS-103 A scrolling box beside a `<video>` that grows is squeezed to nothing

- **Found:** 2027-01-02, Mava: the transcript under the video element.
- **Mava record:** L-113.

A column holds a title, `<video style="flex: 1 1 0; min-height: 0; width: 100%">` with `controls`, and a box with `overflow-y: auto` and a `max-height` holding one line of text. With `flex-shrink: 1` on the last box it is drawn with no height. With `flex-shrink: 0` it shows. A browser shrinks nothing here, as the video's basis of 0 leaves room.

- **Reproduction:** as above. Layout tests with plain boxes in place of the video and the text do not show it, so the cause is not known.
- **Wanted:** the box keeps the height of its content.
- **Status:** open.

## MS-105 `<image>` ignores the EXIF orientation of a photo

- **Found:** 2027-01-02, Mava: the picture editor.
- **Mava record:** L-115.

A JPEG with EXIF orientation 6 (stored on its side, to be turned a quarter clockwise) is drawn as stored. A browser applies the tag by default (`image-orientation: from-image`). The size read for layout is the stored one too.

- **Reproduction:** a 600x400 JPEG with orientation 6 in `<image>`: it shows 600 wide and on its side.
- **Wanted:** decode and measure by the orientation tag, as browsers do. `image` 0.25 gives it through `ImageDecoder::orientation` and `DynamicImage::apply_orientation`.
- **Status:** fixed 2027-01-02. The painter turns the picture by its tag and layout measures it the same way. Checked by tests in `rux-paint` and `rux-runtime` (`image_base`), and on the Mava canvas.
