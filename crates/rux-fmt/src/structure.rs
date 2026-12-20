//! Nested tags written on one line, broken onto lines of their own.
//!
//! `<view><text>a</text><text>b</text></view>` is a tree written as a sentence,
//! and the re-indenter, which only ever moves leading whitespace, cannot give
//! it a shape: there is one line, so there is one indent. This pass gives each
//! element that holds other elements its children on lines of their own, and
//! its closing tag on a line of its own, and then the re-indenter does what it
//! always did.
//!
//! **Nothing written is rewritten.** The only edit is a line break, put where
//! there was none or where there were only spaces, between two tags. An
//! opening tag, its attributes, a `{{ }}`, a comment and every word are left
//! exactly as typed. That is the line Prettier crosses and this does not: it
//! re-wraps attributes, requotes and respaces expressions.
//!
//! **Where a break would change meaning, there is none.** Outside a `<text>`,
//! the space between two tags is layout, and the parser throws it away. Inside
//! one it is the author's sentence (`Read the <text>terms</text> now`), so a
//! `<text>` and everything in it is kept as written. An element holding only
//! words, like `<button>Save</button>`, or nothing, like `<view class="gap"></view>`,
//! is left on its line.
//!
//! **And it is checked.** The result is parsed and compared with the original,
//! tags, attributes and words alike; if they differ in anything but line
//! numbers, the original is kept. A document that does not parse is not broken
//! at all, since there is nothing to check the result against.

use rux_parser::{Element, Node};

/// `text` with the template's nested tags broken onto lines of their own.
pub fn break_nested(text: &str) -> String {
    let Some((body_start, body_end)) = template_body(text) else { return text.to_string() };
    let Some(points) = break_points(text, body_start, body_end) else { return text.to_string() };
    if points.is_empty() {
        return text.to_string();
    }
    let broken = insert_breaks(text, &points);
    match (rux_parser::parse_sfc(text), rux_parser::parse_sfc(&broken)) {
        (Ok(before), Ok(after)) if same_element(&before.template, &after.template) => broken,
        _ => text.to_string(),
    }
}

/// The template's content, between `<template …>` and `</template>`.
fn template_body(text: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    let open = loop {
        let at = from + text[from..].find("<template")?;
        let after = at + "<template".len();
        match text[after..].chars().next() {
            Some(c) if c == '>' || c.is_whitespace() => break at,
            _ => from = after,
        }
    };
    let body_start = open + text[open..].find('>')? + 1;
    // The first close, not the last: a `<script>` string may spell one.
    let body_end = body_start + text[body_start..].find("</template>")?;
    Some((body_start, body_end))
}

/// One open element, while its content is walked.
struct Frame {
    name: String,
    /// Where each child starts: an element, a comment or a run of words.
    children: Vec<usize>,
    /// Whether any child is an element.
    holds_elements: bool,
    /// Inside a `<text>`, at any depth: nothing is touched.
    verbatim: bool,
}

/// Where to put line breaks, as byte offsets into `text`: before each child of
/// an element that holds elements, and before its closing tag. `None` when the
/// tags do not pair up, in which case the document is left as it is.
fn break_points(text: &str, body_start: usize, body_end: usize) -> Option<Vec<usize>> {
    let b = text.as_bytes();
    // The template itself is the outermost frame: its root goes on a line of
    // its own, and so does `</template>`.
    let mut stack = vec![Frame {
        name: String::new(),
        children: Vec::new(),
        holds_elements: false,
        verbatim: false,
    }];
    let mut points = Vec::new();
    let mut i = body_start;
    let mut in_words = false;

    while i < body_end {
        let rest = &text[i..body_end];
        if rest.starts_with("<!--") {
            in_words = false;
            child(&mut stack, i, false);
            i = rest.find("-->").map_or(body_end, |e| i + e + 3);
            continue;
        }
        if let Some((name, closing)) = tag_name(rest) {
            in_words = false;
            let end = tag_end(text, i + 1, body_end)?;
            if closing {
                let frame = stack.pop()?;
                if frame.name != name || stack.is_empty() {
                    return None;
                }
                if breaks(&frame) {
                    points.extend(frame.children);
                    points.push(i);
                }
            } else {
                child(&mut stack, i, true);
                let self_closing = b[end - 2] == b'/';
                if !self_closing && !rux_parser::is_void(name) {
                    let verbatim = stack.last().is_some_and(|f| f.verbatim) || name == "text";
                    stack.push(Frame {
                        name: name.to_string(),
                        children: Vec::new(),
                        holds_elements: false,
                        verbatim,
                    });
                }
            }
            i = end;
            continue;
        }
        if rest.starts_with("{{") {
            // A `<` in `{{ a < b }}` is a comparison, not a tag.
            if !in_words {
                child(&mut stack, i, false);
                in_words = true;
            }
            i = rest.find("}}").map_or(body_end, |e| i + e + 2);
            continue;
        }
        let c = rest.chars().next()?;
        if c.is_whitespace() {
            // A run of words is one child, whatever spaces are inside it; a
            // newline ends it, so words already on lines of their own stay so.
            if c == '\n' {
                in_words = false;
            }
        } else if !in_words {
            child(&mut stack, i, false);
            in_words = true;
        }
        i += c.len_utf8();
    }
    let root = stack.pop()?;
    if !stack.is_empty() {
        return None;
    }
    if breaks(&root) {
        points.extend(root.children);
        points.push(body_end);
    }
    points.sort_unstable();
    points.dedup();
    Some(points)
}

/// Whether an element's content goes onto lines of its own: whenever it holds
/// an element, and is not inside a `<text>`. A wrapper around one leaf,
/// `<view class="btn"><text>+</text></view>`, breaks too: kept on one line it
/// was the case that left a real template, a row of such buttons, unchanged.
fn breaks(frame: &Frame) -> bool {
    !frame.verbatim && frame.holds_elements
}

/// Record a child starting at `at` in the innermost open element.
fn child(stack: &mut [Frame], at: usize, element: bool) {
    if let Some(frame) = stack.last_mut() {
        frame.children.push(at);
        frame.holds_elements |= element;
    }
}

/// The name of the tag `rest` starts with, and whether it closes. What counts as
/// a tag is what the parser takes for one: `<` and a letter, or `</` and one.
fn tag_name(rest: &str) -> Option<(&str, bool)> {
    let closing = rest.starts_with("</");
    let from = if closing { 2 } else { 1 };
    if !rest.starts_with('<') || !rest[from..].starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let len = rest[from..]
        .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_' || c == '.' || c == ':'))
        .unwrap_or(rest.len() - from);
    Some((&rest[from..from + len], closing))
}

/// The offset just past the `>` ending the tag that started before `from`,
/// skipping any `>` inside a quoted attribute value.
fn tag_end(text: &str, from: usize, limit: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in text[from..limit].char_indices() {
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

/// `text` with a line break at each of `points`, replacing the spaces that
/// were there. A point already at the start of a line needs nothing.
fn insert_breaks(text: &str, points: &[usize]) -> String {
    let mut out = String::with_capacity(text.len() + points.len() * 2);
    let mut copied = 0;
    for &p in points {
        let line_start = text[..p].rfind('\n').map_or(0, |n| n + 1);
        if text[line_start..p].trim().is_empty() {
            continue;
        }
        // The spaces before the break would be trailing whitespace; the
        // re-indenter sets the next line's indent from scratch.
        let cut = text[..p].trim_end_matches([' ', '\t']).len().max(copied);
        out.push_str(&text[copied..cut]);
        out.push('\n');
        copied = p;
    }
    out.push_str(&text[copied..]);
    out
}

/// The column an opening tag may reach before its attributes go one to a line.
/// Eighty, as Prettier and so Vue's own formatting use, counting a tab as four.
pub const WIDTH: usize = 80;

/// How many columns a tab is counted as when measuring a line.
const TAB: usize = 4;

/// `text`, already re-indented, with each opening tag that runs past `width`
/// (the tag itself, from the line's start to its `>`) written one attribute to
/// a line:
///
/// ```text
/// <view
///   class="field-reset"
///   r-if="view.blanks.length > 1"
///   @tap="studio.questionRemoveBlank(b.key)"
/// >
///   <text class="field-reset-mark">remove</text>
/// </view>
/// ```
///
/// The attributes are one level in from the tag and the `>` is back at the
/// tag's level, with whatever followed it on the line kept right after it, so
/// `>Hello</text>` keeps a `<text>`'s words exactly where they were. Only the
/// spaces between attributes change. A tag with one attribute has nothing to
/// split. One already written over several lines is laid out the same way,
/// whatever its length (see [`tidy_split_tag`]). Checked as [`break_nested`]
/// is.
pub fn wrap_attributes(text: &str, unit: &str, width: usize) -> String {
    let Some((body_start, body_end)) = template_body(text) else { return text.to_string() };
    let mut out = String::with_capacity(text.len() + 64);
    out.push_str(&text[..body_start]);
    let mut changed = false;
    let lines: Vec<&str> = text[body_start..body_end].split_inclusive('\n').collect();
    let mut i = 0;
    while i < lines.len() {
        if let Some((tidied, used)) = tidy_split_tag(&lines[i..], unit) {
            changed |= tidied != lines[i..i + used].concat();
            out.push_str(&tidied);
            i += used;
            continue;
        }
        match wrap_line(lines[i], unit, width) {
            Some(wrapped) => {
                out.push_str(&wrapped);
                changed = true;
            }
            None => out.push_str(lines[i]),
        }
        i += 1;
    }
    out.push_str(&text[body_end..]);
    if !changed {
        return text.to_string();
    }
    match (rux_parser::parse_sfc(text), rux_parser::parse_sfc(&out)) {
        (Ok(before), Ok(after)) if same_element(&before.template, &after.template) => out,
        _ => text.to_string(),
    }
}

/// An opening tag the author already split over lines, written the same way
/// a long one is wrapped: one attribute to a line, a level in from the tag,
/// and its `>` or `/>` level with the tag. Returns the lines it becomes and
/// how many of `lines` it used, or `None` when `lines[0]` does not start such
/// a tag.
///
/// A split tag is never joined back onto one line, even when it would fit:
/// the author split it, and that is theirs. What changes is only how the
/// attributes sit, so a tag with three on one line and one on the next reads
/// like every other wrapped tag. A quoted value that itself runs over lines
/// is left exactly as written, since joining it would change the value.
fn tidy_split_tag(lines: &[&str], unit: &str) -> Option<(String, usize)> {
    let first = lines[0].trim_end_matches('\n');
    let trimmed = first.trim_start();
    let lead = &first[..first.len() - trimmed.len()];
    let (name, closing) = tag_name(trimmed)?;
    if closing || tag_end(trimmed, 1, trimmed.len()).is_some() || !balanced(trimmed) {
        return None;
    }
    let mut parts = vec![trimmed[1 + name.len()..].trim().to_string()];
    for (n, line) in lines.iter().enumerate().skip(1) {
        let line = line.trim_end_matches('\n').trim();
        if !balanced(line) {
            return None;
        }
        match tag_end(line, 0, line.len()) {
            None => parts.push(line.to_string()),
            Some(end) => {
                let (head, rest) = line.split_at(end);
                let head = &head[..head.len() - 1];
                let (head, self_closing) = match head.trim_end().strip_suffix('/') {
                    Some(h) => (h, true),
                    None => (head, false),
                };
                parts.push(head.trim().to_string());
                let attrs = split_attributes(&parts.join(" "))?;
                let mut out = format!("{lead}<{name}\n");
                for attr in &attrs {
                    out.push_str(&format!("{lead}{unit}{attr}\n"));
                }
                out.push_str(lead);
                out.push_str(if self_closing { "/>" } else { ">" });
                out.push_str(rest.trim_end());
                if lines[n].ends_with('\n') {
                    out.push('\n');
                }
                return Some((out, n + 1));
            }
        }
    }
    None
}

/// Whether every quote a line opens, it also closes.
fn balanced(line: &str) -> bool {
    let mut quote: Option<char> = None;
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None => {}
        }
    }
    quote.is_none()
}

/// One line, wrapped, or `None` when it is not a single-line opening tag too
/// long for `width` with more than one attribute.
fn wrap_line(line: &str, unit: &str, width: usize) -> Option<String> {
    let (content, newline) = match line.strip_suffix('\n') {
        Some(c) => (c, "\n"),
        None => (line, ""),
    };
    let trimmed = content.trim_start();
    let lead = &content[..content.len() - trimmed.len()];
    let columns = |s: &str| s.chars().map(|c| if c == '\t' { TAB } else { 1 }).sum::<usize>();
    let (name, closing) = tag_name(trimmed)?;
    if closing {
        return None;
    }
    let end = tag_end(trimmed, 1, trimmed.len())?;
    // The opening tag is what is measured, not the line: a `<text>` whose
    // sentence is long has long words, not long attributes, and wrapping its
    // attributes would do nothing for the words.
    if columns(lead) + columns(&trimmed[..end]) <= width {
        return None;
    }
    let inner = &trimmed[1 + name.len()..end - 1];
    let (inner, self_closing) = match inner.trim_end().strip_suffix('/') {
        Some(rest) => (rest, true),
        None => (inner, false),
    };
    let attrs = split_attributes(inner)?;
    if attrs.len() < 2 {
        return None;
    }
    let mut out = format!("{lead}<{name}\n");
    for attr in &attrs {
        out.push_str(lead);
        out.push_str(unit);
        out.push_str(attr);
        out.push('\n');
    }
    out.push_str(lead);
    out.push_str(if self_closing { "/>" } else { ">" });
    out.push_str(trimmed[end..].trim_end());
    out.push_str(newline);
    Some(out)
}

/// The attributes written in a tag, each as written: `name`, `name="value"`.
/// Spaces inside a quoted value do not split it, and a stray space around an
/// `=` does not either. `None` for an unclosed quote.
fn split_attributes(inner: &str) -> Option<Vec<String>> {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for c in inner.chars() {
        match quote {
            Some(q) => {
                current.push(c);
                if c == q {
                    quote = None;
                }
            }
            None if c == '"' || c == '\'' => {
                current.push(c);
                quote = Some(c);
            }
            None if c.is_whitespace() => {
                if !current.is_empty() {
                    words.push(std::mem::take(&mut current));
                }
            }
            None => current.push(c),
        }
    }
    if quote.is_some() {
        return None;
    }
    if !current.is_empty() {
        words.push(current);
    }
    // `a = "b"` is one attribute written with spaces.
    let mut attrs: Vec<String> = Vec::new();
    for word in words {
        match attrs.last_mut() {
            Some(last) if last.ends_with('=') || word.starts_with('=') => last.push_str(&word),
            _ => attrs.push(word),
        }
    }
    Some(attrs)
}

/// Whether two templates are the same tree, apart from where their lines are.
fn same_element(a: &Element, b: &Element) -> bool {
    a.tag == b.tag
        && a.attrs.len() == b.attrs.len()
        && a.attrs
            .iter()
            .zip(&b.attrs)
            .all(|(x, y)| x.name == y.name && x.value == y.value && x.has_value == y.has_value)
        && a.children.len() == b.children.len()
        && a.children.iter().zip(&b.children).all(|pair| match pair {
            (Node::Element(x), Node::Element(y)) => same_element(x, y),
            (Node::Text(x, _), Node::Text(y, _)) => x == y,
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(template: &str) -> String {
        format!("<template>\n{template}\n</template>\n")
    }

    fn body(out: &str) -> Vec<&str> {
        out.lines().filter(|l| !l.contains("template>")).map(str::trim).collect()
    }

    #[test]
    fn one_line_of_nested_tags_becomes_a_tree() {
        let out = break_nested(&doc(r#"<view class="row"><text>a</text><button @tap="go()">Go</button></view>"#));
        assert_eq!(body(&out), [r#"<view class="row">"#, "<text>a</text>", r#"<button @tap="go()">Go</button>"#, "</view>"]);
    }

    #[test]
    fn deeper_trees_break_at_every_level_that_holds_more_than_a_leaf() {
        let out = break_nested(&doc("<view><view><text>x</text><text>y</text></view><image src=\"a.png\" /></view>"));
        assert_eq!(
            body(&out),
            ["<view>", "<view>", "<text>x</text>", "<text>y</text>", "</view>", r#"<image src="a.png" />"#, "</view>"]
        );
    }

    /// A wrapper around one leaf breaks too: a row of `<view><text>up</text></view>`
    /// buttons is the case that was reported unchanged.
    #[test]
    fn a_wrapper_around_one_leaf_breaks() {
        let out = break_nested(&doc(r#"<view class="btn" @tap="n++"><text>+</text></view>"#));
        assert_eq!(body(&out), [r#"<view class="btn" @tap="n++">"#, "<text>+</text>", "</view>"]);
        let out = break_nested(&doc(r#"<view class="radio" r-if="a == &quot;x&quot;"><view class="dot" r-if="on"></view></view>"#));
        assert_eq!(body(&out), [r#"<view class="radio" r-if="a == &quot;x&quot;">"#, r#"<view class="dot" r-if="on"></view>"#, "</view>"]);
    }

    /// An element with nothing in it has nothing to break.
    #[test]
    fn an_empty_element_stays_whole() {
        let src = doc(r#"<view class="gap"></view>"#);
        assert_eq!(break_nested(&src), src);
    }

    #[test]
    fn text_is_a_sentence_and_is_left_alone() {
        let line = "<view><text>Read the <text>terms</text> now</text></view>";
        let out = break_nested(&doc(line));
        assert_eq!(body(&out), ["<view>", "<text>Read the <text>terms</text> now</text>", "</view>"]);
    }

    #[test]
    fn words_alone_stay_on_their_line() {
        let src = doc(r#"<button class="save">Save {{ count }}</button>"#);
        assert_eq!(break_nested(&src), src);
    }

    #[test]
    fn attributes_and_expressions_are_kept_exactly() {
        let line = r#"<view :class="{ on: a > b }" @tap="n = n < 3 ? n + 1 : 0"><text>{{ a < b ? "x" : "y" }}</text><text>z</text></view>"#;
        let out = break_nested(&doc(line));
        assert_eq!(
            body(&out),
            [
                r#"<view :class="{ on: a > b }" @tap="n = n < 3 ? n + 1 : 0">"#,
                r#"<text>{{ a < b ? "x" : "y" }}</text>"#,
                "<text>z</text>",
                "</view>"
            ]
        );
    }

    #[test]
    fn already_broken_markup_is_untouched_blank_lines_and_comments_included() {
        let src = doc("<view>\n  <!-- the header -->\n  <text>a</text>\n\n  <text>b</text>\n</view>");
        assert_eq!(break_nested(&src), src);
    }

    #[test]
    fn running_twice_is_running_once() {
        let once = break_nested(&doc("<view><view><text>a</text></view><!-- c --><text>b</text></view>"));
        assert_eq!(break_nested(&once), once);
    }

    #[test]
    fn the_root_leaves_the_template_line() {
        let out = break_nested("<template><view><text>a</text><text>b</text></view></template>\n");
        assert_eq!(out, "<template>\n<view>\n<text>a</text>\n<text>b</text>\n</view>\n</template>\n");
    }

    #[test]
    fn mismatched_or_unparseable_markup_is_not_touched() {
        for src in [doc("<view><text>a</view>"), doc("<view><text>a</text>"), "<template><view>".to_string()] {
            assert_eq!(break_nested(&src), src);
        }
    }

    #[test]
    fn the_other_sections_are_not_read() {
        let src = "<template>\n  <view>\n    <text>a</text>\n  </view>\n</template>\n<script>\n  let s = \"<view><text>x</text></view>\";\n</script>\n<style>\n  .a { color: red; }\n</style>\n";
        assert_eq!(break_nested(src), src);
    }

    const LONG: &str = r#"<view class="field-reset" r-if="view.blanks.length > 1" @tap="studio.questionRemoveBlank(b.key)">"#;

    #[test]
    fn a_long_opening_tag_puts_its_attributes_one_to_a_line() {
        let src = format!("<template>\n  <view>\n    {LONG}\n      <text>remove</text>\n    </view>\n  </view>\n</template>\n");
        let out = wrap_attributes(&src, "  ", WIDTH);
        assert_eq!(
            out,
            "<template>\n  <view>\n    <view\n      class=\"field-reset\"\n      r-if=\"view.blanks.length > 1\"\n      @tap=\"studio.questionRemoveBlank(b.key)\"\n    >\n      <text>remove</text>\n    </view>\n  </view>\n</template>\n"
        );
    }

    #[test]
    fn what_follows_the_tag_stays_against_its_closing_bracket() {
        let src = "<template>\n\t\t\t<text class=\"a-rather-long-class-name\" r-if=\"some.condition && other.condition || yet.another\">Hello {{ name }}</text>\n</template>\n";
        let out = wrap_attributes(src, "\t", WIDTH);
        assert!(out.contains("\n\t\t\t>Hello {{ name }}</text>\n"), "{out}");
        let src = "<template>\n  <image src=\"a/very/long/path/to/some/picture/that/goes/on.png\" alt=\"and a description of it\" />\n</template>\n";
        assert!(wrap_attributes(src, "  ", WIDTH).contains("\n  />\n"));
    }

    #[test]
    fn short_tags_and_single_attributes_are_left_alone() {
        for src in [
            "<template>\n  <view class=\"a\" @tap=\"b()\">\n  </view>\n</template>\n".to_string(),
            format!("<template>\n  <view class=\"{}\">\n  </view>\n</template>\n", "x".repeat(90)),
        ] {
            assert_eq!(wrap_attributes(&src, "  ", WIDTH), src);
        }
    }

    /// A tag the author split is written like a wrapped one: one attribute to
    /// a line, its `>` level with the tag. It is never joined back up.
    #[test]
    fn a_tag_split_by_hand_gets_one_attribute_to_a_line() {
        let src = "<template>\n  <view class=\"a\"\n        @tap=\"b()\">\n  </view>\n</template>\n";
        let want = "<template>\n  <view\n    class=\"a\"\n    @tap=\"b()\"\n  >\n  </view>\n</template>\n";
        assert_eq!(wrap_attributes(src, "  ", WIDTH), want);
        assert_eq!(wrap_attributes(want, "  ", WIDTH), want, "stable");

        let src = "<template>\n  <input class=\"f\" r-model=\"d\"\n    @focus=\"t(true)\" @blur=\"t(false)\"\n    @change=\"go(x)\" />\n</template>\n";
        let want = "<template>\n  <input\n    class=\"f\"\n    r-model=\"d\"\n    @focus=\"t(true)\"\n    @blur=\"t(false)\"\n    @change=\"go(x)\"\n  />\n</template>\n";
        assert_eq!(wrap_attributes(src, "  ", WIDTH), want);

        // A value that itself runs over lines is left as written.
        let src = "<template>\n  <view class=\"a\"\n    @tap=\"one();\n      two()\">\n  </view>\n</template>\n";
        assert_eq!(wrap_attributes(src, "  ", WIDTH), src);
    }

    /// A `<text>` with a long sentence and short attributes is long words, and
    /// wrapping its attributes would not help them.
    #[test]
    fn a_long_sentence_is_not_a_long_tag() {
        let src = format!("<template>\n  <text class=\"hint\" r-if=\"empty\">{}</text>\n</template>\n", "word ".repeat(20));
        assert_eq!(wrap_attributes(&src, "  ", WIDTH), src);
    }

    #[test]
    fn spaces_inside_values_and_around_equals_do_not_split() {
        let attrs = split_attributes(r#" :class="{ on: c.correct }" r-else a = "b c" "#).unwrap();
        assert_eq!(attrs, [r#":class="{ on: c.correct }""#, "r-else", r#"a="b c""#]);
        assert_eq!(split_attributes(r#" a="unclosed "#), None);
    }
}
