+++
title = "Honored CSS"
description = "The authoritative list of properties the runtime interprets, plus selectors, pseudo-classes and transitions."
weight = 4
+++

<!-- GENERATED FROM docs/05-as-built.md BY site/sync-docs.sh. DO NOT EDIT HERE. -->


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
under Drag and drop in [Script](/reference/script/)), `:disabled` / `:enabled` (an
`<input>` or `<button>` with or without `disabled`; a plain box is neither, as in
CSS), `:valid` / `:invalid`, `:user-valid` / `:user-invalid` and `:required` /
`:optional` (an input's checks, under [Forms](/reference/#forms)), and `:enter-from` / `:leave-to`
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
