+++
title = "Author notes"
description = "Behaviour that is correct and still surprises, tracked with the page each one has to be explained on. Every entry is a v1.0 blocker."
weight = 7
+++

<!-- GENERATED FROM docs/09-author-notes.md BY site/sync-docs.sh. DO NOT EDIT HERE. -->


**A register of things the runtime does correctly and an author will still get
wrong.** Each one is behaviour that is right, defensible, and surprising, which
means the fix is not a code change but a sentence in the documentation that does
not exist yet.

**Every entry here is a v1.0 blocker.** Not because the code is wrong, but
because shipping a language whose correct behaviour reliably surprises people is
the same defect wearing a different coat. A trap that is written down can be
taught; a trap that lives only in the head of whoever hit it last gets hit
again by everybody else.

## Why this file exists

These kept turning up as a by-product of hunting real bugs. Someone drives a
feature, something looks wrong, and the investigation ends with "the engine is
right, the example was wrong". That is a genuine finding and it used to
evaporate: the example got fixed, the session ended, and the *reason* went
nowhere. The next person to write that pattern hits the same wall.

The user's framing, 2026-08-19: a fix that does not belong to the language but
to the author's side is still something a developer needs to know when using the
feature, and before v1.0 all of them have to be handled in the official
developer documentation. So they get tracked, with a destination.

## How to use this file

One row per trap. What an author writes, what actually happens, why that is
right, and **where the explanation has to land**. A trap with no destination is
not finished being thought about.

`Status` is `open` until the destination page actually says it. Closing a row
means going and writing the sentence, not deciding it is obvious.

`/learn` is the tutorial and tracks the latest **release**, so a trap in an
unreleased feature waits for that release before its `/learn` half can land. The
reference half does not wait: `docs/05-as-built.md` describes the tip.

---

## Open

### Enter, leave and transitions

| Trap | What actually happens, and why it is right | Destination | Status |
|---|---|---|---|
| Two `r-if` / `r-else` branches authored to cross over **queue instead**, one below the other | Both branches are really on screen during a swap, so the place the `r-else` *would have had* is after the `r-if`, and a departing box with no inset keeps the place it would have had. Correct, and the consequence is not obvious. A crossover needs a shared positioned box with the leaver pinned to its origin. The `<router>` escapes it only because it builds the outgoing page first | `/reference/css/` enter-leave section, and a `/learn` callout | open |
| A departing element leaves a hole, or fails to | Left alone it keeps its place until the swap commits. `position: absolute` on `:leave-to` hands the space over at the *start* instead. Both are wanted, in different situations: a page swap wants the space handed over, a dropped list row does not | `/reference/css/` | partly, `05-as-built` says it, `/learn` does not |
| An element that animates and then animates **back** | Fixed in the engine on 2026-08-19, so no longer a trap. Kept here as the reason the next row exists | none | closed |
| A swap's duration comes from the element's own `transition`, so **two rules at different specificities change how long a swap lasts** | The duration is read off the computed style, which is the single place a duration is written. An override like `.stage.slow .page` therefore changes the swap as well as the walk, which is the intent and still surprises | `/reference/css/` | open |

### `<path>`

| Trap | What actually happens, and why it is right | Destination | Status |
|---|---|---|---|
| Setting `width` on a `<path>` does not scale the drawing | The geometry is in the element's own coordinates; a width changes the box the drawing sits in. Scaling is `transform`, which every other element already uses for the same thing. The alternative was a `viewBox`, deliberately not built | `/reference/paths/` says it; `/learn` has no path chapter | open |
| A fixed-coordinate path **runs off a narrow window** | Follows from the above and bit the first chart written. A drawing does not reflow, so its coordinates have to be chosen for the smallest box it will sit in, or bound with `:d` and computed | `/reference/paths/`, and a recipe | open |
| Two shapes refuse to morph | They interpolate only when their command sequences match. Resampling is deliberately not attempted, because guessing a correspondence folds as often as it morphs. **Also**: both shapes must start at the same point and run the same way round, or the morph turns the shape inside out | `/reference/paths/` has the rule, **not the start-point half** | open |
| A `<path>` with no `alt` is silent to a screen reader | Deliberate: a drawing without a description is decoration, and announcing an unnamed graphic is worse than skipping it | `/reference/accessibility/` | open |

### Script

| Trap | What actually happens, and why it is right | Destination | Status |
|---|---|---|---|
| A component cannot import a file from a parent directory | **Fixed in v0.7.1, and it was not an author trap after all.** `use` resolved downward only, relative to the importing file, so a page in `pages/` could not reach `components/` at the project root and needed its own copy. It is now looked for beside the file first and then from the project root, which is what `use components::task;` reads like. Reported as the thing that caught this author out most often, which is the argument against having filed it here in the first place: a rule nobody can guess is a defect wearing a note's clothing. There is still no `super::` and no `..` | 05-as-built says it; 03-guide still owes an example | **closed** |
| The editor offered `computed(|| expr)` and `effect(|| …)`, and a file written that way would not load | Not an author trap at all, an **editor** one, and recorded here because it is the same failure wearing the other coat: `computed name = expr;` is a declaration and `effect { … }` is a block. The vocabulary pinned every *name* against the docs and nothing pinned the *form*, so two entries taught a rhai call the language does not have. Found by writing a file that followed the completion list: `Function not found: computed (Fn)`. Fixed in `rux vocab`, and the forms are pinned against `docs/07-script.md` now | fixed; no doc owes anything | closed |
| `Ctrl+/` wrote `//` everywhere, including in markup and CSS | Not an author trap, an **editor** one, filed here for the same reason the row above it is: it is a tool teaching a language that does not exist. A `.rux` file is three languages and VS Code reads one set of comment rules per *language*, so the static configuration had to pick one and picked the script's. `//` is not a comment in markup, and in CSS it is not one either and is dropped by the parser without a word, so a rule commented out that way stayed in force. Fixed in extension 0.4.3: the rules follow the cursor's section, and only the script half declares a line comment | fixed; no doc owes anything | closed |
| A closure passed to `filter` / `map` **cannot see the surrounding scope** | A method call passes its receiver by reference and the scope cannot also be borrowed, so method dispatch does not capture. A plain call does. The workaround is a loop, or lifting what the closure needs into a parameter | `/reference/script/` documents the rule for functions; **not for closures inside method calls** | **stale, closed 2026-09-24**: probed, a closure in `filter`, `map` or `reduce` sees handler locals, `fn` locals, parameters and component state. The one real failure was `rux check` reporting `curry`, which rhai writes itself for a capturing closure; fixed |
| There is no ternary | `cond ? a : b` does not exist. Use `:class='{ name: expr }'` or `r-if` | `/reference/script/` | open |
| **A native signal reads its old value inside the handler that set it** | Found by Mava Studio 2 (its L-008), 2026-10-14. `studio.newProject(); if mava.view.dirty { ... }` tests the view from *before* the call, though the call set `VIEW` before it returned. The document reads native signals when it settles (`refresh_native_signals`), not on each read, which is what makes five hundred sets between two paints cost one read, and is documented as "the document reads what is there when it next settles". It surprises exactly when a signal replaces a return value: a handler that used to decide from what a call answered now decides from stale state, and nothing says so. The shape that works is a call that still answers what the handler needs (a `bool`, a result), with the signal for what the screen shows | `/reference/script/`, beside "Signals from Rust" | **fixed 2026-10-14** (owner's option B): the signals are read again after every call into Rust and when an `await` on one returns, whenever something set one, so the handler reads what its call left. Documented under "Signals from Rust" |
| **A handler in an `r-for` reads its row when it runs** | It used to hold the row's values as they were when the row was built. If one gesture runs two handlers (a field's `@blur`, then the `@tap`) and the first changes the row, the second now reads the changed row. After an `await`, an `async fn` still has the row as it was when the handler started it, also when the row has changed or gone since: a save that waits must not end up on another item | `05-as-built`, "List rows are reused" | documented |
| Assigning to the loop variable in a handler still changes nothing | `item.done = true` writes to the handler's own copy, which is dropped when it ends. Only the values in it are newer than before. Write through the list (`items[i].done = true`) or an `r-model` | `/learn` chapter 4 ("The snapshot rule") says the rule; its reason (the value is put into the handler as a literal) is out of date from the release that has this | open |
| A native resource in a loop variable works in a handler | `r-for="lamp in lamps" @tap="lamp.light()"` calls the resource. It used to arrive as text, without its methods, and needed `lamps[i].light()` | `/reference/script/` | open |

### Layout and events

| Trap | What actually happens, and why it is right | Destination | Status |
|---|---|---|---|
| A box that exists only to **swallow** a tap takes a focus ring and a Tab stop | A tap goes to the topmost element with a handler and stops there, so a scrim that dismisses needs the dialog over it to be a tap target of its own or the tap falls through. That much is right. The cost is that a `@tap` box is an interactive element by definition, so the swallow is focusable, and there is no way to say "tappable but not focusable". Found writing the modal recipe | `/reference/touch/`, and the modal recipe says it | open |
| An element with only `@drag` does not respond to a tap | `@tap` is the finished gesture and is what a keyboard activation produces, so a drag-only element is deliberately not a tap target and does not swallow a tap meant for what is under it | `/reference/touch/` says it; worth an example | partly |
| A document grows past the window and simply clips | Nothing scrolls unless told to. `overflow-y: auto` is the answer, and the example that outgrew its window is the argument for saying so early | `/reference/scrolling/`, and `/learn` | open |
| A cover fills the wrapper it is written in rather than the panel it was meant for | `absolute` is measured against the nearest ancestor that is **not** `position: static`, which is CSS's rule, and `static` is the default. So an unpositioned wrapper in between is passed over, and the box you mean has to say `position: relative`. Right, and the reverse of what Rux did until 2026-08-19, when every box was a containing block | `/reference/css/`, and the modal recipe says it | open |
| Sticky headings **pile up** instead of handing over to each other | Two sticky boxes never interact: each is clamped to its own parent. The hand-over in a list of sections is emergent, because one section's bottom edge is where the next section's heading begins. Written as flat siblings of the rows they share the scroller as their parent, so they all pin at the same edge and stack. Right, and the opposite of what it looks like | `/reference/css/` says it; worth a recipe | open |
| **`:id` is not a thing, and says nothing** | `class`, `style` and `to` each have a bound form, so `:id="row + n"` is the obvious generalisation and it is wrong: `id` takes a literal only. Nothing says so. The element builds, the attribute is dropped, and `query("#row-3")` comes back empty with no error to connect it to. Found writing a probe for the sticky claim, where the missing ids read as a `query()` fault. **The wider version is worse:** an invented `:frobnicate`, a near-miss `:clas`, and an invented plain attribute all pass `rux check` in silence too | `/reference/elements/`, beside the attribute table | open |
| **A component that closes stops its pending work** | A handler or an `await` that was still waiting when its component was removed (an `r-if` went false, a route changed) is dropped and does not run. Its source is written in that component's scope, so run at page level it would read names the page lacks or overwrite a page signal of the same name. Other frameworks ignore a late callback to an unmounted component for the same reason. Work that must outlive the component, such as a save that then sets a page flag, belongs in a handler on the page | `/reference/components/` | open |
| **`window.openRemote` reports a failure on the handle, not as an argument** | A fetch that fails, or a document that does not load, does not throw: the call has already answered. `isOpen` reads `false`, `w.error` holds the reason, and `onError` runs. The function takes no arguments, because every callback in Rux takes none today, so the reason is read from the handle (`promo.error`). A bad address, an unknown option or a grant that is not allowed do throw, at the call | `/reference/script/` | open |
| A remote document's `settings` and `secrets` are its own, per origin | Granting them gives the document a store named by its origin (`remote/<host_port>` under the app's data folder; a key prefix on Android; a `localStorage` prefix on the web). The app's own values are never visible to it. Nothing in script clears one | `/reference/script/` | documented |
| A component and its caller sharing a class name now collide | Document rules style the components they use, chosen deliberately in v0.7. `<style scoped>` is the opt-out, and means the same thing from either side | `/reference/components/` | open |
| **How round a box can get is capped by how big it is, and its text is what makes it big** | Reported 2026-08-26: a button reading "Add" would not round past roughly 2.5rem until its width and height were raised. A radius cannot exceed half the shorter side, which is CSS's rule and the only one that can be drawn, and a hug-sized button is only as big as "Add" plus its padding. So the radius is not being ignored there, it is being clamped by a box the author sized with text. **The other half of that report was a real bug and is fixed:** `border-radius: 50%` was not clamped, it was dropped entirely and never mentioned, along with `padding`, `margin` and `gap` in percent. Those now say so. The clamp itself stands and still needs a sentence | `/reference/css/`, beside `border-radius` | open |

### Permissions (2026-11-12)

| Trap | What actually happens, and why it is right | Destination | Status |
|---|---|---|---|
| `permissions.request("location")` throws `undeclared` though the app plainly uses location | Nothing is inferred: the manifest is written from `rux.toml`'s `[permissions]` and the runtime holds a script to the same table. A permission the build added on its own would be one the author did not decide, and the Rust in `native/` cannot be read for what it will ask. The error names the table to add | `07-script` says it; `/reference/` pages when released | open |
| `"location-background"` throws `order` right after `"location"` was requested | Android asks for background location only once the foreground one is granted, and from Android 11 it sends the person to a settings page instead of a dialog. Request `"location"`, wait for `"granted"`, then ask again. Declaring it is one flag: `background = true` under `[permissions.location]` | `07-script` | open |
| `"blocked"` and `"denied"` look alike and need different next steps | `"denied"`: the system will show its dialog again. `"blocked"`: it will not, ever, and only the app's page in the system settings changes it, so `permissions.openSettings()`. Android's own check cannot tell "never asked" from "refused for good", so Rux records that it asked (in the app's private preferences) and reads the system's "would you still show a dialog" beside it. A permission revoked in the settings after being granted can read `"blocked"` when the system would in fact ask again | `07-script` | open |
| Declaring `camera` changes what a file input's `capture` does | Android refuses its camera app to an app that lists the camera permission and has not been given it, and lets an app that never listed it straight through. So declaring `[permissions.camera]` would have broken a `capture` input that worked, and the input now asks first. If the person refuses, the picker opens instead | `05-as-built` file inputs | open |
| An app whose HTTP calls are all in `native/` Rust once had no `INTERNET` in a release | The build looked for an address in `.rux` and `.css` files only. It now also reads `native/` (an address, or a dependency such as `reqwest`); an app whose connections it still cannot see says `network = true` | `05-as-built` | closed |

### Background work (2026-11-23)

| Trap | What actually happens, and why it is right | Destination | Status |
|---|---|---|---|
| The shift is over after the app was reopened | The service lives in the app's process, and the screen cannot be drawn twice in one process (winit builds one event loop). When Android takes the activity back while the service runs, or `close()` is called on shift, the next launch ends the process and starts a fresh one: `background.active` is `false` there. Keep "on shift" in `settings` and call `background.start` again when the app opens | `07-script` "Background work" | documented |
| Swiping the app from Recents stops the service | The task and the process go with it (`stopWithTask`). A service that survives a swipe needs its own process, which Rux does not build | `07-script` "Background work" | documented |
| `background.start` throws `background` | Android 12 and later start a foreground service only while the app is in front. Start it from a tap, not from a timer or a thread | `07-script` "Background work" | documented |
| A `dataSync` shift stops after six hours | Android 15 limits that service type to six hours in a day. A rider's shift that shares a position is a `location` service, which has no limit | `07-script` "Background work" | documented |
| A notification posted from a web page does nothing on a phone | The call throws `unsupported`: Chrome on Android only shows one through a service worker, which Rux does not register. A desktop browser works, from a tap that asked for the permission first. Plan on Android's own build for phones | `07-script` "Notifications" | documented |
| A Windows toast tapped after the app quit does nothing | The tap is heard by the running process; nothing starts the app again from it (that needs a COM activator, not built). `rux run` registers the dev app's id under `HKCU\Software\Classes\AppUserModelId` the first time it posts | `07-script` "Notifications" | documented |
| `location.current` throws `timeout` indoors, or never answers on a bare emulator | A GPS fix can take a minute cold, and the emulator's GPS only reports when it is given a position (`adb emu geo fix`). Allow longer with `timeoutMs`, or ask for `accuracy: "balanced"` where a coarse position will do | `07-script` "Location" | documented |
| A rider's positions stop when the screen locks | A watch ends with the app unless a service keeps the process, and Android throttles background location. Start a `background` service of type `location` beside the watch | `07-script` "Location" | documented |
| `location.watch({ intervalMs: 15000 })` reports every second in a browser | A browser takes no interval or distance: it reports as the device does. Keep the newest and post on your own timer | `07-script` "Location" | documented |
| `links.open` does nothing in a browser | A browser opens another page or app only from a tap: the call throws `gesture` outside one. Call it in the tap's handler, before any `await` | `07-script` "Links and other apps" | documented |
| `links.open("example.com")` throws `scheme` | A URL needs its scheme written out: `https://example.com`. Only `https`, `http`, `tel`, `sms`, `mailto` and `geo` open, on purpose | `07-script` "Links and other apps" | documented |
| `links.directions` opens a pin, not turn-by-turn | Only Google Maps starts guidance; any other maps app gets the place. With none installed, the web page opens | `07-script` "Links and other apps" | documented |
| A `links.dial` button does nothing on a tablet or an emulator without a dialer | The call throws `notfound`; check `links.canOpen("tel:...")` first and show the number as text when it is false | `07-script` "Links and other apps" | documented |
| A `<select>` bound to a number reads `"60"` | Plain options write text. Write them as `{ value: 60, label: `1 hour` }` and, when every value is a number, a pick writes a number and `@change`'s `event.value` is one | `05-as-built` "select" | documented |
| `@scroll` fires for every frame of a smooth scroll | It runs at most once a frame while the offset moves, on purpose: a dot following a carousel wants each one. Do real work in `@scrollend`, which runs once after 100 ms still | `07-script` "Reading the tree" | documented |
| `el.scrollLeft` is the old value straight after `scrollTo` | Scroll reads come from the last frame, as `x` and `width` do. Read it in `@scroll`, or the next handler | `07-script` "Reading the tree" | documented |
| A time picked on Android is refused | Its date dialog can limit days only, so a time outside `min` or `max` on the first or last day is refused when it arrives and the field keeps what it had. Offer a range whose edge days are whole, or say so in the field's label | `05-as-built` "datetime-local" | documented |
| `{{ background.active }}` is undefined in a page | The name is linked from the script, and a template-only mention is not seen. Mention `background` in the page's script once, or write `use native::rux::background;` | `07-script` "Background work" | documented |

### From writing the `rux new` template (2026-09-17)

Every row here was met while writing the scaffold as a real app and driving it,
not by reading the code. That is the argument for the scaffold being a real app.

| Trap | What actually happens, and why it is right | Destination | Status |
|---|---|---|---|
| **A child of a flex column hugs its content instead of filling the width** | `align-items` defaults to `flex-start`, not CSS's `stretch`. It is documented, and it is still the thing that bites hardest: **it bit three times inside one small app**, and each time it looked like a different bug. On the `<screen>`, a list of cards became a narrow column of wrapped text with a horizontal scrollbar. On a page, the inputs came out short. Inside a card, a two-button row wrapped `Mark as not done` onto four lines, which is what an author reads as "the layout is broken", not as "a default differs from CSS". **`align-items` does not inherit**, so there is no setting it once: every flex column in the app needs its own line. The scaffold writes one in each, so the shape a reader copies is the one that fills | `/reference/css/`, the first `/learn` layout chapter, and **worth reopening as a design question**: whether the default should be CSS's | **fixed 2026-09-24**: the default is `stretch`, as in CSS, and the scaffold's workarounds are gone |
| **There is no way to turn text into a number** | Neither `to_int` nor `parse_int` exists, on a string or anywhere else. It matters because a route parameter arrives as **text**: `/task/:id` hands back `"2"`, and a task whose own `id` is the number `2` can never be matched against it. The scaffold gives its tasks text ids for exactly this reason. The message an author gets is `there is no function to_int taking 3 arguments`, which counts the receiver and helps nobody | `/reference/script/`, and it is really a **gap**, not a trap | **fixed 2026-09-24**: `Number`, `parseInt`, `parseFloat` |
| **`'x'` is a character, not a string** | So `r-if="note != ''"` does not compile, and the attribute has to be written `r-if='note != ""'` with the quotes the other way round. Known, and it bit again here. Worse: the page it bit in was **skipped by `rux check`**, so the project reported clean and the failure appeared in the window | `/reference/script/` says it; the check half is a defect | open |
| **A two-word prop is passed with the spelling the component reads** | `:id-of="t.id"` does not reach a component reading `id_of`. Tags are kebab and files are snake, so the reasonable guess is that props are too, and they are not. The error blames the component ("`id_of` is not defined") rather than the caller that misspelled it | `/reference/components/` | **fixed 2026-09-24**: props are declared with `prop`, `:id-of` reaches `prop id_of`, and an attribute the component does not declare is an error at the tag, naming the props it has |
| **`to` is a link, not a prop name** | Passing `:to="…"` to a component makes the component a link; it does not arrive as a prop called `to`. Right, and invisible: the component reading `to` reports it undefined. Pass what the link is built from and let the component build it | `/reference/components/`, beside `to` | **fixed 2026-09-24**: a component tag is not an element, so `to` there is an error unless the component declares `prop to;`, in which case it is an ordinary prop |
| **An app looks right on a desktop and wrong on a phone, because safe areas are opt-in** | `env(safe-area-inset-*)` is a CSS value an author has to ask for, exactly as on the web. Nothing pads itself. So a layout developed in a desktop window, where every inset is legitimately zero, draws its header underneath the status bar the first time it reaches a device, and nothing about that is a change in behaviour: the rules never mentioned the edges. **Fixed in the scaffold 2026-09-20**, which now pads the screen by `env(safe-area-inset-top)` and `env(safe-area-inset-bottom)`, so the first Android app someone builds clears the status bar and the gesture bar. Driven on the emulator before and after. The trap itself stays open, because it is about every app an author writes, not about the scaffold: nothing pads itself, and a layout that looks right in a desktop window can be wrong on a phone | the scaffold now shows the shape; `/reference/css/` beside `env()` | open |
| **A page that calls the app's functions cannot be checked on its own** | `rux check pages/detail.rux` reports `task_by_id` missing against code that works, because functions are shared into the engine by the document that declares them and a page read alone never loads it. So the one command that would check a skipped page reports false errors in it | a defect, not a doc | closed 2026-09-26 (step 7.4 of `docs/archive/language-build-log.md`): a page no longer reaches the app's functions at all; what it shares with the app is a store it imports, which a page checked on its own loads too. The scaffold's `stores/todo.rux` is the pattern |

### From the first physical phone (2026-09-21)

Both rows below were invisible on a desktop and on an emulator, and appeared
within minutes of a real hand touching a real screen.

| Trap | What actually happens, and why it is right | Destination | Status |
|---|---|---|---|
| **A touch coordinate is fractional, so printing one fills the screen** | A drag on hardware reported `total -70.82003784179688,147.15029907226563`, wrapping onto two lines. Nothing is broken: a finger lands between pixels, the physical position is divided by the scale factor, and the result is an `f64` that stringifies at shortest-roundtrip precision, which is exactly what JavaScript prints for the same number. It is invisible everywhere Rux has been driven until now, because **a mouse reports whole pixels** and every synthetic `adb shell input tap` does too, so the same expression yields a tidy `164` on a desktop and seventeen digits on a phone. It bites any author who puts a distance or a coordinate on screen, which the pointer examples all do. **Whether touch coordinates should be rounded before they reach a handler is an open design call**, not a formatting bug | `/reference/script/` beside the event fields, and a design question for the pointer vocabulary | open |
| **`examples/gestures.rux` cannot show the thing it exists to show** | Its own lead text says the finger count "is always 1 unless the hardware is a real touchscreen", and on a real touchscreen it still reads 1. `fingers` is assigned only in `@press`, and `begin_gesture` runs only under `points.len() == 1`, because a second finger deliberately joins the `touches` list rather than starting a competing press. So the count read by `@press` is 1 by construction and can never be anything else. Reading `event.touches.length` in `@drag` reports 3 for three fingers immediately. The engine is right and the example is wrong, which is the worst combination: the one file written to demonstrate multi-touch is the one that denies it works | the example, and `/reference/script/` beside `touches` | open |

### From the security pass (2026-09-24)

| Trap | What actually happens, and why it is right | Destination | Status |
|---|---|---|---|
| **A route that acts when it is opened can be opened by anyone** | With a `scheme` or `link-hosts` in `rux.toml`, any app on the phone and any web page can open the app on any route with any query: `myapp://delete?id=4` arrives exactly as a tap on an in-app link would. That is what a deep link is for, and it is the same on every platform. So a page must not *do* something on arrival that the person did not ask for: show the item and ask, rather than delete it in `mounted`. Route guards run for a link, which is the place to say no, and `linked` is `true` in a guard's scope when the navigation came from outside the app | `/reference/routing/`, beside `scheme` and `link-hosts` | open (a trap for every app, so it stays listed); **`linked` added 2026-09-24**, since a guard had no way to tell a link from a tap |

### From the first real keyboard (2026-09-21)

Found by a user asking a question rather than hitting a bug: *would the keyboard tell a search input from an email one?*

| Trap | What actually happens, and why it is right | Destination | Status |
|---|---|---|---|
| **`<input type="password">` rendered a working field that showed every character** | `type=` is inspected for exactly four values, `radio`, `checkbox`, `textarea` and `select`, and anything else fell through to the plain text path. Nothing validated it, so a type Rux had never heard of was accepted, rendered and typed into, in silence. **This is not the usual shape in this file**: the engine was not right and the author was not wrong. The author wrote the one attribute that means "hide this" and the engine discarded it, which is the worst possible reading of an unknown attribute in the one case where the consequence is a leaked password. An unrecognised `type=` is now an error naming the five that exist. **Which of `search`, `number`, `tel`, `date`, `password`, `email` should become real, and whether they belong in `type=` at all, is an open design call** | the error message carries it; `/reference/inputs/` when the set is decided | **fixed 2026-09-21**, design call open |
| **`items.for_each(|x| total += x)` added up the indexes** | Found probing closures, 2026-09-24. rhai's own `for_each` binds each item to `this` and passes the *index* as the argument, so `x` is 0, 1, 2 and the sum of `[1, 2, 3]` comes out 3. Rux's `forEach` passes the item, as JavaScript's does. Both names resolve, both run, neither warns, and the one that reads like Rust is the one that is wrong for a Rust reader too, since Rust's `for_each` hands over the item. The engine is right by rhai's documentation and the author is right by every other language | `/reference/script/` beside `forEach` (written); whether `for_each` should warn or be reshaped is open | documented, open |
| **A textarea's Enter did nothing on a phone** | `type="textarea"` is documented as multi-line with Enter inserting a newline, and that was true on a desktop only. Android's `EditorInfo` was a constant declaring every field one line deep, so Gboard showed a Done tick and sent an editor action. The engine was right about what a textarea is and wrong about what it told the platform. Worth generalising: **a claim in the spec is a claim per platform**, and the phone is the one where nobody had checked | `/reference/inputs/`, beside the textarea description | **fixed 2026-09-21** |

### From the first CSS pass (2026-10-21)

| Trap | What actually happens, and why it is right | Destination | Status |
|---|---|---|---|
| **A box with no `@tap` over a button does not stop the tap** | A tap is matched against the boxes that answer one, and a box with no handler answers nothing, so a backdrop or overlay with no `@tap` of its own lets a tap through to the button under it. In a browser the overlay is the target and the button never hears it. Found driving `pointer-events: none`, whose control case did not hold: the overlay without `none` let the tap through as well. Until a plain box blocks, a backdrop that must swallow taps needs an `@tap` of its own, even an empty one | `/reference/css/` beside `pointer-events` | **fixed 2026-10-22**: every box a pointer can reach is hit-tested, and a tap runs the `@tap` of the topmost box or its nearest ancestor (watchlist #46). The empty `@tap` can go |
| **A text field under `pointer-events: none` still takes a tap** | `pointer-events: none` lets taps pass through ordinary boxes, but a text field inside one still answers the tap and takes focus. In a browser the field would not hear it. Left alone for now because changing how a field is hit risked keyboard focus. Until it is fixed, disable the field (or leave it out) rather than relying on `pointer-events: none` to make it inert | `/reference/css/` beside `pointer-events` | **fixed 2026-10-22** with the one above: a press reaches a field only when the field, or what it draws, is the topmost box there (watchlist #47). Tab still reaches it |

---
| **A store file's top-level code runs once per window** | Stores are shared by every window, but each window loads the store file itself, so a side effect at the top of one (a request, a print, a write) happens once for each window that uses it. Right, since a window is a document of its own | `/reference/script/` beside `window.open` | documented, open |
| **Calling `window.open` twice opens two windows** | Nothing remembers an earlier call: each is a new window with its own handle. Right, since two inspectors may be wanted. An app that wants one keeps the handle in a signal and checks `isOpen`, or calls `focus()` | `/reference/script/` beside `window.open` | documented |
| **A remote view's loading children are gone once its document is shown** | The view's own children are only the loading state: when the document arrives its tree replaces them, and a binding written in them is not patched. Put what must stay (a title, a close button) outside the view. A failure after it is shown does not fail the page's `<boundary>`: the document's own boundaries catch it | `/reference/script/` "Remote views" | documented |
| **A remote document cannot do some things its file says** | `position: fixed` is `absolute` inside the view's box, which clips (a dragged copy placed with `fixed` is measured from the window, not the box); drag and drop works inside the document only; a sound, a video or an image that is not at an allowed `https` address (`media`, `images`) is removed; only `@name` events the view lists reach the page, the rest are dropped with a line on the panel | `/reference/script/` "Remote views" | documented |
| A component calls a `fn` its parent declared, and `rux check` warns | A component read on its own (which a bare `rux check` now does) cannot see the parent's functions, though the engine shares them at run time, so the call is a *warning* and not an error. A name it reads that is neither a `prop` nor its own is an error. | `docs/05-as-built.md` "What gets checked" | open |
| `el.indexAt`, `el.rectsOf` or `el.caretAt` in `mounted` reads zeros | They read the frame on screen, and `mounted` runs before the first one, so an editor that places a caret from them has to do it from a handler that runs later (a tap, a key, `@scroll`, which also runs once when the scroller first appears) | `docs/07-script.md` "Acting on an element" | closed |
| Column arithmetic for a code editor's caret goes wrong with tabs, wide characters and wrapped rows | Do not count characters times a width. Put each visible line in an absolutely placed `<text>` with `white-space: pre`, a fixed `line-height` and `tab-size`, and ask `rectsOf(start, end)` and `caretAt(index)` where the characters are; `indexAt(x, y)` turns a click back into an index | `docs/07-script.md` "Acting on an element" | closed |
| **A `<canvas>`'s texture is `Rgba8Unorm`, drawn through an `Rgba8UnormSrgb` view** | Rux composes the texture as vello composes any image, which expects sRGB-encoded, unpremultiplied bytes in a plain format. A renderer whose shaders assume an sRGB target (SVF's do) draws into `Frame::view`, not into `Frame::texture`'s own format; drawing into a plain view gives a picture that is too dark or too light, and a premultiplied one fringes at its edges. | `07-script` "Drawing with the GPU" | Written |
| **A depth buffer or a bind group made for a `<canvas>` belongs to its `Frame::target`** | The same `Surface` in two windows or two elements has a texture each, and a new one is made when the box changes size or scale. Keep per-size resources by `target` and drop them in `Draw::released`; one kept for the whole surface is the wrong size for the next place it is drawn. | `07-script` "Drawing with the GPU" | Written |
| **A `<canvas>` out of sight is not drawn, and is drawn once as it comes back** | Rux draws a frame only when one is wanted and the painter shows the box. A `draw` that counts frames to keep time (a clock, a simulation) goes slow while the box is hidden; read `Frame::time` instead. | `07-script` "Drawing with the GPU" | Written |
| **While somebody types fast, a component's effect may run once for several keys** | The values move at every key and the tree is updated once a paint. An effect woken by a prop or a document signal runs at that update, with the last value; a document's own effects and those on the component's own state still run at every key. An effect that counts keys belongs in `@input`. `query()` sees the tree of the last update, so an element an earlier key of the burst made is not found until the next one | `/reference/script/` beside `effect` | open |

## The pattern worth noticing

Most rows here are the same shape: **a rule that is right in isolation, whose
consequence appears somewhere the author was not looking.** A departing box
keeps its place, which is right, and the consequence lands on the element below
it. Paint is CSS, which is right, and the consequence is that specificity
changes an animation's duration.
| A file written for the old spellings (`len`, `to_int`, `parse_int`, a free `sqrt`) stops checking | Those names are retired and `rux check` says what to write. `rux fmt` rewrites the ones that mean the same thing (`.len()` to `.length`, `to_string(x)` to `String(x)`). One is not a rename: `parse_int(s)` threw on text that was not a number, and `parseInt(s)` gives `none`, so it needs `parseInt(s) ?? 0` or a check | `/reference/script/` "Retired names" | closed |

That suggests the documentation these need is not a list of rules. It is a list
of *consequences*, written from where the author is standing when they get
surprised. That is what the recipes section is for, and it is why the recipes
are the piece of v0.7 still outstanding.
