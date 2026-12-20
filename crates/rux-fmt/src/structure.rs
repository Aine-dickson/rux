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
//! words, like `<button>Save</button>`, is left on its line.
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
    /// Whether any child element holds elements of its own.
    holds_a_holder: bool,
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
        holds_a_holder: false,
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
                if frame.holds_elements {
                    if let Some(parent) = stack.last_mut() {
                        parent.holds_a_holder = true;
                    }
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
                        holds_a_holder: false,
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

/// Whether an element's content goes onto lines of its own.
///
/// When it holds more than one thing and at least one is an element, or when
/// it holds an element that holds elements: that is a tree written as a line.
/// A wrapper around one leaf, `<view class="btn"><text>+</text></view>`, is
/// how a button is commonly written, reads as one thing, and stays as it is.
/// The template itself follows the same rule, so its root gets a line of its
/// own whenever the root holds anything nested.
fn breaks(frame: &Frame) -> bool {
    !frame.verbatim
        && frame.holds_elements
        && (frame.children.len() > 1 || frame.holds_a_holder)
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

    /// One wrapper around one leaf is how a button is written, and stays put,
    /// even inside an element that does break.
    #[test]
    fn a_wrapper_around_one_leaf_stays_on_its_line() {
        let src = doc(r#"<view class="btn" @tap="n++"><text>+</text></view>"#);
        assert_eq!(break_nested(&src), src);
        let out = break_nested(&doc(r#"<view><view class="btn"><text>+</text></view></view>"#));
        assert_eq!(body(&out), ["<view>", r#"<view class="btn"><text>+</text></view>"#, "</view>"]);
    }

    /// Inside a `<text>` a space is a word's space, so nothing there moves.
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
}
