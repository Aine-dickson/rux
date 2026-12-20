+++
title = "rux fmt"
description = "Re-indent templates and scripts, give one-line nested tags lines of their own, format the CSS, and rewrite nothing else."
weight = 4
+++

```bash
rux fmt                        # every .rux under the current directory, in place
rux fmt app.rux                # or a named file or directory
rux fmt --check .              # change nothing; exit non-zero if a file would
rux fmt --indent 4 app.rux     # one indent level: spaces, or `tab` (default 2)
rux fmt --stdout app.rux       # write the result out instead of back
rux fmt -                      # read stdin, write stdout, which is what an editor uses
```

## What it changes, and what it leaves alone

`<template>` and `<script>` are **only re-indented**. Nothing on a line is
rewritten, wrapped or reordered.

The one thing added in the template is **line breaks between tags**. Nested
tags written on one line get lines of their own, so the tree has a shape to
indent:

```rux
<view class="row"><text>Total</text><text>{{ total }}</text></view>
```

becomes

```rux
<view class="row">
  <text>Total</text>
  <text>{{ total }}</text>
</view>
```

Only a line break is ever inserted, and only between tags: attributes,
expressions and words stay exactly as typed. Two things are left on their
line:

- **A `<text>` and everything in it**, because inside one the space between
  tags is part of the sentence.
- **An element holding only words, or nothing**, like `<button>Save</button>`
  or `<view class="gap"></view>`.

An opening tag that runs past 80 columns (counting its indent, a tab as four,
and stopping at its `>`), with more than one attribute, gets them one to a
line, the way Vue's formatter writes them:

```rux
<view
  class="field-reset"
  r-if="view.blanks.length > 1"
  @tap="studio.questionRemoveBlank(b.key)"
>
  <text class="field-reset-mark">remove</text>
</view>
```

Whatever followed the tag on its line stays right after the `>`, so a
`<text>`'s words do not move.

A tag you split over lines yourself is written the same way: one attribute
to a line, a level in from the tag, and its `>` or `/>` level with the tag.
It is never joined back onto one line, and a quoted value that runs over
lines is left as typed. Because the attributes take the tag's indent,
`rux fmt --indent tab` after a run with spaces moves them too.

The result is parsed and compared with the original before it is kept. If the
tree differs in anything but line numbers, or the file does not parse to begin
with, nothing is broken or wrapped.

That restraint is deliberate. A `@tap` handler is a script expression, and
rearranging someone's expressions is not a formatter's business. The cost of
being wrong there is silently changing what a program does, which is a much
worse failure than an ugly line.

`<style>` **is** formatted, because CSS has one obvious shape and no such
hazard. One space before `{`, long rules broken one declaration per line, short
ones of up to three declarations kept inline.

Line endings are preserved.

## One implementation

The VS Code extension used to carry its own re-indenter, a port of this one in
JavaScript. The two drifted within a week: the JavaScript copy inherited HTML's
list of tags that never nest, which has `img` but not Rux's `<image>`, so an
`<image src="…">` written without a self-closing slash over-indented everything
after it.

The extension now shells out to this binary. An editor that formats differently
from the project's own tool is worse than one that says it cannot find the tool.

## The shipped examples are not formatted to this

All of the examples in the repository differ from what `rux fmt` would write,
about half on indent width and half on CSS, which inlines short rules that the
examples write expanded.

Running the formatter over them is a real decision rather than an oversight:
the expanded form may read better when teaching. It has not been made.

Projects created by [`rux new`](@/tooling/new.md) *are* formatted to this, and
a test asserts it, so the first `rux fmt` in a new project changes nothing.
