+++
title = "Script"
description = "The script language: grammar, types, state, functions, modules, native code, the standard library, and the calls the runtime gives a script."
weight = 6
+++

<!-- GENERATED FROM docs/07-script.md BY site/sync-docs.sh. DO NOT EDIT HERE. -->


What goes inside `<script>`, in a script-only module, and in a `{{ }}` binding or
an `@tap` attribute. This document is the reference for all of it: the grammar,
the types, the modules and the native boundary, and the calls the runtime gives a
script (windows, keys, files, sounds, settings, the clipboard, the tree).
[As Built](/reference/) is the wider tour of everything else, and where the
two overlap they agree.

Rux parses, checks and runs its own script: a parser (`rux-syntax`), a checker
and interpreter (`rux-script`) and a typed IR (`rux-ir`), with Rust code
generation for release builds (`rux-codegen`). [Architecture](/contribute/)
says how they fit together.

A rule in this reference that the parser, checker or interpreter does not
enforce carries the mark **Not built**, and says what happens instead. Every rule
without the mark runs.

## Principles

1. **Rux owns the language; Rust is the substrate.** Rux types are the contract a
   Rux author sees. Rust types are how the compiler represents them. A Rux author
   never needs ownership, lifetimes, traits or `Arc`.
2. **Borrow famous syntax, exactly, and only where it earns its place.**
   `async`/`await`, `try`/`catch`, `<T>`, `import`, `reduce(fn, init)` are taken
   as the world already knows them. Rux is not "JavaScript compiled to Rust": it
   keeps `signal`, `let`, `mounted { }` and its template language.
3. **One way to say a thing.** Where two spellings would mean the same, one is
   chosen. The named exceptions are `use`/`import`, `T[]`/`Array<T>`,
   `T?`/`Option<T>` and `{ [string]: T }`/`Map<string, T>`. The spellings of the
   old engine (rhai, which Rux ran on until 2026-09-26) are retired, listed under
   [Retired names](#retired-names); a few still parse beside the chosen one
   (`|x| …` closures, `===`, `#{ }`), and each is marked **Not built** where it
   appears.
4. **The boundary to Rust is typed and costs nothing at run time.**
5. **Types are checked, not erased.** Every expression has a type the compiler
   knows, and the same meaning in the interpreter and in a compiled build.

## The three places script runs

Almost every rule below follows from which of these you are in.

| Where | Example | Runs |
|---|---|---|
| The top-level script | `let n = signal(0);` | Once, when the document loads |
| A binding | `{{ n * 2 }}`, `:class`, `r-if`, `r-for` | On every build, possibly many times a second |
| A handler | `@tap="bump()"` | When something happens |

A **binding is an expression that must not do anything**. It is re-evaluated on
every build and once per row of an `r-for`, so a side effect in one happens an
unpredictable number of times. Nothing enforces this for arbitrary code, but it
is why `query()` is rejected in a binding and why `navigate()` in one is a
mistake rather than a feature.

A **handler is a statement**, and may be several. It can write state, call
functions, navigate, and read the tree.

Both are read by the same grammar as `<script>`: a binding as one expression and a
handler as a statement list, with `event` bound.

## Lexical structure

### Comments and whitespace

`// to the end of the line` and `/* a block */`. Whitespace and newlines
separate tokens and mean nothing else. A statement ends with `;`, which may be
left off before a `}` and at the end of a handler or a binding.

### Names

A name is a letter or `_` followed by letters, digits and `_`. Names are case
sensitive.

- **A declared type's name starts with a capital letter.** The built-in types
  are lower case, so the two never collide.
- **Everything else is camelCase by convention**: `pathFor`, `parseInt`,
  `toFloat`. The snake_case names inherited from the old engine are retired: see
  [Retired names](#retired-names).

### Keywords

Reserved everywhere:

```text
as async await break catch const continue do else export false fn for if
import in let loop none private return switch throw true try until while _
```

Reserved only at the start of a top-level statement, so they stay usable as
ordinary names elsewhere (`let type = 1;` works):

```text
type signal computed effect mounted unmounted prop
```

Words held back or answered with the Rux spelling cannot be names either:
`use is match yield var new this null nil void`, and the built-in functions
`print debug eval call curry Fn`. `null`, `()`, `var`,
`new`, `nil` and `this` are errors that say what to write instead (`none`,
`let`, a literal or a function that returns one). `class`, `interface` and
`function` are plain syntax errors, not answered by name. **Not built:** a
message for those three.

A keyword is an ordinary field name after a dot (`m.for`). As a map key it is
written as a string, `{ "for": 1 }`. Words other languages reserve (`default`,
`case`, `static`, `spawn`, `module`, `with`) are free.

`print`, `debug`, `eval`, `call`, `curry` and `Fn` are built-in functions: they can
be called, not declared. `use` and `is` are a statement and an operator that already
work; `match` and `yield` are held for the language.

### Literals

| Literal | Type |
|---|---|
| `0`, `42`, `1_000` | `int` |
| `0.5`, `1.0`, `2e3`, `1_000.5` | `float` |
| `0x1F`, `0b101` | `int` |
| `"text"` | `string` |
| `'x'` | `string` of one character |
| `` `a ${x} b` `` | `string` |
| `true`, `false` | `bool` |
| `none` | `T?` for whatever `T` is expected |
| `[1, 2]` | `int[]` |
| `[...a, x]` | a new array: `a`'s items, then `x` |
| `{ id: 1, name: "ada" }` | a record |

**Single quotes hold exactly one character**, and `'ab'` is an error that says
to use double quotes. A handler inside a double-quoted attribute therefore
cannot hold text: name a function and call it from the attribute.

```rux
<!-- wrong: '#note' is more than one character in single quotes -->
<button @tap="query('#note')[0].focus()">

<!-- right -->
<button @tap="focusNote()">
```

**Not built:** `'text'` as a string of any length. There is no character type.

Escapes in strings: `\n`, `\r`, `\t`, `\\`, `\"`, `\'`, `` \` ``, `\$`, `\xHH`,
`\uHHHH`, `\u{H...}` (one to six hex digits in braces, as JavaScript and Rust
write a character past `￿`: `"\u{2190} back"`) and `\UHHHHHHHH`. A
backtick string decodes the same escapes, and so does a string inside a
template's `{{ }}`. Spreading anything but an array or a string in an array
literal is an error.

**A number literal has no suffix** and no leading `+`. `-1` is the unary minus
applied to `1`.

### Map and record literals

`{ key: value }`, with a name or a string as the key (`{ "x-y": 1 }`), and `{}`
for an empty map. A `{` whose first thing is not `key:` is a block, as after
`if`. No shorthand (`{ a }`) and no spread in a map or record.

```rux
let row = { id: 1, name: "ada" };      // a map
let total = { let t = 0; t + 1 };      // a block, whose value is 1
rows.map(r => { id: r.id });           // returns a map; JS needs ({ … }) here
let noop = () => {};                   // an empty body, not a map
```

`#{ … }`, the old engine's spelling, still parses and `rux fmt` rewrites it to
`{`. **Not built:** refusing it.

## Types

The type system for Rux script: what an annotation says, what the checker does
with it, and what it costs at run time. Functions, state and
[templates](#templates) are checked against it; the checker runs in `rux check`, the
dev overlay and the editor.

### Type annotations

```rux
<script>
  type Filter = "all" | "open" | "done";
  type Task = { id: int, title: string, done: bool, note?: string };

  let tasks: Task[] = signal([]);
  let filter: Filter = signal("all");

  fn visible(): Task[] {
    switch filter {
      "all"  => tasks,
      "open" => tasks.filter(t => !t.done),
      "done" => tasks.filter(t => t.done),
    }
  }

  fn add(title: string) {
    tasks = tasks + [{ id: tasks.length, title: title, done: false }];
  }
</script>
```

Three things decide almost everything else:

1. **Annotations are TypeScript's**: `name: T` after a name, `): T` after a
   parameter list.
2. **Types are erased.** An annotation costs nothing when the program runs. The
   exceptions are the **boundaries**, where a value arrives from somewhere the
   checker cannot see: a prop passed on a tag, and any value tested with
   `x is T`. Those are checked at run time, in release builds too.
3. **A program with no annotations still runs exactly as before.** What the
   checker cannot infer becomes `any` and is reported as a warning, never an
   error. A name that starts with a value takes that value's type, though, so
   an unannotated program can still contradict itself: a signal that starts
   as `0` and is later set to `none` is an error, and the message gives the
   fix, `let x: int? = signal(0)`.

### Where an annotation goes

| Form | Example |
|---|---|
| A `let` or `const` | `let count: int = 0;` |
| A signal | `let filter: Filter = signal("all");` |
| A computed | `computed total: float = items.length * price;` |
| A function parameter | `fn add(title: string) { … }` |
| A function's result | `fn label(t: Task): string { … }` |
| An arrow's parameter | `let add = (a: float, b: float) => a + b;` |
| A prop | `prop label: string;`, `prop price: float = 1;` |
| A named type | `type Filter = "all" \| "open" \| "done";` |

**On a signal, the annotation describes the value**, not a wrapper around it.
Signals read as plain values everywhere, so `filter` above is a `Filter`, and
`filter = "open"` is checked as an assignment of a `Filter`. There is no
`Signal<T>` for an author to write.

**A declared type's name starts with a capital letter.** `Task`, `Filter`,
`RowState`. The built-in types are all lower case, so the two can never
collide, and an import can tell a type from a component by its spelling (see
[Sharing types between files](#sharing-types-between-files)).

### The types

| Type | Holds |
|---|---|
| `int` | A 64-bit signed integer |
| `float` | A 64-bit float |
| `string` | Text |
| `bool` | `true` or `false` |
| `void` | The result of a function that returns nothing |
| `any` | Anything. A union with `any` in it is `any` |
| `"all"` | Exactly that string |
| `T[]`, `Array<T>` | An array of `T`; two spellings of one type |
| `{ id: int, title: string }` | A record |
| `{ note?: string }` | A record whose `note` may be absent |
| `{ [string]: T }`, `Map<string, T>` | A map from text to `T`; two spellings of one type |
| `T?`, `Option<T>` | `T` or `none`; two spellings of one type |
| `Result<T, E>` | A value or an error, kept on purpose; see [Result](#result) |
| `A \| B` | Either |
| `(Task, int) => bool` | A function value |
| `Error` | What `catch` binds: `{ message: string, kind: string }` |
| `Task`, `Page<T>` | A declared or imported type, which may take parameters |

**A record and a dictionary are both written with braces**, and so are map
values (`{ a: 1 }`). The difference is the square brackets:
`{ [string]: bool }` is a dictionary, and anything else in braces is a record.
A record type is structural: any map with the right fields is one, whatever it
was built as. An object **literal** with a field its target type does not have
is an error, because that field is almost always a misspelling of one it does
have.

**A type or a function may take type parameters** (see [Declaring](#declaring)): `type Page<T> = {
items: T[], next: string? };`, used as `Page<Task>`, and
`fn first<T>(items: T[]): T? { items?[0] }`. A call never names them: they are
what the arguments make them, so `first(tasks)` is a `Task?`, and a closure
handed over after the list it works on gets that list's element type
(`pluck(tasks, t => t.id)`). Inside the function a type parameter is a type
nothing is known about: its value can be passed on, stored and compared, and
reading a field of it, adding to it or testing it with `is` is an error. A
generic type named without its arguments, or with the wrong number, is an
error, and so is one given arguments it does not take.

**`void`** is what a function declared `: void` returns: its last statement is not a
result, `return x;` in it is an error, and its call is nothing to use. A callback
typed `(T) => void` takes a function that returns anything.

`number` is not a type: it is an error naming `int` and `float`, and `rux fmt`
rewrites it to `float`.

**Not built:** `Set<T>` (there is no `Set` function either), and `Map<K, V>`
with keys other than `string`; each is an error that says so.

Not in the language, and errors if written: number and boolean literal types,
intersections (`A & B`), tuples, anything class-shaped, `interface`, explicit
type arguments at a call, `extends` constraints, conditional and mapped types.

### Declaring a type

`type Name = …;` at the top level of `<script>` or of a module, before or after
its first use. It declares nothing at run time, and `type` is a word only at the
start of a statement followed by a name and `=`, so `let type = 1;` is an ordinary
`let`. A type may take parameters:

```rux
type Page<T> = { items: T[], next: string? };
type Loaded<T> = { state: "loading" } | { state: "done", value: T };
```

A union may begin with `|` so a long one lines up.

### Types every file can name

These need no `use` and no declaration:

| Type | Is |
|---|---|
| `File` | A file the person chose: `{ name: string, size: int, type: string, url: string, path: string? }`. What `<input type="file">` binds (`File?`, or `File[]` with `multiple`), and what `pickFile` (`File?`) and `pickFiles` (`File[]`) give. `path` is the desktop's alone. `file.text()` is an async method giving the contents as a `string` |
| `Sound` | What `loadSound(src)` gives. Opaque: its methods and properties are used, its inside is not seen |
| `TapEvent`, `DragEvent`, `SwipeEvent`, `KeyEvent`, `SelectEvent`, `InputEvent` | What `event` is in the handlers of that name; see [Templates](#templates). Annotate a function's parameter with one to call it from a handler |
| `TextMark` | One range of a field's `:marks`: `{ start: int, end: int, class: string }` |

[What an event hands you](#what-an-event-hands-you) lists the fields of each event. A file's own `type` of the same name takes the place of these.

**A type from Rust is declared by the app's `native/` crate.** A struct marked `#[rux::export]` is a record type, and a `#[rux::resource]` is opaque: only a value of that same resource fits it. Both are read from the Rust source, so `rux check` and the editor know them without a build; `use type native::shop::Product;` brings one in. A native function's parameters and result are checked against its Rust signature (`Option<T>` is `T?`, `Vec<T>` is `T[]`, every integer an `int`). The `Clone` the signal and channel exports ask of `T` is Rust's, and is covered with them in [Signals from Rust](#signals-from-rust). `settings.get(key)` gives `any?`.

### Numbers

- **An integer literal is an `int`; a literal with a point or an exponent is a
  `float`.**
- **An `int` widens to a `float`** wherever a `float` is expected, and when the
  two meet in arithmetic: `1 + 0.5` is a `float`. A `float` never narrows to an
  `int` by itself; that takes a conversion.
- **`/` always gives a `float`**: `7 / 2` is `3.5`. `intDiv(7, 2)` is `3`,
  truncating toward zero.
- `+`, `-`, `*` and `%` of two `int`s are an `int`; with a `float` on either
  side they are a `float`. `**` is power, and of two `int`s is an `int`: exact,
  or an `overflow` failure, never a rounded `float`. A negative power of an
  `int` fails when it runs; one written out (`2 ** -1`) is a checker error that
  says to make the base a `float` (`2.0 ** -1`).
- **`int` arithmetic that overflows throws** an `Error` with `kind`
  `"overflow"`, in the interpreter and in a compiled build alike. `intDiv(x, 0)`
  and `x % 0` on `int`s throw an `Error` with `kind` `"error"`.
- **`float` keeps IEEE behaviour**: `1.0 / 0` is `Infinity`, `0.0 / 0` is `NaN`,
  and both display under those names.
- **Converting:** `x.toFloat()` on an `int`; `x.trunc()`, `x.round()`,
  `x.floor()`, `x.ceil()` on a `float` give an `int`.
  **Not built:** failing for `NaN`, an infinity or a value out of range; they do
  not throw.
- **Text to a number:** `parseInt(s): int?` and `parseFloat(s): float?` read a
  leading number as JavaScript's do and give `none` where JavaScript gives
  `NaN`. `Number(s)` still exists and follows JavaScript (`NaN` for text it
  cannot read); `isNaN(x)` asks of a `float`; `String(x)` goes the other way.
- **An index is an `int`.** A `float` index is an error with `.trunc()` as the
  fix.

An unannotated `let n = signal(0);` holds an `int`, so `n = n / 2` is an error.
The fix is to say what it is: `let n: float = signal(0);`.

The runtime still holds one kind of number at the tree: a value that goes out to
it and comes back (a component's state, an `r-for` row, `event`) comes back a
`float` holding the same number.

### The empty value

**`none`**, not `null`. `T?` is the short spelling of `Option<T>`.

- `?.` and `?[` read through a value that may be `none`.
- `??` gives the right side when the left is `none`.
- Narrowing by `x != none`, `if x`, an early return, `r-if`.
- A prop declared `T?` that the tag passed nothing to is `none`.

There is no `undefined`. `none` is a literal, not a variable: it cannot be
shadowed, and nothing can subscribe to it. `null` and `()` are checker errors
that name `none`; they still run as `none`, and `rux fmt` rewrites them.

### Checked, not erased

Every expression has a type the checker knows, and the interpreter and the
compiled build both rely on it. Annotations are erased when the program runs;
the type checking is done by `rux check`, the dev overlay and the editor.

- **A name whose type cannot be worked out is `any`, with a warning.** Writing
  `: any` opts out. **Not built:** making it an error in a release build.
- **`any` is the one dynamic type.** Reading a field that is not there, or
  calling what is not a function, fails when it runs. **Not built:** checking
  an `any` where it is assigned to a typed name or passed to a typed
  parameter; it is accepted unchecked. `x is T` is the way to ask without
  failing.

### Inference

Most names need no annotation, because what they start as says what they are.

| Written | Inferred |
|---|---|
| `signal(0)`, `42` | `int` |
| `signal(0.0)`, `1.5` | `float` |
| `signal("")`, `"all"` | `string`: a literal widens, as in TypeScript |
| `true` | `bool` |
| `[1, 2]` | `int[]` |
| `{ id: 1, name: "ada" }` | `{ id: int, name: string }` |
| `items.length`, `x.trunc()` | `int` |
| `parseInt(s)`, `parseFloat(s)` | `int?`, `float?`: text that is no number gives `none` |
| `tasks.filter(t => t.done)` | `Task[]` when `tasks` is a `Task[]` |
| a call to a function | what that function returns |

A string literal stays a literal type only where something asks for one: an
annotation, a field of an annotated record, or a comparison against a literal
union. `let f = signal("all")` is a `string`; `let f: Filter = signal("all")`
is a `Filter`.

**What cannot be inferred becomes `any`, with a warning** naming the place and
suggesting the annotation. The common cases:

- `signal([])`, which says nothing about what the array will hold. This is
  the one that matters most: without an annotation, a `task` inside a later
  `filter` has no completions, because nothing knows what `tasks` holds.
- `signal(none)` or `signal({})`.
- A parameter with no annotation.
- A value from `JSON.parse`, or from a component's `@name` event.

`any` is never an error on its own. It turns checking off for that value and
everything computed from it, which is exactly what an unannotated program had
before, and the warning is how the gap gets found.

**A closure's parameters come from where it is used.** In
`tasks.filter(t => t.done)`, `t` is a `Task` because `filter` on a `Task[]`
calls its argument with one. No annotation is needed, and none is expected. The
built-in methods (`map`, `filter`, `find`, `reduce`, `forEach`, `every`,
`findIndex`, `sort`) all hand their callbacks typed arguments this way. An
arrow that is not an argument, `let add = (a, b) => a + b`, has no context and
needs its parameters annotated.

### Optional fields and `?.`

A field written `note?: string` may be absent, and **it must always be read
with `?.`**. A plain `t.note` is an error:

```rux
{{ t.note }}              <!-- error: `note` may be absent; read it as t?.note -->
{{ t?.note ?? "none" }}   <!-- a string -->
```

This is the reason Rux has `?.` at all. Strict property access is on for every
document, so reading a field that is not there raises, and `?.` is how a
program says "absent is a legitimate answer here". The checker knows which
fields those are and holds every read to it. `t?.note` has the type
`string?`.

**Narrowing relaxes it.** Inside a region where the field is known to be
present, a plain read is allowed, because the region would not be running
otherwise:

```rux
if t?.note != none {
  summary = t.note;       // allowed: this block only runs when it is there
}
```

The same holds after `"note" in t`, after an early return on its absence, and
inside an `r-if` that tested it. Outside such a region, `?.` is still required.

**So is a value that may be `none`.** `sel.title` on a `sel: Task?` raises
when `sel` is `none`, so it is an error unless something has ruled `none` out:
`if sel != none`, an early `return` when it is, an `r-if` that tested it, or
reading it as `sel?.title`, which is a `string?`.

**A dictionary is read the same way.** Any key of a `{ [string]: T }` may be
missing, and a missing key raises exactly as a missing field does, so
`m[k]` is an error unless `k in m` has been established. `m?[k]` reads it as a
`T?`: `?[` guards a missing key, and an index past the end of a
list, as `?.` guards a missing property. `m.k` is held to the same rule,
and read as `m?.k`. The loop variable of `for k in keys(m)` is known to be in
`m`.

A record indexed by a literal union needs none of this when every member is a
field: with `labels: { all: string, open: string, done: string }` and
`f: Filter`, `labels[f]` is a `string`.

### Unions and narrowing

A union is written with `|`, and may begin with one so a long union lines up:

```rux
type Load =
  | { state: "idle" }
  | { state: "loading", since: float }
  | { state: "failed", reason: string }
  | { state: "done", rows: Task[] };
```

A field that every member has with a different literal type, `state` above, is
a **discriminant**. Testing it narrows the whole value.

A union is only as useful as what can be done with it, so these narrow the type
of a name for the rest of the region they guard:

| Form | Narrows |
|---|---|
| `x == "open"` | `x` to `"open"`, and `x != "open"` removes it |
| `x != none` | `x` to everything but `none` |
| `if x` | `x` without `none` inside the block. The `else` learns nothing about a `string?` or `int?`, since `""` and `0` are falsy too |
| `load.state == "done"` | `load` to the member whose `state` is `"done"` |
| `"note" in t` | `t` to the members where `note` is present, and `t.note` to present |
| `x is Task` | `x` to `Task`, checked at run time (see [`is`, and props at run time](#is-and-props-at-run-time)) |
| an early `return` | the rest of the function, to whatever the guard excluded |
| `switch` | each arm, to the case it matched |

In a template, `r-if`, `r-elif` and `r-else` narrow the subtree under them the
same way, so inside `<view r-if="load.state == &quot;done&quot;">` a binding
may read `load.rows`.

**Comparing against a literal a union does not contain is an error.** With
`filter: Filter`, `filter == "al"` can never be true, and it is almost always a
typo for `"all"`. The same goes for any comparison between types with nothing
in common, such as a `string` and an `int`.

**A fact about a signal does not outlive a call that writes it.** After
`if load.state == "done" { refresh(); … }`, `load` is back to the whole union
if `refresh` writes `load`, because it may no longer be `"done"`. The checker
knows which functions write which signals, since a function's writes are in
its body; a function that calls one that writes counts as writing too. An
`await` ends every narrowing of a signal the same way, since anything may have
run while it waited. A local that nothing else can write keeps its narrowing
across both.

### `switch` is checked for every case

A `switch` on a union-typed value with no `_` arm must name every member, and
an error lists the ones it leaves out:

```rux
switch filter {
  "all"  => tasks,
  "open" => tasks.filter(t => !t.done),
}
// error: this switch does not handle "done"
```

That is what makes adding `"archived"` to `Filter` safe: every `switch` that
must now handle it says so. A `_` arm opts out, deliberately. A `switch` on a
discriminant narrows the value in each arm, so `switch load.state { "done" =>
load.rows.length, … }` is allowed.

Arms take `a | b` alternatives, ranges and an `if` guard, and an arm may be a block:
`"done" => { … }`. `match` is only a reserved word.

### `is`, and props at run time

Types are erased, so a value from outside is whatever it turns out to be. A
value from `JSON.parse`, from `settings.get` (`any?`), or from a component's
`@name` event is `any` until something says otherwise. A native function and
an `async fn` give the type their signature declares.

**`x is T` checks it at run time, and narrows.**

```rux
let raw = settings.get("settings");
if raw is Settings {
  settings = raw;           // a Settings from here on
} else {
  print("settings file is not the expected shape");
}
```

`is` walks the value against the type: every required field present and of the
right type, every array element, every union member tried in turn. A field the
type does not mention is allowed, and an optional field may be `none`. A
number is an `int` when it is whole. It answers `true` or `false` and never
raises. A name that is no type is an error from the checker, and at run time
fits nothing.

`is` binds as `<` does, on both sides, so `a + b is int` tests the sum,
`x is T && y` is `(x is T) && y`, and `a == b is int` is `a == (b is int)`. Where it held, `x` is a `T`; in the `else`, a union loses the
members that are all `T`, so `if v is string { … } else { v.n }` reads the
record's field. The compiler generates a validator only
for types that appear on the right of an `is` and for props, so a program pays
for exactly the checks it asks for.

Assigning an `any` to an annotated name is allowed without a check, since
checking there would put a cost on every assignment. `is` is where the author
says the check is worth paying for.

### Result

`Result<T, E>` is for a value an author keeps on purpose, where an error is an
answer rather than an exception. It is a union with a discriminant, so it is
read with the narrowing that already exists and needs no pattern syntax:

```rux
// Result<T, E> is { ok: true, value: T } | { ok: false, error: E }
fn parseAge(s: string): Result<int, string> {
  let n = parseInt(s);
  if n == none { return Err("not a number"); }
  if n < 0     { return Err("negative"); }
  Ok(n)
}

let r = parseAge(input);
if r.ok { age = r.value; } else { problem = r.error; }
```

`Ok(v)` and `Err(e)` build one. `r.unwrap()` gives the value, or throws an
`Error` with `kind` `"unwrap"` whose message carries the error.

### Sharing types between files

A type declared in one file is used in another with `use type`, or
`import type`, which means the same:

```rux
use type types::{Task, Filter};
import type { Task, Filter } from "./types";
```

`use type types::Task` names the `type Task` declared in `types.rux`, found
the way a component import is: beside the file first, then at the project
root. The word `type` is what makes it a type import: `use components::task`
imports the component in `components/task.rux`, and
`use type components::task::Row` imports the type `Row` declared in that file.
Without `type`, a capitalised name (`use types::Task;`) still loads, with a
warning, and `rux fmt` rewrites it.

**The declaration is marked `export`**: `export type Task = { … };`. A type
the file does not export is a warning at the import (`rux fmt` adds the
`export`).

A file with a `<script>` and no `<template>` is a module, so a file used only
for its types is an ordinary one: it holds `export type` declarations and
nothing else. `rux check` checks it like any other. `use type` imports
only types; a module's functions and signals are imported with `use`, as
described under [Modules](#modules).

`use Task;`, with no file in front of the type, is an error that says where
the type has to come from.

### What is an error and what is a warning

**Errors**, which make `rux check` exit 1: a value that does not fit where it
goes, including a value that does not fit what a name started as, a missing or misspelled field, a plain read of an optional field outside
a narrowed region, an impossible comparison, a `switch` that misses a case, a
typed function reading a caller's local, an annotation naming no type, `null`
or `()` written for `none`, `number` written for a type, and a wrong prop at
a tag.

**Warnings**, which do not: a name that became `any` because nothing could be
inferred, including every unannotated parameter and a prop with neither a
type nor a default; a type imported without `type` or not marked `export`.
`rux check --deny-warnings` exits 1 on warnings as well.

That line is deliberate. An untyped program is not wrong, and a warning is how
it is told where checking stops; a typed program that contradicts itself is
wrong, and says so.

## Statements and expressions

### Precedence

Tightest first.

| Level | Operators | Associates |
|---|---|---|
| 1 | calls `f()`, `.x`, `?.x`, `[i]`, `?[i]` | left |
| 2 | unary `!`, `-`, `+`, and `await` | right |
| 3 | `**` | right |
| 4 | `*`, `/`, `%` | left |
| 5 | `+`, `-` | left |
| 6 | `..`, `..=` | left |
| 7 | `??` | left |
| 8 | `<`, `<=`, `>`, `>=`, `is` | left |
| 9 | `in` | left |
| 10 | `==`, `!=` | left |
| 11 | `&&` | left |
| 12 | `\|\|` | left |
| 13 | `=>` | right |

Two things differ from JavaScript: **`??` binds tighter than a comparison**, so
`a ?? 0 == 1` is `(a ?? 0) == 1`, and **`in` binds looser than one**, so
`a < b in c` is `(a < b) in c`.

**Assignment is a statement**, not an operator: `a = b = c` is an error. `=`,
`+=`, `-=`, `*=`, `/=`, `%=`, and `x++`/`x--` in statement position only. The
target is a name, a field (`a.b`), or an index (`a[i]`), to any depth.

`==` compares values structurally: two records are equal when their fields are,
whatever order they were written in. `===` and `!==` are accepted and mean what
`==` and `!=` mean. **Not built:** removing them.

The bitwise operators `&`, `|`, `^`, `<<`, `>>` parse and are not part of Rux:
a handler or binding using one is refused at load, and elsewhere the result is
not meaningful. `|x| body` closures are the old engine's spelling and still
work; arrows are the form to write. **Not built:** refusing either `|x|` or
`===`.

There is **no `?:` ternary**: `if` is an expression, `if a { b } else { c }`.

### Truthiness

JavaScript's rules. Falsy: `false`, `0`, `0.0`, `NaN`, `""`, `none`. Everything
else is truthy, **including an empty array and an empty map**, so
`r-if="items"` means "items exists", and `r-if="items.length"` is what was
meant. **Not built:** a checker warning on a condition whose type is an array
or a map.

### Blocks have values

A block's value is its last expression when that expression has no `;` after
it. That is how a function returns without `return`, and how a `switch` arm or
an `if` produces a value:

```rux
fn label(t: Task): string { t.title }
let size = if wide { 24 } else { 16 };
```

### Control flow

`if … { } else if … { } else { }`, `while cond { }`, `loop { }` (until a
`break`), `for x in c { }`, `for (x, i) in c { }` (item and index),
`for i in 0..n { }` and `0..=n`, `break`, `continue`, `return`, `return value`.
There is no C-style `for`. `do { } while`, `do { } until` and `break value`
parse and are not part of Rux: a handler or binding holding one is refused at
load with "is not part of Rux", and a `<script>` body or function holding one
is not refused and does nothing useful.

`for x in c` iterates an array, a range, a string's characters (as
one-character strings), and a map's keys through `keys(m)`. No iterable
protocol is visible to authors. `r-for="(item, i) in list"` binds the index in
a template.

### Errors: `try`, `catch`, `throw`

```rux
fn save() {
  try {
    native::store::write(draft);
    status = "saved";
  } catch e {
    status = "could not save: " + e.message;
  }
}
```

- **`catch e` binds the error.** An error raised by the language, a native
  `Err`, a failed `await`, an `int` overflow or `r.unwrap()` arrives as an
  `Error`, `{ message: string, kind: string }`. `catch { }` without a name is
  allowed.
- **`throw` takes a value.** `throw "empty title"` arrives as an `Error`,
  `{ message: "empty title", kind: "error" }`. `throw` of a record with a
  `message` field (`throw { message: "empty title", kind: "input" }`, or
  `throw e` to rethrow) arrives as that record.
- **A native error can carry fields.** `e.status`, `e.details` and the like are
  there when the app's Rust added them (see Native code, below); they are
  typed `any`.
- **`rux check` reads `e.kind == "x"`.** Where a `try` body holds only calls it
  can look into (native calls whose Rust error type it can read, `throw`s of a
  string or a record literal, and builtins), `x` has to be a kind the body can
  throw, or one the language raises on its own; a misspelling is an error with
  a "did you mean". A script function, a method on a value of unknown type or a
  closure in the body leaves every kind possible, and nothing is checked.
- **`kind`** is `"error"` for failures the language raises, `"overflow"` for
  `int` overflow, `"unwrap"` for `r.unwrap()` on an error, `"type"` for a
  write to a field a declared record does not have, `"panic"` for a panic in
  native code, and for a native `Err` the kind its `rux::IntoError` chooses, else
  the Rust error type's name.
- There is no `finally`.
- **An error nothing catches** is reported to the dev overlay and `rux check`
  with the file and line. The handler stops there; its writes before the error
  stay.

## Functions

A function sees the scope it was written in, and can read and write it.

```rux
let level = signal(82);

fn drain() { level-- }          // writes the signal, the screen follows
fn is_low() { level < 20 }      // reads it
```

`@tap="drain()"` is a handler like any other and the write is tracked.

**A method call on a function of the file is that function called with the
receiver first**: `thing.helper(a)` is `helper(thing, a)`. It is tried after
the language's own methods (`items.push(x)`) and a native value's.

**A function sees its own file's names**: the file's signals, functions and
props, what the file imports, and, in a component, the instance's state. Not
a caller's local, and not another file's: a component's functions cannot see
the document's, and the document's cannot see a component's. Pass a name in
instead: `@tap="pick(item)"` and `fn pick(item: Task)`. State two files share
lives in a store both import ([Modules](#modules)). See
[A typed function cannot read its caller's locals](#a-typed-function-cannot-read-its-caller-s-locals).

### Declaring

```rux
fn label(t: Task): string { t.title }
fn first<T>(items: T[]): T? { items?[0] }
fn refresh() { load = native::tasks::load(); }
```

- **The result type is written `: T`** and may be left off, in which case it
  is inferred from the body. It must be written on a function that calls
  itself, directly or through another.
- **Parameters are never inferred from calls.** A parameter's type comes from its
  annotation or it is `any`, with a warning. Inferring it from call sites would make
  a function's meaning change with who calls it, and one new call somewhere else
  could break a function that nobody touched. The editor's quick-fix writes in the
  type the calls agree on, and the author reads it before keeping it.
- **Type parameters are always inferred** at the call, from the arguments.
  `first<User>(x)` is not a call form.
- A generic function is compiled once per type it is used with.
- Two functions of one name are not checked for: the later wins. **Not
  built:** refusing a repeated name, and refusing a `fn` that shares a name
  with a variable (the `fn` wins).

**A function is typed when every parameter is annotated**, and a function with no
parameters is typed, since it has none left unannotated. A typed function's body is
checked against its parameters, and its calls against its signature:

```rux
fn label(t: Task): string { t.title }       // typed
fn refresh() { load = settings.get("load"); } // typed: no parameters
fn old(x) { x + 1 }                          // untyped: `x` is any, and warned
```

A function type, `(Task) => bool`, is written only where a function is a value: a
parameter that takes a callback, a field that holds one, or a `let` that holds an
arrow.

### A typed function cannot read its caller's locals

A name read from the caller cannot be typed: the same name would have a
different type, or no type, depending on the caller, and nothing at the
definition says which.

**So a typed function sees only its own parameters and locals, the document's
signals, computeds and functions, and its component's props and state.** A name
from a caller is an error in a typed function. Writing a signal is unaffected,
because signals are not the caller's locals: `fn drain() { level-- }` works as
it always did.

An untyped function can still read a name it does not declare from the handler
or component that ran it (a row's `r-for` variable, the handler's own `let`, a
component's state), which is looked up when it runs. A `let` of a *function*
in between is not reached. Because a function with no parameters is typed,
this rule reaches functions that were never touched by an annotation.

A caller's local is any name the function cannot see itself that something
could have in scope when it calls: an `r-for`'s variable, a handler's own
`let`, or a `let`, parameter or loop variable of another function. The fix the
error suggests is the one that makes the function honest, passing the name in:

```text
app.rux:4: error: `pick` reads `item`, which only whoever calls it has. A function whose parameters are all typed, or that has none, sees its own names and the document's, not its caller's: pass `item` in as a parameter
```

### Arrows and closures

`x => …`, `() => …`, `(x) => …`, `(a, b) => …`, and `(a: int, b: int): int => …`
with types. An arrow in a variable is called like a function.

**A closure copies the local variables it uses.** It reads the value a local
had when the closure was made, and a write to it changes only the closure's own
copy. A closure does write a signal or the document's state:
`items.forEach(i => total += i.price)` adds to `total` when `total` is a
signal. **Not built:** sharing a local variable between a closure and the
function around it.

**Anything heavy belongs in Rust**, reached as a native module
([Native code](#native-code)). Script describes what the UI does; it is not
where work gets done.

## State

`signal(v)` declares a reactive value. A binding that reads one *is* a
subscription to it.

```rux
let level = signal(82);
let items = signal(["a", "b"]);
```

`signal()` is identity: it returns what it was given, and its job is to mark the
declaration. `signal(82)` holds an `int` and `signal(82.0)` a `float`; see
[Numbers](#numbers).

**A top-level `let` without `signal` is a value that is never written.** Writing one,
or a field or element of one, is a checker error that suggests `signal(…)`.
`const x = 1;` declares a name that cannot be assigned, at the top level or in a
function. A `let` inside a function, handler or block is an ordinary local.

**`computed name = expr;`** declares derived state, readable anywhere a signal
is. Refreshing is one pass in declaration order, so a computed may read one
declared above it and not below.

**`effect { … }`** runs when what it read changes, and once on load. It
subscribes to what it actually read on its last run, and is never woken by its
own writes.

Both work inside a component too, and there they run **per instance**, in that
instance's own scope. Two `<card>` tags are two instances, so each holds its own
computed value and each runs its own effect. A component computed may read a
store's signal (see [Modules](#modules)) and re-reads it when that signal moves; an instance's computeds
and effects are dropped when the instance is, so nothing left behind can be woken
by a signal later. See [As Built](/reference/) for the detail on both.

**`prop name;`** declares, in a component, something its caller passes on the
tag. `prop size = 16;` gives it a default, so the caller may leave it off;
without one the caller must pass it, and `rux check` says so at the tag. A prop
is read like any name and is not state: a handler in the component cannot write
it. The tag writes a two-word prop either way round, so `:id-of` reaches
`prop id_of;`. Any attribute on a component tag that is not a declared prop, a
listener or a directive is an error.

```rux
prop label;
prop done = false;
prop price: float = 1;
```

A prop may carry a type, as any declaration may: see
[Type annotations](#type-annotations), and [Props](#props) for how a tag is held to it.

## Lifecycle

**`mounted { … }`** runs once, after the first tree exists. **`unmounted { … }`**
runs when the document stops being the one on screen, which is the window
closing or a hot reload replacing it.

```rux
<script>
  use native::settings;
  let level = signal(0);
  mounted   { level = settings.lastSaved(); }
  unmounted { settings.save(level); }
</script>
```

Blocks, not functions, matching `effect { }`. A hook is not something the author
calls, and giving it a callable name would invite exactly that. Several blocks
of the same kind run in the order written.

`mounted` runs **after** the effects, so a hook reading a signal sees what the
effects decided, and it runs **exactly once**, which is the whole difference
between it and an `effect` that happens to fire on load. Whatever it writes
reaches the first frame: it deliberately runs after the tree exists rather than
during construction, or the screen would show the value the hook was written to
replace.

`unmounted` runs for its side effect. Nothing is done with what it writes,
because by then there is no tree for a write to reach. It runs at most once even
if teardown is reached twice, so a document closed by a reload and then by the
window does not save twice.

### Inside a component

A component may declare both, and they run **per instance**, in that instance's
own scope. Two `<card>` tags on a page are two instances, so each runs its own
`mounted` and each writes its own state.

```rux
<script>
  use stores::visits;

  let draft = signal("");

  mounted   { visits.open(); }
  unmounted { visits.leave(draft); }
</script>
```

An instance mounts the first time a build expands it, and unmounts when a build
stops reaching it: an `r-if` closing over it, its `r-for` row going away, or a
route being left. Leaving and coming back is a **new** instance, so the hooks run
again and the state starts fresh. Anything meant to outlive a visit belongs in a
store, which the component changes through the store's functions: a
component's names are its own, and the document's are not among them.

`unmounted` is the last moment the instance's state can be read, which is what
makes saving from it possible at all. What it writes to its own names goes
nowhere, since the instance is gone; what it hands a store is the point.

Two guarantees are worth stating, because both are cases the runtime has to go
out of its way to get right:

- **`unmounted` never runs without `mounted` having run.** An instance created by
  one build and dropped by the next, before either hook was reached, runs
  neither: it was never on screen in the sense the hooks are about.
- **Unmounts run before mounts** when one build swaps one component for another,
  so the leaver has saved before the arriver reads.

When the app closes, every component still on screen runs its `unmounted`,
deepest first, and then the document runs its own.

## Intervals

`setInterval(ms) { … }` runs a block on a period and hands back a handle.
`clearInterval(handle)` stops it.

```rux
<script>
  let seconds = signal(0);
  let timer = signal(0);

  mounted {
    timer = setInterval(1000) {
      seconds++;
      if seconds >= 5 { clearInterval(timer); }
    }
  }
</script>
```

The handle is why this is a call and not a declaration like `effect { }`: a timer
that cannot be stopped on a condition cannot be used, and unlike a hook, an
interval has something to hand back. Clearing a handle that names nothing is
harmless, so restarting needs no guard.

**An interval belongs to whoever started it.** Started inside a component, it
belongs to that instance and stops when the instance goes, with nothing to
remember to clean up: a timer outliving its component would run a body against
state nobody can reach. Started at document level it lives as long as the
document. Starting one from `unmounted` warns, since there is no longer an
instance for it to belong to.

A period has to be more than zero, and a running interval is one of the clocks
the window wakes for. Nothing is running between ticks, so an app whose timers
are all stopped goes back to using no CPU at all.

The block is a block, not a callback. A function value called later writes to its
own captured copies and cannot move a signal, which for an interval would defeat
the purpose; the body is carried as text and run exactly as a handler is, the
same as `@tap` and the lifecycle hooks.

## Templates

The template language, the `r-*` directives, events and CSS are described in
[As Built](/reference/). This is how script meets them: what the checker
holds each part to.

A template is checked against the script it binds to.

- **`r-for`** gives its loop variable the element type: in
  `r-for="t in visible()"`, `t` is a `Task`. `r-for="(t, i) in visible()"`
  also binds the index `i`, an `int`. An `r-if` on the same element is read
  per row, with both names in scope.
- **`r-if`, `r-elif` and `r-else`** narrow the subtree under them, as in
  [Unions and narrowing](#unions-and-narrowing).
- **A binding** (`{{ }}`, `:class`, `:style`, any bound attribute) is checked as
  an expression. A bound attribute of a built-in element is checked against
  what that attribute takes: `:disabled` (on `<input>` and `<button>`),
  `:readonly` and `:required` (on `<input>`) a `bool`; `:controls`,
  `:autoplay`, `:loop` and `:muted` on `<audio>` and `<video>` a `bool`;
  `:options` a list of text or of `{ value, label, disabled }` maps, `:marks` a `TextMark[]`, `:src` (on `<image>`,
  `<audio>` and `<video>`), `:poster`, `:d` and `:to` a `string`,
  `:style` a `string` or a `{ [string]: any }`, and `:r-transition` a
  `float?`, the progress of a swap or nothing.
- **A `:class` map** is a `{ [string]: bool }`; a value that is not a `bool`
  is an error, which catches `{ active: item }` meant as `{ active: item.on }`.
  `:class` also takes a `string` or a `string[]`.
- **`r-model` must name something of the input's value type**: `string` for
  text, password, textarea, search and date; `float` for number and slider,
  which may also write into an `int`; `bool` for checkbox and switch. A select shows its target as text and
  writes one of its options, so a `Filter` may be bound to one. A radio
  writes its `value`, so its target must take that string. A file input
  writes a `File?`, or a `File[]` with `multiple`.
- **`event` in a handler has the type of that event.** Every gesture's
  (`@tap`, `@press`, `@release`, `@longpress`, `@drag`, `@swipe`) has
  `x`, `y`, `pageX`, `pageY`, `width`, `height`, `button`, the modifier flags
  `ctrl`, `shift`, `alt`, `meta` and `primary`, and `touches`. `@drag` adds
  `phase`, `"start" | "move" | "end"`, and the four distances, `totalX`,
  `totalY`, `moveX` and `moveY`; `@swipe` adds those distances and
  `direction`, `"left" | "right" | "up" | "down"`. The seven drag-and-drop
  events (`@dragstart`, `@dragmove`, `@dragenter`, `@dragover`, `@dragleave`,
  `@drop`, `@dragend`) hand over a `DropEvent`: the pointer fields, and
  `data: any`, `group: string?`, `index: int`, `before: any`, `dropped: bool`,
  `grabX` and `grabY`. `@key` hands over a
  `KeyEvent`. A field's `@select` hands over a `SelectEvent` (`value`,
  `start`, `end`, `caret`). A text field's `@input` hands over an
  `InputEvent`: `value`, and `kind`, the sort of edit, one of `"type"`,
  `"paste"`, `"cut"`, `"undo"`, `"redo"`, `"insert"`, `"drop"` or
  `"autofill"`, and `data`, the text the edit put in (empty for a deletion).
  The `@input` of a key runs before the `@key` of the key after it, however
  fast the keys come. A field's `@change`, `@focus` and `@blur` hand over
  `event.value`: a `float` from a number field bound with `r-model`, `any`
  from a checkbox, switch or slider, a `File` (or `File[]` with `multiple`)
  from a file input, and text from the others. An `<audio>` or `<video>`
  hears `@play`, `@pause`, `@ended` and `@timeupdate` with `currentTime` and
  `duration`, `@loadedmetadata` with `duration`, `videoWidth` and
  `videoHeight`, and `@error` with `kind` and `message`; an `<image>` hears
  `@load` with `width` and `height`, and `@error` with `message`. A
  component's `@name` hands over whatever it emits, which is `any`.
- **A form's `event.values` is a record of its fields**, under each field's
  `name`, or the name of what it binds when it has none. The fields are in the
  markup, so `event.values.email` reads plainly and `event.values.emial` is an
  error. A field under an `r-if` or an `r-for` may be missing, or may be
  several, so it is optional and `any`; a form holding a component, which may
  hold fields of its own, has a `{ [string]: any }` instead. `@invalid`'s
  `event.errors` is a `{ [string]: string }`, because it holds only the fields
  that failed, and is read with `?.`.
- **Props are checked at the tag**, against the component's declaration: a
  missing required prop, an unknown attribute, and a value of the wrong type
  are each an error. A plain attribute passes its text, so
  `kind="big"` is checked as the string `"big"`.

A finding in a template is on the template's line and names where it is:

```text
app.rux:9: error: `:disabled` on <button>: this is `int`, where `bool` is expected
app.rux:10: error: `r-model`: the field writes `float` into `name`, which holds `string`
```

**What is checked is the file being checked.** A document's template is
checked with the document; a component's template is checked when the
component is the file, with its props typed as it declares them.

## Error boundaries

A failing expression is reported and the document carries on: the binding
shows nothing, the handler stops. Once a screen talks to a network, a failure
is not a typo, and the person looking at it should see more than a hole.
`<boundary>` is how a subtree says what to show instead.

```xml
<boundary>
  <order-list :orders="orders" />
  <fallback>
    <text>Could not show the orders: {{ error.message }}</text>
    <button @tap="retry()"><text>Try again</text></button>
  </fallback>
</boundary>
```

- **`<boundary>` shows its children; `<fallback>` takes their place when
  something inside fails.** It leaves no box of its own, as `<slot>` leaves
  none. `<fallback>` is the boundary's last child, and there is one. A
  boundary without one shows nothing when it fails.
- **What fails it:** a binding or a condition in its children, the script of a
  component inside it, and, for a component inside it, a handler, an `async
  fn`, an `effect` or a `setInterval` block that fails with nothing to catch
  it. A `try` that catches the failure is not one: `try` stays the way to
  handle a failure that is expected.
- **The innermost boundary catches.** A failure inside a `<fallback>` goes to
  the boundary around it. With none, the failure is reported and nothing else
  happens, as before.
- **In a `<fallback>`, `error` is what failed**, the same `Error` a `catch e`
  binds: `error.message`, `error.kind`, and the fields a native error carries.
  `retry()` builds the boundary's children again, as new instances, so their
  `mounted` runs again and an `async fn` that loaded them runs again. It does
  nothing outside a `<fallback>`, and an app's own function named `retry` is
  called instead of it.
- **A failure is still reported.** The overlay shows it and `rux check`
  finds it: a boundary changes what the person sees, not what the author is
  told.
- **A first build shows no flash:** what failed is thrown away in the same
  build, and the fallback is built in its place. The instances inside are
  dropped, their `unmounted` runs as when an `r-if` closes over them.
- **A handler written in a boundary's children fails it too**, the page's or a
  component's: a tap on a button inside the boundary that throws shows the
  fallback. A handler outside every boundary only reports, as before.
- **An `async fn` fails the boundary of the handler that started it**, also
  when it fails after an `await`: a page's handler and a component's alike.
  One started outside every boundary only reports.
- **A component that fails with its boundary takes its timers and `async fn`s
  with it**, including ones the failing run itself started.
- **Not caught:** a syntax error (the document does not load) and a failure a
  `try` caught.
- **`rux check` reads a fallback before it shows.** It builds each fallback
  once, with an error that has a `message` and a `kind`, and throws it away:
  an undefined name or a bad call in it is a finding. A missing field of
  `error` is not one, since a native error carries fields the stand-in lacks.
  A typo is found by name instead: `error.mesage` is an error when `mesage` is
  no field any error in the app has (`message`, `kind`, what the app's Rust
  adds through `rux::IntoError` and `.with("name", ..)`, what a `throw { .. }`
  record has) and is a letter or so from one that is. A field nothing is seen
  to add (`error.details` with no `details` anywhere) is not reported, since
  the app's Rust may add it in a way the check cannot read. `rux check` also warns on
  a `retry()` written in a template outside every `<fallback>`, and says
  nothing in a file that declares a `retry` of its own.

## Props

```rux
prop label: string;
prop price: float = 1;
prop kind: "primary" | "quiet" = "quiet";
```

A prop's annotation is its contract with every tag that uses the component.
With a default and no annotation, the default's type is inferred, as for a
`let`. With neither, the prop is `any` and warned.

A plain attribute, `label="Save"`, passes a `string`, so a `float` prop must be
bound: `:price="3"`. Passing text to it is an error at the tag.

Written bare, with no `=`, an attribute passes `true`, as `disabled` is on for
an element: `<driver-fields strict />` is `:strict="true"`. Bare on a prop that
is not a `bool` is an error when the program runs.

**Props are also checked when the program runs, in release builds as well as
in development.** A prop is a boundary: its value can come from a route
parameter, from another file checked separately, or from a value the checker
saw as `any`. A prop whose value does not fit its declared type is reported
with the tag and the prop named, and the component is built without it: the
prop takes its default if it has one, and is otherwise left out, as a
required prop the tag forgot is. The check is a comparison against the
declared type, parsed once per component and run when the tag is built, not on
every read:

```text
app.rux:12: error: `<stat>` was given the text "lots" for `:value`, which is not the `float` `prop value` takes, so it is built without it, and it takes its default
```

**A route parameter is text, and becomes what its prop takes.** For
`<route path="/task/:id" view="detail" />` and `prop id: int;`, the path
`/task/42` passes the number `42`. The same holds for `float`, `bool` and a
literal union; a segment that cannot be one (`/task/abc` for an `int`) is a
prop that does not fit, left out and reported.

A `none` passed to a prop arrives as `none`, so `prop task: Task? = none`
reads `task?.title` safely whether the tag passed nothing or passed `none`.

## Async

Work that takes a while (a request, a file, a database) happens in Rust, and a
page waits for it in an `async fn`:

```rux
<script>
  use native::people;
  use type native::people::User;
  let status = signal("idle");

  async fn load(id: int) {
    status = "loading...";
    let user: User = await people.lookup(id);
    status = `${user.name}, ${user.age}`;
  }
</script>

<button @tap="load(3)">Load</button>
```

- **A handler calls an `async fn`; it never awaits.** `@tap="load(3)"` starts
  `load` and returns at once. What `load` writes before its `await` renders
  with the tap; what it writes after renders when the answer comes, with no
  input and without the window waking for anything else in between.
- **`await` is only written inside an `async fn`**, and only in front of a
  call to another `async fn` or to an `async` native function. It may sit anywhere an
  expression can, `total += await price(id)` included, but not inside a
  closure, which is not `async`.
- **The result type is the value awaited**: `async fn price(id: int): float`
  gives a `float` to `await price(1)`. A call without `await` gives a
  **handle** (an `int`, as `setInterval`'s is), since nothing has come back
  yet: keep it to [cancel](#cancelling) the call.
- **An `async fn` may call another with `await`** and gets its result. Calling one
  without `await` from inside an `async fn` starts it alongside and does not wait.
- **Everything between two `await`s runs without interruption.** There is one
  thread of script. A signal can change under a function only at an `await`,
  so whatever a condition established about a signal before one is not known
  after it, and the checker says so.
- **A failed `await` throws** where it is, and `try`/`catch` takes it. One
  nothing catches is reported as a failing handler is, naming the function and
  the line of the `await`.
- **An `async fn` belongs to whoever started it**, as an interval does. Started
  in a component, it stops at its `await` when the instance goes, and the
  answer that comes later writes nothing. A document reloaded or left drops its
  own the same way.
- **A binding or a `computed` cannot start one**, since either runs again on
  every change. A handler, `mounted` and an `effect` can. What the function
  reads is never a dependency: an `effect` that starts one is subscribed to
  what the effect itself read.

### Cancelling

**`cancel(handle)` stops an `async fn`** that was started without `await`,
as `clearInterval(handle)` stops an interval. It stops at the `await` it is
waiting at, nothing after that runs, and the Rust future it waits on is
dropped (see the end of this section). A timeout is an interval that cancels:

```rux
let job = signal(0);
let timer = signal(0);

async fn send(url: string) {
  status = "sending";
  res = await http.send(url);
  status = "done";
  clearInterval(timer);
}

fn onSend() {
  job = send(url);
  timer = setInterval(10000) {
    cancel(job);
    status = "timed out";
    clearInterval(timer);
  }
}

fn onCancel() {
  cancel(job);
  clearInterval(timer);
  status = "cancelled";
}
```

- **The handle names one run.** Starting `send` again gives a new one; a
  `cancel` of the old one stops only the old run.
- **One already finished, already cancelled, or `0`, is ignored**: cancelling
  twice, or after the answer came, is ordinary rather than a mistake.
- **A run may cancel itself** with its own handle; it stops at its next
  `await`.
- **Every `await` in the run stops with it**, an `async fn` it awaited
  included: there is one run, and it is cancelled whole.
- A file with a `fn cancel(x)` of its own keeps it; the built-in is then out
  of reach in that file.

What a page awaits is an `async fn` in the app's Rust, exported to Rux
([Native code](#native-code)):

```rust
#[rux::export]
pub async fn lookup(id: u32) -> Result<User, LookupError> {
    // …; an Err is thrown at the `await`, with the error type's name as `kind`
}
```

Its future runs off the UI thread: on a thread of
its own by default, or on the app's own runtime once it hands one over with
`rux::set_spawner`. There is no `Future` or `Promise` value on the Rux side,
only the handle a start gives, and no `fetch` or `delay` built in.

**When the run is cancelled, or the component that started it goes, the
future is dropped** where it waits, which is how a Rust future is cancelled: a request it was making goes
no further, and a socket or file it held is closed by its own `Drop`. Nothing
answers, and nothing runs after the `await`. A call that blocks its thread
inside the future (a blocking HTTP client, `std::thread::sleep`) cannot be
reached there, and finishes first; write it with an async client, or check a
flag of its own between steps.

## Modules

A `.rux` file with no `<template>` is a **module**: functions, types and state
for other files to import. It is written as a `<script>` alone, or as bare
script with no tags at all.

```rux
// stores/cart.rux
export type Item = { name: string, qty: int };

export let items: Item[] = signal([]);

export fn add(name: string) {
  items.push({ name: name, qty: 1 });
}

export fn count(): int { items.length }
```

```rux
<script>
  use stores::cart;                     // the whole module, as `cart`
  use stores::cart::{add as put};       // one name it exports
  use type stores::cart::Item;          // a type, marked with `type`
</script>
```

`import` is the same statement spelled the other way: `import cart from
"./stores/cart";`, `import { add as put } from "./stores/cart";`, `import type {
Item } from "./stores/cart";`. A module is found the way a component is, beside
the importing file, then from the project root, and `rux fmt` writes every
import one way when `rux.toml` asks, `[fmt] imports = "use"` or `"import"`.

- **`export` is what another file sees.** `export fn`, `export async fn`,
  `export type` and `export let`; the rest is the module's own. Importing a
  name it does not export is an error that lists what it does.
- **A module is loaded once per document**, however many files import it, and
  its top level runs then, before the document's, each module after the ones
  it imports. Two modules that import each other in a circle are refused.
- **Its top-level signals are a store.** Every file that imports it reads the
  same `cart.items`, and a binding that reads it follows it, whether in the
  document or in any component instance.
- **Only the module changes its state.** `cart.items = []` or
  `cart.items.push(x)` in another file is an error: write the change as a
  function the module exports, and call it, `cart.add("tea")`. A store's rules
  live in one place that way.
- **An imported name is the import everywhere in the file**, so declaring it
  again is an error; `as` renames the import instead.
- A module holds no `computed`, `effect`, lifecycle block or `prop`, which
  belong to a component or a document; an exported function can work out what
  a `computed` would.
- An `async fn` a module exports belongs to the document when it runs: it
  writes only the module's state, which outlives any component that called it.

**A component's names are its own.** Its template, handlers, functions,
`computed`s, `effect`s and lifecycle blocks see its state, its props, what it
imports and what the runtime provides every file (`route`, `params`, `query`),
and not the document's signals or functions. Two components may each declare a
`fn` of one name. What a page and the app share is a store:

```rux
<!-- pages/home.rux -->
<template>
  <view r-for="t in todo.tasks"><text>{{ t.label }}</text></view>
</template>
<script>
  use stores::todo;
</script>
```

### Import rules

`use` and `import` are both accepted and mean the same. A name alone imports the
**whole file**: a component's tag, or a module's namespace (`cart.add(p)`). **Braces
pick what the file exports**, in both spellings. Without braces the last segment of a
`use` is always the file: `use utils::money::format` looks for
`utils/money/format.rux`.

```rux
use components::card;                    // a whole file, under its name
import card from "./components/card";

use stores::cart as basket;              // a whole file, renamed
import basket from "./stores/cart";

use utils::money::{format, tax as t};    // names the file exports
import { format, tax as t } from "./utils/money";

use type types::{Task, Page};            // types
import type { Task, Page } from "./types";
```

**A type is imported with `type`**, never told by its capital letter. A type keeps its
name, so `as` on a type import is an error, and a type imported without `type` loads
with a warning that `rux fmt` fixes. The string after `from` is the `use` path with
`/`: an optional `./`, names, an optional `.rux`. A file is found beside the importing
file first, then at the project root. There is no `super::`, and no `..` or `.` in a
path. Imports and `export` belong at the top level of a file's script; a handler or a
binding cannot hold one.

A types file is a module that exports only types: a type imported that the module does
not export is a warning, and `rux fmt` adds the `export`. **Not built:** a factory that
gives each importer its own copy of a store (the "scoped" half).

`export let` has both meanings: `export let items = signal([])` shares state that only
the module's exported functions change, and `export let RATE = 0.2` shares a constant.

### Values move by copy

Arrays, maps and records are **values**: `let b = a; b.push(1);` leaves `a` as
it was, and a record handed to a function is that function's own copy. This is
the rule JavaScript does not have, and it is what makes a signal's writes
visible: the only way to change state is to write to its name, directly or
through a field or an index, and every such write is tracked. The compiled
build keeps the same meaning with shared, copy-on-write storage, so a copy that
is never written costs nothing.

A **resource** from native code (see [Native code](#native-code)) is the one
thing passed by handle rather than by copy.

## Native code

An app's Rust lives in a `native/` crate beside `rux.toml`, an ordinary
library depending on `rux-native` under the name `rux`. What Rux may call is
marked `#[rux::export]`; each `pub mod` is a module Rux imports as
`native::name` (the crate root is `native` itself; every module on the way must be
`pub`). Both module spellings take it: `use native::database;` and
`import { database } from "native/database";`. A type is `use type native::shop::Product;`.

```rust
// native/src/shop.rs, with `pub mod shop;` in native/src/lib.rs
#[rux::export]
pub struct Product { pub id: u32, pub name: String, pub price: f64 }

#[rux::export]
impl Product {
    pub fn with_tax(&self, rate: f64) -> f64 { self.price * (1.0 + rate) }
}

#[rux::resource]
pub struct Till { cents: Mutex<i64> }

#[rux::export]
impl Till {
    pub fn ring(&self, p: Product) -> Result<u32, TillError> { … }
    pub async fn settle(&self) -> Result<String, TillError> { … }
}

#[rux::export]
pub fn open_till() -> Till { … }
```

```rux
<script>
  use native::shop;
  use type native::shop::Product;

  let till = shop.openTill();
  fn add(p: Product) { count = till.ring(p); }
</script>
```

- **Names become camelCase** (`open_till` is `openTill`); `#[rux(name = "…")]`
  gives another, `#[rux(skip)]` keeps a `pub fn` out.
- **A struct marked `#[rux::export]` is a value**: a record type of the same
  name, every field `pub`, copied across whole. **A `#[rux::resource]` is
  opaque**: Rux holds it, keeps it in state, passes it back and calls its
  methods, and never sees inside. Its methods take `&self`, since Rux may hold
  it in several places; a change goes through a lock inside it.
- **A native value's method is its own, whatever the script names.**
  `studio.save()` calls the resource's `save` even beside a `<script>`'s
  `fn save()`, which a plain `save()` still calls. An app's actions and its
  resource's methods are naturally the same words.
- **A resource may have properties**, read as `value.name` and, when
  writable, written as `value.name = x` (or `+=`), each through Rust: a
  getter and a setter, never a copy. What reads one, a `{{ }}` binding or an
  `effect`, reads it again whenever Rust says something moved
  (`rux::notify()`), so `{{ sound.currentTime }}` follows a playing sound.
  `?.` on one that is `none` is `none`. Writing a read-only one is an error
  that says so. A module written by hand declares them with
  `Module::property`; `#[rux::export]` does not make them yet.
- **What crosses:** `bool`; every Rust integer type as `int`, and one that does not fit
  throws `kind` `"overflow"` rather than wrapping; `f32` and `f64` as `float`;
  `String` and `&str` as `string`; `Option<T>` as `T?`; `Vec<T>` and `&[T]` as `T[]`;
  `HashMap` and `BTreeMap<String, T>` as `Map<string, T>`; `()` as `void`. A function
  returning `Result<T, E>` appears as returning `T`, and its `Err` is thrown as an
  `Error` whose `message` is `e.to_string()` and whose `kind` names the Rust error
  type. **To choose the `kind` and add fields, implement `rux::IntoError` for the
  error type** (a newtype of the app's own when the type is another crate's, since
  the impl must be local):
  `fn into_error(self) -> rux::Error { rux::Error::new(code, message).with("status", 409) }`.
  `Error::with(name, value)` adds one field and `with_fields(a_rux_export_struct)`
  adds a struct's; `message` and `kind` are never replaced, and a value that cannot
  cross (an integer over `i64`) becomes `none`. `const KINDS: &[&str] = &["a", "b"]`
  lists the kinds in string literals, which `rux check` reads from the source (a
  debug build prints to stderr when a kind outside the list is thrown); without it
  any string is allowed. A function returning `Result<T, rux::Error>` throws the
  error as it is. A type with no Rux meaning in an exported signature is a compile error at the
  export, saying why, never dropped silently.
- **Two apps can share one file of exports with `#[path]`.** In each app's
  `native/src/lib.rs`: `#[path = "../../shared/session.rs"] pub mod session;`.
  The file is Rust's own `#[path]` (relative to the file that holds the
  declaration), so it compiles into each app's own crate and its
  `#[rux::export]`s are read and registered as for any module of that crate;
  `rux check` sees them without a build. There is no dependency crate and no
  second registry. `rux run` may not rebuild when a shared file outside
  `native/` changes (not checked): touch a file under `native/`. Exports from a
  dependency crate are not read (UD-015, assessed and parked).
- **`rux::Any` is the boundary value** (`None`, `Bool`, `Int`, `Float`, `Str`, `Array`,
  `Map`, `Resource`); a Rust function taking or giving it is typed `any`.
- **`#[rux::init]`** marks one function run once before the first document loads,
  for setting a spawner or opening a pool.
- **There is no way to call unexported Rust on a Rux value.** A missing capability is
  written as a small exported Rust function.
- **A resource is dropped** when the last Rux value holding it is. It is
  `Send + Sync + 'static`, held in an `Arc`, and equal to another only when it is the
  same resource.
- **An `async` export is awaited**, from an `async fn`; calling one without
  `await` is an error.
- **A panic in a native call is thrown** as an `Error` of `kind` `"panic"`,
  not a crash (except on the web, which aborts).
- **`rux check` and the editor read the Rust source**, not a build, so a typo
  in a native name or a wrong argument type is reported in seconds. A check
  never runs the app's Rust: a native call made while a document is checked
  answers the empty value of its type. **`rux run` compiles the crate in**, and
  builds and restarts the window whenever something under `native/` changes;
  `.rux` files still hot reload. `rux native` prints what Rux sees.
- **A debug build runs Rux optimised.** Everything the app depends on is
  compiled at `opt-level = 2`, and only the `native/` crate as written, for a
  debugger. A debug window scrolls as fast as a release one (a list of 1,000
  rows scrolls about 7.5 times faster than unoptimised); the price is the first
  build, which takes several minutes once.

### Signals from Rust

**A `#[rux::export] pub static` of type `rux::Signal<T>` is a value Rust sets
and Rux follows.** Script reads it like a module's signal, and whatever read it
updates when Rust sets it, from any thread. Nothing else wakes the window:

```rust
// native/src/sim.rs
#[rux::export]
#[derive(Clone)]
pub struct Frame {
    pub tick: u32,
}

#[rux::export]
pub static FRAME: rux::Signal<Frame> = rux::Signal::new();

fn on_step(frame: Frame) {
    FRAME.set(frame);   // any thread
}
```

```rux
<script>
  use native::sim;
</script>
<text>{{ sim.frame?.tick ?? 0 }}</text>
```

- **Its name follows the `static`'s**, lowercased and camelCased (`FRAME` is
  `frame`, `SAVE_STATE` is `saveState`), or `#[rux(name = "…")]`. Its type is
  `T?`: it holds `none` until Rust first sets it.
- **What it holds is `Clone`.** Every read copies the value out to Rux, so
  `T` needs `#[derive(Clone)]`, and the compiler's error says so at the
  `static`.
- **Only Rust writes it.** Assigning to `sim.frame` in script is an error
  that says so; to change it from script, export a function that sets it.
- **The latest value wins.** `set` stores the value and wakes the window, and
  the document reads what is there when it next settles: a simulation setting
  a frame five hundred times between two paints is drawn once, with the
  newest. A status works the same way, and an `effect` reading it runs when it
  changes. For values that must each arrive, use a
  [channel](#channels-from-rust).
- **A handler reads what the Rust it called just set.** After every call into
  Rust, and when an `await` on one comes back, the signals are read again if
  anything set one. So `studio.newProject(); if mava.view.dirty { … }` tests
  the view the call left, not the one from before it. Between two calls into
  Rust the value holds still: a set made on another thread in the meantime is
  read at the next call, or when the document next settles.
- `get`, `clear` and `update` are there too. A check does not run the app's
  Rust, so a signal read while a document is checked holds `none`.

### Channels from Rust

**A `#[rux::export] pub static` of type `rux::Channel<T>` delivers every
value Rust pushes, in order**: a socket's messages, a log, a benchmark's
samples, where a signal would keep only the newest.

```rust
// native/src/feed.rs
#[rux::export]
pub static EVENTS: rux::Channel<Event> = rux::Channel::new();

fn on_message(event: Event) {
    EVENTS.push(event);   // any thread; `extend` pushes several
}
```

```rux
<script>
  use native::feed;
  let log: Event[] = signal([]);

  effect {
    for e in feed.events { log.push(e); }
  }
</script>
```

- **Script reads it as a list, `T[]`, of what was pushed since the document
  last looked**, which is once a frame. An `effect` that reads it runs once for
  each list with anything in it, so every value reaches it exactly once, and a
  burst of a thousand is one update rather than a thousand.
- **Read it in an `effect`** to keep what arrives. Between arrivals it still
  holds the last list, so a binding shows the latest batch; the batch before it
  is gone.
- A check does not run the app's Rust, so a channel read while a document is
  checked is the empty list.

A program that runs the shell itself registers a module with
`rux_runtime::native::Module`, which is what the attribute generates.

### The interface

Exports are read from the Rust **source** (with `syn`, in `rux-bindgen`), not from a
build, so the checker, `rux check` and the editor have them within a second of saving
the Rust, without waiting for `cargo`. There is no interface file. `rux native` prints
the interface in Rux syntax:

```text
// native::shop
export type Product = { id: int, name: string, price: float, note?: string };
export fn catalogue(): Product[];
export type Till;  // a resource: opaque to Rux
export fn openTill(): Till;
//   Product.withTax(rate: float): float
//   Till.ring(p: Product): int
//   Till.settle(): string  (async)
```

`rux check` never builds or runs the app's Rust. `rux run` builds the `native/` crate
into the app and rebuilds and restarts the window when a file under `native/src`
changes. The generated wrapper crate is named `rux-app-<name>`. An async export's
future runs off the UI thread, by default on a thread of its own; an app with its own
runtime installs it once with `rux::set_spawner`. **Not built:** async exports on the
web (no threads). The `native/` crate is never embedded in a build, and a build
honours `CARGO_TARGET_DIR`.

## Built-in methods

The methods of Rux's built-in types are Rux's. Rust's are never inherited, so a Rust
release cannot change what `Array` offers. The names are JavaScript's, with
JavaScript's answers:

- **Arrays:** `map`, `filter`, `reduce`, `forEach`, `find`, `findIndex`,
  `findLast`, `findLastIndex`, `some`, `every`, `includes`, `indexOf`,
  `lastIndexOf`, `at`, `slice`, `concat`, `flat`, `flatMap`, `join`,
  `toReversed`, `toSorted`, and the ones that change the array: `push`, `pop`,
  `shift`, `unshift`, `splice`, `sort`, `reverse`, `fill`. Also
  `insert(i, x)`, `remove(i)`, `truncate(n)` and `clear()`.
- **Strings:** `split`, `charAt`, `at`, `repeat`, `startsWith`, `endsWith`,
  `includes`, `indexOf`, `lastIndexOf`, `slice`, `substring`, `trim`,
  `trimStart`, `trimEnd`, `padStart`, `padEnd`, `replace`, `replaceAll`,
  `toLowerCase`, `toUpperCase`.
- **Numbers:** `toFixed`, so `(1.4123).toFixed(1)` is `"1.4"`.
- **`Math`, `JSON`, `Object` and `Array`**, as namespaces: `Math.max`,
  `Math.min`, `Math.floor`, `Math.ceil`, `Math.round`, `Math.trunc`,
  `Math.abs`, `Math.sign`, `Math.sqrt`, `Math.pow`, `Math.log` and the rest,
  with `Math.PI` and `Math.E`; `JSON.stringify(v)`, `JSON.stringify(v, none,
  2)` indented, and `JSON.parse(text)`, which reads a text nested at most
  512 deep (a sandbox's `max_nesting` is lower); `Object.keys`, `Object.values` and
  `Object.entries`; `Array.from` and `Array.isArray`. A file that declares a
  `Math` of its own keeps it.
- **`Date`, as functions on a time**: `Date.now()` is the wall clock, an
  `int` of milliseconds since 1970 as JavaScript's is, and each of the rest
  takes such a time and reads it in the computer's own time zone.
  `Date.time(ms)` is `"14:02"` and `Date.date(ms)` is `"30 Oct 2026"`;
  `Date.hours`, `Date.minutes`, `Date.seconds`, `Date.day` (of the month),
  `Date.month` (**1 to 12**, where JavaScript's `getMonth` counts from 0),
  `Date.year` and `Date.weekday` (0 for Sunday to 6, as `getDay`) are `int`s.
  How long ago is arithmetic: `intDiv(Date.now() - sentAt, 60000)` minutes.
  There is no `Date` value and no `new`: a time is its milliseconds.

A string's methods **return** a new string and leave their receiver alone, as
JavaScript's do: `name.replace("-", " ")` replaces the first `-` and gives the
result back. `rux check` says so where a statement throws the new value away:
`s.replace("a", "b");` is answered with "write `s = s.replace("a", "b")`". An
array's `sort`, `reverse` and `fill` change the array, as JavaScript's do, and
also give it back; `toSorted` and `toReversed` leave it alone.

**A map** (`Map<string, T>`, also `{ [string]: T }`) has `m[k]` (read with `?[` unless
`k in m` is known), `k in m`, `keys(m)`, `values(m)`, `m.set(k, v)`, which adds a key
(`m[k] = v` writes only a key that is there), and `m.remove(k)`. It keeps its keys
sorted. **Not built:** `m.size`, `m.delete(k)`, and `Set<T>` with `Set([a, b])`,
`s.has(x)`, `s.add(x)`, `s.delete(x)` and `s.size`.

**Spread in an array**, as JavaScript's: `[...a, x]` is `a`'s items and
then `x`, `[...a, ...b]` both in order, and `[..."hi"]` the characters. It
makes a new array and leaves `a` alone. Spreading anything but an array or a
string is an error.

Not there: spread in a map or record, `{ ...o, a: 1 }`, and in a call's
arguments, `f(...xs)`; `Math.random`; and a `Date` value with methods (`Date.now()`
and the functions above take its place).

`forEach` is called with `(item, index)` and falls back to `(item)`, and
`sort((a, b) => a - b)` sorts by the comparison and **returns** the sorted
array.

**Text to a number**, under JavaScript's names and with its answers:
`Number("2")` is 2, `Number("")` is 0, `Number("12px")` is `NaN`;
`parseInt("42px")` is 42 and `parseFloat("12.5px")` is 12.5, reading only what
leads. Where JavaScript's parsers say `NaN`, these say `none`: `parseInt` gives
an `int?` and `parseFloat` a `float?`, so `parseInt(s) ?? 0` is the usual way
to read one. `isNaN(x)` asks of a `float`. `String(x)` goes the other way. A
route parameter is always text, so this is how `/task/:id` meets a list whose
ids are numbers: `tasks.find(t => t.id == parseInt(params.id))`.

**`now()` is a clock**: milliseconds, as a `float`, on a clock that only goes
forward. Only the difference between two reads means anything, so it times
things rather than telling the time (`Date.now()` does that):

```rux
fn send() {
  let started = now();
  // …
  took = now() - started;
}
```

**`.length` is a property.** Arrays and strings only: JavaScript has
no `length` on a plain object, and inventing one for maps would be making up a
rule rather than matching a known one. Use `keys(m).length` and `values(m)` for maps.

**A record keeps its fields in the order its type declares them.** `${item}`,
`{{ item }}`, `keys(item)` and `values(item)` go in that order, as JavaScript,
Dart and Kotlin show an object, and a `{ }` that no type describes keeps the
order it was written in. A map (`{ [string]: T }`) keeps its keys sorted, and
gains a key with `m.set("k", v)`: `m["k"] = v` writes a key that is already
there, and says so when it is not. An
optional field never given reads as `none` (`bob.pet`, on a `User` made
without a `pet`), and a field its type marks optional is left out where the
record is shown or walked while it holds `none`, so `${bob}` is `name: bob`.
Writing a field a declared record type does not have is an error the checker
reports; reached anyway, through `any`, it throws with `kind` `"type"`. Two
records are equal when their fields are, whatever order they were written in.

### Retired names

Rux ran on a fork of rhai until 2026-09-26 and kept some of rhai's spellings
beside JavaScript's. They are gone: `rux check` reports each one as an error
that says what to write, and a program that reaches one anyway fails with the
same sentence. A file's own `fn` of the same name is unaffected.

| Retired | Write |
|---|---|
| `x.len()`, `x.is_empty()` | `x.length`, `x.length == 0`; on a map, `keys(m).length` |
| `x.contains(y)` | `x.includes(y)`; on a map, `keys(m).includes(k)` |
| `a.append(x)`, `a.index_of(x)`, `a.extract(i, n)` | `a.push(x)` (or `a.push(...)` for each item of an array), `a.indexOf(x)`, `a.slice(i, i + n)` |
| `a.retain(f)`, `a.drain(f)`, `a.dedup()` | assign a `filter` of the array back to it |
| `s.to_upper()`, `s.to_lower()`, `s.make_upper()`, `s.make_lower()` | `s.toUpperCase()`, `s.toLowerCase()`, or assign one back |
| `s.starts_with(x)`, `s.ends_with(x)` | `s.startsWith(x)`, `s.endsWith(x)` |
| `s.sub_string(i, n)`, `s.chars()`, `s.pad(n, f)` | `s.substring(i, i + n)`, `s.split("")`, assign `s.padEnd(n, f)` back |
| `x.to_string()`, a free `to_string(x)` | `String(x)` |
| `x.to_int()`, `x.ceiling()`, `x.to_float()`, `x.is_nan()` | `x.trunc()`, `x.ceil()`, `x.toFloat()`, `isNaN(x)` |
| `parse_int(s)`, `to_int(s)`, `parse_float(s)`, `to_float(s)` | `parseInt(s)`, `parseFloat(s)`: these give `none`, not an error, for text that is not a number |
| `abs`, `sqrt`, `min`, `max`, `sin`, `cos`, `tan`, `atan`, `atan2`, `exp`, `ln`, `log10`, `floor`, `ceil`, `round`, `trunc` as free functions, and `x.abs()`, `x.sqrt()`, `x.min(y)`, `x.max(y)` | `Math.abs(x)` and the rest of `Math`; `x.floor()`, `x.ceil()`, `x.round()` and `x.trunc()` stay as methods |
| `log(x)` (base 10) | `Math.log10(x)`; `Math.log` is the natural logarithm |
| `type_of(x)` | `x is string` |
| `is_def_var(n)`, `is_def_fn(n)` | nothing: an undeclared name is an error at check time |
| `range(a, b)` | `a..b` |
| `path_for(...)` | `pathFor(...)` |

## Closing the app

**`@close` on the `<screen>`** runs when the person asks to close the app: the
window's close button, Alt+F4, or Android's Back with no page left to go back
to. It answers the way a route guard does: **`false` keeps the app open**, and
anything else, including saying nothing, lets it close. **`close()`** closes the
app for good without asking `@close` again, because the app has decided.

Together they make a "save changes?" out of the app's own markup:

```rux
<template>
  <screen @close="confirmClose()">
    <view class="dialog" r-if="asking">
      <text>Save changes before closing?</text>
      <button @tap="saveAndClose()">Save</button>
      <button @tap="close()">Don't save</button>
      <button @tap="asking = false">Cancel</button>
    </view>
  </screen>
</template>

<script>
  use native::project;
  let dirty = signal(false);
  let asking = signal(false);

  fn confirmClose() {
    if dirty { asking = true; return false; }
  }
  async fn saveAndClose() {
    await project.save();
    close();
  }
</script>
```

- **`@close` answers at once.** An `async fn` cannot refuse a close: it answers
  nothing until it is done, and by then the app is gone. One that starts an
  `async fn` and lets the app close is told its task was stopped at its first
  `await`. A save that has to wait is the shape above: answer `false`, await,
  then `close()`.
- **A `@close` that fails lets the app close**, and says so. A route guard that
  fails refuses, because letting someone into a page is the risk there; here
  the risk is a window nobody can close.
- **A save that does not wait can go in `unmounted`**, which runs on every
  close, `close()` included.
- **Android** asks `@close` when Back has no page left. When Android ends the
  app on its own, nothing can ask; the app comes back where it was instead.
- **The web does not ask `@close` yet.** A browser wants its answer inside its
  own callback, which the document cannot reach from there, so closing the tab
  closes it without a question; the console says so when a page has a
  `@close`. `close()` does nothing on the web, since a page cannot close its own
  tab.

## The desktop window

An app that sets `[window] decorations = false` in `rux.toml` has no title bar
and no border: it draws its own, from three pieces.

**`app-region: drag`** on a box makes it a handle for moving the window, and
`app-region: no-drag` takes a part of one back. It is inherited, as `cursor`
is. A box with a `@tap`, a gesture or a field is a control and never a handle,
so the buttons in a title row need no `no-drag`. Pressing a drag region moves
the window (on Windows it snaps to an edge as a native title bar does), and a
second press close to the first maximizes it, or restores it.

**`window`** needs no `use`, and has six calls and five values:

| | |
|---|---|
| `window.minimize()` | minimizes the window |
| `window.maximize()` | maximizes it |
| `window.restore()` | brings it back from minimized or maximized |
| `window.toggleMaximize()` | maximizes, or restores a maximized window |
| `window.maximized` | `true` while maximized, `false` otherwise, `none` before the window opens; it follows the window however that changed, so a button can show the right glyph |
| `window.size` | `{ width, height }`, the inside of the window in logical pixels (what `[window] width` and `height` set); `none` before the window opens. It follows the window however the size changed |
| `window.position` | `{ x, y }`, the window's top left corner on the desktop in logical pixels; `none` before the window opens, and where the system does not say where a window is |
| `window.resizeTo(width, height)` | sets the inside size, at least 1 by 1 |
| `window.moveTo(x, y)` | moves the window's top left corner |
| `window.screens` | the screens the system has, a list of `{ x, y, width, height, scale, primary }`. `x`, `y`, `width` and `height` are logical pixels at the window's own scale, so `x` and `y` are in the space `position` is in and the two compare directly; `scale` is the screen's own. The size is the whole screen: a taskbar is not taken out of it. `none` before the window opens. The web and Android have one screen, the page or the display, at `0, 0` |
| `window.screen` | the entry of `screens` the window's middle is on (the one the system puts the window on when it is off all of them); `none` before the window opens |

`size` and `position` are what an app keeps to reopen its window as it was
left: write them to `settings` in `unmounted`, and in `mounted` of the first
document read them back and call `resizeTo` and `moveTo`. A call made in
`mounted` takes effect when the window appears, so the first frame is already
that size. The app is responsible for keeping the corner on a screen that still
exists: Rux does not clamp it, and `window.screens` says which ones there are. A value read from `size` and `position` is a
logical pixel, so it survives a change of display scale.

Closing is `close()`, from "Closing the app" above. The calls act at once.
Android and the web have no such window: the calls throw `unsupported`.

```rux
<view class="bar">
  <text class="title">Studio</text>
  <button @tap="window.minimize()">_</button>
  <button r-if="window.maximized == true" @tap="window.toggleMaximize()">restore</button>
  <button r-else @tap="window.toggleMaximize()">max</button>
  <button @tap="close()">x</button>
</view>
<style>.bar { app-region: drag; display: flex; }</style>
```

A frameless window keeps what a frame gave it: a six pixel band round the edge
resizes it from that side or corner, with the matching cursor. A window that
is maximized has none. On Windows the shell also asks the system for the
window's drop shadow and rounded corners, so a frameless window has the
host's own, not a copy of them.

**Frameless is one way to put content in the title row, not the only one.** It
means the app owns the whole row, window buttons included. The other way keeps
the system's frame (its border, shadow, corners, resize edges and snap layouts)
and lets the app's content sit beside the window buttons, as VS Code's does:

```toml
[window]
title-bar = "overlay"   # "system", the default, is the ordinary title bar
```

**`remember = true` keeps the window for the app.**

```toml
[window]
remember = true
```

When the app closes, the main window's size, place and whether it was maximized are kept (a maximized window keeps the size and place it had before, so restoring it afterwards gives that window back). At the next start the window opens that way, and a saved value wins over `width`, `height` and `maximized`. A place is used only while at least 100 physical pixels of the window would show on a screen that is there now; after a monitor is unplugged or the resolution drops, the size is kept and the system places the window. It needs no script, and it covers the main window only, not the windows the app opens. The file is `window.json` in the app's data folder, beside `settings.json`, and is Rux's: an app that wants more (a different clamp, a place per document) uses `window.size`, `window.position` and `window.screens` itself. Desktop only; Android and the web ignore it.

The page then starts at the top of the window, under where the title bar was,
and the app draws its own row there. `env(titlebar-area-x)`, `-y`, `-width` and
`-height` give the part of the row the window buttons leave free, so the row
stops short of them:

```rux
<view class="bar">
  <text>Studio</text>
  <button @tap="open()">Open</button>
</view>
<style>
.bar {
  app-region: drag;
  display: flex;
  height: env(titlebar-area-height, 40px);
  width: env(titlebar-area-width, 100%);
}
</style>
```

`app-region: drag` works as it does without a frame, and a second press maximizes
or restores. **On Windows** the shell draws the three window buttons itself, in
the system's look (46 by 32, its glyphs, a red close on hover), because the
system cannot draw them over a GPU surface; the maximize button still opens
Windows 11's snap layouts, and the glyphs take a light or dark ink from the
colour behind them. The buttons are 32 logical pixels high, and the row below
them is the app's. **On macOS** the real traffic lights stay over the content,
and `env(titlebar-area-*)` leaves 78 pixels free at the left of a 28 pixel row.
Where there is no overlay (Linux, Android, the web, a `--preview`) the window
keeps its ordinary title bar and `env(titlebar-area-*)` is undefined, so each
use takes its fallback, as in CSS. `title-bar = "overlay"` and
`decorations = false` together are refused.

## Other windows

**`window.open(path, options)`** opens a `.rux` file as a window of its own and
returns a `Window`. `path` is read from the app's folder (where `rux.toml` is),
and the file's root must be a `<screen>`. `window.canOpen` is `false` on Android
and the web, where `open` throws `unsupported`.

```rux
<script>
use stores::project;
use type native::rux::window::Window;
let inspector: Window? = signal(none);
fn inspect() {
  inspector = window.open("windows/inspector.rux", {
    title: "Inspector", width: 360, height: 300,
    props: { id: 7 },
    onClose: () => { inspector = none; }
  });
}
</script>
```

The options are `title`, `width`, `height`, `minWidth`, `minHeight`,
`maximized`, `decorations`, `titleBar`, `resizable`, `owned`, `props` and
`onClose`; a name that is not one throws kind `option`. `rux check` reads a
`window.open` whose path is written out: the file must exist, `props` must name
and type the file's `prop`s, and the options must be known. A path built at run
time is only a warning.

The `Window` has `close()`, `focus()` and `isOpen`, which follows the window
however it closed. `onClose` runs in the window that opened it, after the
window is gone. The closure is an arrow, `() => { ... }`.

**What a new window shares, and what it does not.** Stores (`use stores::...`)
are one set for the whole app: a store changed in one window repaints the
others. Everything else is the window's own: its signals, its `window.*`
(`window.maximized`, `window.minimize()` and the rest mean the window the code
runs in), its focus and its scroll. Props are how the opener hands a value over;
they arrive as `let`s at the top of the child's `<script>`.

A window is **owned by the one that opened it**, so it stays above it and goes
with it when it is minimized. `owned: false` gives it a taskbar button of its
own.

**Closing.** The title-bar button asks the child's own `@close`; a `false` keeps
it open. `w.close()` from the opener and `close()` inside the child have
decided, so nothing is asked. Either way the child's components' `unmounted`
run, deepest first, then the document's. Closing the main window (its `@close`
decides) closes every other window with it: each one's `unmounted` runs, a window
opened by another before the one that opened it, none of them asked their own
`@close`, and then the main window's.

Two things to know before using it:

- A store file's top-level code runs **once per window** that uses the store, so
  a side effect there (a request, a print) repeats. Put one-time work in a
  function the opener calls.
- Calling `window.open` twice opens **two windows**. Keep the handle in a signal
  and test `isOpen`, or `focus()` the one that is there.

**`window.openRemote(url, options)`** opens a document from an address in a
window of its own and returns a `Window`, the same handle `window.open` gives.
It is a call of its own and not a form of `window.open`, so the trust boundary
is written at the call: `window.open` only ever opens the app's own files
(trusted), `window.openRemote` only ever opens a document from elsewhere,
**always sandboxed** and always interpreted. `window.canOpen` is `false` on
Android and the web, where it throws `unsupported`.

```rux
<script>
use type native::rux::window::Window;
let promo: Window? = signal(none);
let failed = signal(false);
fn show() {
  promo = window.openRemote("https://example.com/promo.rux", {
    title: "Promo", width: 420, height: 600,
    sandbox: ["clipboard"],
    onClose: () => { promo = none; },
    onError: () => { failed = true; }
  });
}
</script>
```

The options are `title`, `width`, `height`, `minWidth`, `minHeight`,
`maximized`, `decorations`, `titleBar`, `resizable`, `owned`, `sandbox`,
`onClose` and `onError`; a name that is not one throws kind `option`. There is
no `props`: the opener cannot check what a remote file declares, and what goes
in is a trust question of its own.

- **The call answers at once.** An address that is not `https` (plain `http`
  only for `localhost`, `127.0.0.1` and `[::1]`) throws kind `address`; so does
  anything else `rux run <url>` refuses. The fetch runs on another thread, so
  the window that asked keeps drawing, and the window appears when the
  document has come and loaded. Same limits as `rux run <url>`: the files beside it (below), 1 MiB
  a file, 10 seconds, a redirect stays on its host.
- **`sandbox` names what the document may use**, such as `["clipboard"]` or
  `["links.open@example.com"]` (the forms are in "Security"). None by default.
  It throws kind `grant` for a name that is not a grant. `settings` and
  `secrets` may be granted: a document from an address keeps them in a store
  of its own, named by its origin (host and port), so it never reads or writes
  the app's. Two documents from one site share it; the same site in two apps
  does not. A store holds at most 256 KiB of settings and 8 KiB for each
  secret (kind `limit`).
- **A sandboxed opener hands out no more than it holds.** Each name has to be
  one the opener was granted, or its module granted whole; the document's limits
  are the opener's.
- **When it fails** (a bad answer, too big, too slow, a `use` of another file,
  a parse error), `isOpen` reads `false`, `w.error` holds the reason as text
  (`none` otherwise), the opener's panel says it, and `onError` runs in the
  opener. The function takes no arguments: read the reason from the handle.
- **`rux check`** reads a call whose address is written out: it has to be an
  address that would be fetched, the options have to be known, and a grant
  written out has to be one. An address that is not written out is a warning.
  `window.open` given an address is an error that names `window.openRemote`.

## Remote views

A phone has no second window, so a document from an address is shown inside
the page: `r-remote` on a `<view>`, the address in `src` (or a bound `:src`).
The view's own children show while it loads. The document is fetched as
`window.openRemote` fetches one (https, 1 MiB a file, 10 s in all), runs sandboxed
with only the grants in `:sandbox`, and is drawn in the view's box, which clips
it. Taps, fields, keys, focus, hover and timers work as in any document, and
its state is its own: it cannot read or write the page's names. At most four
are shown at once; a fifth fails with kind `limit`. The web fetches with the
browser's `fetch`, so the server must allow the page with CORS headers.
`:props` that change after it loads reach the document as new values (its
props are signals), under the checks the first ones had; a value that fails
them is reported and the document keeps what it had. A scroller in the
document reads and scrolls as in any document (`el.scrollTop`, `scrollTo`).
**Kept copies (desktop and Android).** The files are kept on disk as the
server's `Cache-Control` says: `max-age=N` is believed for N seconds and
nothing is asked meanwhile, `no-store` keeps nothing, and an answer that says
nothing is asked about each time it is shown, with its `ETag` and
`Last-Modified`, so an unchanged file is not fetched again (a 304). A view that
is already showing a document is not fetched again. When the server cannot be
reached, a copy up to 7 days old is shown and a line on the panel says how
old. A file that fails its checksum on disk is fetched again. The web has no
copy of its own; the browser's cache applies.

**More than one file.** What the document names with `use` and `<style src>`
is fetched from beside it, on the same host and under the folder it came from
(`use components::card;` in `https://example.com/app/card.rux` is
`https://example.com/app/components/card.rux`, and from a file in a folder, the
folder of the entry is tried second, as a load does). At most 32 files and
4 MiB in all; a file that is not there is said at the line that names it. A
relative `<image src>` is at its address on the same host, and needs no `images`
grant there; another host needs `images@host`.

Its viewport is the view's box: its `@media` and viewport units answer the
box's size, not the window's.

**Drag and drop works inside the document and stops at its edge:** a source in
it drops on its targets and never on the page's, and the page's never on its
(each side's groups are kept apart); nothing is carried across, so a document
that wants the page to know uses `emit` from its `@drop`.
**Sounds and videos** play from the addresses the document was granted
`media` for (`media` for any, `media@cdn.example.com` for one host; a relative
`src` is on the document's own host, which then has to be granted). A `src`
that is not an `https` address, or is not granted, is removed. At most 4 a
document; a video does not take the window (no fullscreen), and `autoplay`
starts only when it is `muted`. Its sounds are the document's own: the page's
`query` and keys never reach them. **Not yet:** an image that is not an
`https` picture its grants allow (removed).

```xml
<view class="promo" r-remote src="https://example.com/promo.rux"
      :sandbox='["links.open@example.com"]' :props="{ city: city }">
  <text>Loading…</text>
</view>
```

- **`r-remote` is on a `<view>` and takes no value.** It needs `src`; `src`,
  `:sandbox` and `:props` on a view without it are an error, since nothing
  would read them.
- **`rux check`** reads a `src` written out as `window.openRemote` reads its
  address, and a `:sandbox` written out as its grants (`settings` and
  `secrets` are the document's own stores). `:sandbox` is a `string[]` and `:props` a map.
- **`@error`** hears `event.message` and `event.kind`; any other `@name` is
  what the document emits at its top level with `emit("name", payload)`, run
  in the page with `event` as the payload (a copy, up to 64 KiB). An event the
  page does not list is dropped, with a line on the panel.
- **A failure while loading** (`address`, `grant`, `fetch`, `limit`, `props`,
  `load`) fails the nearest `<boundary>`; with none, `@error` runs and the
  children stay. A failure after it is shown stays in the document: its own
  boundaries catch it, and its warnings join the panel prefixed with the
  address.

## Keys

**`@key`** runs when a key is pressed while focus is on the element or inside
it, on any element and on the `<screen>`. It is handed `event.key`, the key by
the browser's names (`"s"`, `"S"` with Shift, `"Enter"`, `"Escape"`,
`"ArrowUp"`, `"F2"`, `" "` for Space), `event.ctrl`, `shift`, `alt` and `meta`,
**`event.primary`** (Ctrl, or Cmd on macOS, so one test covers both), and
`event.repeat` while the key is held. **Answering `false` takes the key**: it
goes no further, as a guard's `false` refuses.

```rux
<screen @key="shortcut(event)">
```
```rux
fn shortcut(e) {
  if e.primary && e.key == "s" { save(); return false; }
  if e.primary && e.key == "z" { history.undo(); return false; }
}
```

A key goes, in order, to: the focused text field's own `@key`; **the field's own
editing**, for a key it uses (text, Backspace, the arrows, Enter, and Ctrl+A, C,
X, V, and Ctrl+Z and Y while it has a step to undo or redo); each enclosing element's `@key`, innermost first, then the
`<screen>`'s; and the shell's own handling (Tab, Enter on a button, scrolling,
Alt+Left and Right). So Ctrl+Z in a field undoes its typing and outside one
reaches the app's own undo, and Ctrl+S, which no field uses, reaches the app
from anywhere.

**A text field has undo and redo**: Ctrl+Z, and Ctrl+Y or Ctrl+Shift+Z. Typing
is grouped as a browser groups it, a run of typing in one place being one step;
moving the caret, a pause of a second, switching between typing and deleting,
and a paste each start a new one. The history belongs to the field as long as
the field is there, focused or not: leave it, come back, and Ctrl+Z still undoes
what was typed. It is dropped when the app's script writes the field's value,
since an undo would put back text the app replaced. An edit made with
`el.insertText(text)` is the exception: it is undone as a step of its own, as if
it had been typed. With nothing left to undo, Ctrl+Z goes on to the `@key`s
around the field, so an app's own undo can follow the field's.

**An app that keeps one undo for a whole editor** has three ways to line it
up with the fields' own:

- `@input`'s `event.kind` says what the edit was: `"type"` (keys and the
  keyboard's own input), `"undo"` or `"redo"` (the field's own history),
  `"paste"`, `"cut"`, `"insert"` (`insertText`), `"drop"` (text dragged in or
  out) or `"autofill"`. Leave `"undo"` and `"redo"` out of the app's history
  and it records only what was done, not the field stepping back through it.
- `el.clearHistory()` forgets a field's undo and redo, for when the app's
  own undo has moved past them.
- A field's own `@key` sees Ctrl+Z before the field does, so answering
  `false` there keeps the key from the field and the app owns undo outright:

```rux
<input r-model="body" type="textarea" @key="editorKey(event)" />
<script>
  fn editorKey(e: KeyEvent) {
    if e.primary && e.key == "z" && !e.shift { undo(); return false; }
    if e.primary && (e.key == "y" || e.key == "Z") { redo(); return false; }
  }
</script>
```

On a component's tag, `@key` is a listener for an `emit("key")`, as every
`@name` there is.

## The pointer vocabulary

Beyond `@tap`, five events report what a finger or a button is doing (and two more, `@contextmenu` and `@doubletap`, are below):

| Attribute | Fires |
|---|---|
| `@press` | the moment a finger or button goes down on the element |
| `@release` | when it comes up, whether or not it stayed still enough to be a tap |
| `@longpress` | once, after it has been held still for half a second |
| `@swipe` | once at the end of a press that travelled far enough, fast enough |
| `@drag` | at the start of a drag, on every move, and at the end |

`@tap` is deliberately not one of them. It is the finished gesture rather than
raw pointer traffic: a keyboard activation produces one, and so does `tap()`
from script, neither of which has a pointer at all.

```rux
<view class="pad"
      @press="held = true"
      @release="held = false"
      @swipe="if event.direction == &quot;left&quot; { next() }"
      @drag="offset = event.totalX">
```

`@swipe` adds `event.direction`, one of `left`, `right`, `up` or `down`, chosen
by the dominant axis so a slightly diagonal flick still means what the hand
meant.

`@drag` adds `event.phase`, one of `start`, `move` or `end`. The start is not
the press: a press that never moves is not a drag.

Both carry **two distances**, named so they cannot be mistaken for one another:

| Field | Measured from |
|---|---|
| `event.totalX`, `event.totalY` | where the press landed |
| `event.moveX`, `event.moveY` | where the pointer was on the previous event |

`totalX` is what following a finger wants: assign it and the thing tracks the
hand with no bookkeeping. `moveX` is what velocity and flick detection want.
Every pointer event also says where the pointer is now: `event.x`, `event.y`
in the element, `event.pageX`, `event.pageY` in the window, and the
element's `width` and `height` (the table under "A function that takes the
event").

**A drag that ends as a flick also fires `@swipe`.** The two are not rivals: a
page that follows the finger still has to be told, at the end, whether the hand
meant to throw it, and that is exactly how a reversible page transition decides
whether to commit.

**A `@drag` claims the finger.** While a drag is running, the page under it does
not scroll. An explicit handler beats an implicit gesture, which is the simple
half of that rule; whether the scroll can take the finger back mid-gesture is
not decided, and waits for real touch hardware to argue with.

**A long press is exclusive with the other two.** A press that moved is not
resting, so once the pointer wanders past the tap slop the long press is off.

### Buttons, menus and double taps

`event.button` says which button went down, numbered as a browser numbers
them: `0` the primary, `1` the middle, `2` the secondary. A finger is always
`0`. The middle and secondary buttons fire `@press` and `@release` and nothing
else from the table above: `@tap`, `@drag`, `@swipe` and `@longpress` are the
primary button's, as a browser's `click` is. `event.buttons` says which buttons
are down now, added together as a browser does: `1` primary, `2` secondary,
`4` middle.

Two more events are finished gestures, like `@tap`, and each goes to the
nearest element that wrote it. Writing one never takes a `@press` or a `@drag`
away from an element around it.

| Attribute | Fires |
|---|---|
| `@contextmenu` | on a secondary click, on a touch press held still for half a second, and on the Menu key or Shift+F10 with focus on the element |
| `@doubletap` | after the second of two taps close together in time and place, a double-click or a double-tap |

```rux
<view class="row"
      @contextmenu="menu = { row: id, x: event.pageX, y: event.pageY }"
      @doubletap="rename(id)">
```

`@contextmenu` hands over `event.x` and `event.y` in the element, and
`event.pageX` and `event.pageY` in the window, which is where an anchored menu
wants to open. On a keyboard it reports the middle of the focused element.
Where the platform opens its menus (Windows on the release, everywhere else on
the press) the event follows suit. On a touchscreen `@longpress` fires first.

`@doubletap` runs after both taps' `@tap`, in the order a browser's `dblclick`
comes, and a third tap starts counting again.

**`@wheel`** runs when the wheel, or a touchpad's two-finger scroll, turns with
the pointer over the element, on the nearest element above the pointer that
wrote it. `event` is a `WheelEvent`: the pointer fields as for `@tap`
(`x` and `y` are in the element, so a canvas can zoom about the pointer), and
`deltaX` and `deltaY`, how far it turned in px, positive down and right as a
browser has them. A handler that **answers `false`** takes the wheel: the page
does not also scroll, as with `@key`. Any other answer leaves the page to
scroll as well.

```rux
<view class="canvas" @wheel="zoomAt(event)">
<script>
  let zoom = signal(1.0);
  fn zoomAt(e: WheelEvent): bool { zoom = zoom * (1.0 - e.deltaY * 0.002); return false; }
</script>
```

**`@pointermove`** runs on every move of a mouse or pen over the element, on
the nearest element above the pointer that wrote it, with any button down or
none. `event` is a `TapEvent`: `x` and `y` in the element, `event.button` is
`-1` (a move changes no button, as in a browser) and `event.buttons` says which
are down. It is the one way to follow a middle-button pan, which `@drag` does
not report, or to pick what is under a bare pointer, which `:hover` can style
but never tell the app. A finger has no move without a press, so a touch screen
uses `@drag`. The handler runs on every move: keep it short.

```rux
<view class="canvas" @pointermove="track(event)">
<script>
  fn track(e: TapEvent) { if e.buttons == 4 { pan(e); } else { pick(e); } }
</script>
```

### Pinch and rotate

Two fingers on a box are one gesture: a pinch (they move apart or together), a
rotate (the line between them turns) and a pan (the middle moves), reported
together by three events, named as Safari's `gesturestart`, `gesturechange` and
`gestureend`. They run on the topmost box under the two fingers that has one of
them, or its nearest ancestor.

```rux
<view class="photo" @gesturestart="base = zoom"
      @gesturechange="zoom = base * event.scale; turn = event.rotation"
      @gestureend="base = zoom">
```

- **`event.scale`** is 1 where the fingers landed and 2 when twice as far
  apart; **`event.rotation`** is degrees clockwise since they landed, and keeps
  counting past a half turn. **`deltaScale`**, **`deltaRotation`** and
  **`deltaX`**/**`deltaY`** (the middle's move) are since the last event, which
  suits an app that applies each change as it comes. **`x`** and **`y`** are the
  middle between the fingers, relative to the box, as every pointer event has
  them; `touches` still lists both fingers. `phase` is `"start"`, `"change"` or
  `"end"`.
- **The fingers belong to the gesture** once the second lands: whatever the first
  had begun (a press, a drag, a scroll, a text selection) is let go as a cancelled
  touch is, with nothing fired, and neither finger scrolls or taps. `@gestureend`
  runs once, when either lifts or the system takes it; the finger left down does
  nothing until it lifts. A third finger is ignored.
- **A box with none of the three behaves as before**: two fingers on it scroll
  and tap as they did.
- **The scroll under the box does not move** while the box has the fingers,
  so a zoomable image inside a scroller can be pinched.
- **A trackpad's pinch on macOS** runs the same three events at the pointer,
  with `scale` and `deltaScale` and nothing in `rotation`, `deltaRotation`,
  `deltaX` or `deltaY`. (Written, not run on a Mac.)
- **A pinch on a Windows precision touchpad** reaches the app as a wheel turn
  with Ctrl held, as it does a browser, so it is `@wheel` with `event.ctrl`
  true and `event.deltaY` (negative zooms in). It cannot be told from a real
  Ctrl and wheel.
- **Not built:** a mouse standing in for two fingers. Two fingers on a
  touchscreen are the only source of rotation and pan.

### Drag and drop

Picking something up in one place and putting it down in another is four
questions Rux answers and an author cannot: which element a press picks up,
which target the pointer is over, which slot among that target's items it is
at, and when each of those changes. Everything else is written in the app:
what the thing looks like in the air, the gap it leaves, a row sliding aside,
and what a drop does to the data. Rux draws nothing for a drag.

```rux
<view class="lessons" drop-group="outline"
      @dragover="place(section.id, event)"
      @drop="save()">
  <view r-for="l in section.lessons" r-key="l.id" class="row"
        :drag-data="l.id" drag-group="outline"
        @dragend="if !event.dropped { undo() }">
    <view drag-handle>≡</view> {{ l.title }}
  </view>
</view>
```

| Attribute | On | Means |
|---|---|---|
| `drag-data` (or `:drag-data="expr"`) | a source | this element can be picked up, and carries this value |
| `drag-group` | a source | which targets take it; none means those with no group |
| `drag-handle` | inside a source | a press here picks the source up; a source with a handle is picked up by a handle only |
| `drop-group` | a target | the group of source it takes |
| `@dragstart` | the source | it was picked up |
| `@dragmove` | the source | every pointer move of the drag: where to draw its copy |
| `@dragenter`, `@dragover`, `@dragleave` | a target | the dragged thing came over it, is at a slot (on entering and each time the slot changes), left it |
| `@drop` | a target | it was let go over it |
| `@dragend` | the source | the drag is over, dropped or not |

A target is any element with `drop-group` or one of `@dragenter`, `@dragover`,
`@dragleave` and `@drop`. A press moves a source after the pointer has gone a
few pixels, as `@drag` does, and the source's own `@drag`, `@swipe` and
`@longpress` stay out of it. On a finger a source with a handle is picked up
by the handle at once, and one without is picked up by holding it still for
half a second, so a scroll still scrolls; a source picked up by a long press
does not also open its `@contextmenu`. Escape lets go: nothing is dropped.

`event` in all seven is a `DropEvent`:

| Field | Is |
|---|---|
| `data` | what the source's `drag-data` held |
| `group` | its `drag-group`, or `null` |
| `index` | the slot in the target the pointer is at, **counted without the dragged item**, so splicing the data at it is right; `-1` on the source's events and when over no target |
| `before` | the `drag-data` of the item it would land in front of, or `null` at the end |
| `dropped` | on `@dragend`: whether it was dropped on a target |
| `grabX`, `grabY` | where in the source the press landed |
| `x`, `y`, `pageX`, `pageY`, `width`, `height`, `touches` | as for `@tap`; `x` and `y` are in the element the handler is on |

The items of a target are the sources whose nearest target is it, so an
outline's items are its sections and a section's are its lessons, and the
deepest target under the pointer that takes the group is the one it is over.
A target inside the thing being dragged is never the one: a section cannot be
dropped into itself. The slot is read from where the items are: a column by
the pointer's height against each item's middle, a row by its width, and a
run that wraps in reading order. An empty target that has a size takes a drop
at slot 0.

`:dragging` matches the elements carrying what is being dragged, found by
their `drag-data` and not their place, so it stays on the row when a live move
has rebuilt the list around it. `:drag-over` matches the target the pointer is
over. Both are ordinary selectors:

```css
.row:dragging { opacity: 0.35; }
.lessons:drag-over { background: #1b2033; }
```

**To move the data as the pointer travels** (the other rows then make room by
themselves), do it in `@dragover`, which runs when the slot changes, and undo
it in `@dragend` when `event.dropped` is false. **To move it only on a drop**,
do it in `@drop`, and draw the gap from `index` in `@dragover` if one is wanted.
**The copy under the pointer** is a box of the app's own, `position: fixed` and
`pointer-events: none`, put at `event.pageX` and `event.pageY` by `@dragmove`.
**Scrolling a list when the pointer nears its edge** is `scrollBy` from
`@dragmove`: Rux does not scroll for a drag, since how fast and how near are the
app's. **A row sliding aside** is a keyed row's `transition: transform` (see "A keyed
row slides when it moves" in [as built](/reference/)). Driven in
`examples/sortable.rux`.

A source's position is read from where the layout put it: a source inside
something `transform`ed has its untransformed box. A box drawn over a source
(a menu, a backdrop) keeps a press from it.

## What an event hands you

Every handler above, and `@tap` too, has an `event` in scope:

```rux
<view class="card" @tap="mark(event.x, event.y)">
```

`event.x` and `event.y` are **relative to the element the handler is on**, in
logical pixels, because that is the frame you are thinking in: half way across a
card is `event.x > width / 2` wherever the card sits on screen.

`event.pageX` and `event.pageY` are the same point in the **window's** frame,
for when the element cannot be the frame of reference: a drag whose element is
moving under the finger, or anything comparing two elements' positions.

`event.touches` is every finger that is down, each with its own `id`, `x` and
`y` in that same frame:

```rux
<view @tap="report = event.touches.length + \" fingers\"">
```

**A list even when there is one finger**, and a mouse counts as one finger with
`id` 0, so a handler written for a phone reads the same on a desktop. A laptop
touchpad reaches the app as a mouse, so it reports one finger too however many
are on the pad: only real touch hardware fills this list. That shape
is deliberate: a two-finger gesture arrives later without changing what any
handler already written reads. A finger outside the element has negative
coordinates rather than being left out.

**A function that takes the event annotates it by name**, and every script
can name these without a `use`:

| Type | Handed over by | Adds to `x`, `y`, `pageX`, `pageY`, `width`, `height`, `button`, `touches` |
|---|---|---|
| `TapEvent` | `@tap`, `@press`, `@release`, `@longpress`, `@contextmenu`, `@doubletap`, `@pointermove` | `button`, `buttons` |
| `WheelEvent` | `@wheel` | `deltaX`, `deltaY` |
| `DragEvent` | `@drag` | `totalX`, `totalY`, `moveX`, `moveY`, `phase` |
| `DropEvent` | `@dragstart`, `@dragmove`, `@dragenter`, `@dragover`, `@dragleave`, `@drop`, `@dragend` | `data`, `group`, `index`, `before`, `dropped`, `grabX`, `grabY` (see "Drag and drop") |
| `GestureEvent` | `@gesturestart`, `@gesturechange`, `@gestureend` | `scale`, `rotation`, `deltaScale`, `deltaRotation`, `deltaX`, `deltaY`, `phase` (see "Pinch and rotate") |
| `SwipeEvent` | `@swipe` | `totalX`, `totalY`, `moveX`, `moveY`, `direction` |
| `KeyEvent` | `@key` | none of those, only `key`, `ctrl`, `shift`, `alt`, `meta`, `primary`, `repeat` |
| `SelectEvent` | `@select` on a field | none of those, only `value`, `start`, `end`, `caret` |
| `InputEvent` | `@input` on a text field | none of those, only `value` and `kind` (see "An app that keeps one undo" above) |

`TextMark` is one range of a field's `:marks`, `{ start: int, end: int,
class: string }`, so a function that builds them from `[]` can say what it
returns: `fn marks(src: string): TextMark[]`.

```rux
<view @key="onKey(event)">
<script>
  fn onKey(e: KeyEvent) { if e.primary && e.key == "Enter" { send(); } }
</script>
```

`rux check` names the one to write when a parameter is left without a type.

## File dialogs

**`pickFile`, `pickFiles` and `pickSaveFile` ask the person for a file**, with
the platform's own dialog, and are awaited from an `async fn`. They are Rux's
own, so nothing is imported:

```rux
async fn openProject() {
  let file = await pickFile({
    title: "Open project",
    filters: [{ name: "Mava project", extensions: ["mava"] }],
  });
  if file != none { await project.open(file.path); }
}

async fn saveAs() {
  let path = await pickSaveFile({ title: "Save project", name: "untitled.mava" });
  if path != none { await project.saveAs(path); }
}
```

- **`pickFile(options): File?`**, **`pickFiles(options): File[]`**,
  **`pickSaveFile(options): string?`**. Cancelling gives `none`, or `[]`.
  A `File` is what an `<input type="file">` binds: `name`, `size`, `type`,
  `url`, `path`, and `await file.text()`. A save dialog names a file that is
  not there yet, so it gives a path.
- **The options** are all optional: `title`, `filters` (each a `name` and its
  `extensions`, with or without the dot), `folder` to open in, and `name`, the
  file name a save dialog suggests. A field the dialogs do not have is an
  error, as for any record.
- **The window keeps going while the dialog is open**: it is the platform's
  dialog run off the window's thread, and the path comes back as an `await`'s
  answer does. On Linux it is the desktop portal's dialog, not GTK's.
- **The app's Rust reads a `File` itself.** An export takes it as `rux::File`
  (or `&rux::File`) and `await file.bytes()` gives the whole file as a
  `Vec<u8>`: the path on the desktop, the `content://` URI through Android's
  `ContentResolver`, the browser's own file on the web. The bytes never cross
  to script, so an upload is `await api.upload(file)` with the read and the
  request both in Rust. A file gone since it was chosen is an `io` error.
  Shrinking a 12 MP photo before sending it is the app's Rust too (a crate
  such as `image`); Rux gives it the bytes. Driven on Windows and the Android
  emulator; the web reader is written, not driven.
- **`file.path` is the desktop's**, for the app's Rust to open; `file.text()`
  reads it from script, everywhere.
- **On the web and on Android** `pickFile` and `pickFiles` open the picker an
  `<input type="file">` opens (the browser's; the system's document picker),
  `filters` becoming its `accept`, and give the same `File`s, with no `path`.
  `title` and `folder` have nothing to set there. A browser opens a picker
  only during a person's gesture, so call one **in a tap handler, before
  any other `await`**: anywhere else it throws an `Error` of `kind`
  `"gesture"` rather than a picker that never opens. One picker at a time:
  a second call while one is open throws `"busy"`. `pickSaveFile` throws
  `"unsupported"` there, since neither has a save dialog that gives a path.
- Written out, they are `use native::rux::{pickFile};`, which is what a script
  that calls one gets without writing it.

## Sounds

**`loadSound(src)` loads a sound**, awaited, and gives a `Sound`:

```rux
let click: Sound? = signal(none);
let song: Sound? = signal(none);

async fn start() {
  click = await loadSound("sounds/click.wav");
  song = await loadSound(picked.url);
}

fn toggle() {
  if song != none {
    if song.playing { song.pause(); } else { song.play(); }
  }
}
```

```rux
<text>{{ song?.currentTime ?? 0 }} of {{ song?.duration ?? 0 }}</text>
<button @tap="toggle()">Play</button>
```

- **`src`** is a path beside the document, read as an `<image src>` is (so a
  release build plays the sounds it embeds), or a picked `File`'s `url`.
- **Methods**: `play()` from where it is, or from the start once it has
  ended; `pause()`; `stop()`, which pauses and goes back to the start;
  `seek(seconds)`.
- **Properties**, which follow the sound as it plays, so a `{{ }}` reading
  one updates by itself: `volume` (0 to 1), `loop`, `currentTime` (writing it
  seeks, as HTML's does), `duration` (`none` while the file has not said)
  and `playing`. The last two are read-only.
- **Formats**: WAV, MP3, AAC in MP4, FLAC and Ogg Vorbis. Not Opus: loading
  one throws an `Error` of `kind` `"unsupported"`, as does a file that is not
  a sound.
- **One output for the whole app**, mixing every sound playing, opened by the
  first `play()`: an app that only loads sounds touches no audio device. A
  short sound is decoded whole and plays at once; a long one is read a little
  ahead of where it plays, so a song is never held in memory.
- **When the app is put away** (Android), every sound pauses and the output
  is let go; nothing starts again on the way back, and the next `play()`
  carries on from where it was. A call or another app's music pauses Rux's
  too: a sound holds Android's audio focus while it plays, a long one the
  whole of it (another app's music pauses), a short one only enough to lower
  theirs for its moment. A sound playing at volume 0 holds none, so a
  muted one never pauses the person's music. On the desktop, a new output (headphones pulled, or
  another chosen) is followed, and the sound carries on there.
- **In a browser** a sound plays through the browser's own audio, so in
  every format the browser plays (Opus too), and the properties follow it as
  the browser reports, about four times a second. A path the build did not
  embed is fetched relative to the page. **A browser plays only after a
  tap**: a `play()` before the person has touched the page does nothing, and
  says so on the console.
- **`<audio>`** is the same sound as an element, with drawn controls and
  `@play`, `@pause`, `@ended`, `@timeupdate` and `@error` (see the
  elements reference).

## Drawing with the GPU

**`<canvas :surface="view" />` shows what the app's own Rust draws.** The app's
`native/` crate builds a `rux::gpu::Surface` from something that is `Draw`,
returns it from an export, and the element shows it. Rux makes a texture the
size of the box on its own GPU device, hands the device, the queue and the
texture to the Rust code before each frame that shows it, and composes the
result as it composes a `<video>`'s picture. So the box clips, scrolls,
rounds, fades and layers like any other. It is how a renderer that wants a
`wgpu` device (3D, charts, a map) lives inside a page without copying pixels
through the CPU.

```rust
// native/src/organ.rs
use rux::gpu::{Draw, Frame, Next, Surface};

struct Organ { turn: f32 }

impl Draw for Organ {
    fn draw(&mut self, f: &Frame) -> Next {
        // Render into `f.view`, `f.width` by `f.height` physical pixels.
        self.turn += 0.01;
        Next::Again      // `Next::Wait` once nothing moves
    }
    fn released(&mut self, _target: u64) {}
}

#[rux::export]
pub fn organ() -> Surface { Surface::new(Organ { turn: 0.0 }) }
```

```rux
<script>
use native::organ;
let view = organ.organ();
</script>
<canvas :surface="view" label="A beating heart" class="organ" />
```

- **`surface`**: the `Surface` to show, bound, so a new value shows the new
  drawing. A `<canvas>` with none, or one that is not a `Surface`, says so on
  the console.
- **Size.** The box is 300 by 150 until CSS says otherwise, and takes the
  other side by those proportions when CSS gives one. The texture is the box
  in CSS pixels times the scale factor, so it stays sharp on a dense screen,
  and is made again when either changes. Unlike HTML's, a `<canvas>` has no
  `width` and `height` attributes: the box is the resolution.
- **The texture.** `Rgba8Unorm` with an `Rgba8UnormSrgb` view in `Frame::view`,
  which is what most renderers want to draw into. Its alpha is unpremultiplied.
  Everything it held is gone when it is made again, so clear it each frame.
- **When a frame is drawn.** The first time, after the box changes size or
  scale, after `Next::Again`, and after `Surface::request_frame()`, which any
  thread may call. A box out of sight (scrolled away, in a window that is
  hidden) is not drawn, and is drawn once more as it comes back. An idle
  surface spends no frames.
- **Input** is the element's own: `@press`, `@release`, `@drag`, `@wheel`,
  `@pointermove`, `@gesturechange` and `@key` give the position in the element, the buttons
  and modifiers, a drag that goes on past the edge and a two-finger pinch,
  rotate and pan. The handler calls an export that takes the `Surface`
  (`orbit(view, event.totalX)`), and the export changes what `draw` reads.
- **One surface, several places.** The same `Surface` may be shown in two
  elements or two windows. Each has its texture and its own `Frame::target`;
  `released(target)` says when one is gone, so a depth buffer kept for it can
  go too.
- **A panic in `draw`** is caught: that surface stops drawing, the console
  says why once, and the page carries on.
  In a browser a panic cannot be caught and ends the page.
- **Where it runs.** Windows, Android and the browser (WebGPU). In a browser
  `request_frame()` from another thread cannot wake the window: call it from a
  handler, or keep returning `Next::Again`. A `Draw` must be `Send` everywhere
  but the browser: a page has one thread and wgpu's WebGPU handles are not
  `Send`, so a drawing that keeps a buffer or a texture between frames is a
  `Draw` there with no `unsafe` of the app's own.
- **Name it** with `label` (or `aria-label`), as an `<image>` is named: a
  screen reader meets an image with that label.
- **2D drawing from script** (a context with `fillRect`, paths and text, as
  HTML's canvas has) is planned for this same element; today the content
  comes from Rust.

## Secrets

**`secrets.get(key)`, `secrets.set(key, value)` and `secrets.remove(key)`**
keep a string where the platform protects it, for what `settings` (a plain
JSON file) should not hold: a refresh token, an API key. Rux's own, so nothing
is imported; plain calls, not `await`s.

```rux
secrets.set("refreshToken", token);
let saved: string? = secrets.get("refreshToken");   // none when nothing is kept
secrets.remove("refreshToken");                      // nothing there is no error
```

- **Values are strings.** A key is letters, digits and `._-`, up to 128
  (anything else throws `option`). `set` replaces what was there.
- **Android:** an AES-GCM key in the `AndroidKeyStore`, which never leaves it
  and goes with the app; the sealed value is bound to its key's name and kept
  in a file of the app's `noBackupFilesDir`, so a backup leaves it out and an
  update keeps it. **Windows:** DPAPI, readable only by the same person on the
  same machine, with the app's id as extra entropy; kept in `secrets.json`
  beside `settings.json`.
- **macOS, Linux and the web throw `unsupported`.** Nothing is kept rather
  than kept where anyone can read it. A cross-platform app keeps the value in
  `settings` there, knowingly, or not at all.
- **The app's Rust uses `rux::secrets`** (`get`, `set`, `remove`), so a token
  need not pass through script.
- **Driven** on Windows (the real DPAPI, in tests) and the Android emulator
  (set, get, kill the app and get again, remove; the file holds no plain
  text). **Not driven:** the Windows window, a phone, Android 5 and below.

## Settings

**`settings.get(key)`, `settings.set(key, value)` and `settings.remove(key)`**
keep an app's own small values (recent files, a chosen theme, a window's last
size) between runs. They are Rux's own, so nothing is imported, and they are
plain calls rather than `await`s: settings are small, and read at start.

```rux
let recent: string[] = signal(settings.get("recentProjects") ?? []);

fn remember(path: string) {
  recent.insert(0, path);
  recent.truncate(10);
  settings.set("recentProjects", recent);
}
```

- **`get` gives `any?`**: `none` for a key never set. Annotate what you read,
  as above.
- **A value is anything that crosses to Rust**: text, numbers (an `int` comes
  back an `int`), booleans, `none`, arrays, maps and records. A resource lives
  only while the app runs and cannot be kept.
- **Every `set` is written at once**, to a file beside the settings that is
  then renamed over them, so a crash leaves the old values, never half of the
  new.
- **Kept per app, by `[app] id`** in `rux.toml`: `%APPDATA%\<id>\settings.json`
  on Windows, `~/Library/Application Support/<id>/` on macOS,
  `$XDG_DATA_HOME/<id>/` or `~/.local/share/<id>/` on Linux, the app's own
  files on Android, and `localStorage` under the id on the web. A bare
  `rux run file.rux` with no `rux.toml` uses the file's name.
- **Not a signal.** It is a store: read it into a signal, as above, for what
  the screen shows.
- A file with a `settings` of its own (a `use native::settings;`, a `let`)
  keeps it; the built-in is then `use native::rux::settings;`.

## Clipboard

**`clipboard.writeText(text)`** puts text on the system clipboard, the one a
text field's Copy and Paste use, and **`await clipboard.readText()`** gives
what it holds. Like `settings`, they are Rux's own, so nothing is imported.

```rux
fn copyCurl() {
  clipboard.writeText(`curl -X ${method} ${url}`);
  notice = "Copied";
}

async fn pasteUrl() {
  url = await clipboard.readText();
}
```

- **`writeText` is a plain call**, so a `@tap` can make it, and it is not
  awaited. On the web it starts the browser's write and goes on.
- **`readText` is awaited**: a browser asks the person before it hands the
  clipboard over. It gives `""` when the clipboard holds no text (an image,
  or nothing).
- **Both throw** when there is no clipboard to reach, and `readText` throws on
  the web when the person refuses, or the page is not focused. Catch it with
  `try`, as for any native call.
- Every target: Windows, macOS, Linux, Android's clipboard manager, and the
  browser's `navigator.clipboard` (which needs the page served over https).
- A file with a `clipboard` of its own keeps it; the built-in is then
  `use native::rux::clipboard;`.

## Permissions

The platform lets an app use the location, the camera, notifications and the
microphone only when the person allows it. An app says which it will ask for in
`rux.toml`, once, with the reason; the script then asks at the moment it needs
one.

```toml
[permissions.location]
why = "Shows the customer where the rider is"
background = true          # also while the app is not on screen

[permissions.notifications]
why = "Tells you when a new job arrives"
```

```rux
async fn startShift() {
  let state = await permissions.request("location");
  if state == "blocked" {
    permissions.openSettings();
  } else if state == "denied" {
    notice = permissions.why("location");
  }
}
```

**`await permissions.status(name)`** and **`await permissions.request(name)`**
give one of:

| Answer | Means |
|---|---|
| `"granted"` | allowed |
| `"limited"` | a rough position, where a precise one was asked for |
| `"unasked"` | never asked; `request` will show the system's dialog |
| `"denied"` | refused, and the system will ask again |
| `"blocked"` | refused for good: only the app's page in the system settings changes it |

- **The names** are `"location"`, `"location-background"`, `"notifications"`,
  `"camera"` and `"microphone"`, and any platform name listed under
  `android = [...]` in `rux.toml`. **`"location-background"` is a second step**:
  Android asks for it only once `"location"` is granted, and `request` throws
  `order` before then. Declare it with `background = true` under
  `[permissions.location]`.
- **A name `rux.toml` does not declare throws `undeclared`**, naming the table
  to add. Nothing is requested that was not written there, and the manifest is
  written from the same table. `rux check` warns about it first, for a name
  written out in the call (`permissions.request("camera")`), in documents and
  in the app's Rust (`permissions::request("camera")`); a name built from
  pieces is left to the runtime.
- **`request` on a permission that is granted or blocked answers at once**; the
  system shows no dialog for either. Only one dialog is open at a time, and
  asking while one is open throws `busy`.
- **`permissions.why(name)`** gives the sentence from `rux.toml`, for explaining
  after a refusal. Rux draws no dialog of its own.
- **`permissions.openSettings()`** opens this app's page in the system settings,
  the only place a blocked permission changes. It throws `unsupported` on the
  desktop and the web. **`permissions.openLocationSettings()`** opens the
  system's location switch (for a `disabled` location error, see `location.enabled()`),
  and **`permissions.openBatterySettings()`** the battery-optimisation list,
  where a person lets the app run in the background on a phone that stops it.
  Both only open the page: Rux does not ask for the exemption itself, which Play
  limits to certain apps. Each throws `unsupported` off Android.
- **Targets.** Android asks the system. On the desktop there is nothing to ask,
  so a declared name is `"granted"`. The web asks the browser: `status` reads
  `navigator.permissions` (a refusal the browser will not ask about again is
  `"blocked"`), and `request` raises its prompt (a one-shot position, the
  notification request, a camera or microphone stream stopped at once), which a
  browser allows only from a tap, so call it in a tap handler before any
  `await` or it throws `gesture`. `"location-background"`, a platform name and
  `openSettings()` throw `unsupported` there.
- **A file input's `capture` asks for the camera first** when the app declares
  `camera`: Android refuses its camera to an app that lists the permission and
  has not been given it. If the person refuses, the picker opens instead.
- A file with a `permissions` of its own keeps it; the built-in is then
  `use native::rux::permissions;`.

## App state

`app.state` is `"foreground"` while the app is on screen and `"background"` while
it is not. A signal, so `{{ app.state }}` and an `effect` that reads it follow it.
Nothing to import; a file with an `app` of its own keeps it.

```rux
let slow = computed(() => app.state == "background");
```

- **When it is `"background"`.** Android: the activity stopped (Home, another
  app, the screen off). Web: the tab is hidden (`document.visibilityState`).
  Desktop: every window is minimized; a window that another covers still counts
  as in front, since it is drawn.
- **The app's Rust reads the same value**, from any thread: `rux::app::state()`
  gives the same two words, and `rux::app::on_change(|state| ...)` runs a
  closure on each change (on the UI thread, so hand real work on). A poll in
  the app's Rust can slow down when nobody is looking.
- **It is `"foreground"` from the start**, and saying the same thing twice
  changes nothing.
- Leaving the front does not stop the app's Rust. What keeps work going once the
  app is gone from the screen is [background work](#background-work).

## Network

`network.online` is `true` while the device has a network connection. A signal,
so `{{ network.online }}` and an `effect` that reads it follow it. Nothing to
import; a file with a `network` of its own keeps it, and a script mentions
`network.` once to read it in markup.

```rux
<text r-if="!network.online">You are offline</text>
let busy = computed(() => !network.online);
```

- **A link, not a server.** It means a default network exists (Android's
  connectivity callback, a browser's `online` and `offline` events). A captive
  portal or a dead upstream still reads online, so use it to show "offline" and
  pause calls that would only fail, and still handle a failed request.
- **The desktop cannot say** and reports `true`. It is `true` from the start,
  and saying the same thing twice changes nothing.
- **The app's Rust reads it too**: `rux::network::online()` and
  `rux::network::on_change(|online| ...)` (on whichever thread the platform
  reports, so hand real work on).
- **Android** needs `ACCESS_NETWORK_STATE`, a permission with no prompt, which
  a build adds beside `INTERNET` (a dev build, or `[permissions] network =
  true`, or an app that names an address). An app that never has `INTERNET`
  cannot be online anyway.

## Notifications

A local notification, posted by the app: a new job arrived, a timer ran out.
It belongs to a **channel**, which `rux.toml` declares, and it needs the
notification permission declared and allowed.

```toml
[permissions.notifications]
why = "Tells you when a new job arrives"

[channels.jobs]
name = "New jobs"          # what the person reads in the system settings
importance = "high"        # high: sound, pops up; default: sound; low: silent; min: silent, collapsed
```

```rux
notifications.post({ id: "job-41", channel: "jobs", title: "New job", text: "Kololo to Ntinda", route: "/jobs/41" });
notifications.cancel("job-41");
notifications.cancelAll();
```

- **`id` names the notification.** Posting again with the same `id` replaces the
  one on screen instead of adding another; `cancel(id)` takes it away, shown or
  not. `title` and `channel` are required; `text` and `route` are optional.
- **A tap opens the app on `route`**, as a link to that route would: navigated
  to when the app is running, the first page when it was not. Without a `route`
  it brings the app forward where it was.
- **The call is checked in this order.** The channel is declared, else
  `undeclared` (the message lists the declared ones and the table to add).
  `[permissions.notifications]` is declared, else `undeclared`. The person has
  allowed notifications, else `permission`: ask first with
  `permissions.request("notifications")`, from a tap. A wrong or unknown option
  throws `option`. A platform that cannot show them throws `unsupported`.
- **A channel is the person's to tune.** The system settings list each channel
  by its `name`, and the person can silence or switch off one without the
  others, which is why "New jobs" and "On shift" are two. Android keeps their
  choice: changing `importance` in `rux.toml` later does not move a channel
  that already exists on a phone, so pick it before the first release or give
  the channel a new id.
- **The app's Rust posts the same way**, from any thread and with no page on
  screen: `rux::notifications::post(Notice::new("job-41", "jobs", "New job")
  .text("Kololo to Ntinda").route("/jobs/41"))?`, and `cancel(id)`,
  `cancel_all()`. The same checks apply.
- **Targets.** Android, the web and Windows. macOS and Linux throw
  `unsupported`. On the web a notification is the browser's own
  (`new Notification`, the `id` as its tag): ask with
  `permissions.request("notifications")` from a tap first, a tap on it focuses
  the page and opens `route`, and a phone's browser that wants a service worker
  for it throws `unsupported`. On Windows it is a toast headed with the app's
  `[app] name`; a tap restores the window and opens `route` while the app runs,
  and does nothing once it has quit. A `low` or `min` channel's toast is silent.
- **Not built yet:** a notification's own icon (it uses the app's launcher
  icon), sound or vibration choices beyond the channel's `importance`, action
  buttons, and push from a server.

## Background work

What lets the app's Rust go on running while the app is not on screen: a rider
"on shift" keeps getting new jobs, and the app's own thread posts a
[notification](#notifications) when one comes. On Android it is a **foreground
service**, which Android shows as a permanent notification the person can see and
tap.

```toml
[permissions.notifications]
why = "Tells you when a new job arrives"

[channels.shift]
name = "On shift"
importance = "low"          # it stays up, so keep it quiet

[background]
types = ["location"]        # what the service is for; Android refuses one that does not say
keep-awake = true           # optional: hold the processor awake with the screen off
```

```rux
background.start({ channel: "shift", title: "On shift", text: "Looking for jobs", route: "/board" });
background.stop();
{{ background.active }}     // a signal: true while the service runs
```

- **`start` is checked in this order.** `[background]` is declared, else
  `undeclared`. The channel is declared, else `undeclared`.
  `[permissions.notifications]` is declared, else `undeclared`. Then on Android:
  notifications are allowed, else `permission`; and for a `location`, `camera`
  or `microphone` type, that permission is allowed too, else `permission`
  (Android 14 refuses the service otherwise). Starting while it runs updates the
  notification.
- **Android 12 and later start a service only while the app is in front**, so
  call `start` from a tap. From the back it throws `background`.
- **`types`** are `location`, `dataSync`, `mediaPlayback`, `connectedDevice`,
  `remoteMessaging`, `camera`, `microphone` and `health`. The type a service
  declares is the type it is held to: Android 15 ends a `dataSync` service after
  six hours in a day (`background.active` then turns `false`), a `location` one
  has no such limit.
- **Back goes to the back.** While the service runs, Back at the root sends the
  app to the back, as Home does, instead of closing it, so the screen and the
  service stay one process. The notification's tap opens the app on its `route`.
- **The service ends with the process, and so does the shift.** Swiping the app
  away from Recents stops it. So does a launch that finds the app's screen gone
  while the service lived on (Android took the activity back, or `close()` was
  called on shift): this process cannot draw a second screen, so it ends, and
  Android starts the app again in a fresh one with the intent it was opened
  with (a tapped notification's route survives). **After a restart
  `background.active` is `false`: keep "on shift" in the app's own saved state
  (`settings`) and call `start` again when the app opens.**
- **`{{ background.active }}` in markup needs the page's script to mention
  `background` once** (a call is enough), as the name is linked from the
  script; or write `use native::rux::background;`. A file with a `background` of
  its own (a `prop background`, a `let background`) keeps it.
- **`rux check` reads the calls.** A literal `channel:` in `notifications.post`
  or `background.start` that `rux.toml` does not declare, a `Notice::new` in the
  app's Rust with such a channel, and a `background.start` with no `[background]`
  are warned about, naming the table to add. A channel built from pieces is not
  read, and the runtime still throws `undeclared` for it.
- **The app's Rust** has the same calls: `rux::background::start(Options::new(
  "shift", "On shift").text("Looking for jobs").route("/board"))?`, `stop()`,
  `active()` and `on_change(|active| ...)`. Poll on your own thread while
  `active()`.
- **Targets.** Android is built. On the desktop `start` and `stop` succeed and
  `active` follows them: the process runs anyway, and closing the main window
  still quits. On the web they throw `unsupported`.

## Location

Where the device is: one fix, or a watch that keeps reporting. It needs
`[permissions.location]` in `rux.toml` and the person's consent
(`permissions.request("location")`, from a tap).

```rux
let fix = await location.current({ accuracy: "high", timeoutMs: 10000 });
// fix: { lat, lng, accuracyM, at, isMock }   (at: milliseconds since the epoch)

location.watch({ intervalMs: 15000, distanceM: 0, accuracy: "high" });
location.stop();
{{ location.position?.lat }}    // a signal: the newest fix, `none` before one
{{ location.watching }}         // a signal: true while a watch runs
```

- **`current`** gives one fix. Options: `accuracy` (`"high"`, GPS, the default, or
  `"balanced"`, cell and Wi-Fi) and `timeoutMs` (30 000). **`watch`** takes
  `accuracy`, `intervalMs` (the shortest wait between fixes, 5 000) and
  `distanceM` (the shortest move between them, 0). Calling it again replaces
  the watch. `stop` ends it, and stopping what is not running is not an error.
- **Errors, by `kind`.** `undeclared` (no `[permissions.location]`),
  `permission` (not allowed: ask first), `disabled` (location is switched off
  in the system; open its settings), `timeout`, `option` (a wrong or unknown
  option) and `unsupported` (the desktop has no location yet).
- **An approximate-only grant gives `balanced` fixes**, whatever `accuracy`
  asked for, and `accuracyM` says how coarse they are.
- **A watch ends with the app, unless a service keeps the process.** Android
  throttles a background app's location, so a rider who is "on shift" starts a
  [`background`](#background-work) service of type `location` (with
  `[permissions.location] background = true`) beside the watch.
- **The app's Rust hears every fix, with no page on screen**:
  `rux::location::on_fix(|fix| ...)` runs per fix on the thread that delivers
  it (keep it short; hand a request to your own thread), `watch(Options::new()
  .interval_ms(15_000))?`, `stop()`, `position()`, `watching()` and `current(
  Options::new()).await?` are the same calls. Script reads `location.position`,
  which holds only the newest.
- **`{{ location.position }}` in markup needs the page's script to mention
  `location.` once** (a call is enough), as `background` does. A file with a
  `location` of its own (a `prop location`, a `let location`) keeps it.
- **Targets.** Android uses the platform's own `LocationManager`, not Google's
  fused provider (no Play Services; a little more battery). The web uses
  `navigator.geolocation`: the browser asks the person itself, takes no
  `intervalMs` or `distanceM`, and reports `isMock` as `false`. The desktop
  throws `unsupported`.
- **`location.enabled()`** says whether the system's location switch is on, so
  an app can say "turn location on" before a `disabled` error, and
  `permissions.openLocationSettings()` opens the page that turns it on. Android
  reads the switch; the web and the desktop cannot and answer `true`. The app's
  Rust has `rux::location::enabled()` and `rux::permissions::open_location_settings()`.
- **Not built yet:** the battery optimisation exemption (only its page,
  `permissions.openBatterySettings()`), Google's fused provider, and a desktop
  backend.

## Links and other apps

Hands the person over to another app: the browser, the dialer, the messaging
app, a maps app, the share sheet. Nothing here needs a permission: the other
app opens in front, and what happens next (a call, a message) is the person's
to confirm.

```rux
links.open("https://example.com/track/42");           // a URL, in the app that handles it
links.dial("+256 700 000 000");                       // the dialer, number filled in, no call placed
links.sms("+256700000000", "Your parcel is here");    // the messaging app, text filled in
links.directions({ lat: 0.33, lng: 32.6, label: "Pickup, Kololo" });
links.share({ title: "Track your parcel", text: "https://track.example/42" });
if links.canOpen("tel:+256700000000") { ... }          // whether something would take it
```

- **Only some schemes open**: `https`, `http`, `tel`, `sms`, `mailto` and
  `geo`. Anything else (`file:`, `intent:`, `content:`, `javascript:`, a
  custom scheme) throws `scheme`, because a link that came from a server must
  never reach an arbitrary intent. A URL needs its scheme written out
  (`https://example.com`, not `example.com`) and holds no line breaks.
- **`dial`, `sms` and `directions` build their own URL**, so a number or a
  label is escaped, not trusted. A number is digits with an optional leading
  `+`; spaces, dashes, dots and brackets are dropped. Anything else throws
  `option`. WhatsApp is `links.open("https://wa.me/256700000000?text=Hi")`:
  it has no call of its own.
- **`directions` starts turn-by-turn where it can.** Android: Google Maps'
  navigation when it is installed, else a pin in whichever maps app the person
  has (`geo:`), else the Google Maps web page. A desktop and a browser open the
  web page. `lat` is -90 to 90 and `lng` -180 to 180, else `option`.
- **`share`** needs a `text` (and takes an optional `title`). A desktop has no
  share sheet and throws `unsupported`; a browser uses `navigator.share` where
  it has one.
- **`canOpen(url)`** says whether something on this device would handle a URL,
  so a button can be hidden. On Android it reads what the manifest's
  `<queries>` allow (a browser, a dialer, messaging, mail and maps are listed
  for you). A desktop and a browser cannot ask what is registered and answer
  `true`; the open itself throws `notfound` where nothing handles it.
- **Errors, by `kind`.** `scheme`, `option`, `notfound` (nothing on this
  device handles it), `gesture` (a browser opens another page only from a tap:
  call it in a tap handler, before any `await`) and `unsupported`.
- **The app's Rust** has the same calls: `rux::links::open`, `dial`, `sms`,
  `directions(Directions::new(lat, lng).label("..."))`, `share(Share { title,
  text })` and `can_open`, from any thread. Android 10 and later refuse to start
  an activity from an app that is not in front, so a call from a background
  thread while the app is away shows nothing: post a notification with a route
  instead.
- **`rux check` reads the literals.** A `links.open("file:///x")`, or a
  `links.dial("call me")`, is warned about before the app runs. A URL built at
  run time is not read, and the call still throws.
- **Mention `links.` once in the page's script to call it**, as `background` does; a file with a `links` of its own keeps it.
- **Not built:** choosing which maps app, opening a file or a picked document
  in another app, placing the call itself (`CALL_PHONE`), and contacts.

## Talking to the outside

| Call | Does |
|---|---|
| `print(x)`, `debug(x)` | Printf-debugging. Reaches the **dev overlay**, not just stderr, because nobody running a GUI is watching stderr: a badge in the bottom right corner with the last line, which a tap opens into the full list. A print never brings back a panel dismissed for warnings |
| `module.name(…)` | A native function, from `use native::module;`. See [Native code](#native-code) |
| `emit("name")`, `emit("name", payload)` | A component telling its caller something happened |
| `navigate(path)`, `replace(path)` | Router. `replace` is the only way to redirect: `navigate` leaves the redirecting page in the history, so Back returns to it and redirects again |
| `back()`, `forward()` | Walk the history |
| `pathFor("route")`, `pathFor("route", { id: x })` | Build a path from a named route |

**`log` is a logarithm**, not a logging function: `log(2)` returns `0.301`
(base 10), `log(x, base)` takes the base, and `Math.log` is the natural one.
Use `print`.

`emit`, `navigate` and the history verbs record an intent rather than acting
immediately. What they mean belongs to the runtime, and they are applied once the
handler and everything it set off have finished, so a handler that navigates and
then writes a signal does not render the old route with the new state in it.

## Reading the tree

**`query(selector)`** returns the elements matching a CSS selector, in document
order. It takes the same selectors the stylesheet takes, because it is the
stylesheet's own matcher: tags, ids, classes, `role`, and the `>`, `+` and `~`
combinators.

```rux
fn count() {
  report = query(".card").length + " cards";
}
```

**It works in a handler and nowhere else.** In a `{{ }}` binding, a `:style` or
an `r-if` it raises and the overlay says why. A binding that read the tree would
have to invalidate whenever layout changed, and invalidating it rebuilds and
relayouts, which never settles. Every real use of it is handler-shaped.

**It matches the tree, not the template.** A `<view r-if="open">` that is closed
is not there to be found. **A selector that does not parse is an error**, not an
empty list, so a typo cannot look like "nothing matched".

Each result carries:

| Property | Notes |
|---|---|
| `tag`, `id`, `classes` | `id` is absent rather than empty when there is none |
| `x`, `y`, `width`, `height` | The laid-out box, in absolute window pixels |
| `scrollLeft`, `scrollTop` | How far a box that scrolls is scrolled from its start, in logical pixels. `0` on a box that does not scroll |
| `scrollWidth`, `scrollHeight` | The size of what a scroller holds, which the offsets can reach to `scrollWidth - clientWidth`. A box that does not scroll: its own size |
| `clientWidth`, `clientHeight` | The visible part of a scroller: its own box, without the bars |

**Geometry is one frame stale**, exactly as `getBoundingClientRect` is in a
browser: a handler runs before the next layout, so it reads what the last one
produced. It is **absent rather than zero** when there is no frame to read, which
covers both a node hidden by `r-show="false"` and a document that has not been
laid out at all. Under `rux check` it is always absent, since checking runs with
no window and no GPU on purpose.

```rux
let card = query(".card")[0];
report = card.width ?? "not laid out yet";
```

**A scroller's position is read the same way, and one frame stale.**
`scrollLeft` and `scrollTop` are where the box was scrolled to in the frame on
screen, so a handler that calls `scrollTo` and reads `scrollLeft` straight after
sees the old one.

**`@scroll` and `@scrollend` hear a scroller.** `@scroll` runs at most once a
frame while the offset moves, from a wheel, a drag, a fling, a snap glide or
`scrollTo`; `@scrollend` runs once, after it has been still for 100 ms with
nothing coasting or gliding. `@scroll` also runs once when the scroller first
appears (with whatever offset it already has) and again whenever its box changes
size, without a `@scrollend` after either, so a handler can work out which rows
are in view without asking for the size. The handler's `event` is a
`ScrollEvent`: `scrollLeft`, `scrollTop`, `maxLeft`, `maxTop`, and the box's
`clientWidth` and `clientHeight`.

```rux
<view class="row" @scroll="dot = round(event.scrollLeft / 220)">...</view>
```

## Acting on an element

None of these edits the tree, which is why they can exist at all. They move host
state, and the next build produces the tree it would have produced anyway.

| Call | Does |
|---|---|
| `el.tap()` | Presses the element as a finger would |
| `el.focus()` | Puts the caret in a text input |
| `blur()` | Drops focus entirely |
| `el.scrollIntoView()` | Scrolls the containing scroller until it is visible |
| `el.scrollTo(x, y)`, `el.scrollTo(x, y, { smooth: true })` | Scrolls this box to `x` and `y` from its start, clamped to what it can scroll; `smooth` glides there. On an element that does not scroll, the box it is in. Leaves a snap point alone: a carousel's card is `el.scrollTo(index * card.width, 0)` |
| `el.scrollBy(dx, dy)` | Scrolls this box by that many logical pixels, clamped to what it can scroll; an element that does not scroll hands it to the box it is in |
| `el.setSelectionRange(start, end)` | Selects characters `start` to `end` of a text field, the caret at `end`, and gives it focus |
| `el.insertText(text)` | Replaces a text field's selection with `text` as typing would: one undo step, `@input` after it, the caret after the text |
| `el.clearHistory()` | Forgets a text field's undo and redo; its text and focus stay as they are |
| `el.play()`, `el.pause()` | Starts or pauses an `<audio>` or `<video>` |

**Where a text's characters are** is read, not acted on, from the frame on
screen, as `el.x` is (so before the first frame and for a hidden element they
read `0`, `[]` and a caret at `0, 0`, and not `none`). It is how an editor drawn from absolutely placed `<text>` rows puts a
caret, a selection and a squiggle on the right characters, and how a tap
becomes a position in the line:

| Call | Answers |
|---|---|
| `el.indexAt(x, y)` | The character boundary nearest the point `x`, `y`, measured from the element's top-left corner: a point past the end of a row gives the row's end, one past the last row the last row's, one before the start `0` |
| `el.rectsOf(start, end)` | `[{ x, y, width, height }]` covering characters `start` to `end`, one rect for each row they touch (wrapped rows included), from the element's top-left corner |
| `el.caretAt(index)` | `{ x, y, height }`: where a caret before character `index` stands |

Indexes count characters, as strings and `el.selection` do. The numbers follow
the text as drawn, so a tab, a wide character, a ligature or a proportional font
is measured, not guessed from a character width. They also measure text: put it
in a `<text>` and read `rectsOf(0, n)`. A text aligned `center` or `right` is
measured as if left-aligned; an element with no text of its own (a `<view>`)
fails with a message saying so.

**A text field's selection** is `el.selection`, `{ start, end, caret }` in
characters, as strings index, the caret at one end of it. It is where the
selection is while the field has focus and where it was left after, so a button
beside the field reads it although tapping the button moved focus away. A field
that has not had focus, and anything that is not a text field, has `none`.
`focus()` on a text field puts that selection back; a field never focused gets
its caret at the end. `@select` on the field runs each time the caret or the
selection comes to a new place, with `event.start`, `event.end`, `event.caret`
and `event.value`.

```rux
fn complete(name: string) {
  let q = query("#query")[0];
  let s = q.selection;
  if s != none {
    q.setSelectionRange(wordStart(text, s.caret), s.caret);
    q.insertText(name);
  }
}
```

`insertText` replaces where the field's selection is, or was left; a
`setSelectionRange` earlier in the same handler sets what it replaces.

**`el.tap()` is the whole gesture, not a way to call the handler.** It presses the
centre of the element through the same dispatch a real pointer goes through, so
it runs the `@tap` handler, follows a `to=` link, toggles a checkbox or radio,
opens a `type="select"` dropdown, moves keyboard focus and puts the caret in a
text input. It cannot drift from a real press because it is one.

Two consequences follow from that and are worth stating:

- **It hit-tests.** The topmost element at that point wins, so tapping something
  covered by an open dropdown taps the dropdown, as a finger would. A box with
  no `@tap` counts too: a tap on a button under a backdrop is the backdrop's,
  and runs the `@tap` of the backdrop or its nearest ancestor that has one.
- **An element with no box cannot be tapped**, and says so.

A tap runs a handler that can tap again; the chain is cut off after eight rounds,
the same bound as an `emit` chain, so a button that taps itself stops rather than
hanging the window.

**`focus()` is not a tap.** It only puts the caret in a text input: no handler,
no link, no toggle. Only a text input can take focus, because focus is keyed by
`r-model`, and asking anything else says so rather than half-focusing.

`blur()` is free-standing rather than a method, because there is only one focused
element; asking a particular one to blur would either do nothing or take focus
from something else.

## Errors

Every event handler is **compiled when the document loads**, so a syntax error in
a `@tap` is reported rather than waiting to be discovered by whoever taps it.
Handlers in branches that are not currently rendered are checked too, since a
false `r-if` is where a broken handler hides longest. `rux check` goes on to
check a handler's names and types against the script (see [Type
annotations](#type-annotations)).

**A syntax error is Rux's own.** Every script, binding and handler is read by
Rux's parser, so what is wrong is said in this language's words, at the line and
column where it goes wrong: ``expecting `;` to end this statement, found `let` ``.

A failing expression is **reported, not swallowed**. It reaches the dev overlay
and `rux check`: a missing property, an undefined variable, a missing function
and a reserved word all say what they mean in this language's vocabulary.

`print` output is kept apart from warnings. A leftover `print` is not something
wrong with the document and must not fail a build.

An error raised on purpose is `throw`, and one handled is `try`/`catch`; see
[Errors: `try`, `catch`, `throw`](#errors-try-catch-throw).

## Deliberately absent

- **Tree mutation.** No setting a property, no adding or removing children. A
  state change regenerates the affected tree from the template, so any such edit
  would be overwritten by the next patch, reconcile or rebuild, silently, at a
  moment decided by an unrelated handler. The tree is a function of state, and
  state is how it changes.
- **`setTimeout`.** Animation absorbs the cases behind it.
- **A free-floating repeating timer.** A callback on a period that nothing
  owns never lets the app idle again, which nobody notices on a desktop and
  which is the whole battery story on a phone. What Rux has instead is
  [`setInterval(ms) { … }`](#intervals): a block, owned by the component
  instance that started it and stopped when that instance goes.

## Security

- **Compiled app code has full trust**, as any compiled application does, and
  so does every file shipped in the app. Nothing marks a file as trusted:
  trust is what an app's own files have when nobody says otherwise.
- **A document that is not the app's own is sandboxed**, and whoever opens it
  says so. A file cannot mark itself trusted. The opener is the playground,
  `rux run --sandbox`, `rux check --sandbox`, `rux run https://host/app.rux`, `window.openRemote`,
  or Rust calling `Document::from_source_sandboxed`,
  `Document::load_sandboxed`, `rux_runtime::fetch::fetch_document` or
  `rux_runtime::set_default_sandbox`. **A fetched document** is always
  sandboxed, with no grants unless `--sandbox=a,b` names some: the files it names with `use` and `<style src>` are fetched from beside it
  (see "Remote views"), over `https` (plain
  `http` only for `localhost`, `127.0.0.1` and `[::1]`), at most the
  sandbox's `max_source_bytes` (1 MiB), within 10 seconds, and a redirect has
  to stay on the host it started on. It is shown as it came, with no hot
  reload, and its settings are kept apart, under `fetched.<host>`. The interpreter is the sandbox: a
  sandboxed document is always interpreted, since compiled code does not check
  what it spends.
- **What a sandbox limits.** Every limit is checked before the work it limits,
  and a document that passes one is stopped with a message that names the
  limit. In a `<boundary>` the message is `error.message`.

  | Limit | Default | What happens past it |
  |---|---|---|
  | `steps_per_run` | 5,000,000 | the run is stopped ("stopped after N steps") |
  | `max_text_bytes` | 16 MiB | the text is not built |
  | `max_items` | 1,000,000 | the list or map does not grow; `JSON.parse` fails |
  | `run_alloc_bytes` | 64 MiB | what one run newly builds, summed; the run is stopped |
  | `state_bytes` | 64 MiB | the run's changes are undone and reported |
  | `max_nodes` | 50,000 | rows of an `r-for` past it are left out, with a warning |
  | `max_source_bytes` | 1 MiB | a file is refused before it is parsed |
  | `max_nesting` | 64 | brackets, blocks, elements, prefix operators and JSON nest no deeper |

  A run that only copies (`s += "x"` in a loop) is charged for what it adds,
  not for the copy, but a big copy costs steps.
- **No native module unless granted.** A sandbox grants by the name script
  uses: `clipboard`, `settings`, `window`, `permissions`, `app`,
  `notifications`, `background`, `location`, `links`, `secrets`, `network`,
  `files` (the file dialogs and sounds), `images` (an `<image>` from the
  network), `media` (an `<audio>` or `<video>` from the network, in a document
  shown inside a page), and `native::shop` for an app's own module. A grant can be
  narrower than a module: one function (`links.open`, `native::shop.search`),
  and for `links.open`, `images` and `media` one host (`links.open@example.com`,
  `images@cdn.example.com`: that host or a subdomain, for an `http(s)` address;
  repeat the grant for more hosts). A call a grant leaves out fails when it
  runs, naming what was granted; `rux check --sandbox=...` reports a function,
  or an address written out, that the grant leaves out, at the call. An
  address that is not written out, and a method on a resource, are left to the
  run. A document that uses
  one it was not granted is refused when it loads, at the line, and every
  native call asks again when it runs. `window` and `app` are in scope only
  when granted; markup that reads one ungranted gets the same sentence when
  it runs, naming the grant. The playground grants every built-in and no app module.
  `rux run --sandbox=clipboard,files` grants those two.
- **Native code is reached only through an import.** The playground and
  `rux check` have no native code, and a resource handle cannot be forged from
  script.
- **What it is not.** A sandbox is as strong as the Rust interpreter under it:
  it is no defence against a memory-safety bug there or against timing side
  channels. The terms are the document's own, also when a process holds
  several: a window of an app serves its own, and a window a sandboxed document
  opens is sandboxed under the same terms. The row limit counts rows, not every
  element. A host grant limits the address a document may name, not where that
  server sends the request next (an image host that redirects is followed) and
  not what the browser does with a link.
- **Platform permissions** are the app's, not the document's: `rux.toml`'s
  `[permissions]`, with a reason for each, and the manifest is written from it.

## If you know JavaScript

The things most likely to surprise, in the order they usually do:

1. **`int` and `float` are different types.** `/` always makes a `float`:
   `10 / 3` is `3.333…`, and `intDiv(10, 3)` is `3`.
2. **`'x'` holds one character**, and `'ab'` is a syntax error. Text is `"…"`.
3. **Arrays and records are values.** Assigning one copies it.
4. **`none`**, not `null` or `undefined`; there is no `undefined` distinct from `none`.
5. **`let` at the top level without `signal` cannot be written.** `const` is a local
   that cannot be assigned. `let` declares state only at the top level of `<script>`.
6. **No object shorthand or spread in a map**: `{ a: a }`, never `{ a }`. Spread works
   in an array.
7. **`.length` on arrays and strings only**, not on objects; a map has `keys(m)` and
   `values(m)`.
8. **`x++` is a statement**, so `let a = x++` is not a thing.
9. **`if` is an expression**, and there is no `?:`.
10. **A handler cannot `await`.** It calls an `async fn`, which does, and there is no
    `Promise` to `.then`.
11. **A closure copies the local variables it uses.** It writes a signal, not a local
    of the function around it.

## Editor and checking

The extension shows the checker's errors and warnings from this reference as
diagnostics on their lines, when a file is opened and saved. The types exist
only in the checker, so the editor does not work them out. It asks for them: `rux check --format json --types` prints an object instead of
the usual array, with the diagnostics beside two lists.

- `types`: every name read, field read, `let`, parameter and function call the
  checker gave a type, with its file, line, column, the type as written
  (`Task?`, or a function's signature), whether it may be `none`, and the
  fields a `.` after it may read.
- `guesses`: for each unannotated parameter, the type its calls hand it, when
  every call hands it something known.

The extension already runs `rux check` when a file is opened and saved, so it
asks for the table on the same run and keeps it per file. There is no language
server and no second process.

- **Hover** shows `name: Type` above what hover already said, and a function's
  signature on a call.
- **Completion** after `x.` offers the fields of `x`'s record. Choosing an
  optional field, or any field of a value that may be `none`, turns the `.` into
  `?.`, so the line written is one the checker accepts.
- **The quick-fix** on "`s` has no type" writes `: T` after the parameter, `T`
  being its guess. Checking never uses a guess (see [Functions](#functions));
  this only writes an annotation the author then reads.

Every answer is as old as the last save. Entries are matched by name and line,
not by exact position, so an edit moves them only as far as the lines moved,
and a name that is no longer on its line gets no type rather than a wrong one.
Only the file being checked has a table: a page checked through its app, or a
component a document uses, is answered when it is the file opened and saved.

An older `rux` refuses `--types` as an unknown option. The extension then asks
again without it, keeps the diagnostics, and stops asking for the session.
