+++
title = "rux lsp"
description = "A language server over stdio: diagnostics as you type, completion, hover, an outline, folding, go to definition and formatting, for any editor."
weight = 6
+++

`rux lsp` is a language server. An editor starts it and talks to it over stdin
and stdout; you do not run it yourself.

```bash
rux lsp           # what an editor runs
rux lsp --stdio   # the same; accepted because most clients pass it
```

It is part of the `rux` binary rather than a separate install, so it is always
the same version as the `rux check`, `rux vocab` and `rux fmt` it is built from.

## What it does

- **Diagnostics as you type.** The server runs exactly what
  [`rux check`](@/tooling/check.md) runs, with the runtime reading the editor's
  open buffers in place of the files on disk. A page is checked through its
  app and a component with its callers, and an unsaved edit to one open file
  is seen by the others. It waits for typing to pause first.
- **Completion** from the vocabulary [`rux vocab`](@/tooling/vocab.md) prints:
  elements and the components this file imports, directives, each element's
  attributes and their closed value sets, honored CSS properties and their
  values, pseudo-classes, and script globals and members.
- **Hover** on all of those. A CSS property Rux does not honor says so.
- **An outline**: the three sections, elements with a class or id named as
  their selector would be, CSS rules with `@media` owning its own, and the
  script's declarations.
- **Folding** by structure: each element that spans lines, each CSS rule and
  script block, and each comment, however the file is indented.
- **Go to definition** on a `use` path and on the component tag it brings in,
  resolved by the runtime's own rules.
- **Formatting** by [`rux fmt`](@/tooling/fmt.md)'s rules at its default
  indent, so the editor and `rux fmt --check` agree.

## Components

An error inside a component this file imports is also drawn on the `use` line
that brings it in, with the component's file and line. Its warnings show when
the component itself is open.

## Setting it up

In VS Code, turn on `rux.languageServer.enable` in the
[extension](@/tooling/editor.md). In Neovim 0.11:

```lua
vim.filetype.add({ extension = { rux = "rux" } })
vim.lsp.config("rux", { cmd = { "rux", "lsp" }, filetypes = { "rux" }, root_markers = { ".git" } })
vim.lsp.enable("rux")
```

Any other editor that speaks the protocol needs the same two things: the
command `rux lsp`, and `.rux` files mapped to it.

## Not yet

Rename, find references, the types `rux check --types` works out, and
completion of the class names and signals a file declares.
