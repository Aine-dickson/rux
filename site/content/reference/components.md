+++
title = "Components"
description = "Importing a file as a tag, props, slots, events, and what a component cannot see."
weight = 12
+++

<!-- GENERATED FROM docs/05-as-built.md BY site/sync-docs.sh. DO NOT EDIT HERE. -->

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
the boundary is read back from the `__boundary` local the build baked into the
fallback's handler (`rux_style::boundary_of_handler`). A handler written in a
boundary's children is baked with `__caught_by`, the boundary's key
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
`use stores::cart;` ([Script](/reference/script/#modules)).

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
component as anywhere ([Script](/reference/script/)).
