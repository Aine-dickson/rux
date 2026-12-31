+++
title = "Inputs"
description = "Text fields, textarea, select, checkbox and radio, and two-way binding with r-model."
weight = 7
+++

<!-- GENERATED FROM docs/05-as-built.md BY site/sync-docs.sh. DO NOT EDIT HERE. -->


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
[Selection & clipboard](/reference/selection/)).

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
