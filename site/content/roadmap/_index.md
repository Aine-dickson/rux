+++
title = "Roadmap"
description = "Where Rux goes next: milestones, the release cadence, and what is deliberately not being built."
weight = 4
sort_by = "weight"
template = "docs-section.html"
page_template = "docs.html"
+++

<!-- GENERATED FROM docs/06-roadmap.md BY site/sync-docs.sh. DO NOT EDIT HERE. -->


Where Rux goes next. For what works today, read [As Built](/reference/).
This document is only about what is **not done yet**, and in what order. The
milestones that are finished (v0.1 to v0.8), the tooling tiers, the Icons and
Tailwind arguments and the unplanned-surface audit are in
[the roadmap history](./archive/roadmap-history.md).

## Release cadence

Every release is a git tag and a blog post. No post, no tag.

A milestone (v0.9, v0.10, ...) spans several Friday point-releases, and each
Friday ships whatever coherent slice has moved. The slices are not numbered or
scoped in advance; what ships is decided by how far the milestone got that
week, and it has to stand up on its own and be worth a post. A new minor opens
only once the previous milestone's whole scope is done.

## Where we are

The runtime, the script tier, the CLI, the Android and web targets, the editor
extension and the site are built and driven in a window, and `cargo test
--workspace` passes. A feature is not done until it has been driven in the
window: tests protect against regression and do not show that the thing works.

**v0.9 stands as follows.** Items 1 to 6, 8 (audio, and video on Windows,
Android and the web) and 10 are done. Built beside them, not on the original
list: the file input and `pickFile`, Tailwind directives in `<style>`, network,
`data:` and SVG images, `@key`, settings, native signals and channels, `now()`,
`async fn` handles, `<icon>`, and the retirement of the spellings the language
took from rhai (`len`, `contains`, a free `sqrt`; see
[Retired names](/reference/script/#retired-names)). **Still open:** item 7 (physics), item 9
(live regions), item 11 (pinch and rotate, and the `rux doctor` device survey,
both waiting on a phone), `hyphens: auto`, video on macOS and Linux, and the
0.9 publish itself, which has to include `rux-native`, `rux-native-macros` and
`rux-bindgen` before a scaffolded `native/` crate can build outside a
checkout. [As Built](/reference/) is the record of what each built item
does.

---

## v0.9: what remains

1. **Physics.** Kinetic scrolling is built. The rest is momentum,
   rubber-banding and spring easing. The animator has two drivers, `Clock` and
   `Bound`, and a spring is a third, so the architecture takes it without a
   redesign.
2. **Live regions.** The accessibility tree is published, and nothing can
   announce a change through it, so a screen-reader user gets no notice of a
   toast, a validation message or a list that finished loading. Related and
   also open: accesskit action requests (a screen reader asking to click or
   focus) are received and not dispatched, and the tree is flat under the
   window, with no landmarks.
3. **Pinch and rotate.** Touch reporting carries every finger and `@drag` was
   driven with three; nothing yet turns two fingers into a pinch or a rotate.
   Waits for a phone to be judged on.
4. **The `rux doctor` device survey.** `rux doctor` reports the toolchain, not
   the attached device. A phone that is present, offers ADB and cannot be
   claimed by adb (a generic WinUSB binding with no ADB interface GUID, found
   on Windows; a missing udev rule on Linux) looks identical to "nothing is
   plugged in". The survey has to separate those cases and name the repair,
   and to be written so a second platform is another case rather than a second
   implementation. Wireless debugging belongs in the same output. Waits for a
   phone.
5. **`hyphens: auto`.** Not done, by the owner's decision. parley draws no
   hyphen where a line breaks at a soft hyphen, so even `hyphens: manual`
   needs that first; `auto` then needs a hyphenation dictionary per language (a
   new dependency, about 1 MB each) and a `lang` attribute, which Rux does not
   have.
6. **Video on macOS and Linux.** `<video>` plays on Windows, Android and the
   web; elsewhere `@error` fires with `kind` `"unsupported"`.
7. **The 0.9 publish**, including `rux-native`, `rux-native-macros` and
   `rux-bindgen`.
8. **Child windows: built 2026-11-06** (`window.open`, see `07-script`). Driven
   on Windows only; macOS and Linux are not driven, and Android and the web
   have no child windows.

## CSS left out, each needing a decision

- Table properties need tables.
- `user-select` has nothing to act on: static text outside a field cannot be
  selected.
- `writing-mode`: vertical text is a layout model of its own.
- `column-span` (the rest of `columns` is built).
- `hyphens: auto`, above.

## v0.10: data, and the outside world

Async was placed before the component set on purpose: it is the last big
API-shaping change, it moves contracts a component library would sit on, and 1.0
means the API stops breaking, so the largest remaining break wants slack in
front of it. Built so far from this milestone: `async fn` handles, tasks, a
settings store (`settings.get`, `set`, `remove`), `pickFile`, and network
images. Open:

0. **`<canvas>` for GPU content from the app's Rust.** Built 2026-12-12 (Mava's MS-035; `07-script`, "Drawing with the GPU"; driven on the desktop, the Android emulator and a browser). `<canvas :surface>` shows a `rux::gpu::Surface` that a native export draws on Rux's own wgpu device, composed as a `<video>`'s picture is. Open: **2D drawing from script** on the same element (a context with `fillRect`, paths, `fillText`, `drawImage`, transforms, drawn into vello's scene at the box, an `@draw` handler; its API goes to the owner first), **device loss** (the shell has no recovery, so a lost device ends every texture, and `Draw::released` is not told), **the web build's two limits** (a panic in `draw` ends the page, and `request_frame` from another thread does not wake it), a physical phone, and a canvas listed in a remote view.
1. **Error boundaries.** Built 2026-11-25 (`<boundary>` and `<fallback>`, see
   `07-script`, "Error boundaries"; driven on the desktop only). A failing
   expression is reported and the
   document carries on; an author could not catch one and show a fallback for
   that subtree. Once a document talks to a network, the common failure is no
   longer a typo.
   **Error boundaries, future improvements.** Built and driven on the desktop;
   these are known, named and not yet done. Do not lose them.
   - **EB-1. Done 2026-11-28.** Each patchable binding records the boundary it
     was built inside, so a failing patch fails that one and a failing binding
     outside every boundary no longer rebuilds the document. A failed boundary
     still takes one whole build to show its fallback; building only the failed
     boundary's subtree is not done.
   - **EB-2. Done 2026-11-28.** `:last-child` and the rest that count from the
     end count a failed boundary as its fallback, and the children of a
     boundary or a `<slot>` count their place among the siblings before them
     (they started from 1 before). Guarded by tests, not yet driven in a window.
   - **EB-3. Done, found already working 2026-11-28.** A failing `mounted` hook
     of a component fails its boundary; a test now says so.
   - **EB-4. Done 2026-11-28.** A timer or an `async fn` started by the run
     that fails its own component away is not kept.
   - **EB-5. Done 2026-11-28, typos only (owner's choice).** `rux check` reads
     `error.name` in each `<fallback>` and errors when `name` is no field any
     error in the app has (`message`, `kind`, the scan's native error types,
     `.with("name", ..)` in the app's Rust, `throw { .. }` records) and is a
     near miss of one that is. Another unknown field is not reported, since
     the Rust can add fields the text scan cannot see. Not done: typing
     `error` per boundary (which native call failed is unknown at the fallback).
   - **EB-6. Done 2026-11-28.** An `async fn` fails the boundary its handler
     was written in, also after an `await`, a page's included.
   - **EB-7. Driven 2026-11-28** on the web (the playground in Brave: a failing
     binding, "fix" then Try again, a throwing handler) and on the Android
     emulator with a real network call from the app's Rust (refused connection,
     then a server started, Try again, "body: hello from the host"). Not driven:
     the same on the desktop, a phone, a slow or half-open connection.
   - **EB-8. Mostly done, found already working 2026-11-28.** A missing store
     function (`shop.nope()` in a component `fn`) is one error at load. Open:
     when the line then runs it also reports "`shop` is not defined", which
     points away from the real mistake.
2. **A capability model for native code.** Compiled app code has full trust.
   The interpreter is the sandbox for anything untrusted (the playground,
   fetched or over-the-air documents), with step and memory limits and no
   native access unless granted. The platform-permission half is built: an
   app declares what it asks for in `rux.toml`'s `[permissions]`, with a
   reason for each, the Android manifest is written from it, and script asks
   at run time with `permissions` (and the app's Rust with `rux::permissions`).
   Nothing is inferred. The sandbox half is built (2026-11-25): a file shipped
   in the app has full trust, anything opened from elsewhere runs under a
   `Sandbox` its opener hands over, with step, memory, state, size and nesting
   limits and no native module unless granted by name (`07-script`,
   "Security"). The default an unmarked file gets, trusted, is the promise
   1.0 freezes. What is not built:
   - **Fetching documents: two steps done 2026-11-28** (owner's choices:
     Rust and command line, one self-contained file, https, 1 MiB, 10 s, no
     cross-host redirect): `rux_runtime::fetch::fetch_document(url, sandbox)`
     and `rux run https://host/app.rux [--sandbox=...]`; then
     `window.openRemote(url, options)` (the owner chose a call of its own over
     a form of `window.open`, so the trust boundary is written at the call):
     a window of its own, always sandboxed, grants in `sandbox`, `onClose` and
     `onError`, desktop only. Multi-file bundles built 2026-11-30 (the files its
     `use` and `<style src>` name, from beside it; `rux_runtime::bundle`). Caching built 2026-11-30 (`rux_runtime::doc_cache`: kept per the
     server's `Cache-Control`, a silent answer asked about each time with its
     validators, a copy up to 7 days old shown with a warning when the server
     cannot be reached; no hot reload). Not built: an integrity attribute or a reload call (both would be
     syntax or API, for the owner), `props` for a remote
     window, and Android and the web
     (`rux run --device` takes no `--sandbox`; a page has no sockets). Image
     paths in a fetched document still resolve from the working directory.
   - **`<view r-remote src="https://...">`: built 2026-11-29** (a directive on
     `<view>`, not a new element; "Remote views" in `07-script`). The form that
     gives a phone app screens it did not ship with. One child `Document` per
     view, its tree copied into the view's box with every handler and instance
     tagged so a missed route cannot run its code as the page's; calls are
     routed to it; at most 4 alive; props update live. A document's `@media` and
     viewport units follow its view's box (2026-11-30). Drag and drop works inside
     a document (2026-11-30), nothing crosses its edge. Sounds and videos play from an address granted `media` (2026-11-30).
     `settings` and `secrets` can be granted: a document keeps them in a
     store of its own per origin (2026-11-30). Files beside it and a kept
     copy: see the fetching entry above. **All of `r-remote` is built.** Driven
     on the desktop only so far (load and failure); taps, fields, emits,
     scrolling, bundles, stores, drag and drop and media are tested without a
     window; Android and the web are compiled, not driven.
   - **Grants narrower than a module: done 2026-11-28** (a function:
     `links.open`, `native::shop.search`; a host for `links.open` and
     `images`: `links.open@example.com`); `rux check --sandbox` reports a
     function or a written-out address the grant leaves out (`Context::sandbox`,
     `Checker::check_granted`). Not built: other argument rules (a settings
     key, a secret name); a computed address or a resource method reported
     before it runs; and object-capability grants, where a script is handed only the objects it
     may use instead of names gated by a list.
   - **A limit on every element**, not just rows, and on timers and tasks.
   - **Native code hardened against the model** is v1.0 item 3.
3. **Whatever else "the outside world" turns out to mean** once the above is
   in use. File dialogs other than the file picker are not built.

## v0.11: authoring

1. **`rux-lsp`.** Go-to-definition, hover, completion and `rux check`'s
   diagnostics in the editor. It never needed a frozen language; diagnostics
   exist as `rux check` and the extension is published.
2. **A component set, with flavours.** The components page carries a switch
   (or a tab) so a reader picks the styling and takes that version; shadcn and
   flowbite are the reference points. Tailwind is one flavour next to plain
   Rux CSS, so it is a choice made by the reader and not by the project.
   Building the set is also the test the language has not had: it uses every
   feature together at the scale someone else would, and it surfaces the
   patterns that should change before 1.0 freezes them. Icons, `z-index`,
   anchor positioning and the CSS pass it needed are built.

## iOS: blocked on hardware, not on a date

Every step after compiling is Apple-only: the SDK, the linker, `codesign`,
`xcodebuild`, the Simulator and the `.ipa` all run on macOS. A cloud macOS
runner is the only path with no hardware, and it conflicts with how this
project decides something works (defects were repeatedly invisible to the suite
and obvious within seconds of using the app, so shipping a platform from CI
that nobody has used is not acceptable). iOS is therefore gated on a Mac. It
will owe a second packaging pipeline (signing, provisioning profiles,
entitlements), an answer to the UIKit equivalent of the one Java class an
Android app carries, and App Store distribution. Nothing in the runtime blocks
it: winit and wgpu support iOS, the source provider abstracts the filesystem,
and the environment struct already carries safe areas, density and orientation.

## v1.0: freeze

1. **`rux build`, the rest.** What stays is what needs a language that has
   stopped moving: installer formats, an app bundle, and a platform matrix
   wider than the one machine Rux is developed on.
2. **`rux-lsp`**, if it has not landed in v0.11.
3. **Harden native code against the capability model** designed in v0.10.
4. **Close the author-notes register.** [`09-author-notes.md`](./09-author-notes.md)
   is behaviour that is correct and still surprises. Every entry is a 1.0
   blocker; closing a row means writing the sentence, not deciding it is
   obvious.
5. **A test story for app authors.** The runtime has many test binaries;
   somebody writing a `.rux` file has nothing. "How do I test this screen"
   needs a better answer than "open it and look".
6. **Remove the synthetic `checked` class** kept beside `:checked` for
   compatibility.

## Worth deciding early

- **`docs/03-guide.md` should be deleted.** It opens by saying it does not work
  as written and is excluded from the site build; `/learn` covers the same
  ground against the runtime that exists.

## Decisions that still bind

- **A feature is done when it has been driven in the window** (2026-07-15), and
  the driven cases are logged in [User tests](./08-user-tests.md).
- **Controlled state is an opt-in** (2026-07-18): uncontrolled defaults stay
  automatic and survive a rebuild; an author who wants to own a value binds it.
  See [Rationale](/reference/rationale/#ephemeral-ui-state-automatic-by-default-controllable-by-opt-in).
- **Match CSS** unless a divergence is written down. The flex cross-axis default
  is `stretch`, as in CSS (2026-09-18, reverted in v0.8 after a brief
  `flex-start` default).
- **Transitions are authored in CSS** (2026-08-18): `r-transition` marks the
  element and the two sides are `:enter-from` and `:leave-to`. No wrapper
  element and no convention-based class names. Enter and leave keep both
  branches live while a swap is pending, so a cancelled swipe can be reversed.
- **Paths are an element** (2026-08-19): geometry in `d` (`:d` to bind), the
  whole SVG grammar including arcs, paint in CSS.
- **Object literals are `{ }`.** `#{ }`, the spelling chosen on 2026-08-11, is still read, and `rux fmt` rewrites it.
- **`setTimeout` is declined** (the animation tier answers the cases that use
  it); a repeating timer is owned by the runtime and tied to the component
  instance, never a free-floating handle someone must clear.
- **Rux's own interpreter replaced rhai** (owner, 2026-09-26), and `host::` is
  retired in favour of `native` modules behind `#[rux::export]`.
- **Anchored overlays use CSS** (2026-10-13): `anchor-name`, `position-anchor`,
  `anchor()` and `anchor-size()` with `position: fixed`, not a portal element.
  `z-index` follows CSS's whole stacking-context order.
- **Packaging is designed once for web, desktop and mobile** (2026-08-19), with
  embedded a consideration and not a target. A Rux user must never be taken
  through Android Studio or Gradle (2026-08-18). A distribution that needs no
  Rust toolchain was dropped (2026-09-26).
- **The spec is not re-derived** (2026-08-25). [`02-spec.md`](/reference/spec/) is
  design history; [As Built](/reference/) and [Script](/reference/script/) are
  the reference, and a test fails if a name the editor offers is missing from
  them.
- **Async comes before the component set** (2026-08-19), and the author writes
  it, not a Rust programmer on their behalf.
- **Icons are Tabler** (2026-08-21), and a build embeds only the names a project
  writes. **Tailwind is a flavour of the component set** (2026-08-19), and its
  directives in `<style>` follow what Vite does (2026-10-26): the block is
  handed to the `tailwindcss` CLI, which is needed only when a directive is
  present.
- **A milestone closes when its scope is done**, and what is not ready moves to
  the next one rather than holding a release. v0.8 was closed by freezing it,
  with no work that was not v0.8's going in.
- **A touch fling's feel is judged in a release build**; a debug build
  under-flings because winit gives a touch event no timestamp.

## History

Finished milestones, the syntax-coloring and dev-tooling tiers, the Icons and
Tailwind arguments, the Known-ceilings pool and the unplanned-surface audit are
in [the roadmap history](./archive/roadmap-history.md).
