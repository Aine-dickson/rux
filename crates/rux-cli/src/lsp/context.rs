//! Where in a `.rux` file an offset is.
//!
//! The same scanning `editors/vscode/context.js` does, for the same reason: the
//! real parser wants a whole, valid document, and an editor is asked to be
//! useful about a half-typed one. Diagnostics come from the real loader; this is
//! only for deciding what completing or hovering here should offer, and it is
//! written to fail towards offering nothing rather than nonsense.

/// One of the three sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Template,
    Style,
    Script,
}

impl Section {
    pub const ALL: [Section; 3] = [Section::Template, Section::Style, Section::Script];

    pub fn tag(self) -> &'static str {
        match self {
            Section::Template => "template",
            Section::Style => "style",
            Section::Script => "script",
        }
    }
}

/// Where one section sits: `open..body_start` is the opening tag,
/// `body_start..body_end` its content, `body_end..close_end` the closing tag.
/// An unclosed section runs to the end of the text, with an empty closing span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub section: Section,
    pub open: usize,
    pub body_start: usize,
    pub body_end: usize,
    pub close_end: usize,
}

/// Every section in the text, in the order they appear.
pub fn sections(text: &str) -> Vec<Span> {
    let mut found = Vec::new();
    for section in Section::ALL {
        let tag = section.tag();
        let mut from = 0;
        while let Some(rel) = text[from..].find(&format!("<{tag}")) {
            let open = from + rel;
            let after = open + 1 + tag.len();
            // `<templates>` is not `<template>`, and `<style-x>` not `<style>`.
            match text[after..].chars().next() {
                Some(c) if c == '>' || c.is_whitespace() || c == '/' => {}
                _ => {
                    from = after;
                    continue;
                }
            }
            let Some(gt) = text[after..].find('>') else { break };
            let body_start = after + gt + 1;
            let close = format!("</{tag}>");
            let (body_end, close_end) = match text[body_start..].find(&close) {
                Some(rel) => (body_start + rel, body_start + rel + close.len()),
                None => (text.len(), text.len()),
            };
            found.push(Span { section, open, body_start, body_end, close_end });
            from = close_end.max(body_start);
            if from >= text.len() {
                break;
            }
        }
    }
    found.sort_by_key(|s| s.open);
    found
}

/// The section whose body holds `offset`, if any.
pub fn section_at(text: &str, offset: usize) -> Option<Span> {
    sections(text).into_iter().find(|s| offset >= s.body_start && offset <= s.body_end)
}

/// An unfinished opening tag around the cursor.
#[derive(Debug, PartialEq, Eq)]
pub struct OpenTag {
    /// The tag's name as written so far.
    pub tag: String,
    /// Byte offset of the `<`.
    pub lt: usize,
    /// Whether the cursor is still on the tag's own name (`<vi|`).
    pub on_name: bool,
    /// When the cursor is inside an attribute's quoted value, that attribute.
    pub in_value_of: Option<String>,
}

/// If `offset` sits inside an opening tag that has not closed yet, describe it.
pub fn open_tag_at(text: &str, offset: usize) -> Option<OpenTag> {
    const LIMIT: usize = 2000;
    let mut from = offset.saturating_sub(LIMIT);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let before = &text[from..offset];
    let lt = before.rfind('<')?;
    // The last tag closed already, unless that `>` is inside a quoted value
    // (`@tap="n > 1"`), which the walk below would see.
    let inside = &before[lt + 1..];
    if inside.starts_with('/') || inside.starts_with('!') {
        return None;
    }

    let mut quote: Option<char> = None;
    let mut value_start: Option<usize> = None;
    for (i, c) in inside.char_indices() {
        match quote {
            Some(q) if c == q => {
                quote = None;
                value_start = None;
            }
            Some(_) => {}
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                value_start = Some(i);
            }
            None if c == '>' => return None,
            None => {}
        }
    }

    let name_len = inside
        .char_indices()
        .find(|(_, c)| !(c.is_alphanumeric() || *c == '-' || *c == '_' || *c == '.'))
        .map_or(inside.len(), |(i, _)| i);
    if name_len == 0 && !inside.is_empty() {
        return None;
    }
    let tag = inside[..name_len].to_string();
    let on_name = inside.len() == name_len;

    let in_value_of = value_start.map(|vs| {
        // The attribute is the name before `=` before the quote.
        let head = inside[..vs].trim_end();
        let head = head.strip_suffix('=').unwrap_or(head).trim_end();
        let start = head
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(i, c)| i + c.len_utf8());
        head[start..].to_string()
    });

    Some(OpenTag { tag, lt: from + lt, on_name, in_value_of })
}

/// The innermost tag still open at `offset`, for completing `</`. Void and
/// self-closing tags close themselves and never go on the stack.
pub fn unclosed_tag_at(text: &str, from: usize, offset: usize) -> Option<String> {
    let mut stack: Vec<String> = Vec::new();
    let bytes = text.as_bytes();
    let mut i = from;
    while i < offset {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if text[i..].starts_with("<!--") {
            i = text[i..].find("-->").map_or(offset, |e| i + e + 3);
            continue;
        }
        let closing = text[i + 1..].starts_with('/');
        let name_start = i + 1 + usize::from(closing);
        let name_end = text[name_start..]
            .char_indices()
            .find(|(_, c)| !(c.is_alphanumeric() || *c == '-' || *c == '_'))
            .map_or(text.len(), |(n, _)| name_start + n);
        let name = &text[name_start..name_end];
        let Some(end) = tag_end(text, name_end) else { break };
        if end > offset {
            break;
        }
        if !name.is_empty() && !Section::ALL.iter().any(|s| s.tag() == name) {
            if closing {
                if let Some(at) = stack.iter().rposition(|t| t == name) {
                    stack.truncate(at);
                }
            } else if !text[..end].ends_with("/>") && !rux_parser::is_void(name) {
                stack.push(name.to_string());
            }
        }
        i = end;
    }
    stack.pop()
}

/// The offset just past the `>` that ends the tag whose name ends at `from`,
/// skipping `>` inside quoted values.
pub fn tag_end(text: &str, from: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in text[from..].char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return Some(from + i + 1),
            None => {}
        }
    }
    None
}

/// Where the cursor is inside `<style>`.
#[derive(Debug, PartialEq, Eq)]
pub enum CssPlace {
    /// At selector level, right after a `:` (`.card:|`).
    PseudoClass,
    /// Inside a block, on a property name.
    Property,
    /// Inside a block, after `name:`, on its value.
    Value(String),
    /// Anywhere else: a selector being typed, an at-rule, a comment.
    Other,
}

/// Classify `offset` within a style body that starts at `body_start`.
pub fn css_place(text: &str, body_start: usize, offset: usize) -> CssPlace {
    let css = &text[body_start..offset];
    // Comments are not code. Strip them, keeping the length so nothing shifts.
    let mut clean = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        clean.push_str(&rest[..start]);
        match rest[start..].find("*/") {
            Some(end) => {
                clean.push_str(&" ".repeat(end + 2));
                rest = &rest[start + end + 2..];
            }
            // The cursor is inside an unfinished comment.
            None => return CssPlace::Other,
        }
    }
    clean.push_str(rest);

    // The innermost open brace decides whether this is a block. `@media` opens
    // a brace whose content is rules rather than declarations, so a `{` that
    // follows an at-rule prelude does not count as a declaration block.
    let mut stack: Vec<bool> = Vec::new(); // true: a declaration block
    let mut segment_start = 0;
    for (i, c) in clean.char_indices() {
        match c {
            '{' => {
                let prelude = clean[segment_start..i].trim();
                stack.push(!prelude.starts_with('@'));
                segment_start = i + 1;
            }
            '}' => {
                stack.pop();
                segment_start = i + 1;
            }
            ';' => segment_start = i + 1,
            _ => {}
        }
    }
    let segment = &clean[segment_start..];
    if stack.last().copied().unwrap_or(false) {
        match segment.find(':') {
            Some(colon) => {
                let name = segment[..colon].trim().to_ascii_lowercase();
                CssPlace::Value(name)
            }
            None => CssPlace::Property,
        }
    } else {
        // A selector: `:` directly before the word being typed.
        let before_word = segment
            .chars()
            .rev()
            .find(|c| !(c.is_alphanumeric() || *c == '-'));
        match before_word {
            Some(':') if !segment.trim_start().starts_with('@') => CssPlace::PseudoClass,
            _ => CssPlace::Other,
        }
    }
}

/// The components a file imports: `(tag, use path, byte span of the path)`.
///
/// `use components::crew_detail;` contributes `<crew-detail>`; the
/// underscore-to-hyphen swap is the runtime's (`extract_imports`), and the
/// template takes either spelling.
pub fn imports(text: &str) -> Vec<(String, String, (usize, usize))> {
    let Some(script) = sections(text).into_iter().find(|s| s.section == Section::Script) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut at = script.body_start;
    for line in text[script.body_start..script.body_end].split_inclusive('\n') {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if let Some(rest) = trimmed.strip_prefix("use ") {
            let rest_trim = rest.trim_start();
            let path_start = at + indent + 4 + (rest.len() - rest_trim.len());
            if let Some(semi) = rest_trim.find(';') {
                let path = rest_trim[..semi].trim_end();
                if !path.is_empty() && !path.contains(char::is_whitespace) {
                    let last = path.rsplit("::").next().unwrap_or("");
                    if !last.is_empty() {
                        found.push((
                            last.replace('_', "-"),
                            path.to_string(),
                            (path_start, path_start + path.len()),
                        ));
                    }
                }
            }
        }
        at += line.len();
    }
    found
}

/// The import a template tag refers to, in either spelling.
pub fn component_named<'a>(
    imports: &'a [(String, String, (usize, usize))],
    tag: &str,
) -> Option<&'a (String, String, (usize, usize))> {
    let kebab = tag.replace('_', "-");
    imports.iter().find(|(t, _, _)| *t == kebab)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "<template>\n  <view class=\"a\">\n    <text>hi</text>\n  </view>\n</template>\n\n<style>\n  .a { display: flex; }\n</style>\n\n<script>\n  use components::task_card;\n  let n = signal(0);\n</script>\n";

    fn at(needle: &str) -> usize {
        DOC.find(needle).unwrap()
    }

    #[test]
    fn finds_all_three_sections_in_order() {
        let found: Vec<_> = sections(DOC).iter().map(|s| s.section).collect();
        assert_eq!(found, [Section::Template, Section::Style, Section::Script]);
        assert_eq!(section_at(DOC, at("<text>")).unwrap().section, Section::Template);
        assert_eq!(section_at(DOC, at("display")).unwrap().section, Section::Style);
        assert_eq!(section_at(DOC, at("signal")).unwrap().section, Section::Script);
        // Between sections is no section.
        assert_eq!(section_at(DOC, at("</template>") + 13), None);
    }

    #[test]
    fn an_unclosed_section_runs_to_the_end() {
        let text = "<template>\n  <view>";
        let span = section_at(text, text.len()).unwrap();
        assert_eq!(span.section, Section::Template);
        assert_eq!(span.body_end, text.len());
    }

    #[test]
    fn open_tags_know_name_attributes_and_values() {
        let t = "<template><vi";
        assert_eq!(open_tag_at(t, t.len()).unwrap(), OpenTag { tag: "vi".into(), lt: 10, on_name: true, in_value_of: None });
        let t = "<template><input cl";
        let o = open_tag_at(t, t.len()).unwrap();
        assert_eq!((o.tag.as_str(), o.on_name, o.in_value_of), ("input", false, None));
        let t = "<template><input type=\"che";
        assert_eq!(open_tag_at(t, t.len()).unwrap().in_value_of.as_deref(), Some("type"));
        // A `>` inside a value does not close the tag.
        let t = "<template><view @tap=\"n > 1\" cl";
        assert!(open_tag_at(t, t.len()).is_some());
        // A finished tag is not open.
        let t = "<template><view> ";
        assert_eq!(open_tag_at(t, t.len()), None);
    }

    #[test]
    fn unclosed_tag_skips_void_and_self_closing() {
        let t = "<template><view><image src=\"a.png\"><text/>";
        assert_eq!(unclosed_tag_at(t, 0, t.len()).as_deref(), Some("view"));
        let t = "<template><view><text>x</text></view>";
        assert_eq!(unclosed_tag_at(t, 0, t.len()), None);
    }

    #[test]
    fn css_places() {
        let doc = "<style>\n.a:ho";
        let body = doc.find('\n').unwrap();
        assert_eq!(css_place(doc, body, doc.len()), CssPlace::PseudoClass);
        let doc = "<style>\n.a { dis";
        assert_eq!(css_place(doc, body, doc.len()), CssPlace::Property);
        let doc = "<style>\n.a { color: red; position: ";
        assert_eq!(css_place(doc, body, doc.len()), CssPlace::Value("position".into()));
        let doc = "<style>\n@media (max-width: 600px) { .a { dis";
        assert_eq!(css_place(doc, body, doc.len()), CssPlace::Property);
        let doc = "<style>\n@media (max-width: 600px) { .a:ac";
        assert_eq!(css_place(doc, body, doc.len()), CssPlace::PseudoClass);
        let doc = "<style>\n/* .a { dis";
        assert_eq!(css_place(doc, body, doc.len()), CssPlace::Other);
    }

    #[test]
    fn imports_give_both_spellings_one_answer() {
        let found = imports(DOC);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "task-card");
        assert_eq!(&DOC[found[0].2 .0..found[0].2 .1], "components::task_card");
        assert!(component_named(&found, "task_card").is_some());
        assert!(component_named(&found, "task-card").is_some());
        assert!(component_named(&found, "task").is_none());
    }
}
