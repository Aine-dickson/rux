//! The outline, and go-to-definition.
//!
//! The outline is the one the VS Code extension's `symbols.js` draws, so the
//! two editors agree: the three sections, then every element carrying a `class`
//! or an `id` named as its selector would be (`view.row.spread`, `text#total`),
//! every rule in the sheet with `@media` owning its own, and the script's
//! declarations: `let`, `fn`, `prop`, `type` and `computed`, exported or not,
//! and the lifecycle blocks.

#![allow(deprecated)] // `DocumentSymbol::deprecated` is a field every literal must name.

use std::path::Path;

use lsp_types::{DocumentSymbol, Location, Range, SymbolKind, Url};

use super::context::{self, Section, Span};
use super::text::{word_at, LineIndex};

fn symbol(name: String, detail: Option<String>, kind: SymbolKind, range: Range, selection: Range) -> DocumentSymbol {
    DocumentSymbol {
        name,
        detail,
        kind,
        tags: None,
        deprecated: None,
        range,
        selection_range: selection,
        children: None,
    }
}

/// Every symbol in the document, nested.
pub fn outline(text: &str) -> Vec<DocumentSymbol> {
    let index = LineIndex::new(text);
    context::sections(text)
        .into_iter()
        .map(|span| {
            let range = index.range(text, span.open, span.close_end);
            let selection = index.range(text, span.open, span.body_start);
            let children = match span.section {
                Section::Template => template_symbols(text, &index, &span),
                Section::Style => style_symbols(text, &index, span.body_start, span.body_end),
                Section::Script => script_symbols(text, &index, &span),
            };
            let mut s = symbol(span.section.tag().to_string(), None, SymbolKind::MODULE, range, selection);
            s.children = Some(children);
            s
        })
        .collect()
}

/// Elements with a class or id, nested under the nearest such ancestor.
fn template_symbols(text: &str, index: &LineIndex, span: &Span) -> Vec<DocumentSymbol> {
    struct Open {
        tag: String,
        symbol: Option<DocumentSymbol>,
        start: usize,
        children: Vec<DocumentSymbol>,
    }
    let mut stack: Vec<Open> = Vec::new();
    let mut top: Vec<DocumentSymbol> = Vec::new();
    let body = span.body_start..span.body_end;

    // Close the innermost open element at `end`, handing its symbol (or, when
    // it has none, its children) to whoever encloses it.
    fn close(stack: &mut Vec<Open>, top: &mut Vec<DocumentSymbol>, text: &str, index: &LineIndex, end: usize) {
        let Some(open) = stack.pop() else { return };
        let produced = match open.symbol {
            Some(mut s) => {
                s.range = index.range(text, open.start, end);
                if !open.children.is_empty() {
                    s.children = Some(open.children);
                }
                vec![s]
            }
            None => open.children,
        };
        match stack.last_mut() {
            Some(parent) => parent.children.extend(produced),
            None => top.extend(produced),
        }
    }

    let mut i = body.start;
    while i < body.end {
        let Some(rel) = text[i..body.end].find('<') else { break };
        let lt = i + rel;
        if text[lt..].starts_with("<!--") {
            i = text[lt..].find("-->").map_or(body.end, |e| lt + e + 3);
            continue;
        }
        let closing = text[lt + 1..].starts_with('/');
        let name_start = lt + 1 + usize::from(closing);
        let name_end = text[name_start..]
            .char_indices()
            .find(|(_, c)| !(c.is_alphanumeric() || *c == '-' || *c == '_'))
            .map_or(body.end, |(n, _)| name_start + n);
        let name = &text[name_start..name_end];
        let Some(end) = context::tag_end(text, name_end).filter(|e| *e <= body.end) else { break };
        if name.is_empty() {
            i = lt + 1;
            continue;
        }
        if closing {
            if let Some(at) = stack.iter().rposition(|o| o.tag == name) {
                while stack.len() > at {
                    close(&mut stack, &mut top, text, index, end);
                }
            }
        } else {
            let attrs = &text[name_end..end];
            let mut label = name.to_string();
            if let Some(id) = attr_value(attrs, "id") {
                label.push('#');
                label.push_str(id.trim());
            }
            if let Some(classes) = attr_value(attrs, "class") {
                for c in classes.split_whitespace() {
                    label.push('.');
                    label.push_str(c);
                }
            }
            let symbol = (label != name).then(|| {
                let selection = index.range(text, name_start, name_end);
                symbol(label, None, SymbolKind::OBJECT, index.range(text, lt, end), selection)
            });
            let self_closing = text[..end].ends_with("/>") || rux_parser::is_void(name);
            stack.push(Open { tag: name.to_string(), symbol, start: lt, children: Vec::new() });
            if self_closing {
                close(&mut stack, &mut top, text, index, end);
            }
        }
        i = end;
    }
    while !stack.is_empty() {
        close(&mut stack, &mut top, text, index, body.end);
    }
    top
}

/// The unbound value of `name="…"` among `attrs`. `:class` is an expression,
/// not a list of names, so it is not read as one.
fn attr_value<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(rel) = attrs[from..].find(name) {
        let at = from + rel;
        let prev = attrs[..at].chars().next_back();
        let rest = attrs[at + name.len()..].trim_start();
        if prev.is_some_and(char::is_whitespace) {
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim_start();
                let quote = rest.chars().next().filter(|q| *q == '"' || *q == '\'')?;
                let inner = &rest[1..];
                return inner.find(quote).map(|end| &inner[..end]);
            }
        }
        from = at + name.len();
    }
    None
}

/// Rules, with `@media` (and any other at-rule with a block) owning its own.
fn style_symbols(text: &str, index: &LineIndex, start: usize, end: usize) -> Vec<DocumentSymbol> {
    let mut out = Vec::new();
    let mut i = start;
    let mut prelude_start = start;
    while i < end {
        let rest = &text[i..end];
        if rest.starts_with("/*") {
            i = rest.find("*/").map_or(end, |e| i + e + 2);
            prelude_start = i;
            continue;
        }
        let c = rest.chars().next().unwrap();
        match c {
            '{' => {
                let close = matching_brace(text, i, end);
                let raw = &text[prelude_start..i];
                let lead = raw.len() - raw.trim_start().len();
                let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                let from = prelude_start + lead;
                if !name.is_empty() {
                    let range = index.range(text, from, close);
                    let selection = index.range(text, from, from + raw.trim().len());
                    let mut s = symbol(
                        name.clone(),
                        None,
                        if name.starts_with('@') { SymbolKind::NAMESPACE } else { SymbolKind::CLASS },
                        range,
                        selection,
                    );
                    if name.starts_with('@') {
                        let inner = style_symbols(text, index, i + 1, close.saturating_sub(1).max(i + 1));
                        if !inner.is_empty() {
                            s.children = Some(inner);
                        }
                    }
                    out.push(s);
                }
                i = close;
                prelude_start = i;
            }
            ';' | '}' => {
                i += 1;
                prelude_start = i;
            }
            _ => i += c.len_utf8(),
        }
    }
    out
}

/// The offset just past the `}` matching the `{` at `open`, or `end`.
fn matching_brace(text: &str, open: usize, end: usize) -> usize {
    let mut depth = 0usize;
    for (i, c) in text[open..end].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return open + i + 1;
                }
            }
            _ => {}
        }
    }
    end
}

/// Top-level declarations in the script, one per line that starts with one.
fn script_symbols(text: &str, index: &LineIndex, span: &Span) -> Vec<DocumentSymbol> {
    let mut out = Vec::new();
    let mut at = span.body_start;
    for line in text[span.body_start..span.body_end].split_inclusive('\n') {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let line_end = at + line.trim_end().len();
        // `export` shares a declaration with the files that import this one,
        // and `async` marks a function that may wait. Neither changes what is
        // declared, so both are read past to the keyword that does.
        let mut decl = trimmed;
        for modifier in ["export ", "async "] {
            if let Some(rest) = decl.strip_prefix(modifier) {
                decl = rest.trim_start();
            }
        }
        let line_start = at + indent;
        let decl_start = at + indent + (trimmed.len() - decl.len());
        let found = [
            ("let ", SymbolKind::VARIABLE),
            ("const ", SymbolKind::CONSTANT),
            ("computed ", SymbolKind::PROPERTY),
            ("prop ", SymbolKind::PROPERTY),
            ("type ", SymbolKind::STRUCT),
            ("fn ", SymbolKind::FUNCTION),
        ]
        .iter()
        .find_map(|(kw, kind)| {
            let rest = decl.strip_prefix(kw)?;
            let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            (!name.is_empty()).then(|| {
                let name_start = decl_start + kw.len();
                (name.clone(), *kind, name_start, name_start + name.len())
            })
        })
        .or_else(|| {
            ["mounted", "unmounted", "effect"].iter().find_map(|kw| {
                let rest = trimmed.strip_prefix(kw)?;
                rest.trim_start().starts_with('{').then(|| {
                    (kw.to_string(), SymbolKind::EVENT, line_start, line_start + kw.len())
                })
            })
        });
        if let Some((name, kind, s, e)) = found {
            // Only declarations at the top of the script: an indented `let`
            // inside a `fn` is a local, and listing locals buries the outline.
            if indent <= base_indent(text, span) {
                let range = index.range(text, line_start, line_end);
                out.push(symbol(name, None, kind, range, index.range(text, s, e)));
            }
        }
        at += line.len();
    }
    out
}

/// The indentation of the script's first non-blank line, taken as the top level.
fn base_indent(text: &str, span: &Span) -> usize {
    text[span.body_start..span.body_end]
        .lines()
        .find(|l| !l.trim().is_empty())
        .map_or(0, |l| l.len() - l.trim_start().len())
}

/// Where the name at `offset` is defined: the component file a `use` path or a
/// component tag refers to, resolved by the runtime's own rules
/// ([`rux_runtime::imports_of`]) under whatever source is in force, so an
/// import typed and not yet saved still resolves.
pub fn definition(text: &str, offset: usize, path: &Path) -> Option<Location> {
    let span = context::section_at(text, offset)?;
    let imports = context::imports(text);
    let tag = match span.section {
        Section::Script => imports
            .iter()
            .find(|(_, _, (s, e))| offset >= *s && offset <= *e)
            .map(|(t, _, _)| t.clone())?,
        Section::Template => {
            let (start, end) = word_at(text, offset)?;
            let before = &text[..start];
            if !(before.ends_with('<') || before.ends_with("</")) {
                return None;
            }
            context::component_named(&imports, &text[start..end])?.0.clone()
        }
        Section::Style => return None,
    };
    let file = rux_runtime::imports_of(path)?
        .into_iter()
        .find(|(t, _)| t.replace('_', "-") == tag)
        .map(|(_, p)| p)?;
    let uri = Url::from_file_path(std::fs::canonicalize(&file).unwrap_or(file)).ok()?;
    Some(Location::new(uri, Range::default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "<template>\n  <screen>\n    <view class=\"row spread\">\n      <text id=\"total\">1</text>\n      <image src=\"a.png\">\n      <text>plain</text>\n    </view>\n  </screen>\n</template>\n\n<style>\n  /* a comment { not a rule } */\n  .row { display: flex; }\n  @media (max-width: 600px) {\n    .row { display: block; }\n  }\n</style>\n\n<script>\n  use components::stat;\n  let count = signal(0);\n  computed double = count * 2;\n  fn bump() {\n    let local = 1;\n  }\n  mounted { bump(); }\n</script>\n";

    fn names(symbols: &[DocumentSymbol]) -> Vec<String> {
        symbols.iter().map(|s| s.name.clone()).collect()
    }

    #[test]
    fn outline_has_the_three_sections_and_their_contents() {
        let outline = outline(DOC);
        assert_eq!(names(&outline), ["template", "style", "script"]);

        let template = outline[0].children.as_ref().unwrap();
        assert_eq!(names(template), ["view.row.spread"]);
        assert_eq!(names(template[0].children.as_ref().unwrap()), ["text#total"]);

        let style = outline[1].children.as_ref().unwrap();
        assert_eq!(names(style), [".row", "@media (max-width: 600px)"]);
        assert_eq!(names(style[1].children.as_ref().unwrap()), [".row"]);

        let script = outline[2].children.as_ref().unwrap();
        assert_eq!(names(script), ["count", "double", "bump", "mounted"]);
    }

    /// The script as it is written today: typed props, exported state and
    /// functions, declared types, and `async fn`.
    #[test]
    fn script_outline_reads_exports_props_and_types() {
        let doc = "<template>\n  <view />\n</template>\n<script>\n  prop label: string;\n  prop step = 1;\n  export type Line = { name: string };\n  export let lines: Line[] = signal([]);\n  export fn total(): string {\n    let local = 1;\n  }\n  async fn pay() {\n  }\n</script>\n";
        let outline = outline(doc);
        let script = outline.iter().find(|s| s.name == "script").unwrap().children.as_ref().unwrap();
        assert_eq!(names(script), ["label", "step", "Line", "lines", "total", "pay"]);
        let total = &script[4];
        assert_eq!(total.kind, SymbolKind::FUNCTION);
        // The selection is the name itself, after `export fn `.
        let line = doc.lines().nth(total.selection_range.start.line as usize).unwrap();
        let s = total.selection_range.start.character as usize;
        let e = total.selection_range.end.character as usize;
        assert_eq!(&line[s..e], "total");
    }

    #[test]
    fn definition_opens_the_component_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/slots.rux");
        let text = std::fs::read_to_string(&path).unwrap();
        let (_, use_path, (s, _)) = context::imports(&text).into_iter().next().expect("slots.rux imports a component");
        let loc = definition(&text, s + 2, &path).expect("the use path resolves");
        let last = use_path.rsplit("::").next().unwrap();
        assert!(loc.uri.path().ends_with(&format!("{last}.rux")), "{}", loc.uri);

        // And from the tag it contributes.
        let tag = format!("<{}", last.replace('_', "-"));
        if let Some(at) = text.find(&tag) {
            let loc = definition(&text, at + 2, &path).expect("the tag resolves");
            assert!(loc.uri.path().ends_with(&format!("{last}.rux")));
        }
    }

    #[test]
    fn plain_elements_and_locals_are_left_out() {
        let outline = outline(DOC);
        let all = format!("{outline:?}");
        assert!(!all.contains("\"plain\""));
        assert!(!all.contains("\"local\""));
    }
}
