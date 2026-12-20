//! Completion and hover, from the vocabulary `rux vocab` prints.
//!
//! Every name offered here comes from [`crate::vocab`] or from the runtime it
//! reads, never from a list kept in this file: the editor offering a property
//! the cascade would then warn about is the bug `rux vocab` exists to prevent,
//! and a language server with its own copy would bring it straight back.

use lsp_types::{
    CompletionItem, CompletionItemKind, Documentation, Hover, HoverContents, MarkupContent,
    MarkupKind, Range,
};

use super::context::{self, CssPlace, Section};
use super::text::{word_at, LineIndex};
use crate::vocab::{self, Entry};

fn item(e: &Entry, kind: CompletionItemKind, sort: &str) -> CompletionItem {
    CompletionItem {
        label: e.name.to_string(),
        kind: Some(kind),
        detail: Some(e.detail.to_string()),
        documentation: Some(markdown_doc(e.doc)),
        sort_text: Some(format!("{sort}{}", e.name)),
        ..CompletionItem::default()
    }
}

fn plain(name: &str, kind: CompletionItemKind, detail: Option<String>) -> CompletionItem {
    CompletionItem { label: name.to_string(), kind: Some(kind), detail, ..CompletionItem::default() }
}

fn markdown_doc(s: &str) -> Documentation {
    Documentation::MarkupContent(MarkupContent { kind: MarkupKind::Markdown, value: squash(s) })
}

/// The tables are written with `\` line continuations, which leave runs of
/// spaces inside the prose.
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn element_attributes(tag: &str) -> &'static [Entry] {
    vocab::ELEMENT_ATTRIBUTES.iter().find(|(t, _)| *t == tag).map_or(&[], |(_, a)| a)
}

fn attribute_values(tag: &str, attribute: &str) -> &'static [Entry] {
    vocab::ATTRIBUTE_VALUES
        .iter()
        .find(|(t, _)| *t == tag)
        .and_then(|(_, attrs)| attrs.iter().find(|(a, _)| *a == attribute))
        .map_or(&[], |(_, v)| v)
}

fn css_doc(name: &str) -> Option<&'static Entry> {
    vocab::CSS_PROPERTY_DOCS.iter().find(|e| e.name == name)
}

fn css_usage(name: &str) -> Option<&'static str> {
    vocab::CSS_PROPERTY_USAGE.iter().find(|(n, _)| *n == name).map(|(_, u)| *u)
}

/// What to offer at `offset`.
///
/// `components` is the tags this file's imports make writable in its
/// template. Not every `use` is one: `use stores::cart;` brings in a script
/// module and `use native::shop;` the app's Rust, and offering `<cart>` would
/// be offering a tag that renders nothing. The caller asks the runtime, which
/// knows which is which ([`components_of`](super::components_of)).
pub fn complete(text: &str, offset: usize, components: &[String]) -> Vec<CompletionItem> {
    let Some(span) = context::section_at(text, offset) else { return Vec::new() };
    match span.section {
        Section::Template => complete_template(text, span.body_start, offset, components),
        Section::Style => complete_style(text, span.body_start, offset),
        Section::Script => complete_script(text, offset),
    }
}

fn complete_template(text: &str, body_start: usize, offset: usize, components: &[String]) -> Vec<CompletionItem> {
    // `</` closes the innermost open tag, which is the only useful answer.
    if text[..offset].ends_with("</") {
        return context::unclosed_tag_at(text, body_start, offset.saturating_sub(2))
            .map(|tag| {
                vec![CompletionItem {
                    label: tag.clone(),
                    kind: Some(CompletionItemKind::PROPERTY),
                    insert_text: Some(format!("{tag}>")),
                    detail: Some("close the open tag".into()),
                    ..CompletionItem::default()
                }]
            })
            .unwrap_or_default();
    }
    let Some(open) = context::open_tag_at(text, offset) else { return Vec::new() };
    if open.on_name {
        let mut items: Vec<_> =
            vocab::ELEMENTS.iter().map(|e| item(e, CompletionItemKind::CLASS, "1")).collect();
        for (tag, path, _) in context::imports(text).into_iter().filter(|(t, _, _)| components.contains(t)) {
            items.push(CompletionItem {
                sort_text: Some(format!("0{tag}")),
                ..plain(&tag, CompletionItemKind::MODULE, Some(format!("component, from `use {path};`")))
            });
        }
        return items;
    }
    if let Some(attribute) = open.in_value_of {
        let attribute = attribute.trim_start_matches(':');
        return attribute_values(&open.tag, attribute)
            .iter()
            .map(|e| item(e, CompletionItemKind::ENUM_MEMBER, "0"))
            .collect();
    }
    let mut items: Vec<_> =
        vocab::DIRECTIVES.iter().map(|e| item(e, CompletionItemKind::KEYWORD, "0")).collect();
    items.extend(element_attributes(&open.tag).iter().map(|e| item(e, CompletionItemKind::PROPERTY, "1")));
    items.extend(vocab::GLOBAL_ATTRIBUTES.iter().map(|e| item(e, CompletionItemKind::PROPERTY, "2")));
    items
}

fn complete_style(text: &str, body_start: usize, offset: usize) -> Vec<CompletionItem> {
    match context::css_place(text, body_start, offset) {
        CssPlace::Property => rux_style::honored_properties()
            .iter()
            .map(|name| {
                let doc = css_doc(name);
                CompletionItem {
                    label: name.to_string(),
                    kind: Some(CompletionItemKind::PROPERTY),
                    detail: doc.map(|d| d.detail.to_string()),
                    documentation: doc.map(|d| markdown_doc(d.doc)),
                    ..CompletionItem::default()
                }
            })
            .collect(),
        CssPlace::Value(property) => {
            if property == "transition" || property == "transition-property" {
                let mut items: Vec<_> = rux_style::animatable_properties()
                    .into_iter()
                    .map(|p| plain(p, CompletionItemKind::PROPERTY, Some("animatable".into())))
                    .collect();
                items.extend(
                    vocab::EASINGS
                        .iter()
                        .map(|e| plain(e, CompletionItemKind::FUNCTION, Some("easing".into()))),
                );
                return items;
            }
            vocab::CSS_VALUES
                .iter()
                .find(|(p, _)| *p == property)
                .map(|(_, values)| {
                    values.iter().map(|v| plain(v, CompletionItemKind::VALUE, None)).collect()
                })
                .unwrap_or_default()
        }
        CssPlace::PseudoClass => {
            vocab::PSEUDO_CLASSES.iter().map(|e| item(e, CompletionItemKind::KEYWORD, "0")).collect()
        }
        CssPlace::Other => Vec::new(),
    }
}

fn complete_script(text: &str, offset: usize) -> Vec<CompletionItem> {
    let before = text[..offset].trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');
    if before.ends_with('.') {
        let mut items: Vec<_> = vocab::ELEMENT_PROPERTIES
            .iter()
            .map(|e| item(e, CompletionItemKind::FIELD, "0"))
            .collect();
        items.extend(vocab::ELEMENT_METHODS.iter().map(|e| item(e, CompletionItemKind::METHOD, "1")));
        items.extend(vocab::VALUE_METHODS.iter().map(|e| item(e, CompletionItemKind::METHOD, "2")));
        return items;
    }
    vocab::SCRIPT_GLOBALS.iter().map(|e| item(e, CompletionItemKind::FUNCTION, "0")).collect()
}

/// What to show for the word at `offset`. `components` is as for [`complete`].
pub fn hover(text: &str, offset: usize, components: &[String]) -> Option<Hover> {
    let span = context::section_at(text, offset)?;
    let (start, end) = word_at(text, offset)?;
    let word = &text[start..end];
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    let markdown = match span.section {
        Section::Template => hover_template(text, start, word, before, after, components)?,
        Section::Style => hover_style(text, span.body_start, start, word, before)?,
        Section::Script => hover_script(word, before)?,
    };
    let index = LineIndex::new(text);
    Some(Hover {
        contents: HoverContents::Markup(MarkupContent { kind: MarkupKind::Markdown, value: markdown }),
        range: Some(index.range(text, start, end)),
    })
}

fn entry_markdown(title: &str, e: &Entry) -> String {
    format!("**{title}**: {}\n\n{}", squash(e.detail), squash(e.doc))
}

fn hover_template(
    text: &str,
    start: usize,
    word: &str,
    before: Option<char>,
    after: Option<char>,
    components: &[String],
) -> Option<String> {
    // A tag name: `<view` or `</view`.
    if before == Some('<') || (before == Some('/') && text[..start].ends_with("</")) {
        if let Some(e) = vocab::ELEMENTS.iter().find(|e| e.name == word) {
            return Some(entry_markdown(&format!("<{word}>"), e));
        }
        let imports = context::imports(text);
        let (tag, path, _) = context::component_named(&imports, word)?;
        if !components.contains(tag) {
            return None;
        }
        return Some(format!("**<{word}>**: a component, from `use {path};`"));
    }
    let open = context::open_tag_at(text, start)?;
    // Inside a quoted value: a closed-set value.
    if let Some(attribute) = open.in_value_of.as_deref() {
        let e = attribute_values(&open.tag, attribute.trim_start_matches(':'))
            .iter()
            .find(|e| e.name == word)?;
        return Some(entry_markdown(&format!("{attribute}=\"{word}\""), e));
    }
    // An attribute name. `@tap` keeps its sigil in the table; `:class` is the
    // bound form of `class`, and is documented as that.
    if after != Some('=') && after.is_some_and(|c| !c.is_whitespace() && c != '>' && c != '/') {
        return None;
    }
    let event = before == Some('@');
    let bound = before == Some(':');
    let name = if event { format!("@{word}") } else { word.to_string() };
    let e = vocab::DIRECTIVES
        .iter()
        .chain(element_attributes(&open.tag))
        .chain(vocab::GLOBAL_ATTRIBUTES)
        .find(|e| e.name == name)?;
    let title = if bound { format!(":{name}") } else { name.clone() };
    let mut md = entry_markdown(&title, e);
    if bound {
        md.push_str(
            "\n\nBound: the value is an expression, re-evaluated when what it reads \
             changes, rather than literal text.",
        );
    }
    Some(md)
}

fn hover_style(
    text: &str,
    body_start: usize,
    start: usize,
    word: &str,
    before: Option<char>,
) -> Option<String> {
    if before == Some(':') {
        if let Some(e) = vocab::PSEUDO_CLASSES.iter().find(|e| e.name == word) {
            return Some(entry_markdown(&format!(":{word}"), e));
        }
    }
    // A property name is followed, perhaps after spaces, by `:`, and sits in a
    // declaration block.
    let rest = text[start + word.len()..].trim_start_matches([' ', '\t']);
    if !rest.starts_with(':') || context::css_place(text, body_start, start) != CssPlace::Property {
        return None;
    }
    let name = word.to_ascii_lowercase();
    if !rux_style::honored_properties().contains(&name.as_str()) {
        return Some(format!(
            "**{name}**: not honored by Rux. It parses, and the cascade ignores it and warns."
        ));
    }
    let mut md = match css_doc(&name) {
        Some(e) => entry_markdown(&name, e),
        None => format!("**{name}**: honored by Rux"),
    };
    if let Some(values) = vocab::CSS_VALUES.iter().find(|(p, _)| *p == name).map(|(_, v)| v) {
        md.push_str(&format!("\n\nValues: {}", values.iter().map(|v| format!("`{v}`")).collect::<Vec<_>>().join(", ")));
    }
    if let Some(usage) = css_usage(&name) {
        md.push_str(&format!("\n\n```css\n{usage}\n```"));
    }
    Some(md)
}

fn hover_script(word: &str, before: Option<char>) -> Option<String> {
    if before == Some('.') {
        let e = vocab::ELEMENT_PROPERTIES
            .iter()
            .chain(vocab::ELEMENT_METHODS)
            .chain(vocab::VALUE_METHODS)
            .find(|e| e.name == word)?;
        return Some(entry_markdown(&format!(".{word}"), e));
    }
    let e = vocab::SCRIPT_GLOBALS.iter().find(|e| e.name == word)?;
    Some(entry_markdown(word, e))
}

/// The range a completion replaces, so a client inserting `flex-direction`
/// over `flex-d` does not end up with `flex-flex-direction`.
pub fn completion_range(text: &str, offset: usize) -> Option<Range> {
    let start = text[..offset]
        .char_indices()
        .rev()
        // `@` too, so `@ta` becomes `@tap` rather than `@@tap`. Not `:`, which
        // is the bound form's prefix and is kept.
        .take_while(|(_, c)| c.is_alphanumeric() || matches!(c, '-' | '_' | '@'))
        .last()
        .map(|(i, _)| i)?;
    let index = LineIndex::new(text);
    Some(index.range(text, start, offset))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(items: &[CompletionItem]) -> Vec<&str> {
        items.iter().map(|i| i.label.as_str()).collect()
    }

    const HEAD: &str = "<template>\n  <screen>\n    ";

    /// What the runtime would say `use components::task_card;` contributes.
    fn comps() -> Vec<String> {
        vec!["task-card".to_string()]
    }

    /// A `use` that names a script module or the app's Rust is not a tag.
    #[test]
    fn modules_are_not_offered_as_tags() {
        let text = format!("{HEAD}<\n  </screen>\n</template>\n<script>\n  use stores::cart;\n  use components::task_card;\n</script>\n");
        let at = text.find("<\n").unwrap() + 1;
        let names: Vec<String> = complete(&text, at, &comps()).into_iter().map(|i| i.label).collect();
        assert!(names.iter().any(|n| n == "task-card"), "{names:?}");
        assert!(!names.iter().any(|n| n == "cart"), "{names:?}");
    }

    #[test]
    fn template_tag_names_include_imported_components() {
        let text = format!("{HEAD}<\n  </screen>\n</template>\n<script>\n  use components::task_card;\n</script>\n");
        let at = text.find("<\n").unwrap() + 1;
        let items = complete(&text, at, &comps());
        let names = labels(&items);
        assert!(names.contains(&"view") && names.contains(&"image"), "{names:?}");
        assert!(names.contains(&"task-card"), "{names:?}");
    }

    #[test]
    fn attributes_are_directives_then_the_element_s_own() {
        let text = format!("{HEAD}<input ");
        let names: Vec<String> = complete(&text, text.len(), &[]).into_iter().map(|i| i.label).collect();
        assert!(names.iter().any(|n| n == "r-model"), "{names:?}");
        assert!(names.iter().any(|n| n == "placeholder"), "{names:?}");
        assert!(names.iter().any(|n| n == "@tap"), "{names:?}");
        // `src` belongs to `<image>`, not `<input>`.
        assert!(!names.iter().any(|n| n == "src"), "{names:?}");
    }

    #[test]
    fn a_closed_value_set_is_offered_and_an_open_one_is_not() {
        let text = format!("{HEAD}<input type=\"");
        let names: Vec<String> = complete(&text, text.len(), &[]).into_iter().map(|i| i.label).collect();
        // Exactly the set the vocabulary declares, in its order.
        let declared: Vec<&str> = attribute_values("input", "type").iter().map(|e| e.name).collect();
        assert!(declared.contains(&"checkbox"), "{declared:?}");
        assert_eq!(names, declared);
        let text = format!("{HEAD}<input placeholder=\"");
        assert!(complete(&text, text.len(), &[]).is_empty());
    }

    #[test]
    fn closing_tag_completes_the_innermost_open_one() {
        let text = format!("{HEAD}<view>\n      <image src=\"a.png\">\n      </");
        let items = complete(&text, text.len(), &[]);
        assert_eq!(labels(&items), ["view"]);
    }

    #[test]
    fn style_offers_only_honored_properties() {
        let text = "<style>\n  .a { ";
        let names: Vec<String> = complete(text, text.len(), &[]).into_iter().map(|i| i.label).collect();
        assert!(names.iter().any(|n| n == "display"));
        for n in &names {
            assert!(rux_style::honored_properties().contains(&n.as_str()), "{n}");
        }
        assert!(!names.iter().any(|n| n == "float"));
    }

    #[test]
    fn style_values_and_pseudo_classes() {
        let text = "<style>\n  .a { position: ";
        let names: Vec<String> = complete(text, text.len(), &[]).into_iter().map(|i| i.label).collect();
        assert!(names.iter().any(|n| n == "sticky"), "{names:?}");
        let text = "<style>\n  .a { width: ";
        assert!(complete(text, text.len(), &[]).is_empty());
        let text = "<style>\n  .a { transition: ";
        let names: Vec<String> = complete(text, text.len(), &[]).into_iter().map(|i| i.label).collect();
        assert!(names.iter().any(|n| n == "opacity") && names.iter().any(|n| n == "ease-out"), "{names:?}");
        let text = "<style>\n  .a:";
        let names: Vec<String> = complete(text, text.len(), &[]).into_iter().map(|i| i.label).collect();
        assert!(names.iter().any(|n| n == "hover"), "{names:?}");
    }

    #[test]
    fn script_globals_and_members() {
        let text = "<script>\n  let n = sig";
        assert!(labels(&complete(text, text.len(), &[])).contains(&"signal"));
        let text = "<script>\n  let el = query(\"#a\")[0];\n  el.";
        let items = complete(text, text.len(), &[]);
        assert!(labels(&items).contains(&"scrollIntoView"));
        assert!(!labels(&items).contains(&"signal"));
    }

    fn hover_at(text: &str, needle: &str) -> Option<String> {
        let at = text.find(needle).unwrap() + 1;
        hover(text, at, &comps()).map(|h| match h.contents {
            HoverContents::Markup(m) => m.value,
            _ => unreachable!(),
        })
    }

    const DOC: &str = "<template>\n  <screen>\n    <input type=\"checkbox\" :class=\"c\" r-model=\"on\" @tap=\"go()\" />\n    <task-card />\n  </screen>\n</template>\n<style>\n  .a:hover { position: sticky; float: left; }\n</style>\n<script>\n  use components::task_card;\n  let on = signal(false);\n</script>\n";

    #[test]
    fn hover_covers_each_section() {
        assert!(hover_at(DOC, "input").unwrap().contains("<input>"));
        assert!(hover_at(DOC, "checkbox").unwrap().contains("tap-toggle"));
        assert!(hover_at(DOC, "class=").unwrap().starts_with("**:class**"));
        assert!(hover_at(DOC, "model").unwrap().contains("r-model"));
        assert!(hover_at(DOC, "tap=").unwrap().starts_with("**@tap**"));
        assert!(hover_at(DOC, "task-card").unwrap().contains("components::task_card"));
        assert!(hover_at(DOC, "hover").unwrap().starts_with("**:hover**"));
        assert!(hover_at(DOC, "position").unwrap().contains("sticky"));
        assert!(hover_at(DOC, "float").unwrap().contains("not honored"));
        assert!(hover_at(DOC, "signal").unwrap().contains("reactive state"));
        // A value that is not a name has nothing to say.
        assert_eq!(hover_at(DOC, "false"), None);
    }
}
