//! Folding: where each thing in the file starts and ends.
//!
//! An editor left to itself folds by indentation, which is only as good as the
//! indentation, and a `.rux` file whose markup was pasted in on one line, or
//! half-indented, folds wrongly or not at all. These ranges come from the
//! structure instead: every element that spans lines, every multi-line comment,
//! every CSS rule and `@media` block, and every `{ }`, `[ ]` and `( )` in the
//! script. A range ends on the line *before* its closer, which is how editors
//! fold tags and blocks: `</view>` and `}` stay visible under the fold.

use lsp_types::{FoldingRange, FoldingRangeKind};

use super::context::{self, Section};
use super::text::LineIndex;

/// Every fold in `text`.
pub fn ranges(text: &str) -> Vec<FoldingRange> {
    let index = LineIndex::new(text);
    let line = |offset: usize| index.position(text, offset).line;
    let mut out = Vec::new();
    for span in context::sections(text) {
        push(&mut out, line(span.open), line(span.body_end), None);
        match span.section {
            Section::Template => template(text, span.body_start, span.body_end, &line, &mut out),
            Section::Style => brackets(text, span.body_start, span.body_end, false, &line, &mut out),
            Section::Script => brackets(text, span.body_start, span.body_end, true, &line, &mut out),
        }
    }
    out.sort_by_key(|r| (r.start_line, std::cmp::Reverse(r.end_line)));
    out.dedup_by_key(|r| (r.start_line, r.end_line));
    out
}

/// A fold from `start` to the line before `closer_line`, when that is a fold
/// at all.
fn push(out: &mut Vec<FoldingRange>, start: u32, closer_line: u32, kind: Option<FoldingRangeKind>) {
    if closer_line > start + 1 || (kind.is_some() && closer_line > start) {
        let end_line = if kind.is_some() { closer_line } else { closer_line - 1 };
        out.push(FoldingRange { start_line: start, end_line, kind, ..FoldingRange::default() });
    }
}

/// Elements and comments in the template.
fn template(text: &str, start: usize, end: usize, line: &dyn Fn(usize) -> u32, out: &mut Vec<FoldingRange>) {
    let mut stack: Vec<(String, u32)> = Vec::new();
    let mut i = start;
    while i < end {
        let rest = &text[i..end];
        if rest.starts_with("<!--") {
            let close = rest.find("-->").map_or(end, |e| i + e + 3);
            push(out, line(i), line(close.saturating_sub(1)), Some(FoldingRangeKind::Comment));
            i = close;
            continue;
        }
        if rest.starts_with("{{") {
            i = rest.find("}}").map_or(end, |e| i + e + 2);
            continue;
        }
        let closing = rest.starts_with("</");
        let from = if closing { 2 } else { 1 };
        let is_tag = rest.starts_with('<') && rest[from..].starts_with(|c: char| c.is_ascii_alphabetic());
        if !is_tag {
            i += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let name_len = rest[from..]
            .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_' || c == '.' || c == ':'))
            .unwrap_or(rest.len() - from);
        let name = &rest[from..from + name_len];
        let Some(tag_end) = context::tag_end(text, i + from + name_len).filter(|e| *e <= end) else { break };
        if closing {
            if let Some(at) = stack.iter().rposition(|(n, _)| n == name) {
                let (_, open_line) = stack[at].clone();
                stack.truncate(at);
                push(out, open_line, line(i), None);
            }
        } else {
            // An opening tag whose attributes run over several lines folds too,
            // down to its own `>`.
            let open_line = line(i);
            let self_closing = text[..tag_end].ends_with("/>") || rux_parser::is_void(name);
            if self_closing {
                push(out, open_line, line(tag_end - 1) + 1, None);
            } else {
                stack.push((name.to_string(), open_line));
            }
        }
        i = tag_end;
    }
}

/// Brackets in CSS or script, skipping strings and comments. Script also has
/// `//` line comments and template strings.
fn brackets(text: &str, start: usize, end: usize, script: bool, line: &dyn Fn(usize) -> u32, out: &mut Vec<FoldingRange>) {
    let mut stack: Vec<u32> = Vec::new();
    let mut i = start;
    while i < end {
        let rest = &text[i..end];
        if rest.starts_with("/*") {
            let close = rest.find("*/").map_or(end, |e| i + e + 2);
            push(out, line(i), line(close.saturating_sub(1)), Some(FoldingRangeKind::Comment));
            i = close;
            continue;
        }
        if script && rest.starts_with("//") {
            i = rest.find('\n').map_or(end, |e| i + e);
            continue;
        }
        let c = rest.chars().next().unwrap_or(' ');
        match c {
            '"' | '\'' | '`' if script || c != '`' => {
                // To the matching quote, past escapes; an unclosed string runs
                // to the end of its line, which is where a typo ends it.
                let mut j = i + 1;
                let bytes = text.as_bytes();
                while j < end {
                    match bytes[j] {
                        b'\\' => j += 2,
                        b'\n' if c != '`' => break,
                        b if b == c as u8 => {
                            j += 1;
                            break;
                        }
                        _ => j += 1,
                    }
                }
                i = j.min(end);
                continue;
            }
            '{' | '[' | '(' => stack.push(line(i)),
            '}' | ']' | ')' => {
                if let Some(open) = stack.pop() {
                    push(out, open, line(i), None);
                }
            }
            _ => {}
        }
        i += c.len_utf8();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folds(text: &str) -> Vec<(u32, u32)> {
        ranges(text).into_iter().map(|r| (r.start_line, r.end_line)).collect()
    }

    const DOC: &str = "<template>\n  <view>\n    <text>a</text>\n    <view class=\"row\"\n          @tap=\"go()\" />\n  </view>\n</template>\n<style>\n  .a {\n    color: red;\n  }\n</style>\n<script>\n  let s = \"{ not a block\";\n  fn go() {\n    // }\n    let xs = [\n      1,\n    ];\n  }\n</script>\n";

    #[test]
    fn every_section_and_block_folds_to_the_line_before_its_closer() {
        let found = folds(DOC);
        // Sections.
        assert!(found.contains(&(0, 5)), "{found:?}");
        assert!(found.contains(&(7, 10)), "{found:?}");
        assert!(found.contains(&(12, 19)), "{found:?}");
        // The outer `<view>`, and the self-closing tag whose attributes wrap.
        assert!(found.contains(&(1, 4)), "{found:?}");
        assert!(found.contains(&(3, 4)), "{found:?}");
        // A CSS rule.
        assert!(found.contains(&(8, 9)), "{found:?}");
        // `fn go`, and the array inside it, past a `}` in a string and a comment.
        assert!(found.contains(&(14, 18)), "{found:?}");
        assert!(found.contains(&(16, 17)), "{found:?}");
    }

    #[test]
    fn one_line_things_do_not_fold() {
        let found = folds("<template>\n  <view><text>a</text></view>\n</template>\n");
        assert_eq!(found, [(0, 1)]);
    }

    #[test]
    fn a_comment_folds_to_its_last_line() {
        let found = ranges("<template>\n  <!-- one\n  two -->\n  <view />\n</template>\n");
        let comment = found.iter().find(|r| r.kind == Some(FoldingRangeKind::Comment)).unwrap();
        assert_eq!((comment.start_line, comment.end_line), (1, 2));
    }
}
