# Rux: redo only what changed

## Context

Ordinary Rux code slows down as a page grows. When a value changes, whole rows and components that read it are built again or compared again (MS-049, 073, 074, 076). The measured case is Mava's stage: 84 rows with `@tap` and `@drag`, whose `:style` reads an outer list. Scrubbing takes 64 ms a frame (95th percentile), 43 ms of it patching.

The goal is that the obvious code is fast. Work is branched from `fix/stale-restyle` (`7025cb9`, local only).

## Progress

| Step | State |
|---|---|
| 1 | Done, `perf/speed-tests` |
| 3a | Done, `perf/own-style`; in Mava's window a scrubbed frame went from 150 to 350 ms at the 95th percentile to 38 to 40 |
| 3b | Done where a measurement asked for it, `perf/member-paths`: rows by the fields of their component's own values, computeds by the fields of a prop. One rename key in Mava's window went from 114-119 to 85 ms |
| 2 | Done, `perf/live-handlers`; no slower in Mava's window, which it does not make faster either: see below |
| 4 | Closed, not built: its gate is not met. Handing the whole view to Rux takes about 2 ms of a 76 ms rename key in Mava |
| 5 | The reasons a row or component was built again came with step 1 |

Step 3a was built before step 2 and differently from the text below. The tests showed that a row holding a component never reached the row cache on its own: `styled_target` refused it, the whole document was built, and the cache refused every row there. So the fix is in the path before the cache (`restyle_alone`): an element's box is styled again without its contents, and it needs neither the handlers of step 2 nor a scan of the source. What the design below adds to `restylable` is still useful for one case: after such a restyle, the first change to the list builds each row once.

Step 3b was also narrowed by measuring first. Bindings patched in place still match a change by name: all of them together take 0.5 ms of a rename, so paths there would gain nothing. Paths deeper than one field were not needed either. What a rename still spends is on rows and components that are kept, not on ones built for nothing: see MS-073 in the field report.

A component whose copies in the cache go unused is no longer copied (`perf/pane-copies`, `Worth` in `rux-style`): 85 to 80-82 ms with a shorter way to bring a kept row up to date.

The first list change after a restyle is done (`perf/after-restyle`). Styling a box alone now updates the kept row whole: its style and each value that moved. A row that reads such a value anywhere but its own `:class` and `:style` is left as it was and built again, as before. `update_cost.rs` went from 100 rows built to 1, and `kept_restyled.rs` checks the finished screen against a whole build.

One debug proof is stricter than the runtime: `prove_components` runs after the boxes are styled and before the bindings inside them are patched, so a row whose words or accessible name follow the same value is reported as different although the finished screen is right. It was so before this change.

Step 2 was built as designed, with these additions the code asked for:

- Two handlers are equal when their scope is the same one, not when its values are. Comparing values would let a kept tree hold a handler whose scope nothing updates any more. The debug output prints the values, so the proofs still catch a stale one.
- A row keeps its scope between builds (`RowCache::scopes`), from the first build on, so a handler held through a drag goes on with its row also when the row is built again.
- A control Rux writes the handler of (checkbox, radio, slider) reaches its item through the row's place when it runs. A kept row that moved used to write to its old place; its submit button asked for its old form.
- A handler's `event` and row names are handed to the script apart from the component's own (`run_scoped_handler_with`), so a `fn` that looks for a name still finds the state behind a loop variable of the same name.
- A row whose loop variable a `fn` finds by name is not kept on the fields its source reads.

No layout node crosses a thread: `Handler` is not `Send`, and the native, web and Android targets compile. `rux-runtime/tests/live_handlers.rs` has a test for each item under "What can break", and `refind_focus` one in `rux-shell`.

Measured in Mava's window, 84 elements, release, two starts of each build, alternated, against `cd06300`: scrubbing 95th percentile 37.6 to 38.4 ms before and 36.6 to 38.0 after, one rename key 75 to 76 ms in both. The press that starts a drag straight after a scrub took 123 ms before and 110 after, its drop 152 and 141 (one run each). Tapping, dragging to reorder, scrubbing and typing in a field of a list ended in the same picture in both builds. What it buys there is correctness and fewer reasons to build a row, not time: 3a had already taken the rows with handlers out of a scrub.

All steps are done or closed. Moving kept rows over from the live tree instead of copying them (at most about 10 ms of a rename key in Mava) is not needed now.

## Decisions

1. A row's handler reads its row when it runs, through a typed `Handler` (not a string).
2. Member paths are worked out from the source, not recorded while scripts run.
3. An `effect` still wakes on any change to a signal it reads, not on the member it reads. Narrowing that would change how often authors' effects run.
4. Native code gets a `rux::change!` macro. It is built last, and only if the gate below is met.

## Order

One branch per step, each passing the full tests before the next starts.

| Step | Branch | Brief item |
|---|---|---|
| 1 | `perf/speed-tests` | 1, and the row reasons of 5 |
| 2 | `perf/live-handlers` | 2 |
| 3a | `perf/own-style` | 3, the MS-076 case |
| 3b | `perf/member-paths` | 3, the rest |
| 4 | `perf/native-change` | 4 |
| 5 | with each step | 5, component reasons and docs |

**Step 2 alone does not fix MS-076.** The row is also refused because what moved is not a field of its loop variable. Step 3a removes that.

## Step 1: speed tests

New `rux-runtime/tests/update_cost.rs`, using the loader pattern of `row_restyle.rs`:

- (a) 100 keyed rows with `@tap` and `@drag`; an outer list read by each `:style` changes. Once as component state read through a `fn` (Mava's shape), once as a document signal.
- (b) One field of one item of 100 changes.
- (c) One field of a large record, passed as a prop to several components, changes.

Counts are asserted: rows built, rows restyled, components expanded, bindings run. `row_reuse()` and `rows_restyled()` exist; a bindings-run counter is new. Time is printed, never asserted. The first commit asserts today's counts as the baseline; each later step lowers them.

| Case | Target |
|---|---|
| (a) | 0 rows built, 100 restyled |
| (b) | at most 1 row built or restyled, only that row's bindings run |
| (c) | only the components that read the field are expanded |

`row_unchanged` and `locals_unchanged` return a reason instead of a bare `None` (handler, name that moved, ancestor, inherited value, interaction state). `RUX_PROFILE=each` prints the reasons, grouped and counted.

## Step 2: handlers read their row when they run

**Now:** `bind_locals` (`rux-style/src/lib.rs:992`) writes `let it = {...};` into each handler's text. The row then cannot move or be restyled.

**Design:**
- `rux-layout` gets `Handler { src, scope }`, replacing `String` in every handler field. `scope` is a shared, opaque reference, so the crate still depends only on taffy.
- A row's scope holds its own locals and a link to the scope of the row around it.
- When a row is kept, its scope is given the new values in one write (in `bring_up_to_date`, and where a moved row gets its new place). Every handler in the row then sees them.
- Dispatch copies the values out before running, after the instance's state, props and `event`, which is the order the `let`s give now.
- The boundary keys (`__boundary`, `__caught_by`) become fields of the scope. `baked_text`, `BAKED` and `CachedRow::baked` go.

**What changes for authors:**
- A resource held in a loop variable works in a handler. Today it arrives as text.
- If an earlier handler of the same gesture (a blur, say) updates the row, the next one sees the updated row.
- Assigning to a loop variable in a handler still changes only the copy.

**What can break, each with a test:**
- A row variable named like a component's state: `write_back_instance` matches by name and would write the row's value into the state. It must write back by position.
- An `async` handler must still have its row after an `await` (`resume_scoped_task` is handed only state and props).
- Held typing: the two `starts_with("let ")` checks in `rux-runtime` ask the scope instead.
- Focus: `refind_focus` (`rux-shell`) tells rows apart by handler text, which will now be equal. It compares the row's identity too.
- Remote views: `remote_graft.rs` prefixes handler text, and must keep the scope.
- To confirm first: that no layout node crosses a thread, since the scope is an `Rc`.

## Step 3: change tracking

### 3a. A row whose own `:style` alone read what moved

- `restylable` accepts any name, not only the loop variable: component state, props, document signals.
- It applies when nothing else in the row reads that name. The scan is `prop_reads::rest_reads`, following `fn`s as `names_of_props` does, and leaving out `:style` and handlers.
- `restyle_row` is reused as it is, with its existing refusals.
- A row whose item changed only in fields read by `:style` or handlers is restyled too, which covers dragging.

### 3b. Bindings know their member path

- Each binding, row and component records paths (`view.layers`, `it.x`) next to the names in `deps`. They come from the source once per expression, extending `prop_reads.rs`.
- A change carries the old and new value of each name. A reader is skipped when every path it reads holds the same value. Unchanged parts are already shared, so this is normally a pointer comparison.
- The path stops at an index that is not a constant: `moved[at]` reads all of `moved`.
- Anything the scan cannot follow counts as reading the whole value, which is today's behaviour.
- Computeds are skipped by path too. Effects are not (decision 3).

Not included: changing a text or list inside a component without expanding it. Mava measured that at about 3 ms of 29. It is reconsidered only if case (b) or (c) misses its target.

**Why from the source:** recording while scripts run would also follow `moved[at]`, but it costs every evaluation and loses track once a value is assigned to another name.

## Step 4: native code says what changed

```rust
rux::change!(VIEW.layers[3].name = name);
```

- The macro makes the assignment and records the path from the same tokens, so the two cannot disagree. Field renames come from `#[rux::export]`.
- The document applies the recorded changes to the value it holds, instead of converting the whole struct and walking it.
- `set` and `update` work as now, and clear the recorded changes. A reader that has fallen behind the bounded record reads the whole value.
- Adding or removing list items still goes through `update` in this version.
- **Gate:** build it only if converting and comparing is over 10% of the update in a native version of case (b). In Mava it was 2.6 ms of a 29 ms rename.

## Ruling out a stale screen

- Every new path stays under the debug proofs (`prove_lists`, `prove_components`, the cached-build check), which compare with a whole build.
- `Handler`'s debug output includes its scope's values, so those proofs also catch a handler left with old values.
- Step 4 adds a debug check that the changed value equals a whole read.
- A new test makes a few hundred seeded random changes (edit, move, insert, remove, outer list, record field) to one page holding all three cases, under the proofs.
- For each scan rule, a test covers the form it must refuse: alias, spread, method call, whole value passed to a `fn`, shadowed name.

## Files

- `rux-style/src/lib.rs`, `rux-style/src/prop_reads.rs`
- `rux-layout/src/lib.rs` (handler fields)
- `rux-runtime/src/lib.rs`, `remote_graft.rs`, `remote_view.rs`
- `rux-shell/src/lib.rs` and its handler users
- `rux-script/src/lib.rs`, `profile.rs`
- Step 4: `rux-native/src/signal.rs`, `rux-native-macros/src/lib.rs`
- Docs: this design into Rux `docs/`; `05-as-built.md`, `09-author-notes.md`, field report MS-076 (correcting that Mava's `moved` is component state), `HANDOFF.md`; Mava `upstream-limits.md` L-086 and `HANDOFF.md`

## Verification

1. Per step: `cargo test --workspace -j 4` with `RUX_SELF_CHECK=1`. One known failure to compare against: `ruxlang`'s `lsp.rs` session test.
2. After 3a: the brief's Mava check. Release build, 84 elements, `RUX_PROFILE=each`, scrub the timeline, two runs each against `7025cb9`. Baseline 64 ms, 43 of it patching. The nearest measured case, 84 rows restyled on the Preview, patched in 14.5 ms.
3. In the same window: tap, drag, and type in a field inside a list. Mava's settings file is backed up first and restored after.
4. Asked for separately: driving the screen, any push or merge, and moving Mava's pin.
5. Commits carry no attribution trailer, per the workspace rules.
