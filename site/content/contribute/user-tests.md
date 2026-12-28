+++
title = "User test cases"
description = "What a person actually drove for each feature, on what hardware, and what those runs found."
weight = 6
+++

<!-- GENERATED FROM docs/08-user-tests.md BY site/sync-docs.sh. DO NOT EDIT HERE. -->


**Every feature and every release records the cases a person actually drove, and
what those runs found.** Written down here, not in a chat log and not only in a
commit message.

The reason is narrow and evidence-backed: the tests in this repo are good at
what they were written for and blind to what nobody thought of, and almost every
expensive bug in Rux so far was found by a person using the thing rather than by
CI. Touch spent releases half-built because there was no hardware here; it broke
within a minute of a phone opening the playground. A swipe was unreachable on
any element that also declared a drag, and the suite was green through all of
it. **As mobile approaches this gets worse, not better**, because the gap
between what the machine here can exercise and what a user's device does is
about to widen.

## How to use this file

One section per feature or release. For each, the case as a person would perform
it, on what hardware, and the outcome. A case that **found** something is worth
more than a case that passed, so record those first and say what changed.

State the hardware explicitly. "Works" on a desktop with a mouse says nothing
about a phone, and this document exists to stop that sentence being written.

An unverifiable case is recorded as unverifiable, with the reason. A gap that is
written down is a gap someone can close; a gap that is assumed to be covered is
the one that ships.

**Write the cases before the release, not after it.** Standing rule as of
2026-08-19. Every capability a release adds gets its cases written here *while
it is being built*, pointing at what the new thing can now do, so there is a
list for a person to drive **before** the release goes out rather than a record
assembled afterwards from what happened to be tried. A case written afterwards
only ever documents what somebody thought to look at; a case written up front
is the thing that gets looked at.

The cases below are therefore a mix: outcomes where the run has happened, and
**open** where it is waiting for a person. Open cases are release-blocking in
the sense that shipping with them untouched is a decision, not an oversight.

---

## v0.7

### Lifecycle hooks, per instance (2026-08-17)

| Case | Hardware | Outcome |
|---|---|---|
| Two `<session>` cards mount, each numbering itself | desktop, window | Passed: instance 1 and 2, document counter at 2 |
| A card leaves and writes its state out on the way | desktop, window | Passed: the leaving instance's `unmounted` reached the screen |
| A component that mounts and is pruned before either hook ran | desktop, window | **Found a bug.** The mount body ran with no instance to scope it to and reported every one of the component's own names as undefined. Fixed by the pairing rule: `unmounted` never fires unless `mounted` fired |
| A hook that writes a signal *and* its own state | desktop, window | **Found a bug older than the feature.** Only the document's half reached the screen, because a patch is chosen by which document signals moved and instance state is not among them |

### `setInterval` (2026-08-17)

| Case | Hardware | Outcome |
|---|---|---|
| A counter runs 0 to 5 a second apart and stops itself from inside its own body | desktop, window | Passed |
| CPU while every timer is stopped | desktop, 5s sample | Passed: 0 ms, so the window really does sleep |

### Component `computed` and `effect` (2026-08-18)

| Case | Hardware | Outcome |
|---|---|---|
| Three rows, each deriving its own line total from its own quantity | desktop, window | Passed |
| A computed reading a document signal | desktop, window | Passed, after a fix: instance creation runs the script in a scope without the document's signals, so the computed is declared as a placeholder and evaluated at mount |

### Nested routes (2026-08-18)

| Case | Hardware | Outcome |
|---|---|---|
| `/crew/ada` keeps the list on screen with the panel in its outlet | desktop, window | Passed |
| `/crew` fills the outlet with the index route | desktop, window | Passed |
| `params` outside the router reads a *child's* capture | desktop, window | Passed |
| `path_for` on a name written on a child route | desktop, window | Passed: resolved to `/crew/ada` |
| A parent view that forgets its `<router-view />` | test | **Found a gap.** The warning existed but never reached the overlay: only a full rebuild drained the warning sink, and a navigation reconciles instead |

### The pointer vocabulary (2026-08-18)

| Case | Hardware | Outcome |
|---|---|---|
| Press, release and long press on a pad | desktop touchpad | Passed |
| Drag: start, move, end, with distances | desktop touchpad | Passed |
| Swipe | desktop touchpad | **Found a bug.** Unreachable: swipe and drag were exclusive, so any element declaring both could never swipe. A drag that ends as a flick now fires `@swipe` too |
| Which frame the coordinates are in | desktop touchpad | **Found a design gap.** Only element-local and cumulative distances existed; `pageX` / `pageY` and per-event `moveX` / `moveY` were added, and `dx` / `dy` renamed to `totalX` / `totalY` because `d`-anything reads as "since last" to half its readers |
| More than one finger | **unverified** | A laptop touchpad reaches the app as a mouse and reports one finger however many are on it. Needs a touchscreen, or Edge with CDP touch emulation against the wasm build |

### Enter, leave and route transitions (2026-08-18/19)

Everything here is new in v0.7. The first five were driven and each one found
something; the rest are written for a person and are **open**.

| Case | Hardware | Outcome |
|---|---|---|
| A panel opening and closing with `r-transition` | desktop, window | Passed: caught mid-leave, faded and moved, with the card below sliding up behind it |
| A card dragged sideways under `:r-transition`, released past the threshold | desktop mouse | Passed: commits and the card goes |
| The same, released short of the threshold | desktop mouse | **Found two bugs.** The reversal set off from the far end rather than from where the finger left it, because the track's deadline had long expired; and driven progress was being run through the CSS easing, so the card outran the hand. Both fixed |
| A navigation with `r-transition` on the `<router>` | desktop, window | **Found a bug.** The incoming page appeared at its final position and only the outgoing half moved: the settling rebuild ran before the paint, so the `:enter-from` frame was never drawn and the animator's first sight was the final style |
| A page mid-navigation, looked at closely | desktop, window | **Found a bug.** The incoming page was invisible at `opacity: 0` but its scrollbar drew at full strength over the outgoing page. Scrollbars, focus rings and hit regions were all drawn outside the content's transform and opacity |
| Dragging the card with the panel above it closed | desktop mouse | **Found a bug.** The old jump came back: the animator names an unkeyed node by its sibling index, so a sibling leaving renamed the card and dropped its track mid-drag |
| A departing element's space, and what fills it | desktop, window | **Found a bug.** The space was handed over at the *start* of the swap, so what followed jumped up while the element was still on screen. Now the author decides, and the default is to keep the place until it commits |
| Tapping a page while it is still transitioning | desktop mouse, slow motion | Passed. Tapped a crew row while the crew page was still sliding in, and it opened `/crew/grace`. The hit region followed the transform, which is what used to fail silently: the tap landed where the page had been |
| A keyed `r-for` row removed from the middle of a list | desktop, window | Passed. Tapped the middle of five: it faded and slid right **from where it sat**, while the two rows below it moved up behind it. Not from the end of the list |
| Two banners in an `r-if` / `r-else` chain crossing over | desktop, window | **Found that the example was wrong, not the engine.** They queued: "saved" arrived in place and "nothing to save" departed *below* it. Both branches are live during a swap, so the place the `r-else` would have had is after the `r-if`, and a departing box with no inset keeps the place it would have had. The router escapes this only because it builds the outgoing page first. A shared positioned box with the leaver pinned to its origin is what makes it a crossover |
| A route transition driven by a drag rather than the clock | desktop mouse | Passed. Dragged rightwards across the detail page: the navigation opened at the threshold, both pages moved with the hand, and it committed on release with `go forward` correctly lit. **Writing it found a bug** first: a swap handed `null` from the outset was never told its duration and ran for 0ms, so a tab-driven navigation cut instead of animating |
| Any of it on a touchscreen | **unverified** | Every run above was a mouse. A drag-driven swap is the case that most wants a real finger, and the axis claim has never met one |

### `<path>`, vector geometry (2026-08-19)

New in v0.7 and added mid-milestone at the user's request. Driven in the window
the same day, once the screen was unlocked. **Three of the first four cases
found a bug**, none of which the 615 passing tests had an opinion about, and two
of the three stopped something dead rather than making it slightly wrong.

| Case | Hardware | Outcome |
|---|---|---|
| Tap through square, circle and blob in `examples/morph.rux` | desktop, window | **Found a bug, and it needed eyes.** The square set off towards the circle and **froze partway**, and stayed frozen. `close` had no arm for path geometry, so it fell through to "not close" every frame; that comparison is what tells the animator's own last write apart from a fresh authored value, so every frame decided the author had changed the shape, restarted the track, and set the target to what it had itself just written. Adding a variant to `AnimValue` means extending that guard and nothing forces you to |
| Watch the fill and the outline during the walk | desktop, window | Passed: the blob arrives warm yellow with a thicker outline, and the colour and width travel with the geometry rather than in two stages |
| Look at the filled band under the line in `examples/chart.rux` | desktop, window | **Found a layout bug.** The line was drawn a whole band's height **below** its band, outside the frame and across the buttons. The static-position pass put every no-inset absolute box back in the flow *at once* to discover where each would have stood, which measures each against the others; a box that holds no space cannot push its sibling down. Now one goes back at a time |
| Tap "jolt them all" | desktop, window | Passed, after the two fixes above: every reading moves and the count does not, so the whole line travels to its new shape |
| Tap "add a reading" | desktop, window | Passed, and the **jump is the point**. The point count changes, so the sequences no longer match and the line cuts. That is the documented rule, and an example that only showed the walk would hide half of the contract |
| Read path data with arcs, smooth continuations and relative commands | desktop, window | Passed: the circle is four quarter-turn arcs and draws as a true circle, and the wave is `C` followed by `S` |
| Paste a real exported icon from a design tool | **open** | The grammar is complete and tested, but no genuine tool export has been through it |
| A path with `alt=` under a screen reader | **unverified** | It reports as an image with that label, and without `alt` it is left out as decoration. Never driven with assistive technology |
| Any of it on a phone | **unverified** | Geometry is in logical pixels like every other length, so it should scale with the scene. No device |

One example flaw worth recording separately, because it was authoring and not
the engine: the chart was written 480 logical pixels wide and the default window
is narrower, so it ran off the right edge. A drawing does not resize with its
box, deliberately, which means a fixed-coordinate path has to be written to fit.

### Slow motion, and what it exposed (2026-08-19)

| Case | Hardware | Outcome |
|---|---|---|
| Turn on slow motion in `examples/router.rux` and navigate | desktop, window | **Found a bug, and a silent one.** The navigation ran at full speed: `.stage.slow .page` never matched. A component tag expanded with an **empty ancestor chain**, so a document's simple selector (`.page`) reached a component root and a descendant selector did not. Rules cascading into components was settled in v0.7 and only half of it worked. The caller's chain is handed in now, and `<style scoped>` still keeps the caller out |
| The same navigation once it was fixed | desktop, window | **Partly. The incoming page animates over the full duration; the departing page is not something you can see leave.** Disputed by the user, who said they only ever saw the arrival, and they were right to. Measured rather than eyeballed afterwards: sampling the heading band shows brightness collapse within ~150ms of the click and then climb back over ~1400ms, which is the arrival alone |
| Does a departing page animate at all? | desktop, purpose-built probe | Yes. **The first probe was a bad test and the user said so**: page B was nearly empty, which controlled away the very thing under suspicion. Rebuilt with both pages equally prominent, overlapping exactly, and coloured into separate channels so each can be measured through the other. The departing page fades smoothly across the full duration, and it still does with a scroller, with `:r-transition` holding `null`, and with the duration coming from a `.stage.slow .page` override. So the mechanism is sound and the router example is doing something else |
| Navigate **more than once** | desktop, window, measured by colour channel | **Found the real bug, and only a sequence could.** The user: *"on the very first routing from home to crew after launching, the cross fade is perfect but any proceeding ones don't"*. Every check before this had navigated once, so the defect sat outside the test. Measured across four navigations: the first faded (255 to 99 over 800ms), and the second, third and fourth hit zero in ~100ms. **A finished track kept `from` at the value it set off from**, and `value_at` answers with `from` once a track is no longer active, so the next transition on that node was handed a stale start. A page that had faded in 0 to 1 was asked to leave and ran 0 to 0. The first navigation worked and hid it, because that page's track came from `Track::settled`, where `from` and `target` agree |
| The same sequence after the fix | desktop, window, five navigations | Passed, and identically each time: leaving 255, ~185 at 400ms, ~105 at 800ms, gone. **Not only route transitions**: anything that animated and then animated back (a hover ending, a class going off) was setting off from the wrong end |
| Where the leave ends | desktop, window, four navigations, plus a harness running the shell's frame order | **Not a bug, and the earlier reading was the measurement's floor.** Recorded above as "removed at ~850ms of a declared 1400ms while around 39% opaque". That sample was taken through a band both pages occupy, so what fell to nothing at ~850ms was the band's contrast, not the departing page: the arrival's brightness was climbing through the same pixels. Driven again, the page being left is plainly readable at 850ms, still visible at 1340ms, and gone by 1880ms, over four navigations in a row. Measured exactly, a harness that calls `advance_swaps`, the animator and `settle_swaps` in the shell's own order puts it at 1.00 on the first frame, 0.50 at 700ms, and 0.0015 on the frame the swap commits, at 1408ms of a 1400ms declaration. The same harness against the tree before `320a9cb` puts it at 0.000 for every frame, so what was being watched was the stale-`from` bug, and nothing outlived its fix |

**Read a measurement's floor before believing what it says.** Sampling a band
that both halves of a crossfade occupy cannot tell a departure from an arrival:
peak brightness there is the greater of the two, so the departing page appears
to end the moment the arriving one passes it. Two of the readings in this table
were taken that way, and one of them was written up as an open bug that had
already been fixed. Give each half its own colour channel, or read the value the
animator wrote rather than the pixel it produced.

This is the fourth time this project has shipped a rule that applied to only
half of what it claimed (`rem` honored by half the box model, a swipe made
unreachable by a drag, decorations drawn outside their transform, and now the
cascade). Every one of them was silent, and every one was found by a person
looking rather than by the suite.

### Recipes (2026-08-19)

Every recipe was driven in the window before its page was written, which is the
point of writing them: three defects came out of three ordinary patterns.

| Case | Hardware | Outcome |
|---|---|---|
| `examples/recipes/message-list.rux`: send, and make a message arrive six times | desktop, window | **Found a bug in `scrollIntoView`.** The list did not follow its newest row and said nothing. The shell chose which scroller to move by asking whose *visible* rectangle held the element, so a row past the bottom belonged to no scroller and the reveal was dropped. Only reveals already a nudge from being visible worked. Matched against the scroller's content now, and the list follows |
| The same list, before the rows were wrapped | desktop, window | **Found an author trap, not a bug.** `query` hands back a path, which is a position among siblings. With the anchor written straight after the `r-for`, every new message pushed it along one, so the captured path named whatever slid into its place and the thread scrolled to the middle. It lands on a real element, just not the one asked for, so nothing reports it. Fixed by wrapping the rows so the anchor's position cannot move |
| Any of the three, first render | desktop, window | **Found a silent half-rule, again.** `align-items` defaults to `flex-start` rather than CSS's `stretch`, so a scroller with no `width: 100%` is as wide as its longest row: it works perfectly and looks broken. All three recipes now say the width out loud |
| `examples/recipes/tab-bar.rux`: tap along the bar, frame caught mid-navigation | desktop, window | Passed. Both pages on screen at once and **overlaid rather than queued**, the outgoing sliding left as the incoming slides in from the right, the bar outside the router unmoved, and `:current` following the route |
| `examples/recipes/modal.rux`: open it, tap the dialog, then tap the scrim | desktop, window | Passed, and **found what the swallow costs**. Tapping the dialog does not dismiss, which is the `@tap="0"` doing its job, but the dialog takes the focus ring and becomes a Tab stop that does nothing. There is no way to say "tappable but not focusable". Filed as an open author note. Tapping the scrim dismisses, and the page behind never moves |
| `position: fixed` on the scrim | desktop, window | **Not honored, and worse than a limit: silent.** `fixed` was mapped straight to `absolute`, so a cover scrolled away with its ancestor and nothing said a word. Chasing it found three more silent answers and a divergence, all fixed the same day; see below |

### `position`, all four values (2026-08-19)

Asked directly whether the limit could be lifted instead of embraced. It was not
a limit, it was four silent wrong answers and a divergence nobody had noticed.

| Case | Hardware | Outcome |
|---|---|---|
| What `position: fixed` actually did | reading the parser | `"absolute" \| "fixed" => Position::Absolute`. Silently absolute, so it scrolled away with its ancestor. `sticky` and `static` fell through to `relative`, so `static` even honored insets, and **so did every typo**: `position: absolut` was a box that quietly stayed where it was |
| Which box an `absolute` one is measured against | headless, `rux-layout` | **Found the divergence, and it was in a page shipped an hour earlier.** Screen (positioned, 600x400) > wrapper (unpositioned, 200x100) > cover with all insets `0` laid the cover out at 200x100. Rux measured against the **parent**, CSS measures against the nearest non-static ancestor. Invisible until then because the *default* was `relative`, so every box was a containing block and the two rules gave the same answer for a direct child. Every example that uses insets already wrote `position: relative` on the box it meant, out of CSS habit, and was being ignored |
| All four values after the fix | desktop, window, `examples/position.rux` | Passed. The cover skips a `static` wrapper and fills the `.frame` that claims it; an `absolute` badge inside a scroller rides the content out of sight; a `fixed` badge stays exactly put through eight wheel notches. `static` ignores its insets and `relative` honors them |
| `sticky` headings over a scrolling list | desktop, window, `examples/position.rux` | **Found a paint-order bug that every geometry test passed.** The heading pinned to the right pixel and the rows scrolled *straight through it*, because a sticky box was painted before its in-flow siblings and so sat under them. A positioned box paints over in-flow content; sticky children are visited last now, which also puts them on top for hit testing |
| Sticky headings written as flat siblings, no box per section | headless | **Found a second sticky bug, and the user's question found it.** Asked whether the hand-over was real or something the example arranged, and testing the answer showed the clamp used the scroller's *visible* box rather than its content box. A heading clamped to a 200px band that is itself sliding drifts instead of sticking: the first heading came back at -220 where it should have been pinned at 0. Only the flat case exposed it, because a heading inside a section is clamped to the section and never touched the wrong box |
| A sticky heading handing over to the next section | desktop, window | Passed. The first heading rides the scroller's top edge, then is pushed off by its own section ending rather than sitting over the next section's rows |
| A `transform` as a containing block | headless | Passed both ways: a transformed wrapper claims an `absolute` child it would otherwise pass over, and claims a `fixed` one that would otherwise reach the window. This is why `position: fixed` stops being fixed inside a transformed parent, in Rux as in a browser |
| The animation examples, which rely on inset-less absolutes | desktop, window | No regression. `:leave-to { position: absolute }` names no inset, so it keeps its static position and stays with its parent rather than travelling to a containing block. The tab-bar recipe's pages still overlay rather than queue |

### Route guards (2026-08-19)

| Case | Hardware | Outcome |
|---|---|---|
| Tap a guarded tab while it is locked, then unlock and tap again | desktop, window, `examples/recipes/tab-bar.rux` | Passed. Locked, the tab redirects to the sign-in page and `:current` stays off the tab that was refused, because the router really is somewhere else. Unlocked, the same tap goes through and the page crosses normally |
| Back and Forward through a shut guard | headless | Passed, and this is the half worth having a test for. A guard written on `navigate` alone protects nothing: Back reaches the same page without passing it, and Back is how anyone leaves a login screen. Leaving a guarded page is not the guard's business and is still allowed |
| A guard that is syntactically fine and blows up when it runs | headless | **Found a fail-open hole, from a question rather than a test.** Asked whether guards not being compiled at load was a problem or a choice; checking properly showed the compile gap was only half of it. `guard="user.is_admin"` with `user` null warned into the overlay **and let the navigation through**, so a broken auth guard admitted everyone and the app looked fine. A failing guard refuses now, the user's call, and it is the one place in Rux where a failing expression has no benign fallback |
| A refused navigation's warning | headless | **Found a gap while testing.** A refused navigation does no rebuild, and the rebuild is what drains the warning sinks, so a circle of redirects raised a warning that nothing would ever read and the screen simply did not change. The refusal path drains them itself now |

### The playground against the v0.7 candidate (2026-08-19)

Driving the site locally while building an app against the v0.7 candidate.

| Case | Hardware | Outcome |
|---|---|---|
| Paste `examples/recipes/message-list.rux` into `/playground/` | desktop, browser, local `zola serve` | **Found a mismatch that is live on the deployed site, not a local artifact.** `Unknown operator: '++'` at line 12. The playground is pinned to the latest *release* tag by `site.yml`; `/recipes/` and `/reference/` describe the **tip**. So a recipe copied from the page it is documented on fails in the tool sitting next to it |
| How the failure reads | desktop, browser | The error is large, red, and says the operator does not exist. The version, `v0.6.1`, and the words "error, showing last good" are small grey text in the opposite corner. Nothing connects the two, so it reads as a broken example rather than an old runtime |
| How much of the recipes section this covers | reading the three files | **All of it.** Every recipe has a `fn` body that writes a signal, which needs v0.7 lexical scoping; `message-list` also uses `++` and `query()`. Fixing the operator alone would not make one of them run. The recipes are not partly ahead of the playground, they are entirely ahead of it |
| Rebuild the bundle from the branch and reload | desktop, browser | Passed. `cargo build -p rux-web --target wasm32-unknown-unknown --profile wasm-release` then `wasm-bindgen --target web --no-typescript --out-dir site/static/wasm …` puts `0.7.0-dev` behind the badge and the recipe runs. `site/static/wasm/` is gitignored, so this is a local override and changes nothing about what deploys |

**Settled the same day, by the user: local builds track the tip, CI builds
track the tag.** `site.yml` had said the playground runs the last release "so it
demonstrates what /learn and /reference describe instead of unreleased work".
That reasoning holds for `/learn`, which tracks releases, and was false for the
other two: `/reference/` is generated from `docs/05-as-built.md`, which
describes the tip, and `/recipes/` tracks the tip by design.

`site/build-playground.sh` is now the one implementation of the build.
`--from-tag` is what CI passes, so the deployed site still shows what a visitor
can install; a developer running it bare gets the tip, so the recipes they are
writing run in the playground beside them. The two modes cannot drift on
anything except the flag, which is the point of there being one script.

Two things the script does that the inline CI step did not: it reads
wasm-bindgen's version out of **the lockfile of the tree being built** (under
`--from-tag` that is the tag's lockfile, not main's, and an older tag can
resolve an older wasm-bindgen), and it confirms the emitted binary actually
carries the version it was asked to build. A wasm-bindgen step that silently
reuses a stale `--out-dir` is otherwise indistinguishable from a successful one,
which is the exact confusion this whole arrangement exists to end.

### "The whole file" was not the whole file (2026-08-19)

Driving the message-list recipe in the playground on the v0.7 bundle. The user's
read was that the output "isn't what a desktop window would give us".

| Case | Hardware | Outcome |
|---|---|---|
| The recipe, as the page offers it, in the playground | desktop, browser | No bubbles, no thread panel, `.who` not blue, composer spread edge to edge. Nothing like the recipe it illustrates |
| **The same source in a desktop window** | desktop, window, `rux.exe` from the branch | **Identical, pixel for pixel.** So the playground is faithful and the renderer is fine; the source is what differs. This is the measurement that turned a suspected wasm-fidelity bug into a documentation bug in one step |
| The repo's `examples/recipes/message-list.rux` in a window | desktop, window | The recipe as intended: bubbles, panel, right-aligned `.mine`, blue `.who`, the reply button |
| Diffing the two sources | reading | The page's fence, headed **"The whole file"**, is **53 lines of a 179-line file**. No `.app` rule, no `.title` / `.lead`, no bubble backgrounds, no reply button. The prose three lines below said so, and nobody reads a caveat under a heading that says "whole" |
| Which other pages do this | reading all of `site/content` | Only this one. `modal` and `tab-bar` show snippets throughout and never claim otherwise, and the three `/learn/` fences are self-contained documents |

**Why it stopped being a nit.** It was a documentation imprecision for as long as
a fence was something you read. It became a defect the day every fence grew a
Copy button and a Try it link: both hand the fence straight to the playground,
so a reader copying "the whole file" gets an unstyled screen that looks exactly
like a broken renderer.

**Fixed**: `site/sync-examples.sh` fills any fence marked
`<!-- FROM: <path> -->` from that file, `--check` fails on drift, and
`gate_docs_synced` runs it. The examples are already under test, so a
hand-copied second version on the page was a copy of tested code that nothing
tested. Same drift this repo has now been bitten by three times: the extension's
void-tag list, the site's grammar copy, and this.

**Method note.** The window capture walked straight into the trap
[[driving-the-window-headlessly]] already records: a `$hwnd` named `$h` collides
with a `-H` height parameter, because PowerShell variable names are
case-insensitive. The window was sized to the handle value and clamped to 65535
tall, and the capture "succeeded".

### Writing a real app against the 0.4.0 extension (2026-08-19)

The user built a WhatsApp-shaped header in their own workspace, which is the
first time the extension has been driven by someone writing Rux rather than by
its own tests. Four findings, none of which any test had an opinion about.

| Case | Outcome |
|---|---|
| Typing a `justify-content` value | The values **were** offered, buried among `script`, `signal`, `slot`, `sticky`, `style`. All 31 snippets were contributed statically through `package.json`, which has no concept of a section, so every one was offered in every section. A working value list read as a broken one |
| A script error's squiggle | Drawn at **line 1 of the file** while the message said "(line 1, position 19)" and the error was on line 26. `rux check --format json` reported `"line": null`: the position existed only as prose inside the sentence, and it was **script-relative** |
| `signal()` with no argument | "Function not found: signal ()" for a function that plainly exists. `rux_phrasing` has translated this into Rux's vocabulary since it was written, and was applied to every *expression* failure and never to the *load* one |
| Completing a name the file declared | Nothing. The vocabulary knew every name the runtime provides and none the author had just written, so the list went quiet exactly where it should have been most useful |

**All four fixed.**

- Snippets are served from the completion provider, filtered by section, and a
  test asserts every one is placed. The `contributes.snippets` entry is gone.
- `ScriptError` carries rhai's position; `extract_imports` now leaves a blank
  line where it strips a `use` so the numbers still line up (it dropped the line
  before, shifting everything below by one); `Document::load_checked` adds
  `Sfc::script_line`, which had existed and never been read by anything. The
  mapping **refuses** to place a position past the end of the document's own
  script, because past that point the compiled text is appended component
  functions and a confident wrong number is worse than none.
- `explain` is applied to load errors, so it reads "there is no function
  `signal` taking 0 arguments" at 12:19.
- The editor scans the document for `let` / `computed` / `fn`, ranks those above
  everything the runtime provides, and offers them in `<script>`, in `{{ … }}`,
  in `:bound` attributes and in handlers. An `r-for` row variable comes with
  them. After a `.`, an element handle from `query()` offers its own members and
  everything else offers the string and array methods.

**An open design question for the user**, not a defect: `signal()` with no
argument is an error. `signal("")` is the fix and the message now says so, but
whether an empty `signal()` should mean an empty value is a call worth making
rather than leaving to whoever hits it next.

**Seen once and not reproduced**: one `cargo test` run reported 1 failure in a
12-test suite, and seven subsequent runs of the same combination were clean.
Not diagnosed. The warning sinks are process-wide and `check_file` already
clears them for exactly that reason, so a parallel-run race is the suspicion and
not more than that.

### The extension never activated (2026-08-20)

Found while the user was driving the 0.4.x extension in their own app. Six
rounds of "the fix does not work" against code that was demonstrably correct
when called directly.

**`activationEvents` was absent from `package.json`, and had been since 0.3.0,
the version published to the Marketplace.** With no activation event VS Code
never calls `activate()`, so completions, hover, diagnostics, formatting and
every command lived behind a function nothing invoked.

**Why it stayed hidden for three versions:** the *declarative* contributions
need no activation. The TextMate grammar coloured every file, and
`contributes.snippets` answered completions from a static JSON list. Together
those look exactly like a working, if thin, extension. The user's first report
this session, "no CSS completions, just `script`/`signal`/`slot`/`sticky`", was
that static snippet list being the **only** thing answering. Removing the static
snippets in favour of a section-aware provider took even that away, which is why
the symptom got worse right after a fix that was correct.

**The lesson is about the evidence, not the bug.** Every check that was run
(unit tests, driving the provider through a stand-in for the VS Code API,
inspecting the installed files on disk) tested code that was never reached. The
one check that would have caught it was asking whether `activate()` ran at all.
A provider verified in isolation says nothing about whether the editor calls it.

Also fixed in the same pass, all found by the user:

| Finding | Fix |
|---|---|
| A dot on a value of unknown type offered `charAt`, `map`, `join`. `let handle = setInterval(2000) { … }` is a timer handle | The receiver's kind is inferred from its declaration, and **unknown offers nothing**. Guessing endorses calls that cannot work, the same failure as offering an unhonored CSS property |
| An older `rux` on PATH silently stripped capabilities the extension shipped with | `current()` was `live \|\| baked`, all or nothing. It merges per field now, so a binary built before a feature cannot remove it |
| `computed` was not colourable as a keyword | It sat in the same grammar rule as `signal(` and `query(`, which ends in a `(?=\s*\()` lookahead. A declaration has no parenthesis. `effect { … }` had it too |
| A template literal's text and its `${…}` looked identical | Backtick strings were not strings at all in the grammar. Now a string, with the holes highlighted as code |
| CSS property help said only "honored by the runtime" | All 97 describe what they do, with a worked example, gated so none can be added undocumented |
| No selector completion in `<style>` | `.` and `#` offer what the template actually uses; a bare word offers element tags |
| `use` and selectors gave no hover | Both answer now, and a selector says when **nothing in the template has it**, which is the silent dead-rule case |

**Method note, recorded because it cost the most.** Editing JavaScript through a
shell heredoc turned `` in a regex into a literal backspace (U+0008) three
separate times. The file parsed, the regex compiled, and it matched nothing.
`editors/vscode/test/sources.test.js` fails on any stray control character now.

### Three extension symptoms still open at 0.4.8 (2026-08-20)

Left open deliberately rather than closed on an assumption. The user reports,
after a confirmed 0.4.8 install: component tags still coloured as elements,
`length` still showing the `query()` text, and no hover on a declared variable.

**None of the three reproduces here.** Driven through the registered providers
against the user's own file, `search_item` hovers as a signal holding an array,
`length` reads from the value methods, and the grammar scopes `<side-panel>` as
a component and `<view>` as an element.

**The clue worth starting from:** the component colour is pure TextMate grammar.
It needs no activation, no binary, and no provider. A grammar change failing to
land while a behavioural one apparently lands says the editor is not loading the
artifact that was installed, and points away from the features entirely.

Ruled out along the way, each having been a genuine cause earlier:
`activationEvents` absent since 0.3.0; a same-version reinstall not replacing a
running extension; an uninstall leaving its directory behind; and a stale `rux`
on PATH overriding the extension's vocabulary per field.

**What this cost, and why:** more than six rounds of "the fix does not work"
against fixes that were real. Every verification ran against the working tree or
an isolated provider call, and neither is what the editor loads. No evidence was
ever collected from the user's side until a diagnostic command was written, far
too late. `scripts/dev-install.sh` now rebuilds the binary, regenerates the
vocabulary, bumps the version, wipes the old install and reinstalls in one step,
and `--check` reports whether the four moving parts agree.

### The three extension symptoms, all closed (2026-08-20)

The first of the three above is closed, and the answer rules out the theory the
entry above it was built on.

The grammar had been scoping component tags as `entity.name.tag.component.rux`
since 0.4.8, and that is a correct, distinct TextMate scope. It was reaching the
editor the whole time. **A theme resolves a scope through its prefixes**, and no
stock theme has ever heard of `.component`, so every one of them matched the
`entity.name.tag` rule underneath and painted `<header/>` exactly the colour of
`<screen>`. In Abyss, the theme in use, both came out `#225588`.

So the artifact was loading. The distinction existed in the grammar file, in the
crate's scope table, and on the website. It existed nowhere on screen, in the
one place it had been asked for.

Components are now scoped `support.class.component.rux`, which is what Vue and
Svelte use and what themes colour on its own.

**Why every test passed through this.** `rux-highlight` resolves a scope by
longest matching prefix in its own table, where `entity.name.tag.component` duly
beat `entity.name.tag`. Rux's renderer and a VS Code theme resolve the same
scope by opposite rules, so the crate's tests could not have caught it and the
site was genuinely right the whole time. There is now a test that reads the
grammar directly and refuses a component scope that begins with the element
scope, whatever either happens to be.

**The other two, and they were one bug.** No hover on a declared variable and no
completion of one had the same cause, found by sweeping hover across every
offset of the user's real files rather than sampling a few: `declarations()`
returned nothing at all on either file.

The three declaration patterns in `locals.js` are anchored with `$`. In
JavaScript, `$` without the `m` flag matches at the end of the string or before
a final newline, and never before a carriage return; `.` does not match one
either, so the lazy group in the `let` pattern could not step over it to reach
the anchor. The section body was split on the newline alone, so every line of a
CRLF file arrived with a carriage return still on it and **not one declaration
in the file matched**. Completion offered only the globals, hover answered
nothing on a name the author had just typed, and no error was raised anywhere.
`.rux` files on Windows are CRLF, which is to say this was the normal case and
not an edge of it.

The outline kept working throughout, and that was the tell nobody read: it scans
with `/m` and no `$`, so it was the one feature the carriage return could not
reach.

**Why the whole suite passed.** Every fixture in it was written in a JS string
literal with `
`. A fixture set that only spells documents one way cannot test
the way the users' documents are actually spelled. `test/line-endings.test.js`
now runs declarations, inference, completion, hover and loop scoping over the
same document in both endings, and asserts the two agree; six of its cases fail
without the fix.

**And the verification was worse than the bug.** This session reported the two
as not reproducing, on the strength of a harness run that normalised the endings
away: a string replace meant to disable that normalisation silently did not
match, the output looked the same as the run before it, and it was read as
proof. An unasserted edit to a test harness is not evidence. The instruction is
now: reproduce from the user's file bytes, and assert that the bytes under test
are the bytes on disk.

**A second lying instrument, found on the way.** `dev-install.sh --check` reported
0.4.8 installed while VS Code was running 0.4.9. It listed the extensions
directory and took the first entry, and an install leaves the previous version's
directory behind. It now reads VS Code's own `extensions.json`, and names the
leftovers rather than being fooled by them.

## v0.7.1

### The unhonored-property message, split three ways (2026-08-25)

Driven with `rux check` on one file carrying all three cases at once, which is
the only way to see that they now read as three different problems.

| Case | Hardware | Outcome |
|---|---|---|
| `outline: 1px solid red`, real CSS Rux has not built | desktop, `rux check` | Passed: "real CSS that Rux does not honor yet", and it promises nothing more |
| `paddding: 8px`, a typo | desktop, `rux check` | Passed: "is not a CSS property Rux knows", and it offered `padding` |
| `colour: #fff`, the other spelling | desktop, `rux check` | Passed: offered `color`. Worth having, since it is the mistake an author makes once a week |
| `florble: 3`, invented | desktop, `rux check` | Passed: reported unknown and suggested nothing, rather than reaching for the nearest unrelated name |
| All five in one file | desktop, `rux check` | Passed: five warnings, each on its own line number |

**Found while writing the reference for it:** the first chapter of `/learn` told
the reader to add `line-height: 2` and watch the terminal warn. `line-height`
has been honored since v0.5, so the demonstration printed nothing at all and had
been wrong through two releases. Nobody drove the tutorial's own instruction.

### Broken sections, argument counts, and percentages (2026-09-15)

| Case | Hardware | Outcome |
|---|---|---|
| `<template>` opened, never closed | desktop, `rux check` | Passed: "opened here and never closed", at 1:1. Said "missing <template> section" before, with the author looking straight at the tag |
| A file with only a `<style>` | desktop, `rux check` | Passed: genuinely missing, and says what a template is for |
| `<template` with no `>` anywhere | desktop, `rux check` | Passed: "never finished: no `>` after it" |
| `<style>` opened, never closed | desktop, `rux check` | Passed: an error at line 4. Silently meant "this file has no styles" before, which looks exactly like CSS that does not work |
| `two(1)` and `two(1,2,3)` where `fn two(a, b)` | desktop, `rux check` | Passed: names the count given and the count wanted |
| `none(5)` where `fn none()` | desktop, `rux check` | Passed |
| `two(1, 2)` and `none()` | desktop, `rux check` | Passed by staying silent |
| `bump_it(2)` in a component, `fn bump_it` in its parent | desktop, `rux check` | **Whole app: silent** (correct, `fn`s are shared). **Component alone: a warning, not an error** (correct, its parent may define it) |
| `padding: 10%`, `margin: 10%`, `gap: 5%`, `border-radius: 50%` | desktop, `rux check` | Passed: each says it is ignored and why. **All four were silently dropped before** |
| `width: 50%` | desktop, `rux check` | Passed by staying silent: layout resolves it, so it works |
| All 47 files in `examples/` | desktop, `rux check` | Clean |

**The percentage report was four properties, not one.** `border-radius: 50%` was
reported; `padding`, `margin` and `gap` had the same defect and nobody had tried
them. The cause is two functions in one file disagreeing about what a length is:
the interpreter reads these with `parse_px`, which has no percentage, while
`warn_unparseable_lengths` validated with `parse_len`, which does. So the value
was thrown away and then pronounced fine **by the warning added to stop values
being thrown away in silence**.

**Still not driven in the window**: whether a radius clamped by a hug-sized
button's own text is the whole of the other half of that report. It is correct
behaviour by the CSS rule, and the author note stays open until someone looks.

### Severity, unknown events, and which file (2026-09-15)

| Case | Hardware | Outcome |
|---|---|---|
| `{{ nope }}` in a page | desktop, `rux check` | Passed: **error**, exit 1. Was a warning, exit 0 |
| `{{ label }}` in a component checked on its own | desktop, `rux check` | Passed by staying a **warning**: props are not declared, so it cannot be told from a typo |
| `@class="big"` on a `<view>` | desktop, `rux check` | Passed: error, listing the six events that exist |
| `@sent="x"` on a component tag | desktop, `rux check` | Passed by staying silent: that is a listener for an emitted event |
| `r-else=""` | desktop, `rux check` | Passed: error. Needed `Attr::has_value`, since the value is empty either way |
| `r-else` on its own | desktop, `rux check` | Passed by staying silent |
| A warning raised inside an imported component | desktop, `rux check` | Passed: names `components/badge.rux:3`, not `app.rux:3`. It reported the **importer's** name with the **component's** line until this landed |
| All 47 files in `examples/` | desktop, `rux check` | **Found a real bug**, see below, then clean |

**Two live bugs found by the checks on their first run over the corpus, which is
the argument for both of them:**

1. **`examples/recipes/message-list.rux` carried `@submit="send()"` on its
   `<input>`.** An `<input>` raises no events of its own, so pressing Enter had
   never once sent a message. The send button beside it works, which is what
   kept it hidden through every release the recipe has shipped in.
2. **`rux new` scaffolded a project that failed its own `rux check`.** The
   scaffolded `components/task.rux` reads two props and declares nothing, so
   making undefined names an error everywhere turned the tool's own output into
   two errors. That is what produced the page/fragment rule, and it is the
   strongest argument on record for giving props a declaration.

**Also worth recording as a near miss.** Adding line numbers to template
warnings the day before had made the multi-file case *more* dangerous, not less:
warnings from a component carried its line number and the importing document's
name, so they pointed confidently at an innocent line of the wrong file. It was
found by asking what happens with an imported template, not by any test.

### Where a template warning points (2026-09-15)

Driven with `rux check --format json`, which is what the editor reads, against
a file whose line numbers were chosen to be awkward.

| Case | Hardware | Outcome |
|---|---|---|
| `{{ nope }}` on its own line | desktop, `rux check` | Passed: the text run's line. Was unplaced, so it landed on line 1 |
| `@tap` three lines below its `<button` | desktop, `rux check` | Passed: the attribute's line, not the tag's |
| `:class` two lines below its `<view` | desktop, `rux check` | Passed: the attribute's line |
| `r-if` on a child | desktop, `rux check` | Passed: the directive's line. Read by the *parent's* loop, so it reported the parent's line until it was placed |
| `r-for` on a child | desktop, `rux check` | Passed, same shape |
| `{{ }}` inside an `r-for` row | desktop, `rux check` | Passed: the row's text line, once, not once per item |
| A document opening with `<script>` and `<style>`, template starting on line 9 | desktop, `rux check` | Passed: reported line 11, the file's line, not the template section's line 3 |
| All 47 files in `examples/` | desktop, `rux check` | Passed, still no warnings at all |

**The old behaviour is worth naming precisely:** every template warning arrived
with no line, so every consumer fell back to the top of the file. That put the
squiggle on the `<` of `<template>`, which is the one place in a document where
nothing is ever wrong.

### Calls that can never resolve (2026-09-15)

Driven with `rux check` on files carrying each case, and the silent half matters
more than the loud half: the whole value of this check is that it is worth
reading.

| Case | Hardware | Outcome |
|---|---|---|
| `@tap="alert(1)"` | desktop, `rux check` | Passed: names the call and says it does not exist. Silent before |
| `@tap="searching.frobnicate()"` | desktop, `rux check` | Passed |
| `@tap="searching.set(true)"` | desktop, `rux check` | Passed: named as the pre-v0.3 signal API, with the assignment that replaced it. **Not** reported as a missing function, because `set` is registered for arrays and maps and saying otherwise would be false |
| `@tap="n = searching.get()"` | desktop, `rux check` | Passed, same shape |
| `@tap="count.update(...)"` | desktop, `rux check` | Passed, caught by name: `update` is registered nowhere |
| `@tap="tasks.set(0, &quot;x&quot;)"` on an array signal | desktop, `rux check` | **Passed by staying silent.** This is the registered two-argument `set` and it works |
| `@tap="tasks.push(&quot;x&quot;)"`, `count += tasks.len()`, `bump()` | desktop, `rux check` | Passed by staying silent |
| `fn helper() { alert("x") }`, never called | desktop, `rux check` | Passed: a `fn` nobody calls is the quietest place a typo can sit |
| `fn bump() { helper() }` with `helper` declared **below** it | desktop, `rux check` | Passed by staying silent: that resolves at run time, so warning would be wrong |
| **All 47 files in `examples/`** | desktop, `rux check` | **Passed with no new warnings**, which is the false-positive measurement this check lives or dies by |
| 300 handlers in one document | desktop, debug build | 0.37s end to end, so no caching was added for a cost that is not there |

**The `.set()` case is not a typo an author invented.** `docs/02-spec.md` taught
`count.get()` / `.set()` / `.update()`, and that file was billed as the reference
until 2026-08-25. Someone who read the docs and wrote it got a handler that did
nothing and no reason why.

### The `r-for` tuple form (2026-08-25)

| Case | Hardware | Outcome |
|---|---|---|
| `r-for="(pot, index) in pots"` | desktop, `rux check` | Passed: says the form is unsupported and names `pot` and `index` as the two things that do not exist because of it. Before this it only said `index` was undefined and advised declaring it as a signal |
| The same file's follow-on warnings | desktop, `rux check` | Passed: the two undefined-name warnings still appear and now read as consequences of the first, rather than as the whole story |
| `r-for="pot in pots"`, the ordinary form | desktop, `rux check` | Passed: silent, which is the half that would turn the fix into noise if it were wrong |

**The spec was where the tuple form came from.** `docs/02-spec.md` said `r-for`
"supports an index form" and used `:key` in its example, neither of which was
ever built. An author who reads the reference and writes what it says is not
making a mistake. Both lines are corrected.

### The document's own interval, beside a component (2026-09-15)

Found while walking the v0.7.0 release post claim by claim, not by any test.

| Case | Hardware | Outcome |
|---|---|---|
| Document `mounted` starts `setInterval`, a component with a `mounted` hook is on the first build, the component is then dropped | desktop, `rux run` | **Failed before the fix.** The document's interval stopped, the window went to sleep at zero CPU, and the screen froze with the last frame on it. No error, no warning, no panic |
| The same, through a `<router>`: the landing route's view declares `mounted`, then navigate away | desktop, `rux run` | **Failed before the fix**, and this is the shape an author meets first. The router rendered nothing and the app stopped responding to its own clock |
| The same component declaring only `unmounted` | desktop, `rux run` | Passed: the trigger is a `mounted` hook, because that is what the mounts pass drains the queue for |
| The component mounting *later*, after the interval already existed | desktop, `rux run` | Passed, and this is what made the bug look intermittent |
| A component's own interval, started in its `mounted` | desktop, `rux run` | Passed both before and after: it still dies with the instance, which is the half a fix here could easily have broken |

**The cause was attribution, not pruning.** Timer requests queue in one place for
the whole document. `settle_lifecycle` attributes whatever is pending to the
instance that just mounted, and on the first build it ran *before* the document's
own request was drained, so the document's clock was handed to the first
component on screen and pruned with it. The drain moved to directly after
`mounted` runs.

**The frozen app reads as a crash and is not one.** The process sat at zero CPU,
`Responding=True`, with the window still painting its last frame. Nothing was
spinning and nothing had panicked: the runtime had simply stopped asking the
event loop to wake it. Anything that looks like a hang here is worth measuring
before it is debugged as one.

### How a `<route>` names its view (2026-09-15)

Found while walking the v0.7.0 release post claim by claim: the probe app for
the guard claims would not load, and the reason it gave was one the file had
already done.

| Case | Hardware | Outcome |
|---|---|---|
| `view="page_a"` with `use components::page_a;` present | desktop, `rux check` | **Failed before the fix.** Said "which is not imported; add `use components::page_a;` to the script", which is the line sitting two lines below it. Doing what the message says gets the same message back |
| `view="page-a"` with nothing imported | desktop, `rux check` | **Failed before the fix.** Suggested `use components::page-a;`. Pasting it turns the warning into a hard error looking for `page-a.rux`, a filename no convention here produces |
| `view="page-a"` with `use components::page_a;` | desktop, `rux check` | Passed, silent. The control, and the spelling that works |

**Two spellings for one component is the trap, and it is real rather than
avoidable.** A view is named the way its tag is, in kebab, and the `use` that
brings it in names the file, in snake. Both messages now say which spelling the
place they are complaining about wants, and the import they suggest is one that
parses.

### `query()` against the root (2026-09-15)

From the claim walk: the post says a handler can read the screen, and the
reference says `query()` "is the stylesheet's own matcher". It was not, at
exactly one node.

| Case | Hardware | Outcome |
|---|---|---|
| `query(".app .row")` with `.app` on the `<screen>` root | desktop, `rux run` | **Failed before the fix.** Empty, while the identical selector in the stylesheet painted the row red. Two answers about one document |
| `query(".app > .wrap")`, `query("screen > .wrap")` | desktop, `rux run` | **Failed before the fix**, same cause |
| `query(".wrap > .row")`, `query(".row > .t")`, `view > text` | desktop, `rux run` | Passed all along: `>` works, which is what made the bug look like something subtler than it was |
| `query(".row + .row")`, `query(".row ~ .row")` | desktop, `rux run` | Passed all along |
| `query(".app")`, `query("screen")` | desktop, `rux run` | Passed all along: the root was always **findable**, just never an **ancestor** |

**The root's path is empty, and the ancestor chain was rebuilt from depth 1.**
So the one node an author is most likely to anchor a selector at was the one
node that could never appear above anything. `query(".app")` returning 1 while
`query(".app .row")` returned 0 is the tell, and it is why this reads as a
selector-support gap rather than an off-by-one.

### Reaching a component in a parent directory (2026-09-15)

Reported by the user as the thing that catches them out most often, with a
screenshot: `pages/home.rux` in a project whose components live at the root.

| Case | Hardware | Outcome |
|---|---|---|
| `use components::task;` in `pages/home.rux`, component at `components/task.rux` | desktop, `rux check` + `rux run` | **Failed before the fix**, and the only way out was a second copy of the component beside the page. Now resolves from the project root, and the page renders both rows in the window |
| The same import with a component **also** at `pages/components/task.rux` | desktop, `rux check` | Passed: the near copy wins. This is the half that had to keep working, or a document that resolves today would quietly start meaning a different file |
| The same layout with no `app.rux` or `index.rux` anywhere above | desktop, `rux check` | Passed by still failing: nothing marks the top of a project, so there is no root and only the relative form applies |
| `use components::nope;`, nowhere at all | desktop, `rux check --format json` | Passed: `"line": 6`, and the message names both directories it looked in. It used to be a bare OS error with `"line": null` |
| `use components::;`, half typed after a completion | desktop, `rux check` | Passed: "this `use` names no component: a path segment is empty". It used to report `reading component .../components/.rux: The system cannot find the path specified`, which describes a path the author never wrote and blames the disk |

**The squiggle was the visible half.** Every one of these errors came back with
no position, so VS Code drew it on line 1 and pointed at `<template>` for a
mistake on the last line of `<script>`. `LoadError::at_line` places them now,
and the import carries the line it was written on.

### A template with more than one root (2026-09-15)

Reported as "`rux run` too doesn't give me the expected UI", against a project
whose `pages/home.rux` was written as four siblings.

| Case | Hardware | Outcome |
|---|---|---|
| A component with three root elements | desktop, `rux run` | **Failed before the fix, in silence.** Only the first root drew. No warning, no overlay, nothing on stderr, and `rux check` clean |
| The reported project: four roots, the first an `r-if` over an empty list | desktop, `rux run` | **Failed worse.** The first root was the one that rendered, and its condition was false, so the page rendered **nothing at all** and the window showed only the title from `app.rux` |
| The same, after the fix | desktop, `rux check` | Passed: names the file, the line of the second root, how many there are, the tag that starts the dropped run, and to wrap them in a `<view>` |
| The error raised through an import | desktop, `rux check app.rux` | Passed: reported against `pages/home.rux`, the file that is actually wrong, not the importer |
| Every `.rux` in the repo | desktop | Passed: **zero** multi-root templates, so making this an error breaks nothing that exists |

**The rule was real and written down nowhere a reader would look.**
`docs/02-spec.md` says a template "must contain exactly one root element", and
that file was reframed in this same patch line as design history, checked
against nothing. The reference said nothing at all. So the runtime enforced a
rule by dropping markup, and the only document stating it was the one that
announces it does not describe the runtime.

### `r-if` riding on `r-for` (2026-09-15)

Found while writing a routing example to answer a question, which is its own
small lesson: the example was wrong and the runtime said nothing.

| Case | Hardware | Outcome |
|---|---|---|
| `<text r-for="n in nums" r-if="n > 2">` over `[1, 2, 3, 4]` | desktop, `rux run` | **Failed before the fix, in silence.** All four rows rendered. The loop expands the element and the condition is never read, so the filter does nothing and nothing says so |
| The same after the fix | desktop, `rux check` | Passed: names the directive, says the condition is never read, and gives both ways out (filter with a `computed`, or move it to a child) |
| All 47 files under `examples/` | desktop, `rux check` | Passed with no new warnings, which is the false-positive measurement this check lives or dies by |

**Reported rather than honored, deliberately.** Which of the two should win is a
real design question, and Vue has answered it both ways across two major
versions. Quietly picking an answer here would change what existing documents
render, which is not a patch's business.

### Four things a first router app ran into (2026-09-15)

Reported from a tasker app written in the editor: a screenshot of a squiggle
under `<input>`, one of `Ctrl+/` writing `//` into a template, and the question
of why `view="new_task"` was accepted when nothing imported it.

| Case | Hardware | Outcome |
|---|---|---|
| `<view><input type="text"></view>` | desktop, VS Code + `rux check` | **Failed before the fix.** Parse error, and it named the wrong tag: "mismatched closing tag: expected `</input>`, found `</view>`", against a file whose only mistake was being written the way HTML is |
| The same after the fix | desktop, `rux check` | Passed: the void tags close themselves, and `<input></input>` now says "`<input>` holds nothing, so it has no closing tag" rather than blaming the enclosing element |
| `Ctrl+/` in `<template>` | desktop, VS Code | **Failed before the fix, in silence.** Wrote `// <view>`, which is not a comment in markup. In `<style>` it wrote `//`, which is not a comment in CSS either and is dropped by the parser without a word, so a "commented out" rule stayed in force |
| `Ctrl+/` in each section after the fix | desktop, VS Code | Passed: `<!-- -->` in the template and between sections, `/* */` in the style, `//` in the script |
| `<route path="/new" view="new_task" />` with no `use` for it | desktop, `rux check` | **Failed before the fix.** Exited 0. The route was not the one being rendered, and only the matched route's view was ever resolved, so the broken page waited for the first navigation to it |
| The same after the fix | desktop, `rux check` | Passed: an **error** on the `view=`'s own line, said once rather than twice for the route you happen to be standing on |
| A `to="/typo"` beside a `to="/new"` and a `to="/task/7"` | desktop, `rux check` | Passed: only the typo reported, against `pages/home.rux` and its own line, with the `:id` route matching the concrete path |
| `view="new_task"` beside its own `use pages::new_task;` | desktop, VS Code | **Failed before the fix, by design.** Accepted the name only in kebab, and told the author to write the other spelling of a name they had already given correctly. Reported as "why am I forced to write new_task as new-task in view=?" |
| The same after the fix, both spellings, plus `<new_task />` and `<new-task />` | desktop, `rux check` | Passed: either spelling resolves in the template, both file under the one canonical name, and `netask` is still an error |
| The completion list, against a `new-task.rux` | desktop, VS Code | **Failed before the fix.** Offered the stem verbatim, so it wrote `use new-task;`. That resolves only because `use` lines are lifted out before rhai sees them; one line further down the same text is `new` minus `task`. Reported as "would rust agree with having `-` in any naming" |
| The same after the fix | desktop, VS Code + `rux check` | Passed: the list inserts `new_task`, `use new_task;` finds `new-task.rux`, and a hyphenated path still resolves but says it reads as subtraction |
| All 47 files under `examples/` | desktop, `rux check` | Passed with no new findings. The dead-link check found two at first, both in files that link to `/nowhere` **on purpose** to demonstrate `<route fallback>`; running it through the router's own matcher rather than a flattened list of patterns is what fixed that |

**Three of the four were silent, and the fourth pointed at the wrong line.**
That is the shape worth noticing: none of them was a missing feature. The
information existed in every case (the void list was already in the formatter,
the section boundaries were already in the editor's scanner, the imports were
already in the script), and nothing was asking it at the moment it mattered.

### A component could not use a component (2026-09-15)

Found while testing the fix above, on a copy of the user's own project. Not
reported by them: their task list was empty, so the symptom read as "no tasks
yet" rather than as a bug.

| Case | Hardware | Outcome |
|---|---|---|
| `components/task.rux` deliberately broken, `app.rux` importing only the pages | desktop, `rux check` | **Failed before the fix, in total silence.** Exit 0. The file was never parsed: `home.rux` imported it and a component's `use` lines were thrown away, so `<task>` matched nothing and expanded to nothing |
| The same, with `use components::task;` added to `app.rux` | desktop, `rux check` | The breakage appears at once, which is what isolated the cause: the component is only ever loaded through the **document's** imports |
| `<definitely-not-an-element />` | desktop, `rux check` | **Failed before the fix.** Reported nowhere. This is the silence that hid the one above: a tag was the only name in a template with no way to fail |
| Both, after the fix | desktop, `rux check` | Passed: a component's imports are followed, and a tag naming nothing is an error that lists Rux's own elements |
| Two pages, each importing a different `task.rux`, each writing `<task>` | desktop, `rux check` + render | Passed: each renders its own. Under the old flat map the second import replaced the first and one page rendered the other's component |
| A tag the *document* imports, written inside a component that does not | desktop, `rux check` | Passed: reported. A namespace that leaks is not a namespace |
| Two files importing each other | desktop, `rux check` | Passed: loads and renders. A worklist, so a cycle is a map lookup rather than a stack overflow |
| A nested route (`/crew/:id` inside `/crew`) | desktop, `cargo test` | **Caught by the existing suite, not by hand.** Making tags per-file broke it: a route's `view` is named in the file that wrote the `<router>`, and the `<router-view />` placing it is several components deep. Four router tests failed in one run and named the cause |
| All 47 files under `examples/`, plus all 21 components checked individually | desktop, `rux check` | Passed with no new findings, which is the false-positive measurement the unknown-tag error lives or dies by |

**The silence was load-bearing.** Three separate defects sat on top of one
missing diagnostic. Nothing reported an unknown tag, so a tag that resolved to
nothing looked exactly like a tag that resolved to an empty component, which
looked exactly like an empty list. The fix that matters most here is the
smallest one.

### An input that could not be typed into, and a border that was not drawn (2026-09-15)

Reported together, from one file: *"I have an issue with my input elements. They
are uninteractive. Even the css isn't being applied."* Two unrelated defects,
both silent, and each one made the other harder to see.

| Case | Hardware | Outcome |
|---|---|---|
| `<input placeholder="Task title" />`, no `r-model` | desktop, `rux run` | **Failed before the fix, in silence.** The box paints and the placeholder renders, and a tap reaches nothing: the layout makes a focus region only for an input carrying a model, so there is no caret, no keystroke and no value |
| The same, after the fix | desktop, `rux check` | Passed: an error naming the line and what to write |
| `input { border-bottom: 0.1rem #00f solid; }` | desktop, `rux run` | **Failed before the fix.** Nothing drawn. The cascade computed `bottom: 1.6`, and paint read `border.top` |
| `border: 6px solid` (uniform), as the control | desktop, `rux run` | Drawn correctly, which is what isolated the cause: only the uniform case ever worked |
| `border-top: 6px solid` | desktop, `rux run` | **Failed the other way**: drawn on all four sides |
| All three after the fix | desktop, `rux run` + screenshot | Passed: bottom-only, four-sided, top-only, each as written |
| All 47 files under `examples/` | desktop, `rux check` | Passed with no new findings. Every example binds its inputs, and none of them sets an uneven border |

**The cascade was never the problem, which is why it looked like one.** A probe
printing the computed style showed `border-bottom: 1.6` sitting on the node
exactly as written, so "the CSS is not applied" was false and the real fault was
one layer further down, where three of the four sides were dropped on the way
into `PaintRect`. Reading the computed style is not the same as looking at the
window, and this is the case that says so.

### An input inside a component took no text

Reported as "my inputs do not receive values", against `pages/new-task.rux` in
the user's own tasker app: the first keystroke seemed to register as a space and
nothing after it arrived at all. A routed `view=` is a component instance, and
that turned out to be the whole of it.

| Case | Where | Result |
|---|---|---|
| `<input r-model>` on a page (`<screen>` root), as the control | desktop, `rux run` + SendKeys | Passed, before and after. The signal updated on every keystroke |
| `<input r-model>` inside a component | desktop, `rux run` + SendKeys | **Failed before the fix.** The caret painted in the field, three keys went in, nothing was entered. One error on stderr, printed once rather than per keystroke |
| The same, after the fix | desktop, `rux run` + SendKeys + screenshot | Passed: `Hello` typed, shown in the field, and the component's own signal reads it back |
| The user's `pages/new-task.rux`, through the router | desktop, `rux run --route /new` + SendKeys | Passed after the fix: `Buy milk` typed into the field that had taken nothing |
| Two instances of one component | `cargo test` | **Failed before the fix**, and differently: writing one changed what the other read, because the captured build scope was matched on `(model, row)` only |
| `<input r-model>` bound to a **prop** | `cargo test` | Passed: the edit is dropped rather than half-kept, the same rule handlers follow |
| All 47 files under `examples/` | desktop, `rux check` | Passed with no new findings |

**Two things were being driven for the first time here.** No `r-model` test in
the runtime had ever used anything but a `<screen>` root, so the component case
had no coverage at all; and typing had never been driven headlessly. Injected
clicks still do not reach the window, but **`SendKeys` does**, which with a
`mounted` hook calling `focus()` is a complete typing harness.

**The one-line cause sat under the plumbing.** `rux-style` builds an `<input>`
in a branch of its own, and that branch never set `node.instance`, though the
general element branch always had. Every input reported "no instance", so
nothing downstream could have known whose state its model named.

### A name inside a `fn` body that nothing declares

Found in the user's own `pages/new-task.rux` while chasing the input bug: `fn
addUser() { Have }` passed `rux check` clean, as a page as well as a skipped
component. The undefined-name check runs when an expression is *evaluated*, and
a `fn` nobody has called yet is never evaluated.

| Case | Where | Result |
|---|---|---|
| `fn add() { Have }` | desktop, `rux check` | **Failed before the fix**: "no problems found". Now a warning naming `Have` |
| The user's own `pages/new-task.rux` | desktop, `rux check <file>` | Passed after the fix: the same warning, against the file the `fn` is actually in |
| A `fn` reading a **local of the function that called it** | desktop, `rux run` + `print` | Legal, and driven to be sure: `outer` declares `helper_local = 42`, `inner` reads it, the signal ends at 42. Must stay silent, and does |
| A `fn` reading a **handler's** local | `cargo test` | Silent: a handler is a caller like any other |
| A `fn` reading an `r-for` **row variable** | `cargo test` | Silent: the row is in scope for anything the row's handler calls |
| A component's `fn`, while checking the document | desktop, `rux check` | Silent, deliberately: the component's functions ride in the same compiled text, and the warning would carry the document's name against another file's line |
| All 47 files under `examples/`, and each of the 21 components alone | desktop, `rux check` | Passed with no new findings, which is the false-positive measure |

**The obvious check would have been wrong**, and that is the finding worth
keeping. Divergence 4 in the rhai fork makes a call run in the scope it was
written in, so a `fn` sees its caller's locals. Checking a body against its own
parameters and `let`s would report the single most useful thing the fork exists
to allow. The question the check actually asks is the weaker, answerable one:
**is this name declared anywhere at all?** A name that is no signal, no
parameter, no `let` and no loop variable anywhere in the document cannot be in
scope under any caller, because scope is made of declarations and there is no
declaration of it to be in.

It is an **error**, decided by the user while looking at the squiggle: a name
declared nowhere cannot resolve under any caller, and calling it a caution let
`rux check` exit 0 on a document that cannot work. It carries the line the name
is read on; reported without one it was drawn at the top of the file, pointing
at `<template>` for a mistake in `<script>`.

## v0.8

### The operating system's colour scheme, and a box that would not hide (2026-09-19)

`prefers-color-scheme` was wired to the window and driven by flipping Windows
between light and dark while the app was running. The probe was a single box,
red with no query and green under `@media (prefers-color-scheme: dark)`, with a
`LIGHT` and a `DARK` label switched by `display: none`. Colour rather than
timing, so a screenshot answers the question on its own.

| Case | Where | Result |
|---|---|---|
| Machine in dark mode, app launched | desktop, `rux run` | Green, `DARK`. The startup read is right |
| Flipped to light with the app running | desktop, screenshot | Red, `LIGHT`, within a second. `WindowEvent::ThemeChanged` arrives and the environment is rebuilt |
| Flipped back to dark | desktop, screenshot | Green again. It is not a one-way switch |
| `display: none` on a `<text>`, no query involved | desktop, `rux run` | **Failed**: both labels drawn, one on top of the other |

**The probe found a defect that had nothing to do with the feature.**
`display: none` reached taffy, which correctly gave the box no size and no
layout slot, and then the node was painted anyway. On a container that is
invisible, because a zero-sized box with a background paints nothing anyone can
see, which is why this survived every example in the repo. On a `<text>` it is
not: glyphs are drawn from the node's origin whether or not it has a box, so a
hidden label drew its words at its parent's origin, over whatever was really
there. Both labels of the probe rendered as one unreadable overlap.

The fix takes the same road as `r-show="false"`, which already meant "paints
nothing, hit-tests as nothing, and takes its subtree with it". The only
difference between the two, whether a layout slot is reserved, was already
settled correctly one step earlier.

**The harness lied once, and the tell was an off-by-one.** Flipping the theme
by writing the registry and broadcasting `WM_SETTINGCHANGE` by hand reported the
*previous* answer every time: dark at start, still dark after a flip to light,
light after a flip back to dark. Nothing was stale in the runtime. winit asks
uxtheme's `ShouldAppsUseDarkMode`, which caches per process and refreshes when
uxtheme itself handles that broadcast, and a synthetic broadcast can reach the
window before the cache has caught up. Sending it twice, a second apart, gives
the right answer every time. A value that trails one step behind the truth is a
cache that has not been told, not a wire that is not connected.

**Not yet driven:** the flip made through the Settings app by hand rather than
by a synthetic broadcast, and reduced motion, `rux build` and the source
provider from the session before this one.

### The `<screen>` correction, driven both halves (2026-09-19)

Two things were separated: what `<screen>` lays out, and what decides whether a
file is a page. They had been the same line of code.

| Case | Where | Result |
|---|---|---|
| A `<screen>` inside a 240x120 box with `overflow: hidden` | desktop, `rux run` | Covers the whole window: out of the clip, out of the box, out of the root's 60px padding |
| The same, as a test | `cargo test` | `(0, 0, 800, 600)` where it was `(60, 60, 240, 130)`. Proven both ways, since the change is invisible to every existing document |
| `rux check` over a `rux new` project | desktop | **Was**: "checked 1 file, no problems found" over six files. **Now**: 1 document, 4 pages through it, 1 component skipped |
| A mistake in each of the four pages, one behind the `fallback` | desktop | All four reported, each against its own file and line |
| `rux check pages/home.rux` | desktop | **Was**: `tasks is not defined`, against code that works. **Now**: checked through `app.rux`, clean |
| `rux check pages/` | desktop | **Was**: "no .rux files found". **Now**: 4 pages through `app.rux` |
| `rux check components/task-row.rux` | desktop | Unchanged: checked on its own, props reported as warnings and not errors |
| The scaffolded app in the window | desktop, `rux run` | Renders as before: header, list from the app's signals, tab bar. The runtime does not care how the checker classifies |
| All 47 documents under `examples/` | desktop, `rux check --deny-warnings` | Clean, and 13 routed pages were checked that never had been |

**The corpus found the one thing the design gives up.** Classifying by who
imports what means a component nobody uses is checked like a document, and
`examples/components/stat.rux` was exactly that: written for the M9
component-import demo, orphaned ever since, and reporting its two props as
undefined the moment anything looked at it. That is a true finding about dead
code rather than a false one about a component, and the file is gone.

**The harness lied twice, in the same way both times.** A pattern written with
`\n` matches nothing in a CRLF file, and `crates/rux-cli/src/files.rs` is CRLF
while `crates/rux-runtime/src/lib.rs` is LF, in the same repository and the
same commit. Both times it read as "the anchor has moved". Every scripted edit
here now goes through one helper that asks the file which ending it uses.

The second: a fixture written to prove the classifier failed, and the classifier
was right. `<row label="hi" />` does not pass a prop; only the bound `:label`
form does. The component really was being used wrongly by the fixture, and the
error naming `row.rux` was the checker reaching into a component through its
caller, which is the thing being built.

### Safe areas, and a device to see them on (2026-09-19)

`env(safe-area-inset-*)` is the surface that makes the inset mean anything, and
`rux run --preview` is the only way to see a non-zero one without a phone. They
were built and driven together, because either alone is unobservable.

`examples/safe-area.rux` ships as the case: a bar that pads itself clear of the
top edge, a dock that pads itself clear of the bottom, and nothing in the file
that knows which device it is on.

| Case | Where | Result |
|---|---|---|
| `rux run examples/safe-area.rux` | desktop | No padding above the bar or below the dock. Zero is the right answer for a window that owns its whole surface |
| The same file, `--preview phone` | desktop | A 59px strip above `Inbox` and a 34px strip below the dock labels, at the device's density. The file is byte for byte the same |
| `--preview tablet` on a 1280x720 logical monitor | desktop | Capped to 820 by 648 with a line saying so, rather than opening half off the bottom of the desktop |
| `--preview nonsuch` | desktop | Exits 2 and prints all four profiles with what each is for |
| An inset that moves while running | `cargo test` | Re-cascades. `set_environment` used to return early whenever every `@media` query still answered the same way, which was true right up until something read the environment directly |
| `env(safe-area-inset-top, 20px)` on a desktop | `cargo test` | 0, not 20. A fallback covers a name Rux cannot answer, not a known name answering zero |
| `env(nonsense)` | desktop, `rux check` | Two warnings: the name, and the declaration it cost. Exactly what an undefined `var()` already does |

**The window was where the first attempt looked broken, twice, and neither was
the feature.** A probe with `height: 120px` on the padded bar hid what the
padding did, because a height in Rux is the border box and the padding grows
inwards. And the stripes hugged their text instead of spanning the window,
which is the `align-items` divergence still unreverted on this branch. Both read as "the inset did nothing".

### `rux fmt` re-indented a file because it contained an apostrophe

Found writing the example above, in a `<text>` reading `this bar's own
padding`. The formatter treats `'` as the start of a string and skips to the
next one; with none on the line, it swallowed the `</text>` that closed the
element, so **every line below was indented one level deeper, and the next
apostrophe added another.**

| Case | Where | Result |
|---|---|---|
| `<text>the dog's bowl</text>` then a sibling | desktop, `rux fmt` | **Failed**: the sibling and everything under it shifted one level per apostrophe. Now unchanged |
| Two apostrophes on one line (`it's Bob's`) | `cargo test` | Worked before, by accident: the pair looked like a closed string. Still works |
| A brace inside a real string, `let s = "a { brace"` | `cargo test` | Still hidden from the nesting count, which is what the skipping is for |
| All 68 `.rux` files in the repo | desktop, `rux fmt --check .` | The fix changes none of them. The 17 that would be reformatted are unrelated drift that predates this |

`rux fmt` writes in place, so this was a tool corrupting files rather than
merely misreporting them. The fix is one rule: a quote opens a string only if
it closes on the same line. Nothing is lost by it, because neither rhai nor CSS
lets a string span a newline.

### The machine has the whole toolchain, which is the problem (2026-09-19)

`rux doctor` is the Android toolchain's diagnostic, and the machine it was
written on has every piece of that toolchain already, installed by Flutter for
unrelated work. So **a passing run here proves nothing**, and the cases worth
driving are the absent ones.

| Case | Where | Result |
|---|---|---|
| This machine | desktop, `rux doctor` | 7 of 8 found, and it caught a real absence: `aarch64-linux-android` is not installed. Exit 1 |
| This machine, after `rustup target add x86_64-linux-android` | desktop, `rux doctor` | 8 of 8 found, and it says so: "everything an Android build needs is here." Exit 0. The run above is the same machine before the target was installed, kept because the interesting half of this command is what it says when something is absent |
| `ANDROID_HOME` at an empty directory | desktop, `rux doctor` | The SDK is found and all six things inside it are missing, each with its own path and its own fix. Exit 1 |
| No SDK anywhere | `cargo test` | One finding, not eight: there is no point listing six paths inside a directory that does not exist. It names every place it looked and says to set `ANDROID_HOME` |
| A platform older than the floor | `cargo test` | Reported **unusable**, not missing: `android-21` is installed, correct and no use, and its fix is a different command |
| `9.0.0` beside `35.0.0` in build-tools | `cargo test` | 35.0.0 wins. Sorted by version component, because every string comparison puts `9.0.0` last and picking it would hand a build a toolchain seven years too old |
| `rux build --target android` | desktop | Exits 2 and points at `rux doctor`, rather than only refusing. **Superseded:** it builds an APK now |

## The first APK, 2026-09-20

The milestone for this slice was an app on a phone driven by a finger. It was
met on the emulator, which is the point: no Android device was attached to this
machine at any stage, and `adb` cannot tell the difference.

| Case | Where | Result |
|---|---|---|
| `rux-shell` for Android | `cargo check --target x86_64-linux-android` | Compiles warning-clean, and so do desktop and wasm. The whole stack links: wgpu, vello, winit and `android-activity` in one cdylib exporting `android_main` |
| `counter.rux` as an APK | emulator (Pixel 6, API 35, `-gpu host`) | It runs. Vulkan comes up on the ranchu driver, the activity displays in 2.25 seconds, and the count reads 0 in green on the dark background |
| Three taps on Add one | emulator, `adb shell input tap` | The count reads 3, and the button carries its focus ring. Signals, handlers, layout, text and paint all work unchanged on Android |
| `rux run --device` on a fresh `rux new` project | emulator | One command builds, packs, signs, installs and starts. The whole scaffolded Tasks app appears: list, checkboxes, tab bar |
| Tapping the Add tab | emulator | Routing works by finger. The page changes to New task, the tab selection follows, and the form renders with its inputs and a disabled button |
| A second `rux run --device` over the first | emulator | Reinstalls in place, because both builds are signed by the same cached debug key |
| The library entry path | emulator | **Found a defect.** The APK built, signed and installed, then died at launch: `unable to find native library counter_app`. `Path::join` on Windows had written the zip entry with backslashes, and a zip separator is `/` on every platform, so the library arrived as one oddly named file at the archive root rather than inside a directory Android looks in. Nothing before the device could have caught it: every earlier step was happy |
| The status bar | emulator | **Found a gap.** The header draws under the status bar. `env(safe-area-inset-*)` answers on desktop under `--preview`, and nothing populates it on Android yet, so a real notch is still unhandled on the one platform that has one |

## The Java shim, and safe areas on a phone, 2026-09-20

An APK now carries one Java class of its own, compiled by `javac` and dexed by
`d8`. No Gradle, no AAR, no AndroidX, no resources.

| Case | Where | Result |
|---|---|---|
| A dex in the APK at all | emulator | Proven first with a five-line subclass that did nothing, before any of it mattered. The app installed and ran identically, so packaging a dex was ruled out as a suspect before the real class existed |
| Soft keyboard on a text field | emulator | **It already worked, and that was the surprise.** Tapping a field raises Gboard, because `rux-shell` already calls `set_ime_allowed` and winit maps that to `show_soft_input`, which NativeActivity does implement |
| Typing `hi` on the soft keyboard | emulator | Both letters land, `r-model` updates, and the disabled Add task button goes live. Gboard falls back to plain key events when nothing offers it an InputConnection, and Rux handles key events already |
| Backspace | emulator | Deletes one character: `hi` becomes `h` |
| What is still missing | reading the crates | winit's Android backend never emits `Ime::Preedit` or `Ime::Commit`, and `android-activity` has `set_text_input_state` as a literal `NOP: Unsupported` on NativeActivity. So composition, autocorrect and swipe typing are absent, and the keyboard shows no suggestion strip. That is what the InputConnection in this class is for, and it is not written yet |
| `RuxActivity` loading the library | emulator | **Found a defect, and a subtle one.** The first build crashed with `UnsatisfiedLinkError: No implementation found for nativeSafeArea`, while `llvm-nm` showed the symbol exported from the very `.so` that was loaded. `NativeActivity` does not use `System.loadLibrary`; it `dlopen`s the file directly, which finds `ANativeActivity_onCreate` and registers with no class loader, so JNI cannot resolve anything against it. The class now loads the library itself, before `super.onCreate` |
| The activity name in two places | emulator | **Found a second defect**, caught by its own error message: `rux run --device` still started `android.app.NativeActivity` while the generated manifest named ours. Packaged and installed fine, refused to start. Both now read one constant |
| `examples/safe-area.rux` on a device | emulator | **The insets are real.** The bar pads below the status bar and the dock clears the gesture bar, on a screen where the scaffolded app overlaps both. Nothing in the file changed between the desktop and the phone |
| The scaffolded app under the status bar | emulator | Still overlaps, and it is **correct**: `env(safe-area-inset-*)` is opt-in and the template never asks. Logged as an author-side trap, since the first Android app a new user builds inherits the fault |
| The scaffold, after padding its own bars | emulator | **Fixed.** `rux new` now pads the screen by the top and bottom insets, and the header and the tab bar both clear the system bars. `rux check` on the fresh scaffold reports no problems, so `env()` in a shorthand-free longhand is honored rather than warned about. `calc()` does not exist yet, which is why the insets go on the screen rather than being added to the header's own padding |

## `rux build --target web`, 2026-09-20

| Case | Where | Result |
|---|---|---|
| A multi-file project to wasm | desktop, then Edge over `http://localhost` | The bundle loads and the app starts. The console shows `rux: canvas 750x485 css, surface 750x485 physical, dpr 1`, which the shell only prints after the GPU surface is created |
| **Did the documents load from memory?** | the same run | **Yes, and the absence is the evidence.** `start_web_app` logs `rux: <error>` and falls back to an empty document when `Document::load` fails, and that line is printed before the canvas line. The canvas line appears and the error does not, so a project of nine files resolved its entry, components, pages and stylesheet out of a `MemorySource` with no filesystem anywhere |
| A wasm-bindgen version mismatch | desktop | **Found by running it.** The tool was 0.2.126 and the generated crate resolved 0.2.128, after three minutes of compiling. The generated crate now pins the dependency to the version of the tool on `PATH`, so they agree by construction; the check that caught it stays as a guard |
| A rendered frame on screen | **not verified** | Headless WebGPU does not composite into a screenshot, with hardware or with swiftshader, and screen capture is unavailable in this session. The bundle initialises correctly and no frame has been seen |
| A size-tuned release bundle | desktop, then Edge | **35 MB becomes 7.0 MB**, in 4m 26s, and it still initialises: same surface line, no panic. The generated web crate carries its own release profile now (`opt-level = "z"`, LTO, one codegen unit, `panic = "abort"`, `strip`), matching what the playground already uses. The build prints the size, because it is the number that decides whether a bundle is deployable and a visitor pays it before anything appears |

## Release signing, 2026-09-20

| Case | Where | Result |
|---|---|---|
| A `[signing]` block with a real keystore | desktop, then `apksigner verify` | The APK carries `CN=Counter App Release, O=Example, C=UG` where a default build carries `CN=Rux Debug, O=Rux, C=US`. The two are visibly different keys, which is the whole point |
| A signing block with no password exported | desktop | Refused **before compiling**, naming `RUX_KEYSTORE_PASSWORD` and saying why it is not in the manifest |
| A password written into `rux.toml` | desktop | Refused by name, for all four spellings someone might reach for, with the environment variable to use instead. A manifest is a file you commit |
| A keystore that is not there | `cargo test` | Named, with the note that the path is relative to the manifest |
| Half a signing block | `cargo test` | Names the missing half rather than failing at signing time |
| `--release` with no `[signing]` block | desktop | Says the release is signed with the shared debug key and that no store will accept it, before it starts compiling. A debug-signed APK installs perfectly well, which is exactly why it is easy to ship by accident |

## Four ABIs, 2026-09-20

| Case | Where | Result |
|---|---|---|
| `rux run --device` against the emulator | emulator | Asks `ro.product.cpu.abi`, gets `x86_64`, builds exactly that and says so: `wrote ...apk [x86_64]`. A phone would get its own ABI the same way, which is what closes the develop-on-x86_64 divergence |
| A missing Rust target | `cargo test` | Named before any compiling starts, with one `rustup target add` line per missing ABI, rather than on the third of four builds |
| A four-ABI release build at a very long path | desktop | **Failed, and not because of the ABIs.** `LNK1104: cannot open file`, on a path of about 270 characters where Windows allows 260. Most of that is the scratchpad these tests run in; a project at `C:/Users/Name/projects/app` is around 150 and has room. Worth knowing because Android's generated crate path is deeper than desktop's, and because the error names a crate rather than the real cause |
| A four-ABI release build | desktop, then the emulator | **16m 34s**: 4m 39s, 3m 58s, 3m 46s, 4m 11s. The four times being nearly equal is the proof that nothing is shared between target triples. The APK carries all four libraries and is 27.3 MB |
| Installing the four-ABI APK | emulator | Android picks the right one out of the four by itself: `/proc/<pid>/maps` shows `lib/x86_64/libcounter_app.so` loaded, and the app runs with its safe areas intact |

## The input connection, 2026-09-20

The composing half of text input, in the same Java class. Every row below was
driven on the emulator, and four of them are defects that only a device could
have shown.

| Case | Where | Result |
|---|---|---|
| Typing through the input connection | emulator | **Works.** Tapping `h` then `i` puts `hi` in the field, `r-model` updates and the Add task button goes live. The connection reports the whole editing state, not a keystroke |
| Autocorrect and suggestions | emulator | **The thing that was structurally missing.** Gboard now shows a suggestion strip, `hi / Hi / HI`, which only exists when an input method has a real `InputConnection` to talk to |
| The whole flow by finger | emulator | Tap the tab, tap the field, type, tap Add task, tap back to the list: the new task `hi` is in it and the counter reads 1 of 3 done |
| Touch under a full-window overlay | emulator | Unaffected. The view that receives typing covers the whole app, and a field, a button and a tab all still reach Rux, because a plain view with no click listener does not consume a touch |
| Nested classes in the dex | emulator | **Found a defect.** `javac` writes one class file per class, including nested ones, and `d8` was handed only the outer one. The app started and died with `ClassNotFoundException` on the view it needed. Collected by walking now |
| Calling an activity method from Rust | emulator | **Found a defect.** `ndk_context` holds the **Application** object, not the Activity, so an activity method called on it fails with `NoSuchMethodError`, which the error policy logs and swallows. The symptom was a keyboard that never opened and an empty log. The activity hands itself to Rust now |
| The restart loop | emulator | **Found a defect.** An edit rewrote the field, which recomputed focus, which restarted input, which built a connection, which reported an edit. **178 reports of an empty field from one tap**, and a field that could never hold a character. Android is told only when the answer changes |
| A one-pixel editor | emulator | **Found a defect, and the one that cost the most.** An input method declines to open for an editor that small, and `showSoftInput` still returns `true`, because true means the request was delivered and never that a keyboard appeared. The failure reads as success in every log. At full size the same code opens the keyboard every time |
| Does Latin typing compose? | emulator, logging the composing span | **No, and this matters.** Gboard commits every character outright: the composing range is `-1..-1` for `h`, `he`, `hel`. So typing Latin text, autocorrect and the suggestion strip all work **without ever exercising the composing path**. The code that handles a composing range is written and is unproven |
| A CJK input method | emulator | **Could not be tested here.** This Gboard build has 145 subtypes and no Japanese, Chinese or Korean among them, and the AVD is a `google_apis` image with no Play Store to install one from. Switching the device locale to `ja-JP` and restarting the framework did not produce a subtype that does not exist. Left unproven rather than claimed |
| Composing, with a keyboard that composes | emulator, AnySoftKeyboard 1.13.8175 from F-Droid | **The composing path works, and is now proven rather than assumed.** Typing `h`, `e`, `l` gives spans `0..1`, `0..2`, `0..3`, and Rux renders the preedit underlined. Gboard could not show this because it never composes |
| Committing a composed word | emulator, AnySoftKeyboard | Space resolves it: `text=[he'll] compose=-1..-1`, then `[he'll ]`. Autocorrect **replaced** the composed `hel` with `he'll`, which is exactly what was structurally impossible before an input connection existed |
| A surrogate pair, and offsets after it | emulator, AnySoftKeyboard | **The part of our own code most likely to be wrong, and it is right.** An emoji is two UTF-16 units and four UTF-8 bytes. After inserting one, typing reports `compose=8..9`, counted in UTF-16, and the app stays alive, so `utf16_to_byte` mapped 8 to byte 10 correctly. A wrong conversion slices mid-character and panics. The underline covers exactly `ah` and not the emoji |

**A test caught the caveat in the act.** The first version of the empty-SDK
test asserted that everything under the SDK was missing, and it failed: the JDK
was found, because this machine has one on `PATH` and the lookup asked the real
`PATH`. That is precisely the failure the whole module is shaped to avoid, so
`PATH` became data like everything else, and the test now describes a machine
rather than this machine.

## The launcher icon, 2026-09-20

Spiked before it was built, on the user's call: one hand-made PNG through
`aapt2 compile` into an APK, on the emulator, before any density generation or
manifest surface existed. The spike reassembled around the library, dex and
manifest left in `.rux-build` by the previous build, so it needed **no cargo
build at all** and each attempt cost seconds.

| Case | Where | Result |
|---|---|---|
| One PNG, by hand, through `aapt2` | emulator | **The no-Gradle claim survives resources.** Two extra calls, both `aapt2`, which the pipeline already runs. `aapt2 compile --dir` takes the whole tree in one invocation, so five densities are not five processes |
| The icon on the launcher | emulator | **Visible, and the control was free.** Three other Rux apps on the same device still showed the default robot, so the difference was the resource pipeline and nothing else |
| A square PNG, as Android's own docs describe a legacy icon | emulator | **Found the real problem.** The launcher shrank it onto a white plate rather than showing it: our violet square became a small stamp. `MIN_API` is 26 and adaptive icons arrived in 26, so **every device Rux supports masks the icon**, and an app shipping a plain square looks smaller and paler than everything beside it |
| The adaptive icon, two layers | emulator | Fills the mask edge to edge. This is what the manifest keys were then designed around: `icon` is the foreground and `icon-background` is the plate |
| `-R` for the compiled resources | build only | **Found a defect before it was written.** `-R` declares an *overlay*, and an overlay may only replace a resource that already exists. A PNG alone links fine, so the wrong flag survives any test that does not add a `values/` resource; the first `<color>` fails with "does not override an existing resource", which reads like a typo and is not one. The flats go as positional arguments |
| `rux build --target android` with two manifest keys | emulator | **Driven end to end.** One 432px source file became all five density buckets, the adaptive XML and the colour resource; the icon is on the launcher and the app starts from it and renders |
| An app with no icon at all | emulator | Still builds, installs and runs, and shows the platform default. The `android:icon` attribute is absent rather than naming a resource that was never compiled, which `aapt2` would refuse to link |
| Two tests sharing one staging directory | host | **The generator's cleanup proved itself by accident.** The icon tests keyed their temp directory on the process id, so they shared one; `generate` clears the tree it is about to write, and parallel tests deleted each other's output. The product was right and the tests were wrong |

## The splash screen, 2026-09-20

Started by looking rather than by building, because Android 12 and up draw a
splash for every app whether or not it asks, and Rux targets 35. **So the
question was not "how do we add one" but "what does an app do today".**

| Case | Where | Result |
|---|---|---|
| What a cold start looks like now | emulator, frames captured across a launch | **Black. The whole way.** Launcher, then a flat black screen, then the app. Re-checked at 10x animation scale in case a frame was being missed; still black |
| Is a splash created at all? | emulator, logcat | **Yes, and this is why looking beat assuming.** `SplashScreenView: Icon: ... size: 504` says the platform builds one. It was being created and thrown away before anything could see it |
| The theme, packaged | build only | `values/themes.xml` and `values-v31/themes.xml`, the activity carrying `android:theme`. Confirmed in the APK's resource table, both configurations under one style |
| The splash, on screen | emulator | **Violet plate, white icon, full screen.** Caught only by starting the capture loop *before* the launch: it lasts about 660ms and a `screencap` takes about 400ms, so sampling after `am start` lands either side of it |
| What follows the splash | emulator, timestamped frames | **Found the defect. 1.1 seconds of black**, measured between the splash going and the first Rux frame arriving. The splash was correct and useless: it covered the first half second of a two second start |
| Holding the splash by keeping its view | emulator | **Does not work, and the log says it did.** `setOnExitAnimationListener` hands over the splash view and the app removes it when ready; the listener fired, the view was held, the release came 1.05s later exactly as designed, **and the screen was black throughout**. A `NativeActivity` renders into the window surface itself, so a view the platform hands back is never composited |
| Holding the first draw instead | emulator | **Works.** An `OnPreDrawListener` that returns false until Rux has presented keeps the platform from reporting a first frame, so the splash is never asked to leave. Frames across a launch are now splash, splash, splash, app |
| The app after the change | emulator | Re-driven rather than assumed: routing by finger, a task detail page, the Add tab, the field, the keyboard, `hi` typed into it and the button going live. Safe areas still clear both bars |
| An app with no icon | build only | No `android:icon` and no `android:theme`, so no reference to a resource that was never compiled, which `aapt2 link` would refuse |

**The trap that cost the most, and it is not an Android one.**
`RuxActivity.java` is `include_str!`ed into the `rux` binary, so **editing the
Java changes nothing until `rux` itself is rebuilt**. Two APKs were built,
installed and driven against the old class, and the second of those looked like
proof that the exit-listener approach worked when it had never run. The
symptom is silence: no error, no warning, just the previous behaviour. Probe
logging is what found it, by printing nothing at all.

## The scaffold writes a manifest, 2026-09-20

| Case | Where | Result |
|---|---|---|
| `rux new` then `rux build --target android`, nothing edited | emulator | **Works, and did not before.** A scaffolded project could be run and not built: the build stopped at a missing `rux.toml` and the author had to write one by hand before the tool they had just been told about would do anything |
| The scaffolded app on a device | emulator | Installs on the shared debug key, starts, renders, routes by finger. The whole path from `rux new` to an app on a screen is now unbroken |
| A project name with a dash | host, and it would have failed on a device | **Found a defect before it bit.** A dash is legal in a project name and illegal in an Android package segment. `dev.example.my-app` passes our own manifest check, which only looks for dots, and `aapt2` rejects it at the end of a full Android build. The scaffold now derives `my_app`, and a leading digit gains a prefix rather than being dropped |

**The reasoning expired without the code noticing**, which is the second time in
two days. The module said a manifest would commit decisions `rux build` owned
and had not made; `rux build` has since made all of them. `docs/05-as-built.md`
had the same shape of staleness and was corrected alongside the icon work.

## The native picker, 2026-09-20

`<input type="select">` opened a drawn dropdown on every platform. The spec has
asked for the platform control on mobile since before there was a phone to run
it on.

| Case | Where | Result |
|---|---|---|
| Tapping a select | emulator | **The platform's own dialog**, Material, with a scrim, and the current value already selected, which proves the value round-trips out as well as back |
| Choosing an option | emulator | Writes back through the same `apply_edit_in` the drawn dropdown uses: the field reads `mango` and the echo follows it |
| Dismissing with Back | emulator | Leaves the value alone. Dismissal is reported as an answer of -1 rather than as silence, because a shell still waiting for a reply would never open that picker again |
| The desktop dropdown | host | Unchanged. The drawn one is right there and is what `--preview` still shows |

**`jni::Env` by value in an `extern "system"` fn is not FFI-safe, and the
compiler said so.** The warning was read as noise because the surrounding JNI
functions carry a similar one. They do not: they take raw pointers. Taking
`Env` by value shifts the argument slots, so the picker's answer arrived as a
number no option had.

**Nothing failed loudly.** The dialog opened, the choice was made, Java logged
the correct index, `nativeSelectChosen` returned cleanly, no exception, no
`UnsatisfiedLinkError`, and the field did not change. It reads exactly like an
event that was never delivered, which is where the search started and is the
wrong place. The Java-side probe is what proved the answer had left Java, and
that turned the question from "why is the event lost" into "what is it
arriving as".

## Orientation and density, on a device, 2026-09-20

`@media (orientation)` has existed since v0.4 and had never been rotated. The
claim that it worked was an inference from a unit test, which is the kind of
claim this file exists to stop.

| Case | Where | Result |
|---|---|---|
| Rotating the device | emulator, `user_rotation` 0 then 1 | **Works, and live.** Portrait green, landscape orange, without the activity being recreated: the manifest declares `configChanges` for orientation, so the surface resizes and the environment is rebuilt underneath |
| `min-resolution: 2dppx` | emulator, Pixel 6 at 2.625 | Matches |
| `min-resolution: 3dppx` | emulator | Does not match |
| `max-resolution: 3dppx` | emulator | Matches. The three together pin the density between 2 and 3 rather than just asserting that something happened |

**The axis list in the range parser is not a formality.** `min-resolution: 2dppx`
never reaches the `name: value` path at all: lightningcss normalizes it to the
range form `resolution >= 2dppx` first. The range parser decides which side is
the axis from a list of names, and an unlisted name is read as the **value**
instead, so the failure was a warning that `resolution` is not a length. The
message names the axis, which is precisely the wrong end to start looking at.

## A physical phone, and why adb could not see it, 2026-09-21

The first attempt to attach real hardware to this project. No Rux code ran on
the device, because nothing could reach it.

| Case | Where | Result |
|---|---|---|
| Tecno Spark 20, USB debugging on | Windows 11, adb 37.0.0 | **`adb devices` lists nothing.** The emulator on the same server is listed throughout, so adb itself is healthy |
| What Windows sees | `Get-PnpDevice` | The phone enumerates as a MediaTek composite, `VID_0E8D / PID_201D`: MI_00 is MTP, MI_01 is ADB |
| The interface class | compatible IDs | `Class_ff & SubClass_42 & Prot_01`, the ADB signature exactly. A phone exposes that interface only when USB debugging is on, so debugging was never in doubt |
| The bound driver | `DEVPKEY_Device_Service` | `WINUSB`, from `winusb.inf`, problem code 0. Nothing is broken, missing or unsigned |
| The interface GUID | `Device Parameters` | **Empty.** No `DeviceInterfaceGUIDs` value, and that absence is the entire failure |
| Writing the GUID by hand | elevated registry write | The value takes and persists, and the interface registers under the ADB class, but its `Control` subkey never appears, so the interface is never linked |
| `pnputil /restart-device`, then a physical replug | both | Both report success. The instance id comes back identical and the interface is still not active |

**adb's Windows backend finds devices by interface GUID, not by interface
class.** `usb_windows.cpp` works through `AdbWinUsbApi.dll`, which enumerates
the ADB device interface class `{F72FE0D4-CAE5-11D3-A5C4-0050BF3B4E1E}`. A
device can therefore be plugged in, powered, driver-bound and advertising the
ADB interface class, and still be invisible, because none of that is what gets
enumerated.

**A generic WinUSB binding publishes no GUID.** The device carries an
`ExtPropDescSemaphore`, so Windows configured WinUSB from the device's own MS OS
extended-properties descriptor, and that descriptor names no interface GUID. The
descriptor path wins over a hand-written registry value, which is why writing
the value registered the interface without ever activating it. The Google USB
driver is what normally supplies the GUID on a device the inbox INF does not
cover, and it was not installed, because it ships with Android Studio and this
milestone exists to avoid Android Studio.

**The failure reads as "no phone".** `rux run --device` prints "no device is
attached. Plug in a phone with USB debugging turned on." Both halves of that
sentence were already true. Everything above is machine-readable, and none of it
is read, which is what put device diagnostics into the roadmap as v0.8 item 9.

## The pointer vocabulary, on a real screen, 2026-09-21

The same phone, reached over wireless debugging. **The first arm64 APK Rux has
ever built**: `rux run --device` read `ro.product.cpu.abi` off the phone and
compiled `aarch64-linux-android` without being told, which is the whole point of
reversing `DEV_ABI` to the emulator's x86_64. 3m 03s cold, and **7.9s to rebuild
after editing the document**, on a device none of the four ABIs had ever run on.

Driven on a TECNO Spark 20, Android 13, 720x1612 at density 2.0.

| Case | How | Result |
|---|---|---|
| `@press`, `@release` | real finger | Both fire |
| Coordinates | `input tap` at known points | **Exact.** A tap at physical 360,200 reported `rel 164,50 page 180,100`; at 360,600, `rel 164,250 page 180,300`. Predicted to the pixel at density 2.0, in both axes |
| `@drag` | `input swipe`, 1000ms | `drag end, total 0,185`. The swipe crossed 370 physical pixels, which is 185 logical. `totalX` 0 |
| `@swipe` | `input swipe`, 80ms | `swipe up, totalX 0 totalY -185`, **and** a `drag end` from the same gesture. Confirms on hardware that a drag ending as a flick fires both, which was a design decision no screen had yet tested |
| `@longpress` | real finger, held still | **Fires.** A synthetic `input swipe X Y X Y 1200` did *not* produce one, so the injector is not a substitute for a hand here |
| **Two or more fingers** | real hand | **Works, and this is the item's whole premise.** Four simultaneous points reported, and a three-finger drag fired `@drag` carrying all three. `touches` being a list from the start was the right shape: nothing in the vocabulary had to change to meet a second finger |
| Timers, with no input at all | `examples/interval.rux` | Counts 0 to 5 unaided, so `ControlFlow::WaitUntil` wakes the loop on Android. The same five clocks drive caret blink and the animator, so both are covered by this one run |

**The example that demonstrates the vocabulary could not demonstrate it.**
`examples/gestures.rux` read `event.touches.length` only in `@press`, and a
press reports one finger by construction, so the file written to show multi-touch
showed 1 on a four-finger hand. Fixed the same day by reading the count in
`@drag` as well, and driven: a two-finger drag now reports **2**. The lead text
was wrong in the same way and says what actually happens now.

**A coordinate on a touchscreen is fractional.** The same drag reported
`total 90.5,6.5` and a press at `165.5,307`, and an earlier one reported
`-70.82003784179688`. Android's `MotionEvent` carries sub-pixel positions, so
dividing by the scale factor lands anywhere, and a value that is tidy on a
desktop is seventeen digits on a phone. Logged in `docs/09-author-notes.md`.

**Two wrong conclusions were reached and corrected, both by evidence rather than
by argument, and both are the reason this file exists.**

1. **A press reported `y` of 49 three times running, which read as a scaling
   bug.** Injected taps at known coordinates proved every value exact. The
   presses had simply landed near the top of the pad. **A suspicious number is
   not a defect until something with known inputs disagrees.**
2. **A screenshot came back black and was read as a failed render**, which sent
   the search into `gralloc4: Unrecognized and/or unsupported format 0x38` and
   the `AHardwareBuffer` failures under it. The user said the app was on screen
   and running. The capture had caught the splash transition, and those gralloc
   lines are vendor noise that appears while the app renders correctly. **On
   this device `adb exec-out screencap` is reliable only once the app has
   settled**, and the earlier lesson about a black capture applies again in a
   new form: run the control, and ask the person holding the phone.

## The axis claim, settled on the phone, 2026-09-21

The rule had been half-settled since v0.7 for one reason: no screen to argue
with. The argument took about five minutes once there was one.

The probe is a scrolling list of sixteen rows with one `@drag` box in the middle
of it, which is the shape every real app has: a swipe-to-delete row, a slider, a
carousel, a drag handle.

| Case | Before | After |
|---|---|---|
| Vertical drag starting on a plain row | Page scrolls | Page scrolls |
| **Vertical drag starting on the `@drag` box** | **`@drag` fires six times and the page does not move at all** | **`@drag` does not fire, the page scrolls** |
| **Horizontal drag starting on the `@drag` box** | `@drag` fires | **`@drag` fires five times, `totalY 0`, page unmoved** |

The middle row is the defect, and it is the whole argument for the change: a
draggable element inside a scrolling list was a **dead zone**, where a thumb
that happened to land on it could not scroll the page. Scrolling is the primary
gesture on a phone, and no desktop could show this because a mouse scrolls by
wheel.

The bottom row is the half that proves the rule is a rule and not just "the
scroller always wins": nothing can scroll sideways here, so the element keeps
the horizontal axis, and a carousel inside a vertical page works with no CSS
written at all.

**The question was filed wrong, and the hardware is what showed it.** It had
been recorded as "can a scroll take the finger back mid-gesture", which assumes
the decision is about time. Nothing is taken back. The decision happens earlier
and on direction, which is what every platform does and what `touch-action`
already expresses on the web.

**A desktop regression was nearly shipped with it.** `move_gesture` is shared
with `CursorMoved`, and the mouse path has no drag-scroll at all, so a scroller
"winning" a mouse drag would have handed the gesture to something with nothing
to do with it, and drags would have stopped working in a desktop window while
every touch test stayed green. It is gated behind `from_touch`.

**Two vocabulary gates earned their keep.** `touch-action` was honored and
undescribed, and then described with no worked example; both were caught by
tests rather than by review, which is the arrangement working as designed.

## Kinetic scrolling, and a build that hid it, 2026-09-21

An 80-row list, then a 30-row one, on the phone. The gesture is the same drag
every time, 700 physical px, and only its **speed** changes: a slow one should
stop where the finger did, a fast one should carry on.

| Case | Build | Result |
|---|---|---|
| Slow drag, 600 ms | debug | Row 1 to row 7 at the top. Tracks the finger |
| **Fast flick, 100 ms** | debug | **Row 7 as well.** Identical, so no coast at all |
| Slow drag, 600 ms | **release** | Row 1 to row 8, about 126 px past the finger |
| **Fast flick, 100 ms** | **release** | **Runs the list to its end** |

**The debug build made a working fling look broken**, and it is worth knowing
exactly how. The lift velocity is timed by when the shell *processes* each move,
because winit carries no timestamp on a touch event. A build that cannot keep up
spreads a 100 ms flick over about a second of wall clock and concludes the
finger was moving ten times slower than it was. Everything downstream is then
correct and tiny.

**The arithmetic is what identified it, before the release build confirmed it.**
A fling coasts `TAU * (v0 - MIN_V)` before it stalls. Rebuilding with
`TAU = 2500` and `MIN_V = 0.001` sent the same flick to the end of the list,
which puts `v0` near 0.33 px/ms; the finger had actually moved 350 px in 100 ms,
which is 3.5. A tenfold gap is not a tuning problem, and that is what pointed at
the clock rather than at the constants.

**An 80-row list in a debug build barely scrolled at all**, moving about one row
for a 350 px drag, because Android coalesces touch events an app is too slow to
consume. That is not a scrolling defect either, and it is the same cause wearing
different clothes. Thirty rows tracked the finger correctly.

## The app came back black, 2026-09-21

Reported by the user, not by a test: leave the app and return to it, or let the
screen go off and wake it, and the app is **black**. It had been driven for a
whole day without anyone leaving it and coming back.

| Case | Before | After |
|---|---|---|
| Home, then return to the app | **Black**, status bar and scrollbar edge still drawn | Renders, **and keeps its scroll position** |
| Screen off, then on | Black | Goes through the same path; left for the user to confirm, since the phone is locked |

**Android takes the activity's surface away and hands back a different one.**
The log says so plainly: returning to the app produced a fresh
`outSurfaceControl` for the same process, so the activity was never recreated
and only its surface was. The shell was still drawing into the dead one, which
is why the app looks crashed while it is in fact working perfectly into a
surface nobody is showing.

**The bug was one line, and it was a correct line on a desktop.** `resumed`
begins `if self.state.is_some() { return; }`, which is right where `resumed`
fires once for the life of a process. On Android it fires on every return, so
the stale state made the guard skip the rebuild forever. There was **no
`suspended` handler at all**. Adding one that drops the render state turns that
same guard back into "build the state when there is none".

**Nothing the person sees is lost**, and that is a property of where state
lives rather than luck: the document, the signals and the scroll offsets are on
`App`, and only the window, surface, renderer and scene are in `RenderState`.
The list came back at the row it was left on.

**The first fix was correct and too slow, and only the user could say so.** With
the whole of `RenderState` dropped, the app came back right but showed **up to
three seconds of black**, sometimes after a half-second flash of the old frame,
which is Android's task snapshot shown before our empty surface takes over.
Rebuilding a renderer compiles shaders, and that was most of it. A renderer is
built from the device rather than the surface, and the device survives a
suspend, so it is now set aside and picked back up. The user's verdict on the
second version: instant, with no black screen visible at all.

**Measurement could not have settled the second half.** Screen capture over
wireless adb takes about 800 ms, so the floor is coarser than the thing being
judged: the first capture after returning already showed a rendered frame both
before and after the renderer cache. A person watching the screen resolved it in
one try. Prefer the eye for anything this short.

**This is the failure mode a whole day of testing could not find**, because
every test launched the app and drove it without ever leaving. Worth a standing
case: leave the app and come back, on every platform that can take a surface
away.

## Back, and what closing an app costs, 2026-09-21

Reported by the user from the phone: **the phone's Back button does not close a
Rux app.** Worked out on the emulator, because the phone was not attached at the
time, and then **driven on the Spark 20 itself** once wireless debugging came
back: arm64, API 33, 720x1612 at 2.0dppx.

| Case | Before | After |
|---|---|---|
| Back on an inner page | Nothing at all | Pops to the previous page |
| Back at the root | Nothing at all | Closes the app, whatever was behind it comes forward |
| Reopen after closing | (unreachable: nothing could close it) | Opens normally, on the phone and twice in a row on the emulator |
| Back while a guard refuses | (unreachable) | Stays put, app does not close (under test, not driven by hand) |

**The key arrives and is thrown away twice over.** A `NativeActivity` takes the
window's input queue, so a key reaches native code before any view. winit then
reports every key it decodes back to Android as handled, excepting only the
volume keys, which means the platform never runs the stage that would call
`onBackPressed`. Overriding `onKeyDown` in the Java, or `onBackPressed`, or
registering an `OnBackInvokedCallback`, would each wait for a call that never
comes. The key was there the whole time, decoded as `BrowserBack`, and nothing
was listening.

**Closing an app is not `finish()`, and believing otherwise cost two rebuilds.**
The first version asked Java to finish the activity. Back worked, the launcher
came forward, and it looked finished. It was not: winit 0.30 leaves
`MainEvent::Destroy` as a literal `warn!("TODO")`, so the Rust event loop ran on
while the Java activity was torn down. `onDestroy` waited ten seconds for a
thread that was never going to return, logged `Activity destroy timeout`, and
the next launch reused the wedged process and sat on the splash screen.

**The second version fixed the wrong thing and proved it in the log.** Exiting
the event loop makes `android_main` return, `android-activity` finishes the
activity itself, and the destroy is clean with no timeout. Reopening still
failed, and this time said why: `create event loop: RecreationAttempt`. winit
refuses a second `EventLoop` in one process, and Android had kept the process
cached and built the new activity inside it.

**So closing a Rux app ends its process**, by a `process::exit(0)` after the
loop returns. Every launch is then a cold start, which is the only kind winit
supports. Nothing is lost that was not already gone: the activity was closing.

**Three failures, three different logcat lines, and the eye would have called
all three the same thing.** "The app doesn't reopen properly" was a splash
screen, then a launcher bounce, and the cause was different each time. The
screenshots agreed; only the log distinguished them. Read logcat even when the
screen has already told you what happened.

## Text input, against a keyboard that was not the emulator's, 2026-09-21

Reported by the user from the phone, in the new-task form: **Backspace does not
work, and typing in one input after another attaches the first one's contents.**
Driven on the Spark 20 with Gboard, by tapping the real keys rather than
injecting key events, because injection never reaches an input method at all.

| Case | Before | After |
|---|---|---|
| Type into an input | Correct | Correct |
| Backspace inside the word being composed | Correct | Correct |
| Backspace anywhere else | **Nothing at all**, four presses, no change | Deletes, across the committed boundary and down to empty |
| Tap a second input and type | Second input reads **`abcs`**: the first field's buffer, including a letter deleted from it | Second input holds only what was typed into it |
| The moment of switching | First field's text appears in the second for about **half a second** | Not seen in a three-frame burst; left for the eye to confirm |

**Three defects, and the first one found was the least of them.**

**1. The guard asked the wrong question.** `android_set_text_input` took a
`bool` and skipped its work when the answer had not changed. Moving between two
inputs is "yes" then "yes", so `restartInput` was never called and Gboard went
on editing the connection built for the *previous* field, whose `Editable` still
held that field's text. It now takes which field has focus, as model, row and
instance. Typing does not change that triple, so the report loop the `bool` was
really there to cut is still cut.

**2. `restartInput` is asynchronous, and the outgoing connection gets the last
word.** Between the tap and the new connection arriving, the input method still
holds the old one and finishes its composition through it. That report carries
the old text and lands in the field that now has focus. Each focus now carries a
token, stamped on the connection when it is built and returned with every
report; a report under a stale token is dropped.

**This one is invisible to a screenshot and was reported by the user watching
the screen.** Fixing (1) made the end state correct, so every capture agreed
with the fix while the behaviour was still wrong for half a second. A burst of
three on-device captures did not catch it either. Where a defect is measured in
hundreds of milliseconds, the eye is the instrument.

**3. Backspace never reached the text.** `BaseInputConnection.sendKeyEvent`
does not edit the editable: it dispatches the key to the target view, assuming
a `TextView` that will act on it. Rux's view exists only to hold focus and
returns false from `onKeyDown`, so `KEYCODE_DEL` reached nothing, and the report
that followed carried text that had not changed. The connection now deletes for
itself, by code point rather than by `char` so one press takes a whole emoji.

**Why it looked intermittent.** While an input method composes a word it edits
through `setComposingText`, which does maintain the editable, so the first
Backspace of a fresh word works. Every one after a space, a suggestion or a
change of field does not. Testing Backspace on a single freshly typed character
passes and proves nothing; the user said so directly, and was right.

**4. A textarea's Enter did nothing, and the keyboard was right.**
Asked afterwards by the user, and worth asking: `EditorInfo` was a constant,
`TYPE_CLASS_TEXT` with `IME_ACTION_DONE`, for every input there is. It is the
only thing an app ever tells an input method about what is being edited, so a
`type="textarea"` was declaring itself one line deep. Driven: type `ab`, press
the action key, type `c`, and the field reads `abc` on one line, because Gboard
sent an editor action rather than a newline, exactly as it had been asked to.
The field's kind now reaches the connection, a textarea asks for
`TYPE_TEXT_FLAG_MULTI_LINE` with `IME_FLAG_NO_ENTER_ACTION`, and the action key
is a return arrow that inserts a line. **The documented behaviour of a shipped
type was true on a desktop and false on a phone**, which is the shape to look
for in everything else the spec claims.

**The emulator could not have found any of this.** It runs AnySoftKeyboard and
the phone runs Gboard, and the two use different halves of the
`InputConnection` protocol. Every keyboard test before today was on the
emulator. **An input method is a second implementation, not a detail:** what
the text stack is really being tested against is the keyboard, not the device.

## `password` and `search`, on the phone, 2026-09-22

Built after the user asked whether the keyboard could tell one input type from
another. It could not, and the deeper answer was that neither could Rux: four
`type=` values were acted on and everything else was silently a plain text
field. Driven on the Spark 20 with Gboard.

| Case | Result |
|---|---|
| Type into `type="password"` | Shows bullets, one per character |
| The keyboard it raises | Gboard's **incognito** mode: suggestion strip replaced by the no-learning indicator, dictation crossed out, number row added |
| Selection toolbar on that field | **Paste and Select all only.** Copy and Cut are gone and the bar has narrowed to fit |
| `type="search"` | The action key reads Search |

**Masking is display only, and that is the whole design.** The bound signal,
every handler read, and the text handed to the input method all keep the real
value; only the painted string is substituted, at the one place the shown text
is computed. Masking anywhere else breaks editing outright, because an input
method that is handed bullets will compose against bullets.

**The keyboard's part is not the masking.** Rux draws its own text, so
`TYPE_TEXT_VARIATION_PASSWORD` changes nothing on screen. What it buys is
everything an input method would otherwise do with the text: autocorrect, the
suggestion strip, and the personal dictionary. **The realistic leak it closes
is not someone reading over a shoulder. It is the keyboard learning the
password and offering it as a suggestion in a different app.** The incognito
indicator in the screenshot is Gboard confirming it will not.

**A mask that can be copied is decoration**, so Copy and Cut are refused, and
the toolbar drops them rather than showing buttons that do nothing. Paste
stays: text arriving is not text leaving.

**Bullets are counted by `char`, not by grapheme, and that is deliberate.** A
grapheme is the better unit in the abstract, but the shell steps the caret and
Backspace by scalar, so a grapheme mask would paint one bullet where the caret
has two places to stand. **A second way of counting inside one field is worse
than a coarse one used everywhere.** Whether editing should be grapheme-aware
is a real question and a codebase-wide one; a test records this so that
whoever answers it moves this too.

**The first version put the caret in the wrong place, and the user's
description of it named the bug.** Typing into a password field left the caret
part way along and it could never reach the end; the report added that "the
longer the value, the further forward it moves, about one character for every
three". That ratio *is* the defect: a bullet is three bytes in UTF-8, a caret is
a byte offset into the real value, and reading one as the other divides by
three. Six characters typed, caret after two bullets.

**It was not where it looked.** The obvious suspects were the shell's
`caret_geometry` calls, which measure text to place a caret; those were wrong
too and were fixed, but they drive the IME cursor rectangle and the
scroll-to-caret, not the caret anyone can see. The visible one comes from
`apply_focus_in` in the runtime, which attached the offset to the painted text
with `.min(len)` -- a clamp, where a conversion was needed. Selection and the
composing region had the same fault.

**Every offset that meets painted text now maps through one pair of functions**
(`masked_offset` and `unmasked_offset`, beside `mask` itself), and the
arithmetic the user observed is a test.

**`search` is one line, and that is the point.** It sets `IME_ACTION_SEARCH`
and nothing else, because a search field is a text field with a different key
in the corner. Building it proved the distinction the design rests on: **a
`type=` is a different control, and a keyboard is not a control.** `email`,
`tel` and `url` belong with `search` on the hint side, and are deliberately
still refused until that hint attribute exists.

## The clipboard, and a textarea driven by hand, 2026-09-23

Phase 2 of the inputs plan: Android's clipboard wired through
`ClipboardManager`, where it had been a stub. The stub was a data-loss bug,
not a missing feature: the drawn toolbar offered Cut on the phone, and Cut
removed the selection after a write that stored it nowhere. Cut now removes
nothing until the clipboard write has succeeded, on every platform.

Driven on the Spark 20 with Gboard, against a four-field test app (text,
textarea, password, search), each field's signal echoed on screen.

| Case | Result |
|---|---|
| Copy from one field, Paste into another from the toolbar | Pastes |
| Select all, Cut, Paste | **Doubled the text** when the Paste came from Gboard's clipboard strip, not the toolbar. Fixed, re-driven: once |
| Tap or select inside a scrolled textarea | **Landed one scroll-distance above the finger.** Fixed, re-driven: lands under it |
| Long press in an empty field | **No toolbar, so nothing to Paste with.** Fixed: Paste is offered |
| Select text in the first field on the page | **Toolbar drawn under the status bar**, hard to hit. Fixed: goes below the field |
| Drag inside an overflowing textarea | **Moved the caret; only the scrollbar scrolled.** Fixed: the text scrolls under the finger and flings |
| Type past the last visible line of a textarea | **Last line stayed half hidden.** Fixed, re-driven: fully visible |
| Paste a copied emoji; copy out to another app | Not reported separately |

**The doubled paste was the input connection's copy of the text going
stale.** An Android input connection keeps its own `Editable`, and only the
keyboard edited it. Everything Rux did to a field by itself (toolbar Cut,
Paste, Select all, a tap moving the caret) left that copy as it was. After Cut,
Gboard's copy still held the whole text with the caret at the end, and its
paste appended to it. The same fault put typing after a tap wherever the
keyboard last had the caret. The web shell has always resynced its hidden
input (`sync_web_ime`); Android now does the equivalent, rebuilding the
connection when the text changed and calling `updateSelection` when only the
selection did. **Copy never showed it, because Copy changes no text.**

**The textarea tap was the field's own scroll, left out.** The layout records
a field's text box before it shifts the field's children by their scroll, and
the tap-to-text conversion added only a one-line field's horizontal scroll. So
at the top of the field it was right, and after scrolling it was wrong by
exactly the distance scrolled, which read as coming and going.

**The hidden last line had two causes, and fixing one proved nothing.** The
shell scrolled until the line met the box's edge rather than its padding, and
the layout's maximum scroll ended at the last child without the container's
end padding, so no amount of asking could reach the right place. Scrollable
overflow now includes the end padding, as css-overflow-3 and every current
browser have it. **That changes every scroller with bottom padding**, which
can now scroll far enough to show it.

**The toolbar fixes are for the drawn toolbar**, which Android replaces with
`ActionMode` in phase 5. The web keeps the drawn one, so they are not wasted.

## Field attributes and events, 2026-09-23

Phase 3 of the inputs plan: `disabled`, `readonly`, `maxlength`, `inputmode`,
`enterkeyhint`, `autofocus`, and `@input` / `@change` / `@focus` / `@blur`.
The build side is under test in `crates/rux-runtime/tests/field_attributes.rs`
and `maxlength`'s trim in `fit_length_tests`. Everything the shell does with
them (keystrokes, focus, the keyboard) is not, and is driven here.

**Driven on the desktop without hands, and only partly.** A probe with an
`autofocus` field, a `readonly` one, a `disabled` one and a `:disabled`
button: the autofocused field took focus and its `:focus` ring at load, and
`@focus` ran and printed; the disabled field and button drew their `:disabled`
colour. **No keystroke could be delivered**: `SendKeys` was refused the
foreground, and messages posted straight to the window were ignored. The
control, a plain field focused by `mounted`, took no keys through the same
harness either, so this says nothing about the code. Typing is a hand case.

Written before the phone session. Results are filled in as driven.

| Case | Where | Expect |
|---|---|---|
| Open a page with an `autofocus` field | phone, desktop | Caret in it and the keyboard up, with no tap |
| Type 7 letters into `maxlength="5"` | phone, desktop | Stops at 5; nothing is swallowed from the end |
| Home, then type in a full `maxlength` field | desktop | Nothing inserted, the end is kept |
| Paste 10 characters into `maxlength="5"` with 2 in it | phone | First 3 of the paste land |
| Tap a `readonly` field | phone | Caret and selection work, **no keyboard**, toolbar offers only Copy and Select all |
| Type or Backspace in a `readonly` field | desktop | Nothing changes |
| Tap a `disabled` field, its label, a `disabled` button | phone, desktop | Nothing at all |
| `inputmode` numeric, decimal, tel, email, url | phone | Digits; digits and a point; phone pad; `@` to hand; `/` to hand |
| `type="password" inputmode="numeric"` | phone | A PIN pad, and Gboard suggests nothing |
| `enterkeyhint` go, send, search, next, done | phone | The action key's label says so |
| Action key on `next` | phone | Focus moves to the next field, keyboard stays |
| Action key on `done` | phone | Field loses focus, keyboard goes down |
| Type, then tap another field | phone | `@change` then `@blur` on the first, `@focus` on the second, in that order |
| Leave a field without changing it | phone | `@blur` only, no `@change` |
| Enter in a changed one-line field | desktop | `@change` once; leaving afterwards does not fire it again |
| `@input` that writes the field in upper case | phone | Text is upper-cased as typed and the keyboard does not double it |
| Choose a different option in a select | phone | `@change` with the option; choosing the same one does not fire |
| Toggle a checkbox with `@change` | phone | `event.value` is the new state |

**Driven on the Spark 20 the same day**, against a sign-up showcase (a
two-step form using every attribute above, events logged on screen). The user
reports every case working. Seen in their screenshots: `autofocus` raising the
keyboard at launch, the email keyboard with `@` and a Next action key, the
`readonly` referral code selected with a toolbar of only Copy and Select all,
the textarea's `@input` counter at "60 characters left", and `@change` on the
select logging `Tanzania`. The desktop keystroke cases remain undriven, for the
harness reason above.

**The same session reopened the selection toolbar**, by setting Rux's beside
WhatsApp's on the same phone. Three differences, all phase 5 work:

- **Highlight colour.** WhatsApp tints the selection in its accent (green at
  partial alpha); Rux uses one fixed blue-grey for every app.
- **Handles.** WhatsApp draws a teardrop handle at each end of a selection,
  and a single one under the caret after a tap or a long press on empty text.
  Rux draws none, so a selection cannot be adjusted by finger.
- **The toolbar itself.** The system's floating toolbar is a rounded dark
  surface with no dividers, offers Autofill and an overflow arrow, and matches
  every other app on the phone. Rux's drawn one has borders, dividers and a
  different type, and reads as foreign.

## Numbers, switches, sliders and dates, 2026-09-23

Phase 4 of the inputs plan: `type="number"`, `switch`, `slider` and `date`.
The build and the document are under test in
`crates/rux-runtime/tests/new_controls.rs`, including the slider's generated
script run through the real engine (a tap, a drag, a fractional step, a tap
with no pointer). The number and date parsers are under test in the shell.
The keyboard, the finger, the axis claim and the platform picker are not, and
are driven here, against `rux-harness/phase4-controls` (six numbered sections,
events logged at the top).

Written before the phone session. Results are filled in as driven.

| Case | Where | Expect |
|---|---|---|
| Tap the number field | phone | A number keyboard with a minus sign and a decimal point |
| Type `-`, then `1.`, then `1.5` | phone, desktop | The field shows each as typed; `qty` stays 2 through `-` and `1.`, then reads 1.5; `type` says `f64` |
| Type a letter into the number field | desktop | It stays in the field; `qty` does not change |
| Clear the number field, then tap elsewhere | phone | Empty while focused (placeholder shows), then the last number comes back |
| `24,000` on an English phone | phone | `qty` reads 24000; `2,5` reads 25; `1.234,5` stays a draft |
| `@input` and `@change` on the number | phone | `input` fires only when the number changes; `CHANGE` once on leaving |
| `inputmode="numeric"` on a number | phone | A digits-only pad |
| Tap each switch | phone, desktop | The thumb jumps to the other end, the track turns blue (green for the second); `CHANGE wifi true/false` |
| Tap the disabled switch | phone | Nothing |
| Tap along the volume slider | phone, desktop | The thumb lands under the finger, snapped to whole steps; one `input` and one `CHANGE` |
| Drag the volume thumb sideways | phone, desktop | The value follows the finger; `input` per step, `CHANGE` once on lifting |
| Drag the pink slider | phone | 0.1 steps, reading `0.3` and never `0.30000000000000004`; the swatch fades |
| Swipe up or down starting on a slider, and on a switch | phone | The page scrolls; the slider does not move |
| Tap the first date | phone | The platform date picker, on 15 October 2026, with days before September and after December greyed out |
| Choose a day, then dismiss with Back | phone | The day is written and `CHANGE due` fires; Back leaves the day alone |
| Tap the empty date | phone | The picker opens on today |
| Tap the read-only date | phone | No picker |
| Type `2026-9-3` into a date | desktop | Written back as `2026-09-03` on leaving; a half-typed date never reaches the signal |
| A screen reader on each control | phone | Announced as a number field, a switch, a slider with its value, a date |

**First phone results, same day.** The date picker opened on today for the
empty field. Dragging the volume slider back and forth logged one `input` per
whole step and one `CHANGE` on release, and the thumb **hops from step to
step**, as the user put it "just like the switch". That is the step doing its
job: HTML's range input and Android's discrete `SeekBar` both snap while
dragging, and `step="any"` is the continuous one. The switch's jump is the
missing slide animation, a gap already written down.

**Second round, same day, from the user's screenshots.** Typing `-0.356`
digit by digit logged `input 0 · -0.3 · -0.35 · -0.356` with `type f64`
throughout, and `-23.3` in the second field gave `age + 1 = -22.3`: the draft
rule holds. Two drafts that are not numbers behaved as decided, and are worth
knowing about. `,959494956262.22` showed as typed while `age` held
`0.959494956262`, the last text that *was* a number (a leading comma read as
the point). `284846,65946564,659594` held `284846.65946564` for the same
reason. Nothing marks such a field as not holding what it shows; that is
`:invalid`, phase 6. **The comma rule guessed**: `24,000` typed as a thousand
read as 24, and caught the user out. HTML and Android both refuse `24,000`
in a number field; the user chose the forgiving answer instead, and it is
built: the decimal separator is the device language's, and the other one is a
thousands separator before the point. Swiping
up and down starting on a slider scrolled the page and left the slider alone.

The keyboard on this phone is not Gboard, and it offered the same keys (minus,
comma, point, space) for `type="number"` and for `inputmode="numeric"`. What
Android is told differs; which keys appear is the keyboard's decision.

**The screen reader case cannot pass yet**, and asking for it here was a
mistake in the table. Rux publishes its accessibility tree only on the desktop:
accesskit is not built for Android or the web, so TalkBack finds nothing inside
a Rux app at all. That is a gap far wider than this phase, and it is recorded
as one.

**A defect the log itself showed, outside this phase.** The event log is a
`<text>` with `height: 72px; overflow: clip`, and its lines ran down over the
whole page. `overflow` clipped a node's *children* and never its own glyphs,
and a text has no children. Fixed in `rux-layout` (the glyphs are painted
inside the clip) and pinned by `crates/rux-runtime/tests/text_overflow.rs`,
which fails without the fix. Re-driven on the phone: twenty taps on a switch
fill the log and it stops at its border.

## Native selection on Android, 2026-09-23

Phase 5 of the inputs plan: the platform's text menu, selection handles,
`PROCESS_TEXT`, `::selection` and the platform highlight. The cascade is under
test in `crates/rux-runtime/tests/selection_style.rs` and the handle geometry
in the shell; the finger, the menu and the other apps are driven here, against
`rux-harness/phase5-selection` (seven numbered fields). Rows marked *adb* were
driven over `adb shell input` and read from `screencap`; the rest are for a
hand.

| Case | Where | Expect | Result |
|---|---|---|---|
| Long press a word | 1 | The whole word selected, a teardrop at each end, the platform menu: Cut, Copy, Paste, Share, then an overflow | adb: pass, "brown" selected. Before a fix it took "br": the first move after the press cut the word back to the finger |
| Overflow | 1 | Select all, then the `PROCESS_TEXT` apps | adb: pass, Select all and "Ask Gemini" |
| Drag the end handle right | 1 | The selection grows by the finger, the start stays, the menu steps aside and returns on lift | adb: pass, "brown" became "brown fox" |
| Drag a handle past the other | 1 | The ends swap sides; the selection never collapses to nothing || unverified at the v0.8 freeze (2026-10-13): no phone |
| Back with a selection | 1 | The selection goes; the app stays open | adb: pass |
| Plain tap on text | 3 | Caret only, no handle, no menu | adb: pass |
| Long press after the last word | 3 | Caret at the end, the caret handle, Paste and Select all; all gone after about 5 seconds idle | adb: pass, at 3 seconds; the user then asked for 5 as 3 was too short |
| Tap the caret handle | 3 | The menu toggles; the handle's 5 seconds restart || unverified at the v0.8 freeze (2026-10-13): no phone |
| Drag the caret handle | 1 | The caret follows the finger, the field scrolls when it reaches an edge || unverified at the v0.8 freeze (2026-10-13): no phone |
| `::selection` and `accent-color` | 3 | Gold highlight, dark letters, orange handles | adb: pass |
| Default colours | 1 | Highlight and handles in the phone's own accent, as in WhatsApp's fields || unverified at the v0.8 freeze (2026-10-13): no phone |
| Password | 4 | The run of bullets selects as one; menu offers Paste only (Select all is gone once all is selected) | adb: pass for the selection; Select all fix re-driven below |
| Read-only | 5 | Copy, Share, Select all and the apps; no keyboard | adb: pass |
| Copy | 1 | Text on the clipboard, the selection lets go, caret at its end || unverified at the v0.8 freeze (2026-10-13): no phone |
| Translate or Gemini on a selection | 1 | The app opens on the selected text; if it answers, the answer replaces the selection || unverified at the v0.8 freeze (2026-10-13): no phone |
| Share | 1 | The share sheet with the selected text || unverified at the v0.8 freeze (2026-10-13): no phone |
| Paste into a list row | 6 | Stays in that row. Before this phase paste, cut and a committed composition refocused a field with no row, so an input in an `r-for` or a component lost focus mid-edit | adb: pass after a second fix. The user found cut copying but the field keeping its text: `r-model="item.name"` wrote to the loop variable, a copy, so no edit in a row ever stuck. Now Cut empties row 2 and Paste after "gamma" gives "gammabeta" in row 3 |
| Password with a space, long press on the bullets | 4 | All of it selected, not the part on one side of the space | adb: pass ("hunter2 hunter2") |
| Password, long press past the bullets | 4 | Caret at the end, its handle, Paste and Select all | adb: pass |
| Long press in the empty field | 7 | Paste (if the clipboard has text), the caret handle || unverified at the v0.8 freeze (2026-10-13): no phone |
| Caret menu contents | 3 | Paste only with something on the clipboard, Select text, Select all | adb: pass. First build: the menu never showed when the long press also focused the field, because the keyboard attaching restated the focus and that closed the menu; now only a caret that moves closes it |
| Select text | 3 | Takes the word before the caret: "letters" | adb: pass |
| Handles in the textarea | 2 | Across lines; a handle whose end scrolls out of the field disappears || unverified at the v0.8 freeze (2026-10-13): no phone |

**Seen while driving, outside this phase:** a field low on the page is
focused under the keyboard and the page does not scroll it into view; and Cut
or Paste raises the keyboard even when it was down, because a text change
rebuilds the input connection through the call that also shows the keyboard.
Both are on the watchlist.

**The menu sits below the selection near the top of the screen.** On field 1
there is no room between the status bar and the text, so the platform's own
placement rule puts it under the handles, over the next field. That is
`FloatingToolbar`'s decision, the same one it makes for a `TextView`.

## Forms, 2026-09-23

Phase 6 of the inputs plan: `role="form"`, submitting, the checks and the
pseudo-classes that show them, the action key, and a field the keyboard
covers. What a submission checks and sends is under test in
`crates/rux-runtime/tests/forms.rs`; the keys, the keyboard and the screen are
driven here, against `rux-harness/phase6-forms` (form A, fields 1 to 7 and
Join; field B outside any form; form C, a search; field 8 low on the page).
*desktop* rows were driven in the window with SendKeys.

| Case | Where | Expect | Result |
|---|---|---|---|
| Action key on each field | A 1 to 5, 7 | Next on 1, 2, 3 and 4; Go on 7. The textarea (6) shows Enter || unverified at the v0.8 freeze (2026-10-13): no phone |
| Next | A 1 | The caret moves to 2, then 3, then 4, then 6; the checkbox is passed over; the keyboard stays up | desktop: pass, with Tab-style Enter before the Enter rule changed |
| Next into the textarea, then out | A 6 | Enter makes a new line; tapping 7 moves on || unverified at the v0.8 freeze (2026-10-13): no phone |
| Go with bad values | A 7 | Refused: 2, 3, 5 go red, the caret goes to the first bad field, `errors` lists why, `tries` counts 1 | desktop: pass |
| Nothing red before it is touched | A | A fresh form shows no red; a field goes red or green only after it was changed and left | desktop: pass |
| Join with good values | A | `taps` and `tries` count 1, `sent` shows every value, `age` a number, `terms` true | desktop: pass |
| Age below 18 | A 4 | Refused with "Value must be 18 or more." | desktop: pass |
| Tap the label "1. name" | A | The caret goes to field 1 | desktop: pass |
| The button's label | A | "Join" shows, written without a `<text>` || desktop: pass 2026-10-13 (release build) |
| Keyboard Enter in field 1 | A, desktop or a hardware keyboard | Submits (refused, since the form is empty); Tab moves to 2 || desktop: pass 2026-10-13, release build: refused, `tries: 1`, the three errors listed, the caret stays on 1; Tab then moves to 2 |
| Done outside a form | B | The key says Done and closes the keyboard || unverified at the v0.8 freeze (2026-10-13): no phone |
| Search | C | The key says Search; with text it submits and `searched` shows it; empty, it is refused and the caret stays || unverified at the v0.8 freeze (2026-10-13): no phone |
| A field under the keyboard | 8 | Scroll so 8 is low on the screen, tap it: the page moves it above the keyboard | adb: pass on the second build. The user found the first covered: it waited for the window to shrink, and from Android 11 `adjustResize` never shrinks it (the frame stayed 720x1612 with the keyboard up). Now the keyboard's inset is read and the page is laid out above it |
| Next after typing a word | A 1 | The caret moves on, and the typed word stays | adb and by hand: pass on the third build. The first two never moved: the input method's Enter is dispatched from no device and never reaches the window, so Next had never worked, only been reported as working. Now Enter comes over JNI |
| Close the keyboard after a reveal | C | The page goes back to where it was before the field was moved; a page the person scrolled meanwhile stays put | adb: pass. Asked for by the user. Once, the tap that raised the keyboard also showed the caret handle and Paste; not reproduced |
| Autofill suggestions | D email | Tap it: the password manager's accounts appear under the field or in the keyboard strip; the caret menu offers Autofill | adb: pass, both the dropdown under the field and Gboard's inline strip |
| Pick a suggestion | D email | That field fills, the caret after the text; form A below is untouched | adb: pass on the third build. The first offered every field on screen and Google also filled A's name and email; the second filled A but wiped D, because the keyboard's connection was restarted without a new token |
| Sign in, then save | D | "Save password to Google?" with the address and the password typed | adb: pass. Answered Not now, since Save would store a test password in the user's account |
| `autocomplete="off"` | any | No suggestions, no Autofill item || unverified at the v0.8 freeze (2026-10-13): no phone |

## Coming back after Android kills the app, 2026-09-23

Phase 7 of the inputs plan. Android reclaims a backgrounded app whenever it
wants the memory, and on the Spark 20 it wants it within a second of Home, so
"switch away and come back" used to mean "start again at the first page". The
activity now keeps the history (each entry with its scroll), the focused
field (text and caret) and the text of every other field on the page, as native
Android keeps every `EditText`'s, in `onSaveInstanceState`, and puts them back
before the first frame. Other signals are not kept: an app's data is the app's. The history
half is under test in `crates/rux-runtime` (`a_restored_app_is_where_it_was`,
`a_restored_history_goes_through_the_guard`). Driven against
`rux-harness/phase7-restore`: a nav bar, a list of 80 rows, an item page of 60
lines, and a form page with a text field, a password, a number and a textarea.
*adb* rows were driven over wireless adb: Home, `am kill` (which ends only a
backgrounded process, as the low-memory killer does), then the launcher intent.

| Case | Where | Expect | Result |
|---|---|---|---|
| Page and scroll | item page | Open the list, scroll, open a row, scroll it, Home, kill: reopening shows the same item at the same line | adb: pass (`/item/20` at line 14, in a new process) |
| Back after a restore | item page | Back lands on the list at its own scroll | adb: pass |
| Focused field and its text | form, note | Type, Home, kill: reopening shows the text, the field focused, the keyboard up | adb: pass |
| Caret inside the text | top-level field | Put the caret after the first letter, kill: typing after the restore goes in there | adb: pass ("h\|it", then "s" made "hsit") |
| A password | form, secret | Comes back focused and **empty**, with the password keyboard | adb: pass |
| A textarea | form, long | Two lines come back with the line break | adb: pass |
| A number half typed | form, age | "42." comes back as typed, with the number keyboard | adb: pass |
| Other signals | form | `typed` and the button's count start again; one `@input` runs for the restored text | adb: as designed |
| A guarded page | any | Signed out in the new process, the guard turns the restore away | runtime test only |
| "Don't keep activities" | any | The activity is destroyed with the process alive; coming back must not crash | Not provoked: neither the phone nor the emulator applied the setting when it was set over adb |
| The activity rebuilt in the same process | form | Change the system font size with the app open: it keeps working | emulator: **failed, then fixed.** Android rebuilt the activity in the same process, the app showed its last frame and was killed as not responding. The manifest now claims every configuration change, so nothing rebuilds it; re-driven, the font size changed twice and the app kept taking taps in the same process |
| Reopened from Recents | list | Kill in the background, tap the app's card: the list comes back at its scroll | emulator: pass (a new process, `/list` at row 12) |
| Reopened from the launcher icon, by hand | any | As above, from the real icon rather than the adb intent || unverified at the v0.8 freeze (2026-10-13): no phone |
| Tap to move the caret in a component field | form, note | The next letter goes in where the tap put the caret | emulator: pass. The phone's miss was a lost tap |
| Every field's text | form, and the top-level field | Fill the top-level field, note, secret and age, leave focus in the textarea, kill: every field but the password comes back, the textarea focused | emulator: pass. note's `@input` ran once for its restored text; the password came back empty |
| Every field's text, again on the final build | form | "hzello" in note, "oh" in the textarea, kill | emulator: pass |

Found alongside, and fixed the next session: tapping inside a word the
keyboard was still composing left the next letter doubled ("hello", tap after
the h, "z" gave "hzelloo"), in any field. Driven on the emulator with
AnySoftKeyboard's own keys, and a log of every input connection call found two
things the input connection did not do that a `TextView` does:

- **It never confirmed an edit.** A `TextView` calls
  `InputMethodManager.updateSelection` after every edit the keyboard makes;
  Rux only called it for caret moves of its own. The keyboard's idea of the
  caret stayed where the field was first focused, so when the tap came it
  re-took the word one character short (`setComposingRegion(-1, 4)`), and the
  "z" replaced "hell" and left the "o". Each edit is now confirmed at the end
  of the keyboard's batch, and a tap keeps the composing region and reports
  it, leaving the keyboard to decide what the word becomes.
- **It answered `getExtractedText` with null.** On Backspace AnySoftKeyboard
  asks for it to place the caret in the whole text before re-taking the word
  around it; with null it took the caret to be at 0, and "hza|ello" plus
  Backspace gave "hzellollo". It now answers, and sends later changes to a
  keyboard that asks to watch.

| Case | Where | Expect | Result |
|---|---|---|---|
| Tap inside the word being composed | form, note | "hello", tap after the h, "z": "hzello", caret after the z | emulator: pass (was "hzelloo") |
| Keep typing there | form, note | "a": "hzaello" | emulator: pass |
| Space mid-word | form, note | Commits: "hza ello" | emulator: pass |
| Backspace, three times | form, note | "hzaello", "hzello", "hello", caret after the h | emulator: pass (was "hzellollo") |
| Another field while composing | note, then long | Tap the textarea mid-word and type: note keeps its text, nothing leaks across | emulator: pass |
| The same, with Gboard on the phone | phone | As above || unverified at the v0.8 freeze (2026-10-13): no phone |

adb's injected keys still garble a field on the phone under Gboard but type
cleanly on the emulator under AnySoftKeyboard, so that one needs the phone
again.

Three defects came out of driving this, none of them phase 7's own logic:

- **`rux run --device` started the app with a bare `am start -n`.** The task's
  root intent then did not match the launcher's, so reopening stacked a fresh
  activity on the task and the saved state was never read. It now starts the
  app as the launcher does.
- **A field inside a component with an `@input` lost every keystroke.**
  Handlers were baked with the instance's own state as it was at the last
  build, so `@input="typed += 1"` wrote the field's previous text back over
  what had just been typed. Every platform, not only Android; `tests/input_in_a_component.rs`
  now covers it with the handler taken from the laid-out tree, and fails
  without the fix.
- **A configuration change Android was not told the app handles** (font
  size, language, a Bluetooth keyboard) rebuilt the activity in the same
  process, which a Rux app cannot survive: winit stays on the old one. The
  generated manifest now lists every change API 26 knows.

## Hot reload on Android, 2026-09-23

`rux run --device` now stays running after it starts a dev build, watches the
project and sends every changed file to the app, which reloads. Driven on the
`rux_test` emulator against `rux-harness/phase7-restore`, with the phone
attached too, so it was also the first run of `--serial`.

| Case | Where | Expect | Result |
|---|---|---|---|
| Connect | any | After the install the terminal says "the app is connected"; logcat `-s rux` says the port | emulator: pass |
| Edit a page | home | Change a heading's text and colour, save: the screen changes without a build | emulator: pass, about three seconds from save to screen |
| Edit off the root route | list | On `/list`, edit `list.rux`: it reloads and stays on `/list` | emulator: pass |
| A broken file | list | The error overlay over the last good screen; fixing the file clears it | emulator: pass. The overlay named `app.rux` rather than `components/list.rux`, and it draws under the status bar |
| The app restarted | any | Force-stop and reopen: it dials back in on its own and catches up | emulator: pass |
| Two devices | any | `--serial emulator-5554` picks one; without it, a terminal is asked which | emulator: `--serial` pass; the question not yet driven by hand |
| A release build | any | `--release` installs and exits, with no socket and no network permission | tested in `apk.rs`, not driven |
| On a phone, over wireless adb | phone | As above || unverified at the v0.8 freeze (2026-10-13): no phone |

## `outline`, and the focus ring as one, 2026-09-24

Watchlist #4. The ring was drawn by the shell on every focus, tapped or tabbed,
in one fixed look nothing could change. It is now the default stylesheet's
`:focus-visible { outline: auto }`, and `outline` is honoured on any element.
Under test in `crates/rux-runtime/tests/outline.rs`. Driven in the desktop
window against `rux-harness/outline-probe.rux` with `outline-drive.ps1`
(SendKeys for Tab, `mouse_event` for clicks).

| Case | Where | Expect | Result |
|---|---|---|---|
| An outline on a box nobody focused | the green card | Drawn outside the border, following its 12px corners, 4px out | window: pass |
| Tab to a plain button | plain | The default ring, following the button's corners | window: pass |
| An author's ring | custom | `outline: 3px solid` yellow, 3px out, instead of the default | window: pass |
| `outline: none` | none | No ring; the author's focus background instead | window: pass |
| Tab into a field | the field | The ring | window: pass |
| Tab into a list that scrolls | row three | The list scrolls to it; the ring is clipped by the list, as in a browser | window: pass. The ring's lower edge is cut where the row sits flush with the list's edge |
| Click a button | plain | Its tap runs and **no ring** shows | window: pass (`taps: 1`, no ring) |
| Click a field | the field | The ring shows after a click too | window: pass |
| Shift+Tab after a click | none | Keyboard again, so focus shows | window: pass |
| On a phone | any | A tapped button shows nothing; a field shows the ring || unverified at the v0.8 freeze (2026-10-13): no phone |

Found alongside, and fixed the same day: focusing "none" by Shift+Tab
scrolled the list below it back to the top. Scrolling focus into view moved
every scroller the element overlapped sideways, not only the ones it sits in.
The layout now records which scroller holds each element and each scroller,
and only that chain moves. Re-driven: row three, then the field by a click,
then Shift+Tab to "none", and the list stays where it was.

## Deep links on Android, 2026-09-24

`scheme` and `link-hosts` in `rux.toml`, a `singleTask` activity, and
`rux run --device --route` sending a real VIEW intent. Driven on the `rux_test`
emulator against a scratch app with `/`, `/user/:id`, `/login`, and `/admin`
guarded to redirect to `/login`. Under test in `manifest.rs`, `apk.rs`,
`device.rs` and the shell's `link_route`.

| Case | Where | Expect | Result |
|---|---|---|---|
| Cold link | `--route "/user/7?tab=2"` | Opens on `/user/7`, `query.tab` is 2, nothing to go back to | emulator: pass |
| Warm link | on `/`, send `linktest://admin` | The same process takes it (no second activity); the guard redirects to `/login`; Back is possible | emulator: pass, same pid |
| Back after a warm link | `/login` | Back returns to `/`, where the person was | emulator: pass |
| The launcher icon while running | Home, then the icon | Same page, the old link not replayed | emulator: pass |
| Recents after Back closed it | Back out, reopen from Recents | Fresh at `/`; the link that first built the task is not replayed | emulator: pass |
| A link after Android killed it | on `/user/7`, Home, `am kill`, send `linktest://login` | Restored to `/user/7`, then `/login` pushed on top; Back returns to `/user/7` | emulator: pass |
| `assetlinks.json` | `rux build` with `link-hosts` | Written beside the APK with the id and the debug key's SHA-256, and the URL to serve it at printed | emulator build: pass; content checked by eye |
| A verified https link | a real domain serving the file | Tapping `https://<host>/x` in a browser opens the app on `/x` with no chooser | not driven: needs a served domain |
| A link tapped in a browser | phone, Chrome | `myapp://x` in a page opens the app | not driven |

## Inputs in a phone's browser, 2026-09-24

The web half of the inputs plan: everything the Android app learned in phases
2 to 7, checked against the web build. Driven in Edge on the desktop with
touch emulation over CDP (`pointer: coarse` true, taps as touch events), which
exercises the shipped build but not a real phone keyboard. The page is
`rux-harness/web-parity/` (outside the repo), with a driver that reads the
hidden input, the pickers and session storage back as text.

Before this the audit found: Enter did nothing at all (no submit, no Next, no
new line in a textarea), select and date opened drawn controls, a discarded
tab came back empty, and `env(safe-area-inset-*)` and `prefers-reduced-motion`
always answered "none". Driving it found one more: a textarea's text went
through a hidden `<input>`, which drops line feeds, so the first letter typed
after a new line flattened the whole text.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Next | tap the first of two form fields, Enter | the second field takes the caret; the key reads Next, then Go | Edge touch: pass |
| Go submits | Enter in the second field | `@submit` runs with both values | Edge touch: pass |
| Done outside a form | tap a loose field, Enter | the key reads Done, the keyboard goes | Edge touch: pass (hidden input blurred) |
| Textarea new line | tap a textarea, Enter, type `x` | `note`, new line, `x` in the field and the signal | Edge touch: pass after the `<textarea>` twin |
| Select | tap a select | the browser's own picker, on the current option; choosing fires `@change` | Edge touch: picker element shown with the options; choice by script: pass |
| Date | tap a date | the browser's date picker with `min` and `max`; choosing fires `@change` | Edge touch: pass (choice by script) |
| Password | tap a password field | hidden input is `type="password"` | Edge touch: pass |
| Reload keeps the page | type in a field, reload | the field comes back focused, with its text and caret; other fields keep theirs | Edge touch: pass |
| A new visit starts fresh | type, then open the address again | nothing restored | Edge touch: pass |
| Keyboard over a low field | phone, Chrome, tap the lowest field | the page shortens and the field stays above the keyboard | not driven: needs a phone |
| Pickers on a phone | phone, Chrome | the native select sheet and date dialog, by hand | not driven: needs a phone |
| Safe area | phone with a notch, built page | `env(safe-area-inset-top)` non-zero | not driven: needs a phone |
| Gboard in Chrome | phone | composition, Backspace, Next/Go labels on the real keyboard | not driven: needs a phone |

### Driven again before the v0.8 freeze, 2026-10-13

The interpreter, the IR and the layout engine were all replaced after the
table above was driven, so it was driven again on `6f7311e`, the same page and
driver, the web build rebuilt from that commit. One case was added: a number
field.

| Case | Result |
|---|---|
| Next, Go submits | Edge touch: pass (`sent one two`; the keys read Next, then Go) |
| Done outside a form | Edge touch: pass |
| Textarea new line | Edge touch: pass (`note`, new line, `x`) |
| Select, date | Edge touch: pass (`fruit plum`, `day 2026-07-09`; choices by script) |
| Password | Edge touch: pass |
| Reload keeps the page | Edge touch: pass for the focused field, its caret and the other fields, **but see the first finding below** |
| Number field | Edge touch: pass. The keyboard hint is `decimal`; typing `3-7` keeps every key; Done puts the field back to `3`, the last valid number, and fires no `@change` because nothing changed |
| The four phone cases above | still not driven: no phone |

Found:

- **A reload can bring back an older value than the one left.** Choose a
  fruit (`@change` writes `fruit plum` into the log field), then a date (the
  log becomes `day 2026-07-09`), then reload: the log reads `fruit plum`. The
  fields are put back as they were, then the select's `@change` is run again
  so what the app derives from the choice is rebuilt (`adopt_restored_select`),
  and that handler writes over the restored log. The date's `@change` is not
  run again, so the replay is not even in the original order. The same code
  runs on Android. **Fixed the same day, the owner's call: no handler runs on
  a restore** (no `@input`, no `@change`, no `@focus`). Re-driven: fruit, date,
  type in the textarea, reload: the log keeps `day 2026-07-09`, the textarea
  `noteQ` with its caret. The Android rows above that say an `@input` ran for
  the restored text describe the old rule. Not re-driven on the Android
  emulator; the code that changed is the same code on both.
- **A pointer that stops being a finger keeps a stale hidden input.** With
  touch emulation switched off between two runs, a tap focused the textarea
  without moving the browser's focus off the hidden input still holding `two`,
  and the next key replaced the textarea's text with `twox`. Only a device that
  changes its pointer type in the middle of a page can meet it (a tablet docked
  to a keyboard). Logged, not fixed: it needs that hardware to drive honestly.
- Not a defect: `gap` on the page did nothing, because a `<view>` is
  `display: block` by default, as in CSS, and a block container has no gap. The
  test page never said `display: flex`. Nothing warns an author about this.

## Props, and attributes nothing reads, 2026-09-24

Watchlist #5, #7 and #13. A component declares `prop label;` or
`prop size = 16;`, a component tag may pass only what it declares, and every
Rux element refuses an attribute it does not read. Under test in
`crates/rux-runtime/tests/props.rs`. Driven with `rux check` over the examples
and in the window: every example shot in the phone preview before and after
(`rux-harness/shoot-all.ps1`, then a pixel diff of the client area against the
previous night's shots).

| Case | Where | Expect | Result |
|---|---|---|---|
| The examples, once their components declare props | `rux check examples` | clean | desktop: pass, after declaring props in nine components |
| Every example still draws the same | phone preview, all 67 | no change but timing and hover | window: pass. Diffs only in animated examples and hover; `cart_row.rux` and `panel.rux` opened on their own went from load errors to drawing |
| A near miss on an element | `:key` on a `<text>` in `crew_section.rux` | an error suggesting `r-key` | desktop: pass. **A real one**, silently doing nothing since it was written |
| A route passing props | `router.rux`, `:crew` on two `<route>`s | an error until the views declare `prop crew;` | desktop: pass |
| A component checked on its own | `rux check examples/components/cart_row.rux` | loads; declared props say nothing; a document signal read by name is a warning | desktop: pass (it used to fail to load: its `computed` read a prop at script start) |
| A load-time error in a page with `mounted` | `@frob` on `lifecycle.rux`'s screen | reported | desktop: pass. It was not, before: see below |
| The editor, on a component tag | VS Code, typing an undeclared prop | the squiggle names the props it has | not driven: needs the extension rebuilt against this binary |

Found alongside, and fixed the same day: every load-time check (unknown
`@event`, valueless `r-else=""`, and now the attribute errors) was thrown away
in any document whose `mounted`, `computed` or `effect` ran, because each
rebuild replaced the overlay's list. `lifecycle.rux` with a bogus `@frob`
checked clean.

## `{ a: 1 }` as a map, 2026-09-24

A `{` followed by `name:` or `"name":` is a map, as in JavaScript, and `#{`
still is one. `rux fmt` rewrites `#{` to `{`, and the examples were migrated by
running it. Under test in `rux-script` (`bare_brace_maps`,
`braces_that_are_not_maps_are_still_blocks`), `rux-runtime`
(`conditional_class_bare_brace_form`,
`a_nested_map_does_not_end_an_interpolation`), `rux-fmt` (`maps.rs`) and
`rux-highlight`. Driven by shooting every example in the phone preview twice with
the same new binary: once from the migrated files and once from the `#{`
originals at `f5aeb53`, then diffing the two sets.

| Case | Where | Expect | Result |
|---|---|---|---|
| Migrated examples draw as the originals did | phone preview, every example, `{` against `#{` | identical but for timing and hover | window: pass. 68 shot each way; 55 identical in the client area, 12 differ by a caret or a hover fade in untouched files (same binary both times), and `nested-routes.rux` by the prose that was edited on purpose |
| `:class="{ dead: slow }"` chips | `router.rux` | the dead step greyed as before | window: pass, pixel-identical |
| A map in a list signal, a `push({ … })` | `recipes/message-list.rux` | the seeded messages, sides by `mine` | window: pass, pixel-identical |
| `path_for` with a bare map inside `{{ }}` | `nested-routes.rux` footer | `/crew/ada` | window: pass |
| `rux fmt` over the examples | `rux fmt` on the ten files that used `#{` | only the `#` removed, no re-indent | desktop: pass, 41 lines, each differing by `#` alone |
| The scaffold | `rux new`, then `rux fmt --check .` | clean | desktop: pass (`rux-cli` test) |

## Templates, type-checked, 2026-09-24

Step 5 of `docs/archive/language-build-log.md`: a file's template is checked against its script.
Under test in `rux-script` (`check.rs`, the rules) and `rux-runtime`
(`tests/type_check.rs`, the wiring). Driven with `rux check` from the debug
binary, on probe files written to be wrong and on every `.rux` in `examples/`
and in the apps built so far.

| Case | Where | Expect | Result |
|---|---|---|---|
| A misspelt field on an `r-for` variable | `{{ t.titel }}` over a `Task[]` | an error on that line suggesting `title` | desktop: pass |
| A `:class` map holding a record | `:class="{ active: t }"` | an error | desktop: pass |
| A number field bound to text | `<input type="number" r-model="name">` | an error naming both types | desktop: pass |
| A swipe direction that does not exist | `event.direction == "lefty"` | an error suggesting `"left"` | desktop: pass |
| A prop given the wrong thing at the tag | `kind="big"` for `"primary" \| "quiet"`, `:label` a number | an error each; the correct tag beside it silent | desktop: pass |
| `r-if` narrowing an optional field | `r-if="t?.note != null"` then `r-else`, both reading `t.note` | the `r-else` alone is an error | desktop: pass |
| A component checked on its own | its template reading its typed props | clean | desktop: pass |
| The examples and the apps | `rux check`, 83 files | nothing new | desktop: pass, no finding from the template in any of them |
| A form's `event.errors.email` | `tests/forms.rs`'s signup form | an error: only failed fields are there | desktop: pass. **A real one**: that handler raised whenever `code` failed and `email` did not |
| The overlay and the editor showing a template error | `rux run`, VS Code | the error, on its line | not driven |

## Props at run time, and `is`, 2026-09-24

Step 6 of `docs/archive/language-build-log.md`. Under test in `rux-script` (`validate.rs`, the
walk; `check.rs`, `is` narrowing) and `rux-runtime` (`tests/boundaries.rs`).
Driven with `rux run --route` from the debug binary on a probe project: a
`<stat>` given an `any` holding text for `prop value: number = 0`, a `<card>`
given a map with a bad `tag` for `prop task: Task? = null` (`Task` from a
types file), and `<route path="/task/:id">` into `prop id: int = 0`, shown as
`{{ id + 1 }}`.

| Case | Where | Expect | Result |
|---|---|---|---|
| A prop that does not fit | `:value` holding `"lots"` | overlay names `<stat>`, `:value`, the text, `number`; the default shows | desktop: pass, "does not fit = 0" |
| A prop that fits, beside it | `:value` holding `5` | nothing said, `5` shown | desktop: pass |
| A named type walked | `tag: "play"` against `"home" \| "work"` | an error naming `Task?` | desktop: pass |
| A route segment converted | `/task/41` | `42`, not `411` | desktop: pass |
| A route segment that cannot convert | `/task/abc` | overlay names the route and `int`; the default shows | desktop: pass, `1` |
| `rux check` on a routed page | the same project | nothing about the placeholder segment | desktop: pass, **after a fix**: the first run reported `"rux-check"` as a bad `int`, so every typed route parameter failed the check |
| `x is T` in a `mounted` body | an `any` against an imported `Task` | `true` | desktop: pass, under test |
| A `null` prop | `prop task: Task? = null`, read `task?.title ?? "(no task)"` | the fallback text | desktop: pass **after a fix**. Found here: a prop's value had no null, `null` arrived as `""`, and `?.` on text raised, in a program the checker passed. Older than this step. Fixed the same day with a null value of its own |
| Release build | the same probe from `cargo build --release` | the same errors | desktop: pass 2026-10-13, on a new probe in today's syntax (`prop value: int = 0` given `"lots"`, a `string?` prop given `none`): `rux check` and the overlay name `<stat>`, `:value`, the text and `int`; the page shows `0  5  (no task)` |

## Types in the editor, 2026-09-24

Step 7 of `docs/archive/language-build-log.md`: hover, completion after a `.`, and the quick-fix
that writes a parameter's type, all read from `rux check --format json
--types`. Under test in `rux-script` (`check.rs`, the table) and the extension
(`test/types.test.js`). The table was driven from the debug binary on a probe:
`Task` with an optional `note`, `sel: Task?`, a typed `label(t: Task)`, an
untyped `shout(s, n)` called as `shout("hi", 1)` and `shout("yo", 2)`, and
`{{ label(t) }}` in an `r-for`.

| Case | Where | Expect | Result |
|---|---|---|---|
| The table's positions | `rux check --types` on the probe | each name on its file line and column | desktop: pass, `t` in `t.title` at the column it is written |
| The guesses | the same | `s: string`, `n: number`, on the warning's line | desktop: pass |
| A template name | `{{ label(t) }}` | `t: Task` and `label`'s signature, by line | desktop: pass |
| An older `rux` on PATH | the extension with 0.7.1 | diagnostics as before, no error | under test only |
| Hover on a name, a field, a call | VS Code, after a save | `t: Task`, `title: string`, `fn label(t: Task): string` above the usual hover | not driven |
| Completion after `t.` and `sel.` | VS Code | the four fields; choosing `note`, or any field of `sel`, writes `?.` | not driven |
| The quick-fix | the lightbulb on `shout`'s warning | `: string` after `s`, `: number` after `n`, and one action for both | not driven |

## `async fn` and `await`, 2026-09-26

Step 6 of `docs/archive/language-build-log.md`. Driven in a desktop window with
`crates/rux-shell/examples/async_demo` (`cargo run -p rux-shell --example
async_demo`): `host::lookup(id)` answers from another thread after a second,
`host::store(x)` fails after half a second. The harness is
`rux-harness/async-drive.ps1`. Under test in `rux-script` (`tests/async_fn.rs`)
and `rux-runtime` (the `an_async_fn_*` tests).

| Case | Where | Expect | Result |
|---|---|---|---|
| A tap starts one | "Load user 1" | `loading user 1...` at once, the window stays responsive | desktop: pass |
| The answer arrives with no input | wait a second after the tap | `user 1: Grace, 31`, the window asleep until then | desktop: pass |
| A failed `await` caught | "Save (fails)" | `saving...`, then `could not save: the disk is read-only` | desktop: pass |
| A second call with new arguments | "Next id", then "Load user 2" | `user 2: Edsger, 32` | desktop: pass |
| A task in a component instance | a component's `mounted { fetch(); }` | its own state renders the answer | under test only |
| An instance closed while its task waits | `r-if` false before the answer | nothing written, nothing reported | under test only |
| An error nothing catches | `await` of a host function that fails | a warning naming the `async fn`, at the `await`'s file line | under test only |
| Web and Android | the same demo | the same | not driven: a host function is registered from Rust, and neither target has an app registering one yet |

## Script modules and stores, 2026-09-26

Step 7 of `docs/archive/language-build-log.md`. Driven in a desktop window with `rux run` on
`examples/store.rux` (a cart store in `examples/stores/cart.rux`, a bare
`examples/utils/money.rux`, a `<product>` card and a `<basket>` badge shown
twice), and on the two examples whose shared state moved into stores. The
harness is `rux-harness/store-drive.ps1` (`RUX_DOC` picks the document). Under
test in `rux-script` (`tests/modules.rs`) and `rux-runtime` (`tests/modules.rs`
and the `with_store` tests).

| Case | Where | Expect | Result |
|---|---|---|---|
| One store, read by the document and two components | `examples/store.rux` opened | both badges `0 items $0.00`, prices formatted by the money module | desktop: pass |
| A component writes the store through its function | "add" twice on flat white, once on sourdough | both badges `3 items $14.50`, each card counting its own line | desktop: pass |
| The document writes it too | "empty the basket" | both badges back to `0 items $0.00`, every card at 0 | desktop: pass |
| A component's own function beside another's of the same kind | "add" on olive oil | `1 item $11.00`: the basket's own `word()` says "item" | desktop: pass |
| Every row follows a store's signal | `examples/component-reactives.rux`, "toggle the sale" | every row's note says "on sale" | desktop: pass |
| A row's effect after its own quantity moves | then `+` on the first row | its note says `2 in the basket` | **Found a bug older than step 7**: the note stays at `1`, the same with the 7.3 binary on the old example. On the watchlist (#34). **Fixed 2026-10-13**: desktop, `+` on the first row, note `2 in the basket`, the other rows unchanged; the build before still says `1` |
| A leaving instance hands its state to a store | `examples/lifecycle.rux`, two marks on the left card, "close the cards" | `last card to leave: left card, holding 2 marks` | desktop: pass |
| Coming back is new instances | "open the cards" | instance numbers 3 and 4, `opened so far: 4`, marks empty | desktop: pass |
| A component does not see the document's signals | a card reading a document signal by name | not shown, and reported as not defined | under test only |
| What a module does not allow | a circle, a private name, a type picked without `type`, a pick from a component, a component used in a module, a `computed` in a module, a write from outside | each refused where it is written | under test only |
| Web and Android | the same examples | the same | web: pass 2026-10-13. `examples/store.rux` and its files built with `rux build --target web --release` and served: add twice, add once gives both badges `3 items $14.50`, each card its own count, olive oil makes `4 items $25.50`, "empty the basket" puts everything back to 0. Android: not driven, no phone |

## Native modules, 2026-09-27

Step 8 of `docs/archive/language-build-log.md`. Driven in a desktop window on
`examples/native-shop`, an app with a `native/` crate (`native/src/shop.rs`:
a `Product` record with a method, a `Till` resource with a `Result` and an
`async` method), built with `rux build` and with `rux run`. The harness is
`rux-harness/native-drive.ps1` (`RUX_EXE` the built app, `RUX_PROC` its
process name); shots in `rux-harness/step8-shots`. Driven overnight with
nobody at the machine: the screenshots are what was looked at. Under test in
`rux-native` (`tests/macros.rs`), `rux-bindgen`, `rux-script`
(`tests/native.rs`, the checker's native tests) and `rux-runtime`.

| Case | Where | Expect | Result |
|---|---|---|---|
| Rust records render, and a Rust method runs in a binding | the app opened | Tea, Bun, Jam with `price + tax = …` from `withTax`; Bun's optional note shown | desktop: pass |
| An async Rust method runs off the UI thread | "settle" on an empty till | `settling...` at once, the window live, then `TillError: nothing to settle` from the Rust `Err` | desktop: pass |
| A resource keeps its state across calls | Tea, Bun, Bun | `3 items, 5.9` (whole cents inside, never a float sum) | desktop: pass |
| Its async method succeeds | "settle" | `settled 3 items for 5.90`, the till back at `0 items, 0` | desktop: pass |
| `rux run` builds the crate in | `rux run examples/native-shop/app.rux` | the app opens | desktop: pass |
| A change to the Rust rebuilds and restarts | a fourth product added to `shop.rs` while it runs | the window comes back with Oats, about eight seconds later | desktop: pass |
| `rux check` knows the Rust without building it | a copy with `shop.catalog()`, `till.rng(p)`, a `float` into a `string`, and a Rust export returning a tuple | each reported where it is, the tuple at its `.rs` line, and nothing compiled | CLI: pass |
| What cannot cross | `&mut self`, a private field on a value struct, a generic fn, `Rc`, a map keyed by `u32` | each refused at the export with the reason | under test only |
| Overflow and panics | `u64::MAX` returned, `300` into a `u8`, a panicking export | thrown as `overflow` and `panic`, caught by `catch` | under test only |
| Web and Android | the same app | the same | not driven: an async export on the web needs `rux::set_spawner`, and no phone this week |

## Records in their declared order, 2026-09-28

Step 10, track (c) of `docs/archive/language-build-log.md`: a record keeps its fields in slots,
in the order its type declares them. Driven with `rux run` in a desktop
window on `rux-harness/track-c/records-probe.rux` (`type Pt = { y: int, x:
int, label?: string }`, declared in an order that is not alphabetical, so a
sorted display would show). The harness is `rux-harness/track-c/shoot.ps1`,
the shot beside it. Under test in `crates/rux-script/tests/records.rs` and on
both engines in `rux-aot-tests` (corpus script 13).

| Case | Where | Expect | Result |
|---|---|---|---|
| A record shows in its type's order | `{{ pt }}` | `y: 2, x: 1` | desktop: pass |
| An optional field never given is left out | `{{ bob }}`, `{{ cat }}` | `name: bob`; `name: ann, pet: tom` | desktop: pass |
| `keys` goes in the same order | `{{ keys(pt) }}` | `y, x` | desktop: pass |
| A row keeps its order through the runtime | `{{ p }}` in an `r-for`, and `show(p)`, a function handed the row back | the two alike, `y: 4, x: 3` and `y: 6, x: 5, label: five` | desktop: pass |
| A typed loop over records | `{{ total(pts) }}` | `90` | desktop: pass |
| A row handed to a tap handler | a `@tap="pick(p)"` that stores `p` and shows it | the stored record in its type's order | not driven: injected clicks never reach the window here |
| Compiled | the same app, `rux build --release` | the same | not driven in the window; both engines agree in `rux-aot-tests` |

## The app's window, 2026-10-12

MS-002 in `docs/field-reports/mava-studio-2.md`: the title from `[app] name`,
the size from `[window]` in `rux.toml`. Driven on a scratch project outside the
repository (`name = "Window Check"`, `width = 1100`, `height = 700`, `min-width
= 900`, `min-height = 600`), reading the window's title, client size and
maximized state through user32 at 1.5x scale. The `rux build` row is also
MS-001: no `--rux-source`, from outside the checkout. Under test in
`manifest.rs` and `build.rs` of `rux-cli`.

| Case | Where | Expect | Result |
|---|---|---|---|
| `rux run` takes the manifest's title and size | `rux run app.rux` | `Window Check`, 1100 by 700 | desktop: pass |
| A file with no manifest keeps the old window | the same file in a bare directory | `Rux · app.rux`, 420 by 640 | desktop: pass |
| `maximized = true` | added to `[window]` | opens maximized | desktop: pass |
| A misspelled key is refused | `min_width = 3` | `rux run` stops, naming `min-width` | desktop: pass |
| A dev-version `rux build` outside the checkout | `rux build` with no `--rux-source` | builds against the checkout, and the exe opens `Window Check` at 1100 by 700 | desktop: pass |
| The minimum holds | drag the window edge inward | stops at 900 by 600 | not driven: injected drags never reach the window here |

## Closing the app, 2026-10-13

Mava Studio's MS-006: `@close` on the `<screen>`, `close()`, and `unmounted`
running on every close. Under test in `crates/rux-runtime/tests/closing.rs` and
the two `close` tests in `rux-runtime`'s own (a save that waits for its answer
and then closes; an `async fn` that cannot refuse). Driven in a desktop window
with the release build on a probe: a "Unsaved: true" line, a toggle, and a
dialog that `@close="confirmClose()"` opens while it is unsaved.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Close with unsaved work | press the window's close button | the window stays; "Save changes before closing?" opens | desktop: pass |
| Cancel | then "Cancel" | the dialog goes, the window stays | desktop: pass |
| Don't save | close button again, "Don't save" | the window closes (`close()`) | desktop: pass, the process ends |
| Nothing to save | "toggle unsaved", then the close button | the window closes at once | desktop: pass |
| Save, then close | `@close` answers `false` and starts an `async fn` that awaits a save and calls `close()` | open until the answer, then closed | under test only (`a_close_can_wait_for_a_save_and_then_close`) |
| `unmounted` on a close | components and the document | every component's, deepest first, then the document's | under test only. Nothing in the window shows it after the window is gone |
| Android Back off the last page | emulator or phone | `@close` asked, as on the desktop | not driven: the code is the same call; emulator not run this session |
| The web | a built web app with `@close` | the console says `@close` is not asked on the web | not driven |

Found while building it: **neither the document's `unmounted` nor any
component's ever ran on a close or a hot reload.** The runtime had the function
and its documentation said the shell called it; nothing did. Both paths call it
now.

## Keys, and undo in a text field, 2026-10-13

Mava Studio's MS-004: `@key`, and Ctrl+Z / Ctrl+Y in a text field. Under test
in `crates/rux-runtime/tests/keys.rs` (a handler's answer, its instance, a
component tag's `@key` staying a listener) and `rux-shell`'s `field_history`
(how typing is grouped into steps). Driven in a desktop window with the release
build on a probe: `<screen @key="shortcut(event)">` counting Ctrl+S as a save
and Ctrl+Z as an app undo, and one text field.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Undo typing | click the field, type `hello`, Ctrl+Z | the field empties in one step; the app's undo count stays 0 | desktop: pass |
| Redo | then Ctrl+Y | `hello` again | desktop: pass |
| A shortcut no field uses | Ctrl+S with the caret in the field | the app saves (`saves: 1`); the field is untouched | desktop: pass |
| The app's own undo | click outside the field, Ctrl+Z | the app's undo runs (`app undos: 1`); the field keeps `hello` | desktop: pass |
| A modifier on its own | press Ctrl | `@key` sees `"Control"`, as a browser's `keydown` does | desktop: seen |
| Ctrl+Shift+Z | in the field after an undo | redo | not driven; the same call as Ctrl+Y |
| A phone's hardware keyboard | Android with a keyboard attached | as on the desktop | not driven: no phone |

## Signals from Rust, 2026-10-13

Mava Studio's MS-003: `#[rux::export] pub static X: rux::Signal<T>`, set by
Rust from any thread and followed by the document. Under test in
`rux-runtime`'s own tests (`a_native_signal_*`: the newest value after two
sets, an `int` staying an `int`, a set from another thread, a write from script
refused), `rux-native` (the signal and its count) and `rux-bindgen` (its name
and type from the source). Driven with a scratch app whose `native/` crate
starts a thread in `#[rux::init]` that sets `TICK` five times a second, built
with `rux build --release`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| `rux check` reads it from the source | `rux check` on the app | `clock.tick` known as `int?`; no problems | desktop: pass |
| The window follows Rust | open the built app, wait | the number climbs on its own, with no input | desktop: pass, `tick 23` then `tick 29` 1.1 s later |
| A binding derived from it | the line under the number | "on a fifth" on multiples of five, "between" otherwise | desktop: pass, seen both |
| Web and Android | a built web app, a phone | the same | not driven |

## File dialogs, 2026-10-13

Mava Studio's MS-005: `await pickFile`, `pickFiles` and `pickSaveFile`, the
platform's own dialogs, not blocking the window. Driven in a desktop window
with the release build on a probe: two buttons, the path shown, and a counter
an interval moves four times a second, to see the window keep going.

| Case | Steps | Expected | Result |
|---|---|---|---|
| `rux check` | the probe, and the same with `use native::rux::{…}` written out | no problems either way | desktop: pass |
| A misspelt option | `pickFile({ titel: "x" })` | an error naming `title` | desktop: pass, "did you mean `title`?" |
| Not awaited | `let p = pickFile({})` | an error saying to `await` it | desktop: pass |
| Open, with a filter | "Open a file" | Windows' own Open dialog, the filter "Rux" | desktop: pass |
| The window keeps going | the counter while the dialog is open | it moves | desktop: pass, 53 then 60 with the dialog up |
| A file chosen | type a path, Enter | its full path shown | desktop: pass |
| Cancelled | "Open a file", Escape | `cancelled` (the answer was `none`) | desktop: pass |
| Save, with a name | "Save as" | Windows' own Save dialog, `untitled.rux` suggested | desktop: the dialog opens; the name box was under the probe window in the shot, not seen |
| Linux, macOS | the same | the portal's dialog, Apple's | not driven: no machine |
| Web and Android | `pickFile` | throws `unsupported` | under the code only, not driven |

Found while building it: a native function imported by name and called inside
a `fn` was reported as "does not exist", because the check of `fn` bodies only
knew the document's own functions. It now leaves linked native names to the
type checker, which holds them to their signatures. No example had a native
call inside a `fn` before.

## Settings, 2026-10-13

Mava Studio's MS-007: `settings.get`, `set` and `remove`, kept per `[app] id`.
Under test in `rux-shell`'s own (`settings`: a value through JSON and back with
its `int` intact; a write that leaves no part file behind). Driven in a desktop
window with the release build on a probe with `id = "dev.ruxlang.settingsprobe"`:
a count and a list of the last three, loaded at start and saved on each tap.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Saved where the id says | tap three times | `%APPDATA%\dev.ruxlang.settingsprobe\settings.json` with `count: 3` and the three lines | desktop: pass |
| It survives a restart | close, open again | `count 3`, the list in order | desktop: pass |
| Forgotten | "forget it", close, open | `count 0`, the list empty, the file `{}` | desktop: pass |
| A bare `rux run` | no `rux.toml` | kept under the file's name | under the code only |
| Web, Android | `localStorage`, the app's files | the same | not driven |

## `z-index` and stacking, 2026-10-13

CSS's paint order for a stacking context, with `isolation`. Under test in
`rux-layout` (`tests/z_index.rs`: fifteen cases, among them the layer order,
negative layers found inside an unindexed positioned box, a context drawn
whole, the clip put back around a box drawn later, the tap finding the top box,
Tab order kept, and scroller ids kept while a page fades). Driven in a desktop
window with a debug build on one probe page, in three variants.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Higher over later | two overlapping squares, `z-index: 2` first, `1` second | the first over the second | desktop: pass |
| Negative under its box | `z-index: -1` slab inside a `relative` card with no `z-index` | the slab under the card, showing only where it sticks out | desktop: pass |
| A dropdown over the next row | `z-index: 5` menu in a `relative` row of an `overflow: clip` panel | over the next row, cut off at the panel's edge | desktop: pass |
| A transform is a context | middle of three tiles `scale(1.3)` | over both neighbours, the later one included | desktop: pass |
| A fixed header over scrolled content | `fixed` header with `z-index: 10`, a scroller under it full of `relative` boxes, scrolled | the header over all of them | desktop: pass |
| A fixed header in a scrolling screen | the `<screen>` itself `overflow: scroll`, scrolled to the bottom (watchlist #43) | the header stays at the top while the page moves under it | desktop: pass |
| A tap on the top box | | the box drawn on top answers | under the code only (injected clicks do not reach the window) |
| Web, Android | the same page | the same | not driven |

## Anchor positioning, 2026-10-13

CSS anchor positioning in place of a portal (owner's choice). Under test in
`rux-layout` (`tests/anchor.rs`: ten cases, among them every side, explicit
names, fallbacks, a missing and a hidden anchor, the last of two names,
`anchor-size()` and both insets, following a scrolled panel and vanishing
when the anchor is scrolled away, escaping a clip, and the tap finding the
menu where it is drawn) and in `rux-style` (`maps_anchor_positioning`).
Driven in a desktop window with a debug build on one probe: a 220px scrolling
panel of ten rows, each button named `--row-N` through `:style`, and a `fixed`
menu with `position-anchor` set through `:style` to the open row.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Under its button | open row 3, panel at the top | the menu's top on the button's bottom, right edges in line | desktop: pass |
| Follows a scroll | open row 3, the panel scrolled two rows | the menu moved up with the button | desktop: pass |
| Gone with its button | open row 3, the panel scrolled to the end | no menu | desktop: pass |
| Out of the panel | open row 5, the last row showing | the menu runs past the panel's bottom edge, uncut | desktop: pass |
| A name per row | `:style` with `anchor-name: --row-${item.id}` | each row its own anchor, the menu on the open one | desktop: pass |
| A tap on the menu | | the menu answers where it is drawn | under the code only (injected clicks do not reach the window) |
| Web, Android | the same page | the same | not driven |

## Spaces in a `<text>`, 2026-10-14

CSS's `white-space` collapsing, the first step of inline text (owner's choice:
CSS's rule, `{{ }}` values included, plus `pre-line` and `pre-wrap`). Under
test in `rux-style` (`white_space`: ten cases on the rule itself, CRLF, runs
and `&nbsp;` among them; `white_space_tests`: four on built documents,
including a value patched later) and in `rux-parser` (spaces kept inside a
`<text>` only). Driven in a desktop window with a debug build on one probe.

| Case | Steps | Expected | Result |
|---|---|---|---|
| A sentence over lines | a `<text>` written over three indented lines, extra spaces between two words | one line, single spaces, no indentation | desktop: pass |
| A value with newlines | `{{ notes }}` holding three lines, one indented | one line of words | desktop: pass |
| `pre-line` | the same value, `white-space: pre-line` | three lines, the indentation gone | desktop: pass |
| `pre-wrap` | the same value, `white-space: pre-wrap` | three lines, the indentation kept | desktop: pass |
| `&nbsp;` | `[a&nbsp; b]` | two spaces between `a` and `b` | desktop: pass |
| Web, Android | the same page | the same | not driven |

## Sentences: a `<text>` inside a `<text>`, 2026-10-14

Inline text flow (owner-approved: nested `<text>` as runs of one sentence,
`<image>` and `<path>` as boxes in the line with `vertical-align`). Under test
in `rux-text` (`tests/rich.rs`: seven cases on measuring, line heights,
`vertical-align`, wrapping and the cache), `rux-layout` (`tests/inline.rs`:
six on joining, placing a box, a run's tap region, Tab stop and role, a
hidden run, and a measure that cannot place), `rux-style`
(`sentence_tests`: seven on building, inheriting from the sentence, `*` not
reaching the words between tags, a run's binding, what a screen reader hears,
and the error for a `<view>` in a `<text>`) and `rux-parser` (the words
between tags wrapped as runs). Driven in a desktop window with a debug build
on one probe page, and once more with a `mounted` hook that taps the link.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Runs in a sentence | bold, italic, an underlined blue link and a highlighted run in one `<text>` | one paragraph, each run styled, the spaces between them single | desktop: pass |
| Icons in a line | a 16px square `<path>` after words, under each `vertical-align` | baseline stands on the baseline, middle lower, text-top at the top of the text, text-bottom at its bottom | desktop: pass |
| Wrapping | a 260px sentence with a bold run and an icon | wraps as one paragraph, the run and the icon moving with their words | desktop: pass |
| A value and an `r-if` in runs | `Taps: <text>{{ taps }}</text><text r-if="taps > 0"> (thanks)</text>`, the link tapped twice from `mounted` | `Taps so far: 2 (thanks).` | desktop: pass |
| A `<button>` in a `<text>` | `rux check` | an error at its line saying to put them side by side in a `<view>` | desktop: pass |
| A pointer tap on a run, hover | | the run answers where its words are drawn | under the code only (injected clicks do not reach the window) |
| Web, Android | the same page | the same | not driven |

## `direction` and `dir`, 2026-10-14

Right-to-left layout and text (owner-approved: `dir` and `direction`,
inherited, `ltr` by default; logical properties in the same step). Under test
in `rux-text` (`tests/direction.rs`: five cases, among them a right-to-left
paragraph that starts with a Latin word, and the direction mark never showing
in a width or an index), `rux-layout` (`tests/direction.rs`: a row mirrored),
and `rux-style` (`direction_tests`: six, on inheritance, a rule over the
attribute, `auto`, logical against physical in declaration order, an inline
`style`, and `text-align`; `logical`: four on the mapping). Driven in a
desktop window with a debug build on one probe page.

| Case | Steps | Expected | Result |
|---|---|---|---|
| A mirrored row | three cells in a flex row, then the same under `dir="rtl"` | 1 2 3 from the left, then 3 2 1 ending at the right | desktop: pass |
| Arabic and Hebrew | a paragraph of each under `dir="rtl"` | starting at the right edge, the full stop at the far left | desktop: pass |
| Latin first | `Rux هو إطار عمل للواجهات.` under `dir="rtl"` | `Rux` at the right end, the full stop at the left, nothing drawn for the mark | desktop: pass |
| `text-align` | `start`, `end`, `left`, `right` under `dir="rtl"` | right, left, left, right | desktop: pass |
| `margin-inline-start: 40px` | on a box, then the same box with `dir="rtl"` | the gap on the left, then on the right | desktop: pass |
| A right-to-left sentence | Arabic with a bold run and a `<path>` icon | one paragraph, read from the right, run and icon in their places | desktop: pass |
| A right-to-left scroller | twelve cells in a 300px `overflow-x: scroll` strip under `dir="rtl"` | opens on cell 1 at the right, its thumb at the right | desktop: pass |
| Scrolling it | | travels to the left as far as the content reaches, the last cell ending at the left | under the code only (`rux-layout` `tests/direction.rs`; `scrollIntoView` is vertical, injected input does not reach the window) |
| A right-to-left field | `<input dir="rtl" placeholder="الاسم">` | the placeholder at the right | desktop: pass |
| Arrows in Arabic | Left at the start of an Arabic word | the caret moves on into the word | under the code only (`rux-text` `a_visual_step_follows_what_is_drawn`; keys do not reach the window) |
| Web, Android | the same page | the same | not driven |
| A Hebrew name, no `dir` | `User <text class="b">שלום</text> 5 replies` | the 5 joins the name's right-to-left order and is drawn before it (the bidirectional algorithm's answer, and a browser's) | desktop: pass |
| The same name, `dir="rtl"`, then `dir="auto"` | | `User שלום 5 replies`: the name set apart, the 5 after it | desktop: pass |
| An English name in Arabic | `كتب <text dir="ltr">Rux 2</text> 5 ردود` under `dir="rtl"` | `Rux 2` kept whole and reading left to right, the 5 to its left | desktop: pass |
| `:hover` on a run | `Read the <text class="link">terms</text> first.`, `.link:hover { color: red }`, the pointer put on `terms` | `terms` blue at rest, red under the pointer, the rest of the sentence black | desktop: pass |

## Text editing: words, lines, triple-click, 2026-10-14

Roadmap v0.9 item 3, steps 1 to 3 (owner left the choices to the build:
Home/End by line, the platform's own chords). Under test in `rux-text`
(`tests/editing.rs`: five, on a word at a time, right-to-left words, word edges
for deleting, the ends of a wrapped line, and the line or paragraph under a
point). Driven in a desktop window with a debug build: keys sent with
`keybd_event` after `SetForegroundWindow`, which **does** reach the window, and
clicks with `mouse_event`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Ctrl+Left | `one two three`, click at the end, Ctrl+Left, type `x` | `one two xthree` | desktop: pass |
| Ctrl+Backspace | the same field, click at the end, Ctrl+Backspace | `one two ` | desktop: pass |
| Ctrl+Delete | click at the start, Ctrl+Delete | `two three`: the word and the space after it (Windows) | desktop: pass |
| Ctrl+Shift+Left | click at the end, Ctrl+Shift+Left, type `q` | `one two q`: the last word selected and replaced | desktop: pass |
| End on a wrapped line | a textarea wrapping `alpha beta gamma / delta …`, click on line 1, End, type `y` | `gammay delta`: on line 1, not the start of line 2 (the first try, before the fix, gave `gamma ydelta`) | desktop: pass |
| Home on a wrapped line | click on line 2, Home, type `z` | `zdelta` | desktop: pass |
| Ctrl+End | click on line 2, Ctrl+End, type `w` | the end of the whole text | desktop: pass |
| Triple-click | `alpha beta gamma\nsecond line here`, three quick clicks on line 1, type `x` | `x\nsecond line here`: the paragraph, not the line break | desktop: pass |
| Double-click and drag | double-click `two` in `one two three`, drag into the middle of `three`, type `q` | `one q`: both whole words | desktop: pass |
| macOS chords | Option+arrows, Cmd+arrows | the word and line moves | not driven (no Mac) |
| Web, Android | the same page | the same | not driven |

## Dragging a selection, 2026-10-14

Roadmap v0.9 item 3, step 4: fields only, as decided for this cut. Under test
in `rux-shell` (`drop_tests`: two, on whole words moving as words and part of
a word moving as it is). Driven in a desktop window on a probe of three fields
(`red green blue`, `one two`, and a read-only `locked`).

| Case | Steps | Expected | Result |
|---|---|---|---|
| Within a field | double-click `green`, drag it past `blue` | `red blue green`, `green` selected (the first drive, before words moved as words, gave `red  bluegreen`) | desktop: pass |
| To another field | double-click `blue`, drag to the end of `one two` | `red green` and `one two blue` | desktop: pass |
| Copy | double-click `red`, drag to the start of `one two`, Ctrl held at the release | `red green blue` kept, `red one two` | desktop: pass |
| Onto a read-only field | drag `blue` onto `locked` | nothing changes | desktop: pass |
| The drop caret | drag `blue` over `one two` and hold | a caret between `one ` and `two`, the toolbar put away (the first drive found it covering the field) | desktop: pass |
| A click in the selection | double-click `green`, click inside it, type `x` | the caret where clicked, the selection gone | desktop: pass |
| Undo | move `green` within its field, Ctrl+Z | `red green blue`, `green` selected again | desktop: pass |
| Web, Android | the same page | the same | not driven; a finger's press in a selection is the long-press menu, not a drag |

## Scrolling: each axis, chaining, scrollbars, 2026-10-14

Roadmap v0.9 item 4, steps 1 to 3 (owner: "cover step 1-3", and
`scrollbar-width` / `scrollbar-color` in the same run). Under test in
`rux-style` (`overflow_tests`: the axes, the shorthand's two values, a longhand
beside it, `visible` beside `hidden`/`auto` and beside `clip`), `rux-layout`
(`tests/scroll.rs` `an_axis_that_only_clips_has_no_range`) and `rux-shell`
(`bar_tests`: four, on the fade, thin and wide, `none`, and `scrollbar-color`).
Driven in a desktop window on a probe page that scrolls, holding four lists:
A plain, B `overscroll-behavior: contain`, C `overflow-x: hidden; overflow-y:
auto` with wide rows and `scrollbar-color: #e01010 #ffd0d0`, D
`scrollbar-width: none`. Wheel notches sent with `mouse_event`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Chaining | 25 notches down over A | A to `a 12`, then the page scrolls on | desktop: pass |
| The run stays with A | the same | list B, sliding under the pointer as the page moves, is not scrolled | desktop: pass (the first drive scrolled B to its end; fixed by the wheel latch) |
| `contain` | 25 notches over B in a fresh window | B to `b 12`, the page does not move | desktop: pass |
| Bars show, then fade | a shot during the notches, another a second after | bars on A and the page, then none | desktop: pass |
| One axis | C's rows are wider than C | no sideways bar, the rows cut at C's edge | desktop: pass |
| Hover and colour | the pointer in C's bar lane | a wide red bar on a pink track; thin and red once the pointer leaves | desktop: pass |
| `scrollbar-width: none` | 3 notches over D | D scrolls, no bar | desktop: pass |
| A track click | click on A's lane below the thumb | A pages down, `a 1` to `a 5` | desktop: pass |
| A thumb drag | drag A's thumb to the bottom | `a 12` | desktop: pass |
| A held track | hold the press on the track | pages on until the thumb reaches the pointer | under the code only (not driven) |
| Touch chaining, web, Android | a finger on A | the same chaining | not driven |

## `position-try`, 2026-10-15

Fallback places for an anchored box (owner's order, 2026-10-15). Under test in
`rux-layout` (`tests/anchor.rs`, eight more cases: a margin on an anchored
side, `flip-block` with and without room, a flip carrying the margin across,
`flip-inline` and `flip-start`, a named rule replacing only its sides, nothing
fitting, `most-height`, and the fallback that last fitted tried first and
forgotten when the anchor changes) and in `rux-style` (`maps_position_try`).
Driven in a desktop window with a debug build on one probe: a scrolling panel
of twelve rows filling the window, each button named `--row-N`, a `fixed`
menu with `margin-top: 4px` and `position-try-fallbacks: --above`, and a
140px tip right of a dot at the window's right edge with `position-try:
flip-inline`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Room below | open row 2 | the menu under the button, 4px between them | desktop: pass |
| No room below | open row 12, at the panel's foot | the menu above the button, 4px between them | desktop: pass |
| Back to a row with room | open row 12, then row 2 | under row 2 again, not still above | desktop: pass |
| The right edge | the tip beside a dot at the right edge | the tip left of the dot, 6px apart | desktop: pass |
| A fallback kept while it fits | a flipped menu, its panel scrolled until there is room below | still above | under the code only |
| Web, Android | the same page | the same | not driven |

## Long lists: `content-visibility`, 2026-10-15

Roadmap v0.9 item 4, step 4 (owner's order, 2026-10-15). Under test in
`rux-layout` (`tests/content_visibility.rs`: only rows near the screen have
contents, a row scrolled away keeps the size it was drawn at, `hidden` never
measures its contents) and measured by `layout_cost` (`long_list_*`). Driven
in a desktop window, release build, on one probe: 2,000 rows of three texts in
a scroller filling the window, each `content-visibility: auto;
contain-intrinsic-size: auto 22px`, and a button whose handler calls
`query(".row .name")[1500].scrollIntoView()`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| The first frame | open it | rows 0 to 21 drawn whole, none empty | desktop: pass |
| Wheel through it | forty wheel notches | rows 40 onward drawn whole, the scrollbar where it should be | desktop: pass |
| Reveal a skipped row | the button | row 1500 on screen, drawn whole | desktop: pass |
| The same without `content-visibility` | the button | the same | desktop: pass, **after a fix**: before it nothing happened at all |
| Tab into a skipped row | | | not built (written down in `05-as-built`) |
| Web, Android | the same page | the same | not driven |

**Found driving it: `query()` was quadratic.** `query(".row .name")` over the
2,000 rows took 2.0 s in a release build, so the button looked dead with or
without `content-visibility`; a 20-row copy of the page answered at once. Each
match looked up its box by scanning every box, and each element's selector
context was rebuilt by scanning every element for each ancestor and copying
every sibling before it. Now 7.7 ms (`.row + .row .name`: 374 ms, now 30 ms).

## Backgrounds: size, position, repeat, clip, origin, attachment, 2026-10-20

First CSS pass, step 3f (owner's order, 2026-10-15). Under test in
`rux-style` (`background_tests`: the shorthand's every part, lists repeated
to the number of images, a shorthand after a longhand resetting it,
positions of one to four values, `-x` and `-y`). Driven in a desktop window
on two probes: twelve 140 x 120 boxes with a 6px dashed border and 12px
corners, and two 300px scrollers scrolled to their ends by `mounted`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| A url() with nothing else | open it | the 160px image at its own size from the padding box's corner, tiled under the border | desktop: pass |
| `center / cover`, `center / contain no-repeat` | open it | covers the box; fits inside it, the colour around it | desktop: pass |
| `background-size: 40px`, `round` at 50px | open it | 40px tiles; tiles stretched to a whole number | desktop: pass |
| `no-repeat right 8px bottom 8px / 40px` | open it | one tile 8px in from the padding box's bottom right | desktop: pass |
| `repeat-x`, `space` | open it | one row through the middle; whole tiles with even gaps, the end ones touching the edges | desktop: pass |
| A 20px gradient tile | open it | stripes across the box, under the border too | desktop: pass |
| `content-box` | 14px padding | the gradient inside the padding only, the colour cut with it | desktop: pass |
| Two layers | an image over a gradient | the image on top | desktop: pass |
| `fixed` | a red to blue gradient | the box shows the window's gradient at its place: purple | desktop: pass |
| `local` beside `scroll` | both scrolled to the end | `local` shows the gradient's blue end; `scroll` the whole gradient | desktop: pass |
| `examples/background-image.rux` | now written `center / cover` | as before | desktop: pass, **after a fix**: the slash in `url(assets/logo.png)` was read as the shorthand's |
| Web, Android | the same pages | the same | not driven |

**Behaviour change:** a url() background used to be drawn cover-sized. It
is now its natural size and tiled, as in CSS (owner's choice, 2026-10-20);
`background-size: cover` is the old look.

## Text: decoration, transform, indent, ellipsis, font features, 2026-10-20

First CSS pass, step 3g (owner's order, 2026-10-15). Under test in
`rux-style` (`text_look_tests`: the decoration shorthand, indents, ellipsis
needing a box that clips, variants as features, what inherits),
`rux-layout` (`transform_tests`), and `rux-text` (`tests/look.rs`: an indent
and a transform reach the shaping; `ellipsis_tests`). Driven in a desktop
window on two probes of 18px text, Windows' own fonts.

| Case | Steps | Expected | Result |
|---|---|---|---|
| `text-transform` | uppercase, capitalize | capitals, with `ß` left as written, `The Quick-Brown Fox's Den` | desktop: pass |
| `text-indent: 40px`, `40px hanging` | 360px wide paragraphs | the first line in; every line but the first in | desktop: pass |
| `text-overflow: ellipsis` | 260px, nowrap, `overflow: hidden` | `text-overflow: ellipsis on a line…` | desktop: pass |
| The same without `overflow` | | spills out whole, and a warning says why | desktop: pass |
| Decorations | wavy red, dotted, dashed, double; 3px green over and under 6px down; blue line-through | each as named | desktop: pass |
| A sentence | a caps run and a wavy run inside it | each run its own | desktop: pass |
| `font-variant: small-caps`, `font-feature-settings: "smcp"` | Calibri | small letters as small capitals | desktop: pass for the feature, **but see watchlist #45**: Calibri draws without its capitals or most digits, with or without features |
| `font-stretch` | Bahnschrift, `condensed` and `125%` | narrower; the widest the font has | desktop: pass |
| `caret-color` | | | not driven: no injected input reaches the window |
| Web, Android | the same pages | the same | not driven |

## Images, pointers and smooth scrolling, 2026-10-21

First CSS pass, step 3h (owner's order, 2026-10-15). Under test in
`rux-layout` (`tests/paint.rs`: where each fit puts a 200 x 100 picture in a
square, an image drawn inside its padding, `pointer-events: none` leaving no
hit region and its focus). Driven in a desktop window on one probe, the
`pointer-events` taps made by `tap()` from `mounted` and the scrolls by a
one-second `setInterval` calling `scrollIntoView()`, captured in bursts of
twenty frames 50ms apart.

| Case | Steps | Expected | Result |
|---|---|---|---|
| `object-fit` | a 619 x 925 picture in six 80 x 60 boxes with 4px padding | fill stretched; contain whole; cover cut; none its own size, centred; scale-down as contain; `object-position: left` at the left | desktop: pass |
| `pointer-events: none` over a button | `tap()` the button | the button takes it | desktop: pass |
| The same without `none` | `tap()` the button | the overlay takes it | desktop: pass, **once the overlay had an `@tap`**: a box with none lets a tap through (author note) |
| `scroll-behavior: smooth` beside `auto` | both scrolled between their ends each second | smooth caught on its way in several frames; auto only ever at an end | desktop: pass |
| Web, Android | the same page | the same | not driven |

## Boxes with no handler take the tap, 2026-10-22

Watchlist #46 and #47. Under test in `rux-layout` (`tests/paint.rs`: a
backdrop keeps the tap from the button under it, `pointer-events: none` lets
it through, a tap inside a button is the button's and so is its cursor, a
covered or `none` field is not reached and its label is). Driven in a desktop
window by real mouse clicks on one probe, then on `examples/form.rux` as the
control.

| Case | Steps | Expected | Result |
|---|---|---|---|
| A backdrop with no `@tap` over a button | click the button | its count stays 0 | desktop: pass |
| The same over a text field | click the field, type `xy` | nothing typed | desktop: pass |
| A button's own text | click the text | the button's count goes up | desktop: pass |
| A field with `pointer-events: none` | click it, type `zz` | not focused, nothing typed | desktop: pass |
| `examples/form.rux` | type in a field, click a checkbox's label, click a radio | each works as before | desktop: pass |
| Web, Android | the same page | the same | not driven |

## Calibri draws whole, 2026-10-22

Watchlist #45. Under test in `rux-text` (`outline_tests`: a bitmap strike
beside outlines is hidden and the table directory stays sorted; a font with
no strike, with colour bitmaps, or with nothing but bitmaps is left alone).
Driven in a desktop window on one probe.

| Case | Steps | Expected | Result |
|---|---|---|---|
| `font-family: Calibri` at 20px | `Calibri: ABC xyz 0123456789` | every glyph | desktop: pass (before: only `i`, `i`, `8`) |
| The same bold | `Calibri bold: ABC xyz 0189` | every glyph, bold | desktop: pass (before: `b`, `b`, `8`) |
| Calibri at 48px | `ABC 0189 big` | every glyph | desktop: pass |
| Segoe UI beside it | the same text | unchanged | desktop: pass |
| Web, Android | the same page | the same | not driven: neither has Calibri unless a page ships it |

## `:first-child`, `:nth-child()`, `:not()`, 2026-10-22

Under test in `rux-style` (`nth_child_counts_the_siblings_before`,
`an_ancestors_place_is_its_own`, `not_matches_what_none_of_its_list_does`,
and in `from_the_end_tests` a whole document whose `r-if`, `r-else` and
`r-for` have to be counted before they are built, and `query()` over it).
Driven in a desktop window on one probe: a five-row keyed list with
`:nth-child(even)` stripes, a `:first-child` bar, `:not(.done)` bold labels
and `:nth-child(-n+2)` yellow labels, and a disabled button styled by
`:disabled`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| First frame | open | rows 2 and 4 striped, row 1 barred, row 3 (done) not bold, rows 1 and 2 yellow, the disabled button red | desktop: pass |
| A row leaves | tap "Drop first" | row 2 takes the bar, the stripes move to rows 3 and 5, row 3 turns yellow | desktop: pass |
| `:last-child`, `:nth-last-child(2)` | open the same list with the last row bordered pink and the one before it cyan | row 5 pink, row 4 cyan | desktop: pass |
| The last row changes | tap "Drop first", then "Add" | the new row 14 pink, row 5 cyan, row 4 neither | desktop: pass |
| Web, Android | the same page | the same | not driven |

## CSS from Tailwind's gaps, 2026-10-23

The owner's answers (`content-box`, CSS's default colours) and the not-built
list. Under test in `rux-style` (`html_is_the_root_element`,
`data_attributes_are_read_by_selectors`, `controls_are_border_box_and_the_rest_content_box`,
`the_root_takes_its_schemes_canvas_and_text`, `appearance_none_leaves_a_bare_box`,
`snap_points_follow_the_css`, `a_box_knows_the_scroller_it_is_in`,
`before_and_after_generate_boxes`, `columns_lay_children_out_side_by_side`),
`rux-text` (`balance_evens_the_lines_where_the_alignment_puts_them`),
`rux-shell` (`a_scroll_rests_on_the_nearest_point`) and `rux-layout`
(`box_sizing`). Every example's boxes were dumped at two window sizes before
and after `content-box` and match. Driven in a desktop window at 1.5x on
probes; no input could be injected, so nothing was tapped, scrolled or
flung.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Default colours | open a screen with no colours written | black text on a white window | desktop: pass |
| `color-scheme: dark` | the same with `:root { color-scheme: dark; }` | white text on `#121212` | desktop: pass |
| Canvas | a 200px screen with a background | the background fills the window | desktop: pass |
| Examples stay dark | open recipes/tab-bar | pages readable, light on dark | desktop: pass |
| `text-wrap: balance` | centred, right-aligned and underlined headings in 300 to 460px boxes | even lines, centred or at the edge as aligned, the run's colour kept | desktop: pass |
| Snap on reveal | `scrollIntoView()` a row in a `y mandatory` list | the list rests with a row's top at its top | desktop: pass |
| Two lists | the same row lying over a second list | the first list moves, not the second | desktop: pass |
| Snap by finger, fling, wheel | drag, throw and wheel a snapping list | comes to rest on a row | not driven |
| `::before`/`::after` | required star, card bar and badge, bullet run, quote marks | each where CSS puts it | desktop: pass |
| Columns | five paragraphs, `column-count: 3`, a rule | 2/2/1, wrapped a column wide, rules in the two gaps, box as tall as the tallest | desktop: pass |
| The `<select>` dropdown, light | open one on a light screen | a white panel | not driven |
| Web, Android | the same pages | the same | not driven |

## `<input type="file">` and `File`, desktop, web and Android, 2026-10-23

Steps A.1 to A.4 of `docs/13-file-input-and-media-plan.md`. Under test in
`rux-runtime` (`tests/file_input.rs`: the build, the layout's region, the
button's pseudo-element, `required`, the checks; `an_image_src_may_be_a_file_url`),
`rux-script` (`a_file_is_nameable_everywhere_and_typed`) and `rux-shell`
(`files::tests`). **Driven in a desktop window at 1.5x, with the real Windows
file dialog**: clicks and keys injected (`SetCursorPos`, `SendKeys`), a path
typed into the dialog's name box. Tests cannot open the dialog; the drive can.

| Case | Steps | Expected | Result |
|---|---|---|---|
| The look | open a page with three file inputs, one `multiple`, one with a `::file-selector-button` rule | grey bordered "Choose file" / "Choose files", "No file chosen"; the third a blue pill | desktop: pass |
| Dark | the same with `:root { color-scheme: dark; }` | the button dark grey with white words | desktop: pass |
| Pick | tap the first, type an image's path, Enter | its name beside the button; `name`, `size`, `type` shown; the image drawn from `photo.url`; `@change` once | desktop: pass |
| Cancel | tap it again, Escape | `@cancel` once, the file kept | desktop: pass |
| Several | tap the `multiple` one, choose two | "2 files", a list of two | desktop: pass |
| Read | pick a UTF-8 text file, then `await other.text()` | its text, accents intact | desktop: pass |
| Keyboard | Tab to the first, Enter; then Space, Escape | focus ring on the input; the dialog opens both times | desktop: pass |
| A path with a space and an accent | `<image src="file:///…/img%20dir/pic%20%C3%A9.png">`, static and bound | both drawn at their natural size | desktop: pass |
| Filter | `accept="image/*"`, `".pdf"`, `"text/plain"`, and none, each opened on a folder of a png, a txt and a pdf | only the png under "Images"; only the pdf; only the txt; all three under "All Files"; the image dialog's type list offers "Images" then "All files" | desktop: pass |
| Disabled, required | `disabled`; `required` with nothing chosen | no dialog; `:invalid` until a pick | under test only |
| `pickFile` gives a `File` | a button awaiting `pickFile` with a `txt` filter, then `f.name`, `f.type`, `f.path`, `await f.text()` | `note.txt (text/plain) at C:\…\note.txt: Hello…`, accents intact | desktop: pass |
| Web: pick, cancel, several, read | the same page in Brave, the file chooser intercepted over CDP and answered with files | the chooser opens from the tap (`selectSingle` with `image/*`, `selectMultiple`); the image drawn from its `blob:` URL; "2 files"; `await other.text()` reads it | web (Brave): pass |
| Web: cancel | the chooser opened, then the input's `cancel` event | `@cancel` once, the file kept | web (Brave): pass, the event dispatched by the driver |
| Web: a finger | touch emulation (`pointer: coarse`), a touch on the button | the chooser opens; the image drawn | web (Brave): pass |
| Web: the real cancel, `capture` | close a real chooser; a phone browser's camera | `@cancel`; the camera | not driven |
| Android: several | on the `rux_test` emulator, tap the `multiple` input, long-press files in the system picker, Select | `OPEN_DOCUMENT` with `LAUNCH_MULTIPLE`; "3 files", a list of three | emulator: pass |
| Android: read | the plain input, `note.txt` from Downloads, then `await other.text()` | its text through the `ContentResolver`, the accent intact | emulator: pass |
| Android: `capture` | `accept="image/*" capture="environment"`, shutter, accept | the camera opens, not the picker; `capture-….jpg` beside the button; the photo drawn at `width: 120px` with its own proportions; `@change` once | emulator: pass |
| Android: killed behind the camera | open the camera, `kill -9` the app's process (as root), take and accept a photo | the app comes back with the new photo in that input and `@change` run; the other inputs empty, their `File`s being app data | emulator: pass |
| Android: cancel | open the camera, Back | `@cancel` once, the photo kept | emulator: pass |
| Android: `pickFile` | a button awaiting `pickFile` with a `txt` filter, then `f.name`, `f.type`, `await f.text()`; again, Back; then the camera input, Back | the picker opens on `text/plain` (the png greyed); `note.txt (text/plain): Hello…`, accent intact; `none`; the input's `@cancel` runs, so the picker is free again | emulator: pass |
| Web: `pickFile` | the same button in Brave, the chooser intercepted over CDP; then cancelled; then the first input | the chooser opens from the tap with `accept=".txt"`; the file's name, type and text; `none`; the input opens its own chooser after | web (Brave): pass |
| Web: `pickFile` with no gesture | a `mounted` hook awaiting `pickFile` in `try`, writing `e.kind` | `gesture`, shown at load, no chooser | web (Brave): pass. **Found**: the web loaded the document before installing Rux's modules, so this call cached the module's placeholder and every later `pickFile` in the page answered `none`; fixed by installing first |
| Android: on a phone, a recorder, `capture="user"` | the same on hardware; `accept="audio/*" capture` | the front camera; a recorder, or the picker where there is none | not driven |

## `loadSound` and `Sound`, desktop, 2026-10-23

Step B.1 of `docs/13-file-input-and-media-plan.md`. Under test in `rux-audio`
(each format decoded from a fixture and checked to be its tone; the mixer
summing, pausing, ending, looping and seeking; a long sound streaming the same
samples and seeking and looping on its reading thread), in `rux-runtime`
(a resource's properties read, written, followed, refused when read-only, and
followed by a binding that first ran before the resource arrived) and in
`rux-script` (`Sound` typed in an optional, its properties). **Driven in a
desktop window** with clicks injected; heard through the speakers with the
`play` example.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Load and play | a page that loads a 12 s MP3 and a short Ogg in `mounted` and plays the first | "loaded"; `duration` 12; `currentTime` counting up in step with the clock; `playing true` | desktop: pass |
| Pause | tap Play / pause while it plays | `playing false`, the time stopped | desktop: pass |
| Seek and volume | `s.currentTime = 10`, `s.volume = 0.5` from template handlers | time 10, volume 0.5 shown at once | desktop: pass |
| A short sound, twice | tap the click's button twice | it plays each time, from the start | desktop: pass, heard |
| Through the output | `cargo run -p rux-audio --example play -- tone12.mp3` | the time in step with the clock, ended once | desktop: pass, heard |
| Android | the same page, a dev APK on the `rux_test` emulator (x86_64), taps through `adb shell input` | plays through AAudio (`AAUDIO_OK`, started); play again after the end, half volume, seek to 10, the click twice, the end at 12 of 12, pause: each as on the desktop | Android emulator: pass |
| Android, the app away | Home while it plays, back after 6 s | before B.2 it played on (2.3 to 8.7 s) | Android emulator: superseded by B.2 below |

## `loadSound` and `Sound` in a browser, 2026-10-23

The web half of B.1: the browser's own audio, an `HTMLAudioElement` per
sound. **Driven in Edge** over CDP (`rux-web` release wasm, the same page
as the desktop's, served by a test server that answers Range requests, and a
second page for errors and a picked file). Not heard: the times are what the
element reported, drawn by Rux.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Load | the desktop page, `play()` in `mounted` | "loaded", `duration` 12; the browser refuses the untapped `play()`, said on the console as a warning | web: pass |
| Play, pause, volume | tap Play / pause, Half volume, Play / pause twice | time counting, `playing` following, volume 0.5 | web: pass |
| Seek | tap Seek to 10 s while it plays | time 10, then 12 of 12 and `playing false` at the end | web: pass (fails on a server with no Range support: the browser cannot seek a fetched file) |
| Again after the end | tap Play / pause once it has ended | from the start | web: pass |
| A picked file | `pickFile({})`, `loadSound(f.url)`, `play()` in one tap | the Ogg's `blob:` URL plays to its end, 0.25 of 0.25 | web: pass |
| Errors | `loadSound("http://...")`, `loadSound` of a `.rux` file | `"io"` (no networking yet, as on the desktop); `"unsupported"`, "is not a sound this browser can play" | web: pass |

## The audio lifecycle, 2026-10-24

Step B.2 of `docs/13-file-input-and-media-plan.md`. Under test in
`rux-audio` (a sound moved to a new output, at the same rate and at
another, picks up where it was). **Driven on the `rux_test` emulator**
with the B.1 page, taps through `adb shell input`, the focus read from
`dumpsys audio`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| The app away | play from the start, Home 1 s in, back after 5 s | paused at 2.36 and still at 2.36 on the way back; the focus given back while away | Android emulator: pass |
| Back, and play | tap Play / pause | carries on from 2.36 on an output opened again | Android emulator: pass |
| A call | `adb emu gsm call` while the song plays, then cancel it | `playing false` at 3.8, still paused after the call, no focus held | Android emulator: pass |
| A song's focus | the song playing; then played to its end | `AUDIOFOCUS_GAIN`; given back at the end | Android emulator: pass |
| A short sound's focus | tap Click | `AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK`; given back when it ends | Android emulator: pass |
| Another app's music | a music app playing, then a Rux song, then the click alone | theirs pauses for the song; only lowers for the click | not driven (no music app on the emulator) |
| Desktop: a new output | pull headphones (or choose another output) while a song plays | it carries on through the new default from where it was | not driven (needs this machine's output changed by hand) |

## `<audio>`, desktop, 2026-10-26

Step B.3 of `docs/13-file-input-and-media-plan.md`. Under test in
`rux-runtime` (the controls follow a sound reached by key, their buttons ask
the shell, `query().play()` and `.pause()`, the events belong to `<audio>`).
**Driven in the window** on Windows: a page with `<audio controls>` on a
12 s MP3 logging `@play`, `@pause`, `@ended` and counting `@timeupdate`, an
`<audio>` on a missing file, a muted `autoplay` one, and two buttons calling
`play()` and `pause()` through `query()`. Clicks by `SetCursorPos`, read from
screenshots. The web and Android are B.4.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Loaded | open the page | play icon, `0:00 / 0:12`, the thumb at the start; `@error` with `kind` `"io"` for the missing file | desktop: pass |
| `autoplay` | an unmuted `autoplay` on the page, then the same `muted` | the first waits and says why on stderr, and does not start at the first click; the muted one plays at once (`@play` logged) | desktop: pass |
| Play | click the play button | pause icon, the time counting, `@play` once, `@timeupdate` about four a second | desktop: pass |
| Mute | click the speaker | the crossed speaker; click again, the speaker | desktop: pass |
| Seek to near the end | click the bar at 90% | `0:12 / 0:12`, play icon, `@pause` then `@ended` | desktop: pass |
| Script | `query("#song")[0].play()`, a second later `.pause()` | from the start (it had ended), then paused: `@play`, `@pause` | desktop: pass |
| Drag | press the thumb, drag to the middle, let go | `0:05 / 0:12`; `@timeupdate` for each seek while paused | desktop: pass |
| Heard | all of the above | the tone, silent while muted | not judged by ear (driven headless) |

## Audio on the web and Android, 2026-10-26

Step B.4 of `docs/13-file-input-and-media-plan.md`: B.3's page (plus a
`preload="none"` player on a 0.25 s Ogg, and an unmuted `autoplay`) driven
**in Edge and Brave** over CDP (the release `rux-web` wasm, a test server
answering Range requests) and **on the `rux_test` emulator** (`adb shell
input tap`, focus read from `dumpsys audio`). Not judged by ear.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Loaded | open the page | controls drawn, `0:00 / 0:12`; `@error` for the missing file | web: pass (`kind` `"unsupported"`: the test server answers an unknown path with the page itself); Android: pass (`"io"`) |
| Unmuted `autoplay` | open the page | waits, says why | web, Android: pass |
| Muted `autoplay` | open the page | plays at once, `@play` | Android: pass, **holding no audio focus** (after the fix below; before it, `GAIN` for 12 s). Web: **refused by the browser** in Edge and Brave, as Chromium allows muted autoplay for video only; the console says so. Owner chose 2026-10-28 to leave it as it is, written down (plan B.4 (c)) |
| Play, mute | tap play, then the speaker twice | pause icon, time counting, `@play`, `@timeupdate`; crossed speaker | web (Edge, Brave), Android: pass |
| Muted focus | Android: mute the playing song, then unmute | focus given back, then `GAIN` again | Android: pass |
| Seek to the end | tap the bar at 90% | `0:12 / 0:12`, `@pause` then `@ended` | web (Edge, Brave), Android: pass |
| Drag | drag the thumb to the middle | `0:06 / 0:12` | web: pass |
| `preload="none"` | tap its play | loaded on the press and played: `@play`, then `@ended` | web (Edge, Brave), Android: pass |
| Script | `play()`, then `pause()` | from the start, then paused, `@play`, `@pause` | web (Edge, Brave), Android: pass |
| A call | Android: `adb emu gsm call` while the song plays, then cancel | telecom takes `GAIN_TRANSIENT`, the song pauses (`@pause`) and stays paused after | Android: pass |
| The app away | Android: Home while it plays, back after 3 s | paused, `@pause`, not playing again on return | Android: pass |

## `[dev] watch` and `[build] before`: Tailwind beside `rux run`, 2026-10-26

A scratch project: `app.rux` in Tailwind classes, `<style src="app.css">`, and
a `rux.toml` running the Tailwind v4.3.3 standalone CLI from a directory
beside the project (`../tw-bin/tailwindcss`). Desktop, Windows 11, `rux run`
started in a console of its own so stdin is a terminal.

| Case | Steps | Expected | Result |
|---|---|---|---|
| First run | no `app.css`; `rux run app.rux` | `before` writes it, then the window opens styled, then `watch` starts | pass: card, shadow, indigo text, screenshot |
| Edit a class | `text-indigo-600` to `text-rose-600` in `app.rux` | Tailwind rewrites `app.css`, the window reloads rose | pass |
| Close | close the window | `rux` and Tailwind both gone | pass |
| Not installed | `before = ["tailwindcss ..."]` with none on PATH | refused before the window, names PATH and where the CLI comes from, exit 1 | pass |
| `--watch` with stdin closed | first try ran it with a null stdin | | **found**: Tailwind's `--watch` ends when stdin closes, so it stopped at once. Fixed: commands get the terminal's stdin |

Not driven: `rux build` (desktop, web, Android) running `before`, and
`rux run --device` with `watch`; a native/ app's loop.

## Owner's quirks of 2026-10-28: `r-for` index, component warnings, `:dir()`

Desktop, Windows 11, scratch projects.

| Case | Steps | Expected | Result |
|---|---|---|---|
| The owner's nav list | `r-for="(item, index) in navItems" r-if="index != navItems.length - 1"`, rows `{{ index + 1 }}. {{ item }}`, `.row:last-child` tinted | Home, School, Work numbered 1 to 3, Settings left out, Work tinted | pass, screenshot; `rux check` clean, `index.nope` an error on `int` |
| Three names | `r-for="(a, b, c) in xs"` | a warning naming the form, on its line | pass |
| A component's mistakes | `header.rux` with `colr: red` in its `<style>`, a bad `r-for`, `r-show` beside `r-for`, used from `app.rux` | each on its line of `header.rux`, none on `app.rux` | pass (before: the CSS one on `app.rux` with no line, which VS Code draws on line 1; the directive ones in `header.rux` with no line) |
| `:dir()` | `<screen dir="rtl">`, `.a:where(:dir(rtl), [dir="rtl"], [dir="rtl"] *)`, `.b:dir(rtl)`, `.c::rtl` | the first two match with no warning; `::rtl` warns and names `:dir(rtl)` | pass (`rux check`; matching by unit test) |

## Tailwind's directives in `<style>` blocks, 2026-10-28

A scratch project: `assets/input.css` (`@import "tailwindcss"`, a `@theme`
colour `--color-brand`), `app.rux` with `@reference "./assets/input.css"` and
`.card { @apply p-4 bg-brand rounded-lg; }`, and `components/header.rux`,
`<style scoped>`, with `@reference "../assets/input.css"` and
`.bar { @apply px-4 bg-green-500 hover:bg-green-700; }`. Tailwind v4.3.3
standalone on PATH. Desktop, Windows 11.

| Case | Steps | Expected | Result |
|---|---|---|---|
| First check | `rux check app.rux` | both blocks compiled, no problems | pass, 1.9 s (two CLI runs); `.rux-build/tailwind/` holds two files |
| Cached | the same again | no CLI run | pass, 0.11 s |
| Window | `rux run app.rux` | green bar padded `px-4`, brand-coloured rounded card | pass, screenshot. `hover:` not driven: injected pointer input does not reach the window here |
| A misspelt class | `bg-gren-500` in the component | an error on the component's line 6, Tailwind's message | pass |
| No CLI | PATH without it, a block edited so the cache misses | an error on the line of `@reference`, naming PATH and where the CLI comes from | pass |
| Release build | `rux build --release`, then `dist/twapp.exe` with `tailwindcss` off PATH and `.rux-build/tailwind` moved aside | the same window, from what the build carried in | **found**: the app failed to load asking for the CLI. The component's `../assets/input.css` is `components/../assets/input.css` in the app's embedded files, which did not resolve the `..`, so its block hashed differently. Fixed (paths resolved before reading), rebuilt: pass, the same window, screenshot |

Not driven: `rux run --device` sending compiled blocks to a phone, and the web
build. The playground keeps the warning (it has no CLI).

## Network images and `@load` / `@error`, desktop, 2026-10-28

Desktop, Windows 11, a scratch document, the network live.

| Case | Steps | Expected | Result |
|---|---|---|---|
| `https://` image | `<image src="https://www.rust-lang.org/logos/rust-logo-256x256.png">` (answers 301 first) | the window opens at once, the box takes the logo's size when it comes | pass, screenshot |
| Background | `background-image: url(https://…/rust-logo-128x128.png)` on a 120x60 box | the logo, `cover` | pass |
| A host that does not exist | `src="https://example.invalid/x.png"` with a red border | an empty box, no crash | pass |
| `@load` | a local PNG, the network logo | `event.width`/`height`: `619x925`, `128x128` | pass, screenshot |
| `@error` | the invalid host | `event.message`: `io: No such host is known. (os error 11001)` | pass |
| `data:` | the 21 KB `examples/assets/logo.png` as base64 in `src` and in `background-image: url("data:…")` | both drawn | pass, screenshot |
| SVG | a Tabler-style 24x24 star file at its size and at 120x120; Tailwind forms' checkmark as `data:image/svg+xml` in `background-image` | sharp at both sizes, `@load` 24x24, the check drawn | pass, screenshot |
| `loading="lazy"` | a 250 px scroller: an eager logo, a 3000 px spacer, a lazy 128x128 logo with `@load`; `setInterval` scrolls to it at 4 s | at 3 s the lazy one has not loaded; after the scroll it has, and shows | pass, screenshots. The same page as a scrolling `<screen>` with a sticky header scrolled but did not show the target, lazy or not: watchlist #54 |
| `srcset` | by unit test (x, w, `sizes` with a media condition) | | not driven in the window: one density on this machine |
| `@load` misspelt as a plain `let` | handlers writing a plain `let` | the checker says to make it a signal | pass (and `@load` is no longer "not an event") |
| Android | the network page as a dev APK (x86_64) on the `rux_test` emulator | the same three boxes | pass, screenshot: both logos over TLS, the empty red box; logcat has `cannot load image https://example.invalid/nothing.png: io: failed to lookup address` |

The APK build is also the proof that `ring` (under rustls) compiles with the
NDK clang `rux build` now hands C build scripts. Not driven: the web (builds;
the browser's `fetch` not yet run in a page), and a release APK's `INTERNET`
on a device (unit-tested in the manifest).

## `<video>`, Windows, 2026-10-28

Step C.2 of `docs/13-file-input-and-media-plan.md`. Under test in
`rux-video` (H.264 and VP9 fixtures, both decoders, seeks, B-frames) and
`rux-runtime` (the box before it loads, the poster, the controls, the
events allowed). **Driven in the window** on Windows from
`rux-harness/video-el`: a page with `<video controls poster>` on a 6 s
640x360 H.264 clip (ffmpeg's `testsrc2`, which prints its own time and frame
number into the picture) logging `@play`, `@pause`, `@ended`, `@error`,
`@loadedmetadata` and counting `@timeupdate`; a second `<video>` with no
poster in a 160x120 box; one on a missing file; and two buttons calling
`play()` and `pause()` through `query()`. Clicks by `SetCursorPos`, read from
screenshots.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Loaded | open the page | the poster filling a 16:9 box (the clip's shape, not 300x150), the controls band with `0:00 / 0:06`; `size: 640x360` from `@loadedmetadata`; the small one shows the clip's first frame letterboxed on its dark background; `@error` with `kind` `"io"` for the missing file | pass |
| Play | click the play button | the picture moving in place of the poster, pause icon, the time counting, `@play` | pass |
| Pause | click pause 2.5 s in | the picture holds (the clip's own counter reads 2.733), `@pause` | pass |
| Played out | click play, wait | the clip's last frame (frame 179, 5.967 s), play icon, `0:06 / 0:06`, `@pause` then `@ended` | pass, after two fixes (below) |
| Again | click play after the end | from the start | pass |
| Script | `query("#clip")[0].play()`, 1.2 s later `.pause()` | plays, then holds at 1.4 s: `@play`, `@pause` | pass |
| Seek | drag the thumb to four fifths | the frame at 4.467 s while paused | pass |
| 1080p60 | release build, `<video autoplay muted loop>` on a 10 s 1920x1080 60 fps H.264 file, filling the window, 20 s | 60 renders a second, every frame shown | pass: 0 to 1 frames of 300 passed over per 5 s; 2.0 ms median (3.6 p95) to write a frame into its texture |

Found by the driving and fixed before the commit:
- **It never ended.** Media Foundation stamped the clip's frames 0.067 s
  late (it ignores the MP4 edit list ffmpeg writes for B-frames), so the
  last two came after the clip's own 6.0 s and the clock, which stops at
  the length, never reached them. The decoder now starts the pictures at 0
  (`rux-video`, under test with a B-frame fixture), and a picture stamped
  past the length ends the video.
- **Frames were missed at 1080p60**: about 100 in 300 at first, as the
  player decoded the next picture before showing a due one. Shown first and
  decoded after, then 8 to 17; with four pictures decoded ahead, 0 to 1.
- **The controls never moved and the box kept 300 by 150**: a `Video`'s
  properties were read through a module interface that declared only
  `Sound`'s. `Video` is declared beside it.
- **`rux check` overflowed a debug build's stack** on the shipped examples
  and a fresh project (watchlist #41) with the `<video>` branch inside the
  element builder's recursion. The branch is a function of its own, as
  `<text>`'s is.

## `<video>` sound and sync, Windows, 2026-10-28

Step C.3 of `docs/13-file-input-and-media-plan.md`. Under test in
`rux-video` (the sound tracks of the MP4 and WebM fixtures, AAC and Opus,
decoded and sought; none in a silent file) and `rux-audio` (its streams
through the new `Stream`). **Driven in the window**, release build, from
`rux-harness/video-el`: `av.rux`, a `<video controls>` on a 20 s 1920x1080
60 fps H.264 file with AAC sound (ffmpeg's `testsrc2` and a 440 Hz tone
beeping each second), `avw.rux` the same at 720p30 in a WebM with Opus
sound (`av-drive.ps1`), the C.2 page again (`drive-rel.ps1`), and
`offscreen.rux`, a muted looping video above a 3000 px spacer scrolled away
by the wheel and back (`off-drive.ps1`, counting `RUX_PROFILE` reports).
Sync was read by a temporary log, removed before the commit, of each
picture's time against the sound's heard time as it went up.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Sound | click play on `av.rux` | the tone heard, the picture moving | pass |
| Sync, 1080p60 MP4 | 14 s playing | pictures within a frame of the sound, every frame shown | pass: within 2 ms of the heard sound (p95 1.6 to 1.7 ms), 0 to 3 of 300 passed over per 5 s |
| Sync, 720p30 WebM, Opus | the same on `avw.rux` | the same | pass: p95 1.6 ms, none passed over |
| C.2's cases with sound | play, pause, play to the end, on C.2's page | as in C.2 | pass: held at 2.8 s, `@play @pause @play @pause @ended`, last frame 5.967 s |
| Out of sight | scroll the playing video away, wait, back | it plays on; nothing drawn for it away; back, it is moving | pass: 60 redraws a second in sight, 20 away (the time notices), 60 back |
| Loop | `autoplay muted loop`, past the 20 s end | round again | pass (during the out-of-sight run) |

Found by the driving and fixed before the commit: the pictures following
the mixer's own time showed 35 to 43 ms before their sound, the condvar's
15.6 ms tick made every picture late, and one thread decoding and keeping
time dropped up to 11 in 300. Each is written up under C.3 in the plan. Not
driven: the app put away (Android, no video there yet), an output unplugged
mid-play, and a sound track this machine cannot decode (none to hand; the
warning path is the same call as `@error`'s).

## `<video>` controls hiding, and fullscreen, Windows, 2026-10-28

Built after C.3 (plan, C.2's notes). **Driven in the window**, release
build, `rux-harness/video-el/fs-drive.ps1` on `av.rux` (the 1080p60 clip with
sound), clicks and pointer moves by `SetCursorPos`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| The button | open the page | a fifth button, fullscreen, at the band's end | pass |
| Hides | click play, move the pointer below the video, wait 4.5 s | the band gone, the picture playing | pass |
| Comes back | move the pointer over the picture | the band back at once, time counting | pass |
| Fullscreen | click the fullscreen button | the window borderless over the monitor; the video filling it on black, letterboxed; the button now "exit fullscreen" | pass: the surface went to 1920x1080 and drew 60 frames a second; the picture checked in a build that maximised instead (below) |
| Hides there too | 4 s idle in fullscreen | the band gone | pass (in the maximised build) |
| Escape | press Escape | the window as it was, the page under it, still playing | pass |

**The fullscreen window itself could not be photographed**: GDI,
`PrintWindow` and Desktop Duplication all returned the last composed frame
once the window was flipped straight to the display. What it showed was
checked by one build where the button maximised the window instead, which
the compositor still draws, and by logging the surface's size. Not driven:
Back on Android, and a key on a focused band button keeping the band up.

## `<video>` on the web, 2026-10-28

C.1's web half (plan). **Driven in Brave** over CDP from
`rux-harness/video-web` (the audio harness's server and driver), release
wasm, a 420x640 viewport: `<video controls>` on the 720p30 WebM with Opus
sound logging its events and size, and a `<video poster>` beside an
`<image>` of the same poster. Read from CDP screenshots, which see the
WebGPU canvas, and `document.fullscreenElement`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Loaded | open the page | the first picture in a 16:9 box, the band with `0:00 / 0:20` and the fullscreen button; `size: 1280x720` | pass |
| Play | click play | the picture moving, `0:02`, `@play` | pass |
| Pause | click pause 4.5 s later | the picture holds at `0:05`, `@pause` | pass |
| Hides | play, then pointer off the video, 4.5 s | the band gone | pass |
| Hides with the pointer resting on it | play, leave the pointer on the picture, 4.5 s | the band gone | pass, after a fix (below) |
| Fullscreen | click the fullscreen button | the canvas fullscreen, the video filling it letterboxed, exit icon | pass: `document.fullscreenElement` is the canvas |
| The browser leaves | `document.exitFullscreen()`, as its Escape does | the page back, the video in its place, enter icon | pass |
| Played out | let it run | `@pause` then `@ended`, `0:20 / 0:20` | pass |

Found by the driving and fixed before the commit: the controls never hid
while the pointer rested on the video, as the browser repeats the
pointer's place over a canvas drawing every frame; only a move to a new
place stirs now. Not a video fault, and not fixed here: the poster, and an
`<image>` of the same file, draw nothing in this harness, whose page holds
the `.rux` source and no project files. Not driven: the sound heard (the
browser plays it), a `blob:` URL from a picked file, Edge.

## `<video>` on Android, 2026-10-28

C.1's Android half (plan). Under test in `rux-video` (`yuv`: I420, NV12 and
the flexible format, both matrices, a crop, a vendor layout refused).
**Driven on the `rux_test` emulator** (x86_64) from
`rux-harness/video-droid` (`droid.sh`: a release APK, taps by
`adb shell input`, screenshots by `screencap`): `<video controls>` on an
8 s 854x480 30 fps H.264 file with AAC sound, logging its events and size.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Loaded | open the app | the first picture in its true colours, the band, `0:00 / 0:08`, `size: 854x480` | pass |
| Play | tap play, 5 s | moving, on time (frame 174 at 5.8 s), `@play`; the band gone after 3 s; the sound output opened (AAudio) | pass |
| Pause | tap pause | held, the band back, `@pause` | pass |
| Seek | tap a quarter along the bar, paused | the picture at 2.067 s | pass |
| Put away | play, Home, back 3 s later | paused where it was (4.233 s), `@pause` | pass |
| Played out | play to the end | the last frame (239, 7.967 s), `@pause` then `@ended` | pass |

Not driven: the sound heard (the emulator's output is not listened to), a
phone (none), a `content://` file from the picker, Back leaving
fullscreen, frame rates worth recording (the emulator cannot show C.0's
page alone at 60).

## Invalid CSS dropped before the cascade, and unkeyed rows, 2026-10-29

Found by the owner in a Tailwind project: `.grid { grid-template-rows: minmax 1fr; }`
in a `<style src="assets/tailwind.css">` body, on a `<screen class="grid grid-rows-2">`.
A copy of that project in a scratch folder, Tailwind v4.3.3 standalone. Desktop,
Windows 11.

| Case | Steps | Expected | Result |
|---|---|---|---|
| The owner's case, check | `rux check app.rux` | a warning on line 17 naming `minmax` as a function | pass |
| The owner's case, window | `rux run app.rux` | `grid-rows-2` still applies: the nav's border halfway down the window, as a browser draws it | pass, screenshot. Before: `auto 1fr`, the border right under the text |
| No false alarms | the owner's current version (`grid-rows-[auto_1fr]`) against its generated sheet | no problems | pass |
| Unkeyed rows with inputs | `r-for` with an `<input r-model>`, no `r-key` | a warning on the `r-for` line | pass |
| Keyed rows, plain rows | the same list with `r-key`, and an unkeyed list of `<text>` | no warning | pass |

Not driven: that focusing an input in one unkeyed row no longer puts a caret
in every row. Injected clicks do not reach the window here; it is under test
only: `an_unkeyed_row_is_its_position` in `crates/rux-runtime/tests/list_rows.rs`
edits the second unkeyed row and finds the first untouched.

## Long lists scrolled, and rows scrolled out of view, 2026-10-29

Tracer's AW-018: 1,000 rows of a JSON viewer scrolled at about 2 fps in a debug
build. Two documents: Tracer's own probe 2 (`probes/`, a debug app built by
`rux run` against this checkout, 1,002 coloured lines), and the same rows
written alone in `rux-harness/aw018/app.rux` (run by `rux run`, release and
debug). Driven with `measure.ps1` and `probe.ps1` there: 40 wheel notches over
the list with `RUX_PROFILE=each`, CPU read from the process. Desktop, Windows 11.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Scrolling, release | `app.rux`, 1,000 rows, 40 notches | layout a frame well under 16.8 ms, the rows drawn where they scroll to | pass: 4.2 ms median (about 4x faster); 719 ms CPU for the 40 notches, was 1,313 |
| Scrolling, debug | the same through a debug `rux` | layout a frame near the release figure's order, not 400 ms | pass: 12.7 ms median (about 31x faster). `RUX_SELF_CHECK=1` puts the proofs back: 400 ms |
| Tracer's probe 2, loaded | **1k lines** | the lines drawn, the window answering | pass: 2.0 s CPU; `patch` 765 ms, was 10.3 s |
| Tracer's probe 2, scrolled | 40 notches over the viewer | smooth enough to read, layout near 13 ms | pass: layout 13.4 ms median, 2.5 s CPU for the 40 notches (Tracer measured 29 s) |
| Tracer's probe 2, sync load | **clear**, then **1k · sync Rust** | the window keeps answering | pass: never "not responding" in 40 samples 250 ms apart; was about 9 s |
| Clear and reload | load, wheel 20 notches, **clear**, then **1k lines** | the list empties, then comes back, each without a hover | pass, screenshots |

Not driven: a tap on a header with a row scrolled up under it, which needs
rows with a handler, and probe 2's have none. Under test: `crates/rux-runtime/tests/scrolled_out_taps.rs`, a tap
and a hover over the header with rows scrolled up beneath it.

## Clipboard from script, 2026-10-30

Tracer's AW-025: `clipboard.writeText(text)` and `await clipboard.readText()`.
Under test in `rux-runtime` (`a_script_copies_to_and_reads_the_clipboard`: a
tap's plain call copies, an awaited read lands in the page). Driven in a
desktop window, a debug `rux` from this checkout, on a probe with a **copy**
and a **paste** button; the clipboard set and read from PowerShell.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Paste what another program copied | `Set-Clipboard "from outside 42"`, **paste** | `pasted: [from outside 42]` | desktop: pass |
| Copy for another program | **copy**, then `Get-Clipboard` | `curl -X GET https://example.com/0` | desktop: pass |
| An empty clipboard | clear it, **paste** | `pasted: []`, no error | desktop: pass |
| The web, Android | `navigator.clipboard`, the clipboard manager | the same; a refused read throws on the web | built for both targets, not driven |

## Cancelling an `async fn`, 2026-10-30

Tracer's AW-026: a call to an `async fn` without `await` gives a handle, and
`cancel(handle)` stops it and drops the Rust future it waits on; a component
going drops its futures the same way. Under test in `rux-runtime`
(`the_rust_future_is_dropped_with_its_instance`, `cancel_stops_a_started_async_fn_and_its_rust_future`,
`a_task_that_cancels_itself_stops`): each holds a guard in a Rust future that
never finishes and waits for its `Drop`. The first fails without the change.
`rux check` of the docs' timeout example: no problems.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Cancel a send | start it, then **cancel** | nothing after the `await` runs; the Rust future dropped | under test only |
| A timeout | `setInterval` that cancels | the same, after the period | `rux check` only; not driven in a window |
| A forgotten `await` | `let u: User = load(1);` | an error naming `await load(…)` | pass, `rux check` |

## Keyboard focus past a box that appears, 2026-10-30

Tracer's AW-031: keyboard focus was kept as a place in Tab order, so a box an
`r-if` showed before the focused element took its focus and its ring. Focus is
now found again by what it is after each layout. Under test in `rux-shell`
(`focus_tests`: a newcomer before a field, rows that move, a row whose data
changed, one that went). Driven in a desktop window on Tracer's reproduction
(a "clear" box before the field, an "after" box behind it), the old installed
`rux` and a debug `rux` from this checkout side by side.

| Case | Steps | Expected | Result |
|---|---|---|---|
| A box appears before the field | click the field, type `a` | "clear" shows with no ring; the field keeps its ring | pass (old build: "clear" ringed) |
| Tab from the field | then Tab | "after" in one press | pass |
| A row arriving above a tapped row | Tracer's history | the tapped row keeps focus | under test only |
| An `autofocus` field after a tap elsewhere | Tracer's Ctrl+K palette | only the field shows focus | not driven; the caret now moves keyboard focus onto its field |

## A select's dropdown near the window's edge, 2026-10-30

Tracer's AW-032: the drawn dropdown always opened below its select, so options
under the window's edge could not be picked, and the wheel and arrows did
nothing in it. It now opens below when every option fits there, else above
when they fit there, else on the side with more room, scrolling. Under test in
`rux-shell` (`dropdown_tests`). Driven in a desktop window (150% scale, 640
logical px tall), a debug `rux` from this checkout, with a select about 170 px
above the bottom.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Ten options, no room below | open it | above the select, all ten showing, the chosen one outlined | pass |
| The arrows and Enter | Down three times, Enter | the outline moves to "four"; Enter takes it, `chosen: [four]` | pass |
| Thirty options, room on neither side | open, End | the larger side, scrolled inside its panel, "item 30" in view | pass |
| The wheel over it | turn it up | the list scrolls to its top and stops; the page stays | pass |
| Escape, Tab | with it open | it closes | under the code only |
| The web, Android | the platform's own picker | unchanged | not affected |

## The wall clock and a time's parts, 2026-10-30

Tracer's AW-033: script had only `now()`, which only goes forward. `Date.now()`
and functions that read a time in the local time zone, in the shape the owner
chose (functions on milliseconds, no `Date` value). Under test in
`rux-runtime` (`date_reads_the_wall_clock_and_a_times_parts`: each part against
chrono's reading of the same time on the machine running it). Driven in a
desktop window on a probe that ticks once a second, Windows 11, UTC+3.

| Case | Steps | Expected | Result |
|---|---|---|---|
| The time and date | open it | the computer's clock: `17:02 on 30 Oct 2026` | pass, against `Get-Date` |
| The parts | the same | `2026-10-30 17:2:3 weekday 5` (Friday) | pass |
| How long ago | a time three minutes back | `sent 3 min ago` | pass |
| A name `Date` lacks | `Date.parse("x")` | `rux check` says there is no such function | pass |
| The web | the browser's time zone | the same | built, not driven |

## Spread in an array, 2026-10-30

Tracer's AW-020, the part left: `[...a, x]` said "`...` cannot start an
expression". Under test in `rux-runtime` (`javascripts_everyday_helpers_answer_as_javascript_does`:
`[...a, 4]`, `[0, ...a, ...[9]]`, `[..."hi", "!"]`, and `[...a].reverse()`
leaving `a` alone). Driven with a debug `rux` from this checkout.

| Case | Steps | Expected | Result |
|---|---|---|---|
| A file with spreads | `rux check` | no problems | pass |
| `rux fmt` | on the same file | unchanged, `...` as written | pass |
| Spreading a number | `let bad = [...n];` | "`...` spreads an array or a string, and this is an `int`" | pass |
| `{ ...o }`, `f(...xs)` | | not there yet | not built |

## Wrapped text in a flex row that shrinks it, 2026-10-30

Tracer's AW-035: in probe 2 at about 1000 by 1040, each record's `url` line
wrapped but its row stayed one line tall, the second line painted over the
next row. Text was wrapped at the width taffy knew for its box, which is the
border box: the `:style` `padding-left` counted as room. Under test in
`rux-shell` (`flex_text_height`: probe 2's page and styles through the text
engine at eight widths; it fails without the fix). Driven in Tracer's probes
window at 978 by 984 client, a debug build of this checkout.

| Case | Steps | Expected | Result |
|---|---|---|---|
| The `url` lines | probe 2, **1k lines** | lines 6, 16, 26 two lines tall, the next row below them | pass |
| The rest | the same | one line each, as before | pass |

## A text field's selection, marks and undo, 2026-11-05

Tracer's AW-046 and AW-047: `el.selection`, `el.setSelectionRange`,
`el.insertText`, `@select`, `:marks`, a field's undo kept across focus, and
Ctrl+Z with nothing to undo going on to the app. Under test in `rux-runtime`
(`tests/field_selection.rs`: characters against bytes with `é` and `ö`, a
field left keeping its selection, `focus()` putting it back, marks as runs and
the later of two overlapping ones winning) and in `rux-shell`
(`an_empty_history_has_no_step_to_take`, `an_insert_from_script_is_its_own_step`).
Driven on desktop with a debug `rux` from this checkout, a page with a
textarea marked `query` (`.kw`) and `naem` (`.bad`, wavy underline), three
buttons and a `<screen @key>` counting Ctrl+Z.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Marks drawn | open the page | `query` blue on a tint, `naem` with a wavy red underline, the rest plain | pass |
| `@select` | click just after `naem` | `19-19 caret 19` | pass |
| `el.selection` after leaving | tap "read selection" | the field loses focus; `19-19 caret 19` | pass |
| `setSelectionRange(0, 5)` | tap "select 0-5" | `query` selected, the field focused, `@select` says `0-5 caret 5` | pass |
| Typing over it | type `Q` | `Q { user { naem } }`, the keyword mark gone with the word, the underline moved with `naem` | pass |
| Undo | Ctrl+Z | `query` back, selected | pass |
| Ctrl+Z with nothing left | Ctrl+Z again | the field unchanged, the app's count 1 | pass |
| Undo across focus | type `ab` at the end, type `zz` in another field, click back, Ctrl+Z | `ab` gone, `zz` left | pass |
| `insertText` | type a space, tap "insert name" | `name` at the caret the field was left with, the field focused, caret after it | pass |
| Its own undo step | Ctrl+Z | `name` gone, the space typed before it kept | pass |
| `setSelectionRange` and the toolbar | as above | the Copy / Cut / Paste strip shows, as for any selection on desktop | as designed then; since AW-052 (below) no strip for a script's selection |
| Android: the same, on the `rux_test` emulator (Pixel, API 36, AOSP keyboard), a dev APK from this checkout, taps and `adb input` | marks, `@select` (19), `el.selection` after leaving (19, keyboard down), `setSelectionRange`, typing `Q` over it, `insertText` | as on desktop; the platform's own Cut / Copy / Share menu instead of the drawn strip | pass |
| Android: Ctrl+Z from a keyboard | `input keycombination KEYCODE_CTRL_LEFT KEYCODE_Z` after typing `ab`, twice | (found) typed `z`: winit's Android backend sends no modifier changes, so no Ctrl chord ever reached a field or `@key`. Fixed: the shell follows the modifier keys themselves there, and the shim no longer commits a Ctrl or Meta chord as text. Then `ab` undone, and the second reaches the app (count 1) | pass |
| Web | | not driven | open |

## A focused field taken out of the page, 2026-11-05

The shell let go of a field that left the tree, and nothing else did: the
document kept its focus and `:focus` kept matching. Driven on desktop with a
debug `rux` from this checkout, a field under `r-if` with `input:focus` tinted
red, and F2 on the `<screen @key>` toggling it. F2 rather than a tap or
Escape, which both blur through the shell first and hide the defect.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Before the fix | click the field, type `ab`, F2, F2, type `x` | (found) the field back tinted, a caret in it, and `x` going nowhere | defect |
| After | the same | the field back plain, no caret, `x` going nowhere as nothing has focus | pass |
| Focusing it again | click it, type `y` | tinted, `aby` | pass |
| Android, the emulator | tap the field, type `ab`, F2 (`input keyevent`), F2 | the keyboard goes down as the field leaves; the field comes back plain | pass |

## A selection over marks, and an edit's kind, 2026-11-05

Tracer's AW-048 and AW-050 (AW-049, the `SelectEvent` and `TextMark` names,
is under test in `rux-runtime`'s `tests/type_check.rs`, with `event.kind`'s
type; `clearHistory()` reaching the shell in order is in
`tests/field_selection.rs`). Driven on desktop with a debug `rux` from this
checkout. AW-048: a 32px textarea `query { user }`, `query` marked `.kw {
color: #0055ff; background: #e0e8ff; }`, a button calling
`setSelectionRange(0, 8)`. AW-050: a field whose `@input` writes down
`event.kind`, buttons for `clearHistory()` and `insertText("!")`, and a
`<screen @key>` counting Ctrl+Z.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Selection over a mark | tap "select 0..8" | the selection shows over `query` and ` {` alike; sampled `#b3caf5` behind `query` (the selection over the mark's tint) and `#c4d6f5` after it, no `#e0e8ff` left | pass |
| Kinds | type `abc`, Ctrl+Z, Ctrl+Y, Ctrl+V | `type type type undo redo paste` | pass |
| Cut and insert | Shift+Left, Ctrl+X, tap "insert" | `cut insert` | pass |
| `clearHistory()` | tap "clear history", click the field, Ctrl+Z | the text stays `abcP!`; the app counts 1 | pass |
| Web, Android | | not driven; the web compiles (`cargo check` for wasm) | open |

Then Tracer's AW-052: the selection toolbar only for a finger's selection.
The same AW-048 page.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Keyboard | click the field's end, Shift+Home | the line selected, no toolbar | pass |
| Mouse | drag across `query { ` | selected, no toolbar | pass |
| Script | tap "select 0..8" | 0 to 8 selected, no toolbar; Ctrl+C then puts `query { ` on the clipboard | pass |
| A finger | long press a word on a touch screen, or a phone's browser | the word selected, handles and the toolbar | not driven: no touch screen here, and Windows' injected touch did not reach the window |

## `rux new`, native/ and kept locks, 2026-11-05

The scaffold was rethought: `rux new` asks for a name at a terminal, writes a
`minimal` project by default (`--template tasks` for the larger one), puts the
app's Rust in `native/` unless `--no-native`, and `rux build` keeps
`locks/<target>.lock`. Under test in `crates/rux-cli/tests/new.rs`, `new.rs` and
`build.rs`. Driven on scratch projects outside the repository, desktop only,
with the dev `rux` building against the checkout and one shared
`CARGO_TARGET_DIR`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| A default scaffold with its Rust builds | `rux new demo`, `rux build` | `dist/demo.exe` and `locks/desktop.lock` | desktop: pass, 10 min 27 s on a fresh target, 4.0 GB of target |
| The home page renders | open `dist/demo.exe` | header `demo`, `Hello, World!` from Rust | desktop: pass |
| The greeting follows the field | click the field, type `Ada` | `Hello, Ada!` | desktop: **fail, then pass.** It said `Hello, demo!` for any input, including `hello.greet("Zed")`. The scaffold replaced every `{name}` in every file, which rewrote the Rust's own `format!("Hello, {name}!")`. Compiled, checked clean and passed every test; only typing showed it. Fixed with tokens that cannot occur in Rust or Rux (`%%NAME%%`), pinned by `the_scaffold_leaves_the_authors_own_braces_alone`. Passes on a rebuilt fresh scaffold |
| A kept lock rebuilds a fresh clone | delete `.rux-build/`, `rux build --locked` | builds, lock unchanged | desktop: pass |
| `--locked` with no lock | `rux build --locked` first | refuses, says to build once without it | desktop: pass |
| `--locked` after a dependency is added | add `itoa` to `native/Cargo.toml`, `rux build --locked` | refuses rather than resolving | desktop: pass |
| `cargo test` inside `native/` | not driven | needs `rux-native` on crates.io | **not driven**: `rux-native`, `rux-native-macros` and `rux-bindgen` are not published yet |
| Android and web builds of a scaffold with native | not driven | | **not driven** |

## Right-click, double-tap and `event.button`, 2026-11-06

Mava Studio's MS-011. Driven on the Windows desktop with the probe
`C:\Users\USER\Mobile\rux-harness\ms011\app.rux` and `drive.ps1` beside it
(real `mouse_event` and `keybd_event` input, captured with `PrintWindow`). One
row inside a `@drag` list, the row declaring `@contextmenu`, `@doubletap`,
`@press`, `@release` and `@tap`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Right-click | right-click the row | `@press` and `@release` with `event.button` 2, `@contextmenu` once, no `@tap` | desktop: pass (Windows fires it on the release) |
| Middle click | middle-click the row | `@press` with `event.button` 1, `@release`, nothing else | desktop: pass |
| Left click | click the row | `@press` with `event.button` 0, `@tap`, no `@contextmenu` | desktop: pass |
| Double-click | click the row twice quickly | two `@tap`s, then one `@doubletap` | desktop: pass |
| A drag on the list still drags | drag on the list's blank part | the list's `@drag` runs, the row's handlers do not | desktop: pass |
| Menu key | focus the row (Tab), Shift+F10 | `@contextmenu` at the middle of the row (150, 30 in a 300 by 60 row) | desktop: pass |
| Touch long press opens the menu | hold a finger on the row | `@longpress`, then `@contextmenu` | **not driven**: no phone, and the emulator has not been tried |
| Right-click on the web | right-click in a browser | `@contextmenu` fires and the browser's own menu does not show | **not driven** |
| Right-click on macOS and Linux | | `@contextmenu` fires on the press | **not driven** |

## A frameless window, 2026-11-06

Mava Studio's MS-012. Driven on the Windows desktop with the project
`C:\Users\USER\Mobile\rux-harness\ms012` (`rux.toml` with
`decorations = false`, a title row with `app-region: drag`, and its own three
buttons) and `drive.ps1` beside it, with real mouse input.

| Case | Steps | Expected | Result |
|---|---|---|---|
| No frame | open it | no title bar or border, the app's own row at the top | desktop: pass |
| Drag the row | press on the row's blank part and drag | the window moves with the pointer | desktop: pass (120,80 further on) |
| Double-click the row | double-click it, twice | maximizes, then restores | desktop: pass |
| The app's own buttons | click `max` twice, `_` once | each acts; the buttons do not start a drag | desktop: pass; minimize left the window iconic |
| `window.maximized` | maximize by the row, by the button | the glyph and `maximized: true` follow | desktop: pass |
| Resize from a corner and an edge | drag the bottom right corner, then the left edge | the window grows, and the left edge moves it | desktop: **fail, then pass.** winit's undecorated window has no resize border on Windows; the shell now has its own six pixel band |
| Rounded corners | look at a corner against a busy background | the system's corner, not a square one | desktop: pass, set by the system (`set_corner_preference`); the drop shadow is requested too and was not looked at |
| Snap to an edge or a corner | drag the row to the screen's edge | Windows snaps it | **not driven** |
| macOS and Linux | | drag, maximize, resize band | **not driven** |
| The web and Android | call `window.minimize()` | throws `unsupported`; `maximized` reads false | **not driven** |

## A title row beside the system's buttons, 2026-11-06

Roadmap item 8: `[window] title-bar = "overlay"`. Driven on the Windows 11
desktop at 150% scale with the project
`C:\Users\USER\Mobile\rux-harness\titlebar-overlay` (a dark row using
`env(titlebar-area-*)` with `app-region: drag`, and a `tool` button in it) and
`drive.ps1` beside it, with real mouse input.

| Case | Steps | Expected | Result |
|---|---|---|---|
| The frame stays, the row is the app's | open it | no system caption; the app's row at the very top; the window's border, shadow and corners kept | desktop: pass |
| The size asked for | open a 640 by 420 window | the page is 640 by 420 logical (960 by 630 at 150%) | desktop: pass (outer 982 by 641: the frame is the rest) |
| The buttons look native | look at the right end of the row; hover each | 46 by 32 each; a grey wash on minimize and maximize; a red close with a white glyph | desktop: pass |
| The glyph ink follows the row | a dark row on a light page | light glyphs | desktop: **fail, then pass.** the first build chose the ink from the page's colour scheme and drew black on the dark row; it now reads the box under the middle button |
| Snap layouts | hover the maximize button for a second | Windows 11's snap layout flyout | desktop: pass |
| The buttons act | click minimize, maximize, restore (the same button), close | each does it, with the system's own animation | desktop: pass; close hid the window |
| `@close` on the close button | give the app a `@close` that says no | the close button asks it, as the frame's does | **not driven**: it posts `WM_CLOSE`, which is what winit turns into the same event |
| Drag the row | press on the row's blank part and drag | the window moves with the pointer | desktop: pass |
| Double-press the row | twice, quickly | maximizes, then restores | desktop: pass |
| The app's own button in the row | click `tool` | its `@tap` runs and the window does not move | desktop: pass |
| A maximized window | maximize it | the row is whole, not cut off by the frame's overhang | desktop: pass |
| `window.maximized` | maximize by the row and by the button | the value follows | desktop: pass |
| Resize from the top and right edges | drag the top edge up, the right edge out | the window grows from that edge | desktop: pass |
| Resize from the left, bottom and corners | | the system's own | **not driven** (the frame's; only the top edge is the shell's) |
| Win+Arrow, and dragging to the screen's edge to snap | | Windows snaps it | **not driven** |
| Inactive window | click another window | the glyphs dim | **not driven** |
| Other scales, Windows 10, a dark system theme | | the same | **not driven** |
| `env(titlebar-area-*)` without an overlay | the same page in a plain window | each use takes its fallback | pass, in the style crate's tests |
| macOS | | the real traffic lights over the row; `env(titlebar-area-x)` is 78 | **not driven**: no Mac |
| Linux, Android, the web | | the ordinary title bar, and the fallbacks | **not driven** |
| A screen reader | | the three buttons are announced | **not built**: the buttons are drawn by the shell and have no accessibility nodes |

## Keyed rows that slide, 2026-11-06

MS-010, step 1: a row of a keyed `r-for` whose `transition` names `transform`
slides from where it was to where the list has put it. Driven on the Windows 11
desktop at 150% with `C:\Users\USER\Mobile\rux-harness\ms010` (four keyed rows
with `transition: transform 1500ms linear`, four plain keyed rows beside them,
and a button that moves the first item to the end) and `drive.ps1`, with a real
click and screenshots through the slide.

| Case | Steps | Expected | Result |
|---|---|---|---|
| A moved row slides | click the button | the first row travels down past the others, the other three move up one place | desktop: pass |
| It arrives | wait past the 1500 ms | every row at its place, in the new order | desktop: pass |
| A row with no `transform` transition | the plain rows beside | they jump | desktop: pass |
| Reversing a list | reverse four rows | they cross at the middle of the slide, the last in the tree painting on top | desktop: pass (not a bug: it is what linear crossing looks like) |
| Moved again mid-slide | | carries on from where it is drawn | pass, in the shell's tests; **not driven** |
| A hit on a sliding row | click a row mid-slide | the row under the pointer takes it | pass, in the layout's tests (the region moves with the box); **not driven** |
| A resize under a list | resize the window | rows reflow and do not slide | pass, in the shell's tests; **not driven** |
| A list inside a scroller that scrolls | | scrolling is not a move | **not driven** |
| Touch, the web, Android, macOS, Linux | | the same | **not driven** |

## Drag and drop, 2026-11-06

MS-010, step 2. Driven on the Windows 11 desktop at 150% with
`examples/sortable.rux` (two lists sharing a group, handles on the rows, a live
move in `@dragover`, a copy the app draws from `@dragmove`, undo on a cancelled
drag) copied to `C:\Users\USER\Mobile\rux-harness\ms010-dnd` with `drive.ps1`,
with real mouse and keyboard input and screenshots.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Pick up by the handle | press the grip of "Intro", move out of the row | the drag starts; the row dims (`:dragging`); the app's copy follows the pointer | desktop: pass |
| Live move into the other list | move over the second list, between two rows | the target lights (`:drag-over`); the dragged row appears between them; the others make room | desktop: pass |
| Drop | release there | `@drop` and `@dragend` run (`dropped`); the order stays | desktop: pass |
| Escape | pick up, move over the other list, press Escape | `@dragend` with `dropped` false; the app undoes the move; the copy goes | desktop: pass |
| The body is not the handle | press a row's body and drag | nothing is picked up | desktop: pass |
| The slot, by the pointer's height | in the other list: above the first row, between two, below the last | `index` 0, 1, 2 | pass, in the shell's tests (a column, a row, a wrapping run, with the dragged item left out); driven for between two rows |
| A section into itself, nested targets, groups | | the deepest accepting target wins; never one inside the dragged source; another group is refused | pass, in the shell's tests; **not driven** |
| Drop on an empty list | drag the last row out of a list, then back | the empty list takes it at 0 | **not driven** |
| `scrollBy` | a button calls `query("#s")[0].scrollBy(0, 60)` on a 160 px scroller, twice | the list scrolls 60 px each time | desktop: pass (probe `rux-harness\ms010-scroll`); the edge-of-list drag use is **not driven** |
| Touch: handle, and a long press without one | | the handle picks up at once; without one, half a second still; a scroll still scrolls | **not driven**: no touch hardware in this run |
| A box over a source | a menu over a row, press | the row is not picked up | **not driven** |
| Web, Android, macOS, Linux | | the same | **not driven** |

## Child windows, 2026-11-06

Steps 3 to 5. Driven on the Windows 11 desktop with the project
`C:\Users\USER\Mobile\rux-harness\child-windows` (`start.ps1`, `act*.ps1`,
`s5*.ps1`), real mouse input, and a `print` in each `unmounted`.

| Case | Steps | Expected | Result |
|---|---|---|---|
| Shared store | `+1` in either window | both show the same count | desktop: pass |
| Props | open the inspector with `props: { id: 7 }` | `id: 7` | desktop: pass |
| `window.*` is the window's own | toggle maximize in the child | only the child's `maximized` changes | desktop: pass |
| `w.close()`, the child's X, `close()` in the child | each | only the child closes; `onClose` runs once | desktop: pass |
| The child's `@close` | `@close` answers `false`, press X; then `true`, press X | the first keeps the window; the second closes it and its `unmounted` runs | desktop: pass |
| The main window closes | open the child, press the main's X | the child's `unmounted`, then the main's, then the process exits | desktop: pass (log order) |
| Owned and not owned | `owned: true`, `owned: false`, minimize the main | the owned child hides with it; the other has no owner | desktop: pass |
| The taskbar button, macOS, Linux | | | **not driven** |
| A child's hot reload; a load failure on the overlay | | | **not driven** |
| `onClose` when the opener is itself a child; `titleBar: "overlay"` or `decorations: false` in a child | | | **not driven** |
| Two documents with tasks waiting at once | | each takes its own answers | read in the code (`collect_answers` is per engine); **not driven** |
| Android and the web | `window.canOpen` | `false`; `open` throws `unsupported` | **not driven** (not compiled here) |

## The router question in `rux new`, 2026-11-06

| Case | Steps | Expected | Result |
|---|---|---|---|
| No terminal | `rux new y` with stdin closed or piped | routed, no question (tests) | pass (`tests/new.rs`) |
| Flags | `--no-router`, `--router`, both, `--template tasks --no-router` | plain, routed, refused, refused | pass (`tests/new.rs`) |
| Router off checks and formats clean | `rux check`, `rux fmt --check` | no findings | pass (`tests/new.rs`) |
| At a real terminal: Enter, `n`, a stray answer then `y`, Ctrl+Z, no name then a name | `rux new` in its own console, keys written with `WriteConsoleInput` (`rux-harness/rux-new-router`) | routed; plain; one `answer y or n`; `needs an answer` and no directory; both questions asked | pass |
| The routed project in a window | `rux run`, real click on About then Home | the tab highlights and the page changes | pass (Windows) |
| The router-less project in a window | `rux run` | the greeting, no tab bar | pass (Windows) |
| `color` written on an `<icon>` | `.pink { color: #f38ba8 }` on `<icon class="pink">` in a routed page, `rux run`, tap About | a pink heart, not the text colour | pass (Windows; it drew white before the fix) |
| MS-014: `<icon>` in a dev build with a native crate | `rux build`, run `dist/ico.exe`, click About | the heart is drawn; the build says it embeds all 5148 icons | pass (Windows; the build took 10 minutes cold) |

## Permissions, 2026-11-12

| Case | Where | Result |
|---|---|---|
| `[permissions]` declaring location (with `background`), notifications, camera | emulator (Android 15), read with `dumpsys package` | The installed app lists exactly `ACCESS_FINE_LOCATION`, `ACCESS_COARSE_LOCATION`, `ACCESS_BACKGROUND_LOCATION`, `POST_NOTIFICATIONS`, `CAMERA` and `INTERNET` (a dev build). No `RECORD_AUDIO`: nothing is added that was not declared |
| A reason containing `--` | emulator | The manifest links and installs: the `--` is written as `- -` in the comment, which XML would otherwise refuse |
| `permissions.status` before anything was asked | emulator | `"unasked"` for notifications and camera |
| `permissions.status("microphone")`, not declared | emulator | Throws `undeclared`, and the message is the table to add, `[permissions.microphone]` with a `why` |
| `request("location")`, refused twice with "Don't allow" | emulator, `pm clear` first | The system dialog (precise or approximate) shows; the answers are `"denied"`, then `"blocked"`; a third `request` answers `"blocked"` at once and shows no dialog |
| `openSettings()` from a blocked permission | emulator | The app's page in the system settings opens |
| `request("location")` with "While using the app" | emulator | `"granted"` |
| `request("location-background")` with `"location"` not granted | emulator | Throws `order`, saying to request `"location"` first |
| `request("location-background")` after `"location"` is granted | emulator | Android 15 sends the person to the app's location permission page, not a dialog. Choosing "Allow all the time" and going back resolves the call with `"granted"` |
| `request("notifications")` | emulator | The system dialog, then `"granted"` |
| `request("camera")` | emulator | The system dialog, which names taking pictures and recording video |
| A file input with `capture="environment"` while `camera` is declared and not granted | emulator, `pm clear` first | The camera dialog shows first. "Don't allow" opens the document picker instead. Asked again and allowed, the camera app opens. Without this, declaring `camera` would have broken a capture input that worked |
| **Found by driving** | emulator | Tapping the probe while its dialog was on screen dismissed the dialog, and two dismissals made the permission `"blocked"` with no dialog ever shown to the person. That is Android's rule, not a Rux fault, and it is why `"blocked"` cannot be told from "refused for good" except by what the system will still show |
| `permissions` on the desktop | `cargo test` only | `"granted"` for a declared name, `openSettings` throws `unsupported`. **Not driven in a window** |
| `rux check` on a call naming a permission that is not declared | desktop | One warning at the call's line, "permissions.status: 'microphone' is not declared: add [permissions.microphone] with a 'why' to rux.toml"; the declared `camera` call beside it is not reported. Nothing is reported outside a project with a `rux.toml` |
| `permissions` on the web, a real `rux build --target web` bundle | Edge 2026-11-23 over CDP, canvas read by screenshot; the browser's permission state set in the profile's own settings | All four names in each state. Granted: `status` and `request` answer `"granted"` (no prompt). Blocked: `"blocked"` for both. Ask: `status` answers `"unasked"`; with the media prompt auto-accepted, `request("microphone")` raises it and ends `"granted"`. `location-background` throws `unsupported`, saying a web page has none. A name not in `rux.toml` throws `undeclared` (what the playground bundle shows, since it has no manifest). **Not driven:** the `gesture` error, the location and notification prompts themselves (a browser will not answer them from here), `openSettings` (`unsupported` is thrown and an unhandled one shows nothing on screen), Safari and Firefox. Found: the `rux` on the PATH predates the permissions work and drops the table from a web build; build with `target/debug/rux` |
| `rux::permissions` from the app's Rust | `cargo test` only | Without a shell every call fails with `unavailable`. **Not driven on a device**: no probe app has native code calling it yet |
| An address, or an HTTP crate, in `native/` | `cargo test` | `INTERNET` is asked for in a release build. Before, only `.rux` and `.css` files were read |

## App state, 2026-11-23

| Case | Where | Result |
|---|---|---|
| `{{ app.state }}` and an `effect` logging each value, no import | Windows 11, `rux run`, probe `rux-harness\ud003` | Reads `foreground` at start. After `window.minimize()` and a restore the log is `foreground background foreground` |
| `app.state` on the web | `cargo check --target wasm32-unknown-unknown` only | A `visibilitychange` listener reports it. **Not driven in a browser** |
| `app.state` on Android | not built or run | `onStart` and `onStop` call `nativeVisible`. **Written, not compiled**: the Java and the JNI function have not been through an NDK build here |
| A window covered by another | not driven | Counts as in front by design (only minimizing hides) |

## Channels and background in rux.toml, 2026-11-23

| Case | Where | Result |
|---|---|---|
| `[channels.*]` and `[background]` read, written, refused | `cargo test -p ruxlang` | Parsed with their defaults; a channel with no `name`, a bad `importance`, an unknown key, a background with no or an unknown `types`, and a missing `[permissions.notifications]` (or `location`, `camera`, `microphone` for a service of that type) each refused with the table to add |
| The manifest | `cargo test -p ruxlang` | `[background]` writes `FOREGROUND_SERVICE`, one `FOREGROUND_SERVICE_*` per type, `WAKE_LOCK` only with `keep-awake`, and a `<service>` with `foregroundServiceType` and `stopWithTask`; none of it without `[background]` |
| The wrapper | `cargo test -p ruxlang` | `set_channels` and `set_background` are written into `main`, empty tables included |
| **Not run** | | No APK was built with these tables: the `<service>` names `RuxActivity$Background`, which the Java does not have until step 4 |

## Notifications on Android, 2026-11-23

Emulator `rux_test` (Android 15, 1080x2400), probe `rux-harness\ud003-and`, a dev build from `target/debug/rux`, read with `dumpsys notification --noredact` and screenshots.

| Case | Result |
|---|---|
| `notifications.post` before the person allowed notifications | Throws `permission`, saying to `request` from a tap first |
| A post to a channel `rux.toml` does not declare | Throws `undeclared`: "`nope` is not a declared channel (it declares jobs, shift). Add it to rux.toml:" and the table |
| `permissions.request("notifications")` | The system's "Allow ud003-and to send you notifications?" dialog; Allow |
| A post on `jobs` (`importance = "high"`) | One record, `tag=job-41`, `importance=4`, `channel=jobs`; the shade shows the title and the text |
| The same `id` posted again with another title | Still one record for `job-41`, with the new title and text (replaced, not added) |
| A second `id` | A second record. Android adds its own `ranker_group` summary |
| A post on `shift` (`importance = "low"`) | `importance=2`, listed under Silent |
| `cancel("job-41")`, then `cancelAll()` | The record goes, then every record |
| Tapping a notification with `route: "/jobs/41"`, the app in the back | The app comes forward on `/jobs/41` (the page's `route` reads it) |
| The same with the app's process killed (`am kill`; the notification stays posted) | A new process starts on `/jobs/42`, the notification's route |
| **Not driven** | A notification's small icon (the probe has no launcher icon, so Android's fallback `info` icon shows), sound and vibration on a phone, Android 12 and below (`areNotificationsEnabled`), "Don't allow" followed by a post, a notification from the app's Rust with no page on screen, a tap with `route` empty |

## An activity Android destroys while the app runs, 2026-11-23

Emulator `rux_test`, probe `rux-harness\ud003-and`. The wedge was reproduced first with a throwaway debug hook that called `finish()` from `onNewIntent` (removed), then the fix was driven with a real system-style destroy: `am start --activity-clear-task`.

| Case | Result |
|---|---|
| Before the fix: the activity destroyed while the loop runs | The log says "Activity destroy timeout" after 10 s, the process lives on, and relaunching it sits on the system splash screen for good. The main thread is blocked in `onDestroy`, waiting for `android_main` to return, and winit ignores the destroy message that would end it |
| After: `am start --activity-clear-task` on a running app | `onDestroy` asks the loop to end, the log says "the activity is being destroyed: closing", the process exits cleanly, no timeout. **That launch itself is lost**: the new activity was starting in the process that was ending, so the person lands on the launcher |
| Back, then a launch | Unchanged: the process ends, the next launch is a cold start on the first page |
| **Not driven** | A destroy while a background service holds the process (the next step) |

## Background service on Android, 2026-11-23

Emulator `rux_test` (Android 15), probe `rux-harness\ud003-and` with `[background] types = ["dataSync"]`, read with `dumpsys activity services`, `dumpsys notification` and screenshots.

| Case | Result |
|---|---|
| `background.start` before notifications were allowed | Throws `permission`, saying to ask from a tap first |
| `background.start` after allowing | `isForeground=true foregroundId=1 types=0x1` (dataSync), the notification "On shift / Looking for jobs" on channel `shift` (importance 2) under Silent, and `{{ background.active }}` turns `true` |
| Back with the service running | The process keeps its pid, the launcher is on top, the service is still foreground |
| Tapping the service's notification with the app in the back | The app returns in the same process on `/board` |
| `background.stop` | The service and its notification are gone, `active` is `false` |
| Swiping the app from Recents with the service running | The process and the service both end (`stopWithTask`) |
| A launch that clears the task while the service runs, before the fix | The new activity's `android_main` panics with `RecreationAttempt` and finishes, the service lives on, and the person lands on the launcher with no way to open the app's screen |
| The same, with the restart | Log "a second activity in this process: restarting it", the old process dies, Android starts a new one into the app on the first page; the service is gone and `active` is `false` |
| The restart with a link (`am start --activity-clear-task -a VIEW -d rux-notification:///jobs/77`) | The new process opens on `/jobs/77` |
| **Not driven** | `background.start` from the back (needs an app thread), `types = ["location"]` without location allowed (`permission`), `keep-awake`, `onTimeout` (Android 15, six hours), the app's Rust calling `rux::background`, a real phone under Doze and vendor killers |

## Notifications on the web, 2026-11-23

Edge over CDP, probe `rux-harness\ud003-web` (a real `rux build --target web` bundle from `target/debug/rux`), the notification permission set in the profile, the page read by screenshot and the kept `Notification` objects read from `window.__ruxNotices`.

| Case | Result |
|---|---|
| `notifications.post` on a `high` channel, allowed | One `Notification`, title and body as written, tag = the id, not silent |
| The same on a `low` channel | `silent` is true |
| A second post with the same id | Replaces the first (one entry for the tag) |
| A channel `rux.toml` does not declare | Throws `undeclared`, naming the channels it declares and the table to add |
| Notifications blocked in the browser | Throws `permission`, saying to ask from a tap first |
| Tapping the notification (its `onclick`) with `route: "/jobs/41"` | The page's `route` reads `/jobs/41` |
| `notifications.cancel(id)` and `cancelAll()` | The named one closes, then none are left |
| **Not driven** | The OS toast itself and its sound (headless-style capture), a phone browser (Chrome on Android throws from `new Notification` without a service worker, which the call reports as `unsupported`), Safari and Firefox, a tap after the page was reloaded (the notification is gone with it) |

## Notifications on Windows, 2026-11-23

Windows 11, probe `rux-harness\ud003-win` run with `target/debug/rux run`, driven with the mouse and read by full-screen screenshots (`act.ps1`, `tap.ps1`). `rux run` registers the dev app's id under `HKCU\Software\Classes\AppUserModelId` at the first post, with the `[app] name` as its header.

| Case | Result |
|---|---|
| `notifications.post` on a `high` channel | A toast headed `ud003-web` (the app's name) with the title and text, shown bottom right |
| The same on a `low` channel | Posted without error and silent (`<audio silent>`); its toast was not told apart from the loud one by eye, the sound was not heard |
| A channel `rux.toml` does not declare | Throws `undeclared`, naming the channels it declares |
| Tapping the toast with `route: "/jobs/41"` | The window's `route` reads `/jobs/41` |
| The same with the window minimized | The window comes back (restored and in front) on the route |
| `notifications.cancel(id)` while the toast shows | The toast goes |
| `notifications.cancelAll()` while a toast shows | The toast goes |
| **Not driven** | A tap after the app quit (does nothing, recorded), `min` importance (`SuppressPopup`, action center only), the Action Center list, a packaged or installed build (only `rux run` was driven), the toast's sound, macOS and Linux (`unsupported`) |

## Location on Android, 2026-11-23

Emulator `rux_test` (Android 15), probe `rux-harness\ud002-and`, a dev build from `target/debug/rux`, fixes from `adb emu geo fix`, read by screenshots. Permission granted with `pm grant` (the system dialog itself is the `permissions` rows above).

| Case | Result |
|---|---|
| `location.current` before location was allowed | Throws `permission`, saying to `request` from a tap first |
| `location.current` after `geo fix 32.58 0.31` | `{ lat 0.31, lng 32.58, accuracyM 5, isMock false }` at once (Android's `getCurrentLocation`) |
| `location.watch({ intervalMs: 2000 })`, then new `geo fix` values | `location.watching` is `true` and `location.position` follows each fix |
| `location.stop()`, then a new fix | `watching` is `false` and `position` stays where it was |
| Location switched off in the system (`settings put secure location_mode 0`), then `current` | Throws `disabled`, saying it is switched off in the system settings |
| **Not driven** | The fix from a real GPS, `balanced` accuracy and an approximate-only grant, a timeout (the emulator always has a fix), Android 10 and below (the `requestLocationUpdates` path for `current`), a watch with the screen off and with a `location` service, `on_fix` from the app's Rust, `isMock` on a real device |

## Location on the web, 2026-11-23

Edge over CDP, probe `rux-harness\ud002-web` (a real `rux build --target web` bundle from `target/debug/rux`), the browser's location permission set in the profile, fixes from `Emulation.setGeolocationOverride`, the page read by screenshot.

| Case | Result |
|---|---|
| `location.current`, allowed | `{ lat 0.31, lng 32.58, accuracyM 10, isMock false }` |
| `location.watch`, then new overrides | `location.watching` is `true` and `location.position` follows (`isMock` is always `false`: a page cannot tell) |
| `location.stop()`, then a new override | `watching` is `false` and `position` stays |
| Location blocked in the browser, then `current` | Throws `permission` |
| **Not driven** | The browser's own location prompt (the profile answered it), a `timeout`, a phone's browser, Safari and Firefox, a page on plain http (a browser refuses location there, which reports as `permission`), `intervalMs` and `distanceM` (a browser takes neither) |

## Links and other apps, 2026-11-23

Three targets, one probe app (`rux-harness\ud005-win`, `ud005-and`, `ud005-web`), each a dev build from `target/debug/rux`.

| Case | Result |
|---|---|
| Windows 11: `links.open("https://example.com/?from=rux")` | The default browser opens that exact URL |
| Windows: `links.open("file:///C:/Windows/notepad.exe")` | Throws `scheme`, naming the schemes that open |
| Windows: `links.canOpen("https://x.co")`, `links.share(...)` | `true`; `share` throws `unsupported` |
| Android emulator (Android 15): `links.dial("+256 (700) 000-000")` | The dialer, with `+256 700 000000` filled in and the call not placed |
| Android: `links.sms("0700 000 000", "Hi & bye")` | The messaging app opens |
| Android: `links.directions({ lat, lng, label })` | Google Maps opens (its first-run screen on the emulator) through the navigation intent |
| Android: `links.share({ text: "hello" })` | The share sheet, "Sharing text", with `hello` |
| Android: `links.canOpen` for `tel:`, `geo:` and `https:` | `true` for all three (the manifest's `<queries>`) |
| Edge over CDP, anchor clicks logged: `open`, `dial`, `sms`, `directions` | `https` opens `target=_blank rel="noopener noreferrer"`; `tel:+256700000000`; `sms:0700000000?body=Hi%20%26%20bye`; the Google Maps `dir` URL with the destination |
| Web: a `file:` URL, and `share` | `scheme`; `share` answered through `navigator.share` |
| **Not driven** | `open` on Android through the probe (its first row sat under the status bar, so the tap did not land: the same call as `dial`), a phone with no dialer or maps app (`notfound`), turn-by-turn actually starting, WhatsApp, `share` to a real target, `gesture` in a browser, macOS and Linux, a call from a background thread, Safari and Firefox |

## A scroller's position, date-time inputs and select options, 2026-11-24

Windows 11 (`rux-harness\ud014-win`, `ud013-win`, `ud013s-win`, `rux run` from `target/debug/rux`) and the emulator `rux_test` (Android 15; `ud013-and`, `ud013s-and`). Read by screenshots, input by `mouse_event`, `SendKeys` and `adb shell input`.

| Case | Result |
|---|---|
| A horizontal snap carousel: `el.scrollLeft`, `scrollWidth`, `clientWidth` in a handler | `0`, `1080`, `300` for a 300 px box over five 200 px cards with 20 px gaps |
| `el.scrollTo(220, 0)` | `scrollLeft` reads 220 after the next frame; `@scroll` ran once, `@scrollend` once |
| `el.scrollTo(440, 0, { smooth: true })` | It glides: `@scroll` ran about 23 times (once a frame), then `@scrollend` once |
| Three horizontal wheel notches over the carousel | It moves, snaps back to a snap point, and `@scrollend` ran once for the wheel and its snap together |
| `scrollTo` with an option it does not have | A warning naming `smooth`; nothing queued |
| Windows: typing `2026-11-24T9:30` into `type="datetime-local"` | Written as `2026-11-24T09:30` |
| Windows: typing `9:05` into `type="time"` with `min="08:00"`, then `7:00`, then `8:00` | `09:05`; `7:00` refused, the signal stays `09:05`; `08:00` accepted |
| Android: a tap on `type="time"`, OK at 8:27 PM with `max="18:00"` | The time dialog; the value is refused and the signal stays empty |
| Android: the same, AM chosen, OK | `08:27` |
| Android: a tap on `type="datetime-local"` with `min="2026-11-24T08:00"` | The date dialog with days before the 24th greyed; choosing the 25th and OK opens the time dialog; AM and OK writes `2026-11-25T08:28` |
| A select with `[{ value: 60, label: `1 hour` }, { value: 120, ... }, { value: 240, label: `4 hours`, disabled: true }, { value: 480, ... }]` bound to a signal holding `60` | The closed field shows `1 hour` while the signal reads 60 |
| Windows: the dropdown | Labels, "4 hours" dim; a tap on it does nothing and the list stays open; "2 hours" writes the number 120, the field shows `2 hours`, and `@change` ran once with `event.value` 120 |
| Windows: the arrows from `2 hours`, Down, Down, Enter | Pass over `4 hours` and write 480 |
| Android: the select dialog | The same four labels with `4 hours` greyed and not tappable (the dialog stays open); `8 hours` writes 480 and shows `8 hours`, one `@change` |
| **Not driven** | A phone browser's hidden inputs for `datetime-local`, `time` and `<option disabled>` (they run only where `touch_first()`), typing on the web, a touch fling's `@scrollend`, a finger resting mid-drag (`@scrollend` fires after 100 ms still), an RTL scroller's `scrollLeft`, Android 10 and below, a select whose options change while its dropdown is open |

## Secrets and a file's bytes in the app's Rust, 2026-11-24

Android emulator `rux_test` (Android 15), probe `rux-harness\ud0047-and` (a `native/` crate with `#[rux::export] async fn describe(file: rux::File)`), built with `target/debug/rux build --target android`. Windows: the unit tests, which call the real DPAPI.

| Case | Result |
|---|---|
| `secrets.get` before anything is kept | `none` |
| `secrets.set("refreshToken", "tok-abc-123")`, then `get` | `tok-abc-123` |
| `force-stop` the app, start it, `get` | Still `tok-abc-123` |
| `adb run-as ... cat no_backup/rux-secrets/refreshToken.bin`, searched for `tok-abc` | The file is under `no_backup/rux-secrets/` and holds no plain text |
| `secrets.remove`, then `get` | `none` |
| Windows: set, replace, remove, a second key, and `secrets.json` read as text | Values come back; the file holds neither text; a changed blob is refused |
| Android picker: `pickFile({})`, choose `pick.png` (286 B), then `await files.describe(f)` | Script shows `picked pick.png 286 image/png`; the Rust read `286 bytes (said 286), starts 89 50 4e 47` (a PNG's first four bytes) through the `content://` URI |
| Desktop: `rux::File::bytes` on a picked path; the file deleted; a file with no path | The bytes; `io`; `io` |
| **Not driven** | The Windows window for `secrets`, the web reader for `File::bytes`, a camera photo after Android killed the app, a file over a few MB, Android 5 and below |

## Pinch and rotate, network, location switch and settings pages, 2026-11-24

Android emulator `rux_test` (Android 15), probe `rux-harness퀄7-and`. Two fingers injected with `sendevent` on `/dev/input/event2` (the emulator's multi-touch device; needs `adb root`), by `two_touch.py`: 14 steps of 50 ms around (540, 1200) on a 1080 x 500 box with `@gesturestart/@gesturechange/@gestureend`.

| Case | Result |
|---|---|
| Two fingers 240 px apart spread to 640 px apart | `zoom` 2.6666 (640 / 240), `turn` 0, `event.touches.length` 2, `@gestureend` ran; the page did not scroll and nothing was tapped |
| Two fingers 400 px apart, the line turned a quarter turn clockwise | `turn` 90, `zoom` unchanged |
| Pinched back in to 240 px | `zoom` 1.0001, `turn` 0 |
| `network.online` with airplane mode on, then off | `false` at once; `true` again after the emulator's Wi-Fi came back (about 10 s) |
| `location.enabled()` with `settings put secure location_mode 0`, then 3 | `false`, then `true` |
| `permissions.openLocationSettings()` | The system's Location page opened |
| `permissions.openBatterySettings()` | "App battery usage" opened |
| UD-012's Android shape: a component's `async fn verify()` awaits a native call that sets a native signal (`files.session`) from its own thread, and the page's `effect` on that signal starts `load()`, which awaits another native call | The component ends on `verified` (not stuck on "Checking..."), the page shows `3 orders` and `true`: fixed on Android |
| An inset box-shadow (`inset 0 3px 0`) on a tab, Windows at 150% | Before: a faint pale line down the tab's left edge. After the hard-edged cut: gone (seen zoomed, before and after) |
| Desktop wheel over a sideways scroller, plain and with `scroll-snap`, the page taller than the window | The page scrolls: nothing wrong |
| The Android keyboard hidden by Back and by its own hide key, five frames each | No white window: not reproduced |
| **Not driven** | A real phone's fingers (the emulator's are exact), three or more fingers, a pinch on a scroller's content, macOS trackpad pinch, the web and desktop (no touch here), Android 9 and below for `location.enabled()`, `network.online` on a captive portal |

## UD-012 on the desktop, map tiles, a retired name in a timer, 2026-11-24

**UD-012, the client app's shape.** The emulator probe above never removed the sign-in component, and the field
report's desktop runs (2026-11-12) still failed. The app's shape as a test
(`a_component_removed_by_the_signal_its_await_sets_lets_the_pages_load_finish` in
`crates/rux-runtime/tests/async_listeners.rs`): `<sign-in />` under `r-elif="!signedIn"`, `computed signedIn =
api.signedIn ?? false`, `effect { if signedIn { load(); } }`, the app's `effect` handing the session to a store.

| Case | Expected | Result |
|---|---|---|
| The test, before the fix, 3 runs | the list loads after sign-in | fail, 3 of 3: the signed-in view with `[][][false][]`, the field report's "No orders yet." `load()` never started |
| The same with the sign-in component left mounted, and with no app `effect` | | fail both: neither is the cause |
| The `effect` reading `api.signedIn ?? false` itself, not the `computed` | | pass: the cause is a component's `effect` on a `computed` |
| After the fix, 3 runs | | pass, 3 of 3 |
| A component's `effect` reading only `computed more = twice + 1` (`twice = n * 2`), a tap setting `n` | `seen more 9 runs 2` | pass; before the fix it stayed at `more 3 runs 1` |

**Map tiles.** Probe `rux-harness/tiles-perf/app.rux`: 64 PNG tiles of 256 px (8 x 8, `make_tiles.py`) in a
`transform: translate(...) scale(...)` box in an 800 x 600 `overflow: hidden` viewport, moved by a 16 ms
`setInterval` for 750 steps. `RUX_PROFILE=1`, 18 s per run, release builds, Windows 11 at 150%. Before: the
installed CLI (2026-11-12); after: `target/release/rux.exe` from this tree.

| Case | Before | After |
|---|---|---|
| Frame, median of 12 reports of 60 frames | 10.2 ms | 4.5 ms (about 2.2x faster) |
| `patch` per frame | 6.3 ms | 1.8 ms (about 3.5x faster) |
| CPU for the 18 s | 7.3 s | 3.8 s |
| The same 64 cells as plain coloured boxes | `patch` 1.75 ms | `patch` 1.7 ms: an image now costs what a box does |
| Screenshot mid-pan | | the grid drawn, panned and zoomed (`shot2_moving.png`) |

The cause: a patch builds a fresh tree and resolved every `<image>` in it, reading each file from disk and parsing
its header, every frame. Sizes are now read once per path and forgotten on each load (hot reload included).

**A retired name in a timer.** `sin(t)` in a `setInterval` block inside `mounted` passed `rux check` and failed
16 ms after the window opened (`sin` is retired: write `Math.sin(x)`). After the fix, `rux check` says it at the
line, in the block, in `mounted`, and in a `fn` (once, not twice).

**Not driven:** the client app itself with a CLI built from this tree (sign-in during a booking, desktop and
Android); tiles on a phone or the emulator; a real drag or pinch over the tiles.

**A map that keeps panning, tiles from the network.** Probe `rux-harness/tiles-perf/map.rux`: the 20 tiles under
an 800 x 600 view in a keyed `r-for`, placed with `left`/`top`, from `tile_server.py` (a local server drawing any
`/z/x/y.png`, 100 ms before each answer), panned 24 px a frame for 2,500 frames; `stress.ps1` samples the process
every 5 s. The installed CLI from `431787e`.

| Case | Result |
|---|---|
| 1,300 distinct tiles over 40 s | memory 215 MB at 5 s, then about 11 MB a second, 635 MB at the end, never given back (about 330 KB per tile seen: a decoded 256 px picture is 256 KB). Threads 18 to 27. `patch` 1.3 ms, `layout` 0.2 ms; `gpu` 9 to 14 ms; no frame over 16.7 ms after the first second; tiles drawn in place |
| The same pan over 16 repeating URLs (control) | memory 183 to 201 MB over 25 s (a creep of about 0.7 MB a second, not explained); `gpu` 2.5 ms |

So a map is not limited by layout or patching. It is limited by memory: every answer from the network
(`remote.rs`) and every decoded picture (`rux_paint::ImageCache`) is kept for the life of the process, with no cap.
A few minutes of panning on a phone would end with the system killing the app. New pictures also cost the GPU
about 4x a frame while they arrive (not investigated).

**Bounded, 2026-11-24** (plan `bounded-image-memory-and-disk-cache.md`, the owner's choices: fixed budgets,
`Cache-Control` with 7 days by default, memory first). `map_long.rux` pans for 100 s, about 3,300 tiles. A
temporary counting allocator in the CLI found what the stores did not explain.

| Case | Result |
|---|---|
| Painter budget (128 MB) and remote budget (32 MB) | growth slowed from 11 to about 5 MB/s, still endless: 781 MB at 110 s |
| Same, pictures decoded but not drawn | the same growth: not vello, not the GPU |
| Same, list without `r-key` | the same: not the row cache |
| Same, one shared HTTP client | the same; and a server that closes each connection made reused ones fail ("Peer disconnected", failures cached for good), so reverted |
| The heap by block size | 2 to 4 KB blocks grew without end; sampled backtraces: `rux_style::interpreted`'s memo of inline styles, emptied only by a whole build, never by a patch, so a `:style` moving every frame added about 20 entries a frame |
| The memo capped at 1,024 declaration sets | flat: working set 450 MB from 30 s to the end, Rust heap 163 MB (128 of it the picture budget) |
| With the disk cache, cold (3,300 tiles fetched and written) | flat at about 350 MB; frames median 15.8 ms, none over 16.1 ms; `patch` 1.45 ms; no failed load; 3,304 files, 6.9 MB on disk; CPU 52.8 s, against 33.3 s warm: writing a new file costs about 6 ms of CPU (likely Defender's scan and the rename), on the fetch threads |
| With the disk cache, warm (every tile from disk, the server answered nothing) | flat at about 350 MB; CPU 33.3 s |
| `map_still.rux` with the server, then with the server stopped | the same 20 tiles both times, no load error (`disk_both.png`) |
| The `gpu` phase at 9 to 14 ms while tiles arrive | not GPU work: it includes waiting for the next frame in `get_current_texture`, and an arrival wakes the window for an extra frame between the timer's; no fix needed |

The rest outside the Rust heap (about 190 to 290 MB) fits vello's image atlas, which grows to 8192 x 8192 (256 MB)
before it evicts anything: upstream behaviour, a report for Linebender, not a Rux change.

**Android emulator** `rux_test` (Android 15, x86_64), probe `rux-harness/tiles-and` (the same pan, built with
`target/release/rux.exe` from `c962f8c`, `RUX_PROFILE=1` baked in), the tile server reached through
`adb reverse tcp:8765 tcp:8765`, `stress-and.ps1` reading `dumpsys meminfo` every 10 s.

| Case | Result |
|---|---|
| The build | compiles and installs (the plain `cargo check` for Android needs the NDK that `rux build` sets up) |
| 96 px a step for 240 s, 4,200 tiles | native heap 37 MB at 10 s, 97 MB at 30 s (the 64 MB picture budget full), then about 9 KB a tile to 135 MB: the network-bytes budget filling (tiles average 8 KB here), which stops at 32 MB. Total PSS 191 MB at the end. Before this change the same pan kept every picture |
| Disk cache | 4,209 files, 34 MB in `cache/rux-images`; every tile fetched (server 4,200) |
| Frames | about 230 ms each (`patch` 69 ms, `gpu` 150 ms): the emulator's software GPU and translated CPU, not a phone; no speed claim is made from it |
| The screen after 240 s | tiles drawn; Android's "System UI isn't responding" over them (the system's own process, starved by the emulator's load, not the probe's) |

**Not driven:** a phone (speed and memory there), a real server's `Cache-Control`, the web.

## `rux check` over a project with a component that fails in its caller, 2026-11-25

Desktop, `target/debug/rux check <dir>`, probes in the session scratchpad (an app routing to one page that uses `components/owner_fields.rux`).

| Case | Before | After |
|---|---|---|
| The component's own `let network` read in a `fn`, with the 2026-11-24 shadowing fix taken out | "no problems found", exit 0; `Document::load` failed with "`network` is what line 0 imports" | not rerun with the fix out; the rule below covers it (the caller's load is what found it) |
| `prop amount = 0;` and `{{ amount.toFixed(2) }}`, the caller passing `amount="ten"` | "no problems found", exit 0, while `rux check app.rux` reported the error | `components/row.rux:1: error`, exit 1 (test `a_component_that_fails_only_inside_its_caller_is_reported`) |
| A call to a store function that does not exist, `shop.nope()` in a component's `fn` | three errors and a warning on line 4 for one mistake ("declared nowhere" beside "does not export `nope`") | unchanged: noise around a real mistake, left for later |

## Error boundaries, 2026-11-25

Desktop window, `rux run` with `--preview phone`, probe `C:/Users/USER/Mobile/rux-harness/boundary` (`shoot.ps1` takes three captures; the page taps its own buttons with `query(...).tap()` from `mounted` and a `setInterval`, since injected clicks do not reach the window).

| Case | Result |
|---|---|
| A component inside `<boundary>` whose `@tap` handler throws `{ message, kind }` | The orders drop out and the fallback shows "Could not show the orders: the server did not answer" and a Try again button; the title and the footer outside the boundary stay. stderr still says "handler `load()` failed" |
| Try again (`retry()`) 4 s later | The orders are back, as new instances |
| The crash button tapped again | The fallback shows again |

Tests: `crates/rux-script/tests/boundary_capture.rs`, `crates/rux-runtime/tests/error_boundaries.rs` (a failing binding, a component's script, a handler, an effect, an `async fn`, nesting, rows, retry, unmounts).

**Not driven:** Android and the web; a failure from a real network call; a boundary inside an `r-for` in a window; an `unmounted` hook beyond its test; the overlay's own panel for a caught failure (the failure reaches stderr and `diagnostics()`, and the screenshots show no panel).

## The sandbox, 2026-11-25

Desktop window, debug `rux` built from this tree, `--preview phone`, probe `C:/Users/USER/Mobile/rux-harness/sandbox` (`shoot.ps1 -Doc -Flag -Name -First`; a page taps its own button from `mounted`, since injected clicks do not reach the window).

| Case | Result |
|---|---|
| `rux run copy.rux --sandbox`, the page calls `clipboard.writeText` | no window; stderr: "failed to load copy.rux: `clipboard` is not available in this document: whoever opens it has to grant it (`--sandbox=clipboard` on the command line, `.grant("clipboard")` in Rust)" |
| `rux run copy.rux --sandbox=clipboard`, the page taps Copy | the page shows "copied" |
| `rux run copy.rux`, no flag | the page shows "copied", as before |
| `--sandbox`, a handler in a `<boundary>` doubles a string in a loop | the fallback shows "Stopped: text of 33554432 bytes is longer than a sandboxed document may build (at most 16777216)", with Try again, and the footer outside stays; the text was refused before it was built |
| `--sandbox`, a handler in a `<boundary>` loops for ever | the fallback shows "Stopped: stopped after 5000000 steps without finishing; a loop that never ends, or work too big for one handler" |
| `rux run copy.rux --sandbox=clipbord` | exit 2, "`--sandbox` cannot grant `clipbord`; the names are clipboard, settings, ...", no window |

Tests: `crates/rux-script/tests/sandbox.rs` (limits, grants, memory, state), `crates/rux-runtime/tests/sandbox.rs` and `default_sandbox.rs` (documents, rows, image grant, the process default), `crates/rux-cli/tests/check.rs` (`--sandbox`), and one each in `rux-syntax` and `rux-parser` for the nesting scans. Benchmark of the trusted path before and after the memory checks: the same within noise (`interp_cost`, release, three runs each).

**Not driven (then; the playground and Android were driven 2026-11-27, below):** the playground in a browser (its build is checked with `cargo check -p rux-web --target wasm32-unknown-unknown`, and the grants are tested); Android; a sandboxed document opened from the network (not built); `rux check --sandbox` over a whole project beyond its test; the row limit and the state limit in a window (tested through `Document`).

## The sandbox in the playground and on Android, 2026-11-27

**Playground:** the real page (`zola serve`, bundle from `./site/build-playground.sh` on this tree), Brave over CDP, probe `C:/Users/USER/Mobile/rux-harness/sandbox-web` (`drive.py` sets the editor and presses Run, then reads `#pg-status`, `#pg-error`, `#pg-warnings`; `tap2.py FILE NAME x,y…` taps the canvas).

| Case | Result |
|---|---|
| `{{ window.maximized }}` (the playground grants `window`) | shows "max false" |
| `use native::shop;` | error "there is no native module native::shop: …", last good kept |
| a top-level loop that never ends | error "stopped after 5000000 steps without finishing; …", last good kept |
| a top-level string doubling | error "text of 33554432 bytes is longer than a sandboxed document may build (at most 16777216)" |
| `r-for` over 60,000 rows | 50,000 drawn, panel and warnings box: "a list of 60000 rows was cut to 50000: …" |
| `JSON.parse` of 2,000 `[` | error "JSON.parse: nested more than 64 deep, the most this document may read" |
| elements nested 300 deep | error "elements are nested more than 64 deep, the most a sandboxed document may have" |
| a button calling `clipboard.writeText` | runs (granted) |
| a tapped `while true` | stopped; the page stays live; **before the fix nothing said so**; now the panel says "expression `spin()` failed: stopped after 5000000 steps …" |
| a tap whose `JSON.parse` is 600 deep | panel: "… nested more than 64 deep …" |

**Android:** `rux_test` emulator, `rux run --device --no-watch` from this tree, trusted app `C:/Users/USER/Mobile/rux-harness/sandbox-and` (shots in `shots/`).

| Case | Result |
|---|---|
| tap "parse 500 deep" (a trusted `JSON.parse` 500 deep on the phone's thread) | "parsed 500 deep", no crash |
| tap "parse 600 deep" | refused, app alive; logcat "JSON.parse: nested more than 512 deep, the most this document may read"; **before the fix no panel**, now the panel shows it |
| tap the panel, then "fail" (`msg = nope + 1`) | the panel goes, then comes back with "`nope` is not defined; …" in place of the JSON line |

Found and fixed on the way: a failed tap was never on the panel when the tap only patched, and the press's own restyle wiped it when it was (`05-as-built`, "A tap that fails is listed when it fails"). Markup reading an ungranted `window` now gets the not-granted sentence: `rux check --sandbox` says "`window` is not available in this document: whoever opens it has to grant it (`--sandbox=window` …)".

**Not driven:** a sandboxed document on Android (nothing opens one there: `rux run --device` takes no `--sandbox`, and fetching is held by the owner); the ungranted-`window` read in the browser (the playground grants `window`; tested and checked from the command line).

## Error boundaries: counting from the end, timers and `async fn`s, 2026-11-28

Desktop window, debug `rux` built from this tree, `--preview phone`, probe `C:/Users/USER/Mobile/rux-harness/eb2` (`shoot.ps1`).

| Case | Result |
|---|---|
| A list of `first`, a `<boundary>` whose child fails on mount (its `<fallback>` is two rows) and `last`, with `.row:last-child` pink and `.row:nth-last-child(2)` cyan | `first`, `fallback one` grey; `fallback two` cyan; `last` pink. Before, the boundary counted as one row, so the total was one short and `last` was not the last child. |

Tests: `crates/rux-runtime/tests/error_boundaries.rs` (a failing `mounted`, a timer of a component that fails with its boundary, the same for a timer its own failing run started, an `async fn` of a page and of a component failing after an `await`, one started outside every boundary not borrowing another's, the count from the end, and a boundary's child counting its place among its siblings).

**Not driven:** the timer and `async fn` cases in a window (tested through `Document`); Android and the web (EB-7).

## Sandbox terms per document, 2026-11-28

Tested through `Document`, not driven: two windows with different terms need a sandboxed app and a trusted one in one process, which nothing in the shell opens yet (fetching documents is held).

| Case | Result |
|---|---|
| A 20-row list loaded sandboxed (cap 5) and trusted, in both load orders, each made current and rebuilt | 5 rows and 20 rows, and back to 5 |
| `remote_images_allowed` for a document without `images`, with it and a trusted one, switching between them | false, true, true, false |
| A sandboxed document that reads `window` in a handler, with a trusted one loaded after it | "`window` is not available in this document" (not "not defined") |
| A window opened from a sandboxed document | sandboxed, 5 rows; from a trusted one, trusted, 20 rows |

Tests: `crates/rux-runtime/tests/sandbox.rs`. Each of the first three fails with `make_current` emptied.

## Boundary attribution and narrow grants, 2026-11-28

Desktop window, debug `rux` built from this tree, `--preview phone`, `RUX_TRACE=1`, probes `C:/Users/USER/Mobile/rux-harness/eb1-out`, `eb1-in` and `grants` (`shoot-any.ps1 -Doc -Out -Extra`; each page changes its state from `mounted`, since injected clicks do not reach the window).

| Case | Result |
|---|---|
| A binding outside every boundary fails after a change, a boundary elsewhere on the page (EB-1) | trace: `change ["n"] -> patched in place (no rebuild)`; the boundary still shows its children; the failure is on the overlay panel |
| The same binding inside the boundary | trace: `rebuilt (structural)`; the fallback shows, the text outside it stays |
| `--sandbox=links.open@example.com`, the page calls `links.dial("123")`, `links.open("https://evil.com")` and `links.open("https://example.com")` in `try` | the first says it was granted `links.open@example.com`, not `links.dial`; the second says it may only reach example.com; the third runs and the browser opens example.com |

Not driven: `images@host` against a real image server, and a window opened with two different grants.

## Fetched documents, 2026-11-28

Desktop window, debug `rux` built from this tree, a `python -m http.server` on `127.0.0.1:8765` serving `C:/Users/USER/Mobile/rux-harness/fetch` (`app.rux` sets a setting from `mounted`; `two-files.rux` has a `use components::card`).

| Case | Result |
|---|---|
| `rux run http://127.0.0.1:8765/app.rux --sandbox=settings` | the window shows "fetched and sandboxed" and "settings: ran"; `%APPDATA%\fetched.127.0.0.1\settings.json` holds the value, nothing under the app's own id |
| the same with no `--sandbox` | no window; "`settings` is not available in this document: whoever opens it has to grant it ...", exit 1 |
| `two-files.rux` | no window; "a fetched document is one file: `use components::card` cannot load beside it", exit 1 |
| `http://example.com/app.rux`, `http://127.0.0.1:1/app.rux` (nothing there) | exit 2 with the https rule; exit 1 with "could not fetch" (test) |

Found while driving: the first build fetched before the event loop existed, and the built-in modules were not installed yet, so `settings.set` answered and kept nothing. Not driven: a real https server, a redirect in a window, Android and the web (not supported).

## Error boundaries on the web and Android, 2026-11-28

Web: the playground built from this tree (`site/build-playground.sh`), `zola serve`, Brave over CDP, probe `C:/Users/USER/Mobile/rux-harness/eb7-web` (`drive.py`). Android: the `rux_test` emulator, `rux build --target android` of `rux-harness/eb7-net` (a `native/` crate with `async fn get(host_port)`, a plain TCP/HTTP request), `adb shell input tap`.

| Case | Result |
|---|---|
| Web: a binding that throws inside a `<boundary>` | the fallback "FAILED: no value yet" with Try again; the rows above and below stay |
| Web: tap fix (`n = 1`), then Try again | the children build again: "value: row1" |
| Web: a handler in a boundary throws | the fallback "HANDLER FAILED: boom" (the panel listed `go()`, after the fix to drop the baked `let __caught_by`) |
| Android: `load()` inside a boundary, nothing listening on the host | "FAILED: could not reach 10.0.2.2:8770: Connection refused (os error 111)" and Try again |
| Android: start the server, Try again, load | "body: hello from the host" |

Not driven: the same real network call on the desktop, a phone, a slow or half-open connection.

## `window.openRemote`, 2026-11-28

Desktop window, debug `rux` built from this tree, a Python server on `127.0.0.1:8765` (`C:/Users/USER/Mobile/rux-harness/open-remote/server.py`: `/ok.rux`, `/big.rux` over 1 MiB, `/slow.rux` that sleeps 12 s, `/multi.rux` with a `use components::card`, anything else 404). `app.rux` calls `window.openRemote` for each from `mounted`; `drive.ps1` launches it and captures the screen at 4 s and 16 s; the callbacks `print` the handle's `error`.

| Case | Result |
|---|---|
| `/ok.rux` with no `sandbox` | a window titled "ok", 360 by 220, appears within 4 s showing the document; its `settings.set` is refused with "`settings` is not available in this document: whoever opens it has to grant it ..." |
| `/slow.rux` fetching at the same time | the "ok" window is up and drawing at 4 s while it is still pending: the opener and the other windows are not blocked by a fetch |
| `/slow.rux` after 10 s | no window; `isOpen` false, `onError` ran, `w.error` is "could not fetch ...: timeout: global" |
| `/nope.rux` (404), `/big.rux` (over 1 MiB), `/multi.rux` | no window each; `onError` ran, `w.error` says "answered 404", "is longer than a sandboxed document may be (at most 1048576 bytes)", "a fetched document is one file: `use components::card` cannot load beside it"; each also listed on the opener's panel |
| `sandbox: ["settings"]` | throws kind `grant` at the call; `rux check` reports it at the line |
| `http://example.com/ok.rux` | throws kind `address` at the call; `rux check` reports it at the line |

Not driven: a real https server, a redirect, closing the opener while a fetch is in flight, a sandboxed opener handing a grant on (unit tests only: `rux-runtime/tests/remote_terms.rs`), a granted `clipboard` in a remote window, Android and the web (the call throws `unsupported`; compile-checked only).

## Component props and roots, 2026-12-28

Probe `rux-harness/ms041-052` (`drive.ps1`, Windows desktop). A component handler adds to its own counter, handed to a child as a prop: the child's `effect` followed (`made` 0, 1, 2). A card with `r-if` on its root showed and left with no space where it was. Mava MS-041 and MS-052.

## Outer shadows, 2026-12-28

Probe `rux-harness/ms055` (`drive.ps1 -shot name`, Windows desktop). Boxes with no background and a spread ring, an offset shadow, a glow, a 50% radius and two rounded corners showed a filled block before and only the shadow outside the box after; a white box with a soft shadow looked the same. Mava MS-055.

## Standing gaps

Cases nothing here can currently exercise. They are the shape of what v0.8 has
to prove.

- ~~**Two or more fingers**: reported by the runtime, never yet produced.~~
  **CLOSED 2026-09-21**, above: four at once, and a three-finger drag.
- ~~**Kinetic scrolling and inertial fling**: unimplemented.~~ **CLOSED
  2026-09-21**, above. Built and driven, and judge it in a release build.
- ~~**The axis claim in full**: a `@drag` claims the finger, but whether a
  scroll can take it back mid-gesture needs a real screen to have an opinion
  about.~~ **CLOSED 2026-09-21**, above. The screen had an opinion, and it was
  that the question was the wrong one.
- ~~**Native pickers, safe areas, orientation, density**: no device.~~ Driven on
  the emulator 2026-09-20, and **not yet re-driven on the phone**.
- ~~**IME on real hardware**: composition is proven only against
  AnySoftKeyboard on the emulator.~~ Partly closed 2026-09-21, above:
  typing, Backspace and moving between fields are driven against Gboard on
  the phone. **Composition proper is still not**, because English Gboard
  composes a word rather than a character; CJK and a dead key remain
  emulator-only.
- ~~**Every `type=` that is not one of the five is silently a text field.**~~
  **CLOSED** in the inputs work of 2026-09-23: an unknown `type=` is an error,
  `password` masks, and `email`, `tel` and `url` are a keyboard hint. The text
  below is the gap as it was.
  The only values any code inspects are `radio`, `checkbox`, `textarea`
  and `select`, and nothing validates the rest. `<input type="password">`
  parses, renders and accepts typing **as visible plain text**, with no
  masking and no warning; `email`, `number` and `search` likewise become
  plain text. Not a missing feature but a silence, and the password case
  is one an author would not notice until it mattered.
- **A locked screen captures as pure black.** Not a standing gap, but worth
  knowing: on 2026-08-19 every screenshot came back black until the user
  unlocked the machine, including one of a known-good example. Run the control
  before concluding a feature is broken, and if the control is black too, it is
  the screen and not the code.

## `<view r-remote>`, 2026-11-29

Desktop window, debug `rux` built from this tree, a Python server on `127.0.0.1:8766` (`C:/Users/USER/Mobile/rux-harness/remote-view/server.py`: `/card.rux` with two tap boxes, one `emit("done", 7)`, a field and a signal named `greeting`; anything else 404). `app.rux` has a boundary around a view of `/card.rux` with `@done="got = event"`, and one around a view of `/nope.rux`; `drive.ps1 -clicks ... -type ...` raises the window to 0,0, clicks and types.

| Case | Result |
|---|---|
| Load | the card is drawn in its view's box, 300 px wide and clipped; "page says page, done=0" above it is the page's own `greeting`, not the card's |
| Tap "tap me" | the card's text becomes "card says tapped"; the page's line is unchanged |
| Tap "emit done" | the page's line becomes "done=7": the listener ran in the page |
| Click the field, type `abc` | the field shows `abc` with the focus ring and "name: abc" under it (the card's signal); the page's own `greeting` is untouched |
| `/nope.rux` | its boundary shows "failed: fetch"; the panel says "answered 404" |

**Android** (the `rux_test` emulator, x86_64, dev build, probe `C:/Users/USER/Mobile/rux-harness/remote-view-and`, the server reached through `adb reverse tcp:8766 tcp:8766`): the same page loads the card, "tap me" gives "card says tapped", "emit done" gives "done=7", a tap on the field raises the keyboard and `adb shell input text abc` shows `abc` and "name: abc"; the 404 view falls back with the panel line. **Web** (the playground built from this tree, Brave over CDP, probe `rux-harness/eb7-web/drive.py`, the server sending `Access-Control-Allow-Origin: *`): the same card loads, a tap gives "card says tapped", an emit gives "done=7". With no CORS header the view fails with kind `fetch` and "the server has to allow this page with an `Access-Control-Allow-Origin` header". **Trap while driving:** a probe's own log inside the app folder is watched by `rux run --device` and reloads the app on every line, so the fetch never finishes; keep logs outside the folder.

One shown document, measured (`measure_what_a_shown_document_holds`, release): about 69 KiB each for a small card, 100 held at once. Memory is not what limits the count, so `MAX_REMOTE_VIEWS` stays 4, which bounds interpreters' CPU budgets.

Not driven: a scroll inside a remote view, a form submit, hover styles, an `https` server, a slow or oversized document, five views at once, a physical phone.

### r-remote leftovers, 2026-11-30 (desktop window)

Probe `C:/Users/USER/Mobile/rux-harness/remote-all` (`server.py` on 8767 serving `apps/card.rux`, `components/tile.rux`, `look.css`, `logo.png`, `s.wav`, each with an `ETag`; `drive.ps1 -clicks "x,y" -drag "x1,y1,x2,y2"`; the request log is `requests.log`). The page shows the card in a 360 px view with `:sandbox='["settings","images","media"]'`.

| What | Result |
|---|---|
| A component beside the document (`use components::tile`) and `<style src="look.css">` | Drawn, styled: the server saw `card.rux`, `components/tile.rux`, `look.css` |
| A relative `<image src="logo.png">` | Drawn at the document's host. Found while driving: it was laid out with no size (blank) until the page read it on arrival; fixed (`picture_size_of` in the graft) |
| `settings.set` in the document | Written to `%APPDATA%/app/remote/127.0.0.1_8767/settings.json`; the app's own `settings.json` is not created; the page's own read of the same key stays `unset` |
| A second run | The server got `If-None-Match` for each file (the cache holds validators); a changed file (new `ETag`) came again |
| Server stopped, run again | The document is shown from the kept copy, with the line "`r-remote`: ... could not be fetched (...); showing the copy kept a few minutes ago" on the panel |
| Drag inside the document (press "drag me", move over "drop here", release) | `@dragstart` ran, then `@dragend` with `dropped` true, in the document's own state |
| `@media (max-width: 500px)` in the document's CSS, in a 640 px window and a 360 px view | The card took the rule: the document sees the view |
| `<audio controls src="s.wav">` with `media` granted | **Found while driving, three faults, all fixed:** a sound from the network was never loaded (the first read answers "still coming", which the loader took for a failure; now it is tried again on arrival); the controls read `__rux_media` through the `files` module, which a `media` grant did not reach (now `media` brings the sound and video calls of Rux's own module, not the file dialogs); after both, the play button plays (pause icon, "0:00 / 0:02", the bar moves) |

Not driven: the web (compiled only) and Android for any of these, an `https` server, a `no-store` or `max-age` answer from a real server, a video, five views at once, the page's own settings changing while a view is shown, sound heard (the window shows the player moving, not the speakers).

**Web** (the playground built from this tree, Brave over CDP, probe `rux-harness/remote-all`: `webdrive.py web.rux NAME dx,dy ...`, `DRAG=x1,y1,x2,y2`; the card server sends `Access-Control-Allow-Origin: *`; canvas points are CSS pixels, the screenshot is 1.5 times that): the same page loads the card with its component, stylesheet and relative image, takes the narrow view's `@media` rule, "save setting" writes `localStorage` key `rux:settings:rux:remote:127.0.0.1_8767:k` (the page's own read stays "unset"), a drag inside the card ends with `dropped` true, and the sound plays through ("0:02 / 0:02"). Not driven on the web: a failing CORS answer, a kept copy (the browser's cache is the browser's).

**Android** (the `rux_test` emulator, x86_64 dev build, probe `rux-harness/remote-all-and`, the server reached through `adb reverse tcp:8767 tcp:8767`): the card, component, stylesheet, image and `@media` rule all load; "save setting" writes `files/remote/127.0.0.1_8767/settings.json` (the page's own read stays "unset"); the play button plays the sound to "0:02 / 0:02"; a held press on "drag me" moved to "drop here" (`input motionevent DOWN`, 1.2 s, `MOVE`, `UP`) ends with `dropped` true, while a finger that moves at once scrolls and starts no drag, as designed. The documents cache folder `cache/rux-documents` is made by the shell. Not driven on Android: the offline copy, a physical phone, heard sound.

**Window geometry** (Mava's MS-022, 2026-12-10, probe `rux-harness/ms022`, desktop, display scale 1.5): an app whose `mounted` calls `window.resizeTo(640, 420)` and `window.moveTo(200, 150)` opens at that size and place (OS rectangle 300,225 physical, client 960 x 630), and `{{ window.size }}` and `{{ window.position }}` read `640 x 420` and `200, 150` in the first frame. Before the fix the same call in `mounted` threw "the window is not open yet". Not driven: dragging or resizing the window by hand to see the signals follow, a second monitor, Wayland (where a position is `none`), Android and the web (`size` and `position` are `none`, the calls throw `unsupported`).

**Text geometry** (Mava's MS-024 P2, 2026-12-10, probe `rux-harness/idx/app.rux`: a `white-space: pre-wrap` monospace `<text>` with a tab, an accented word and a comment that wraps; a tap calls `el.indexAt(event.x, event.y)` and draws `rectsOf(i, i + 1)` and `caretAt(i)` over it): **desktop** (display scale 1.5, `drive.ps1` clicks): a tap on the third character of "narrow" on the wrapped row answers index 85 and the mark sits on that `r`; a tap beside the tab answers 14 and the mark sits on the `e` of `let`, the tab four columns wide as `tab-size: 4` says. **Web** (the playground built from this tree, Brave over CDP, `eb7-web/drive.py`): the same two taps answer 17 and 88 and the marks sit on the `s` of `let s` and on the `w` of `narrow`. **Android** (the `rux_test` emulator, `input tap`): the taps answer 17 and 51 and the marks sit on the `s` and on the `e` of `comment`, in a fallback font that is not monospace and sets wide spaces. Not driven: a physical phone, a centred or right-aligned text (measured as left-aligned), a ligature font, right-to-left text, a `mounted` read (it runs before the first frame and reads zeros). Trap: the hot-reload host watches the whole project folder, so a log or a screenshot written there reloads the app and drops its state, which reads as a tap that did nothing.


**Screens and remembered window** (Mava's MS-026, 2026-12-10, probes `rux-harness/ms026` and `ms026r`, desktop Windows, display scale 1.5): `window.screens` listed 2 screens and `window.screen` the primary, 1280 by 720 logical at scale 1.5, with the window at 76, 76. With `[window] remember = true` the window was moved and resized by the harness and closed with WM_CLOSE: `window.json` held `x 230, y 170, width 718.67, height 429.33`, and the next start read back 153.33, 113.33 and 718.67 by 429.33 (the same place and size). A saved place of x = 9000 opened at 76, 76 with the size kept; a saved maximized state opened maximized (`window.maximized` true) and the file kept the earlier 718.67 by 429.33 on close. Not driven: unplugging a monitor, macOS, Linux, a different scale on restart. Traps: the screen was locked at the first attempt, so the capture showed the lock screen (the probes print through `print` to read values instead); `rux run` takes the `.rux` file, not the folder.

**`<canvas :surface>`** (Mava's MS-035, 2026-12-12, probe `rux-harness/canvas-gpu`: a native module whose `Surface` clears itself to a colour, counts its draws and reports the size of its last one; a still one, a `Next::Again` one far down the page, and one that panics; desktop Windows, display scale 1.5, `use.ps1` clicks, drags and wheel): the still canvas drew once, at 450 x 225 for a 300 x 150 box (`last` read `450x225 @1.5`), and stayed at one draw over several seconds with the window idle. A `@drag` across it turned the hue and drew a frame per drag (the surface called `request_frame`). `border-radius: 24px` rounded the picture and `opacity: 0.9` applied. Scrolled by the wheel, it was clipped at the scroller's edge. The spinning canvas below the fold was never drawn while out of the window (count flat), drew continuously once scrolled into view (about 60 a second), and stopped again (count flat over 5 seconds) when scrolled away. The panicking canvas put up one warning panel, "a `<canvas>`'s drawing panicked, and it draws no more", and the page carried on. Scrolled away for a few seconds (the spinning canvas animating), the still one kept its texture: `released` had not been called (`freed 0`) and it showed its picture on return. Away for 36 seconds it was released (`freed 1`) and made again on return, drawn at once. Not driven: a resize or a change of display scale (the remake path), the same surface in a second window, a surface made with a different alpha, a canvas inside a remote view, a lost device.

**`<canvas :surface>` on Android and the web** (2026-12-12, same probe): **Android** (the `rux_test` emulator, x86_64 dev build, display scale 2.625, `adb input`): the canvas drew once at 788 x 394 for the 300 x 150 box (`last` read `788x394 @2.625`); a swipe across it turned its colour (touch `@drag`); scrolled by swipe it was clipped and rounded; the spinning canvas below the fold drew about 50 a second in sight (the count went from 135 to 332 in about six seconds) and the count stayed flat once it was scrolled away; the panicking one put up the warning panel and the page carried on. **Web** (a debug build of the probe with `rux build --target web`, Brave over CDP, WebGPU, display scale 1.5): the same checks passed: `last` read `450x225 @1.5`, a drag turned the colour and drew once more, an idle page stayed at its count over 4 seconds, the spinning canvas drew continuously in sight (166 to 419 in 3 seconds) and stopped (509, flat over 4 seconds) when scrolled away. **A panic in `draw` ends a web page**: the module is built with `panic = "abort"`, so the catch the desktop and Android have does not exist there, and the console shows `__rust_abort`. Not driven on either: a resize, a second window, a lost device, a physical phone. Traps: Windows ran out of disk during the Android link (`No space left on device`; the fixture's `.rux-build` is about 5 GB for each target, delete it when done); a CDP `mouseWheel` reaches the page only after a `mouseMoved` over it; `rux run --device` writes `last` and the rest on one line that wraps and hides under the next row on a phone, so the probe puts each on its own row. Traps: the first `rux run` of an app builds its own copy of the whole shell and took about ten minutes; the app's window is a process named after the app, not `rux`.

**`@pointermove`** (2026-12-15, Mava's MS-036 and MS-038, Windows desktop, a probe app with `@pointermove` and `@press` on one 300 x 300 box showing `event.buttons`, `event.button` and a move count): five moves with no button read `buttons 0`, `button -1`, `moves 5`; a middle-button press (`mouse_event` 0x20) and three moves read `buttons 4`, `button -1`, `moves 8`, `presses 1` (the press still fires `@press`); after the release a move read `buttons 0`; a left press and two moves read `buttons 1`, `presses 2`. Layout test `pointermove_has_its_own_owner_and_starts_no_press`. Not driven: the web build, the Android emulator (a finger has no move without a press, so none is expected there), a pen, a physical trackpad. Trap: a script string does not interpolate `{e.x}`; the probe printed it literally.


- 2026-12-15, a changed prop reaches a component's computed and effect (Mava MS-040, MS-041). Probe `rux-harness/prop-wake` (`base.ps1 -clicks`): a child with `prop asset`, `prop all`, `computed items = all.filter(..)` in an `r-for`, and `effect { probe = asset }`. Clicks A, B, A read `asset=a probe=a` (the effect follows each prop change, A, B, A included); two "drop one" taps took `all` from 4 items to 2 and the list showed `item 2` only, no step behind. Not driven: a code-editor like Mava's dock, the web, Android. MS-037: macOS pinch written, not run on a Mac; Windows needs no code (a precision touchpad pinch is `@wheel` with `ctrl`).
