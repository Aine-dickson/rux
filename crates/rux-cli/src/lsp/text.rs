//! Positions, as the protocol counts them and as Rust does.
//!
//! The protocol addresses text by line and **UTF-16 code unit**, because that is
//! what JavaScript strings are and the protocol grew up in VS Code. Rust strings
//! are byte-indexed UTF-8. The two agree on ASCII and nowhere else, so every
//! offset that crosses the wire goes through here: a `€` in a template string is
//! one character, three bytes and one code unit, and a squiggle computed in the
//! wrong unit lands to the right of the word it means.

use lsp_types::{Position, Range};

/// Line starts of one document, for converting between byte offsets and
/// positions. Rebuilt whenever the text changes, which is cheap next to
/// anything else a change sets off.
pub struct LineIndex {
    /// Byte offset of the start of each line. Always holds at least `0`.
    starts: Vec<usize>,
}

impl LineIndex {
    pub fn new(text: &str) -> Self {
        let mut starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        Self { starts }
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// The text of line `line` (0-based) without its line ending, or `""` past
    /// the end.
    pub fn line<'a>(&self, text: &'a str, line: usize) -> &'a str {
        let Some(&start) = self.starts.get(line) else { return "" };
        let end = self.starts.get(line + 1).map_or(text.len(), |&n| n - 1);
        text[start..end.max(start)].trim_end_matches('\r')
    }

    /// The protocol position of a byte offset. An offset inside a multi-byte
    /// character is moved back to that character's start.
    pub fn position(&self, text: &str, offset: usize) -> Position {
        let offset = floor_char_boundary(text, offset.min(text.len()));
        let line = match self.starts.binary_search(&offset) {
            Ok(l) => l,
            Err(l) => l - 1,
        };
        let start = self.starts[line];
        let character: usize = text[start..offset].chars().map(char::len_utf16).sum();
        Position::new(line as u32, character as u32)
    }

    /// The byte offset a protocol position names, clamped to the text: a
    /// character past the end of its line is the end of that line, and a line
    /// past the end of the text is the end of the text. Editors do send both.
    pub fn offset(&self, text: &str, pos: Position) -> usize {
        let Some(&start) = self.starts.get(pos.line as usize) else { return text.len() };
        let line = self.line(text, pos.line as usize);
        let mut units = 0usize;
        for (i, c) in line.char_indices() {
            if units >= pos.character as usize {
                return start + i;
            }
            units += c.len_utf16();
        }
        start + line.len()
    }

    /// A range over the byte span `start..end`.
    pub fn range(&self, text: &str, start: usize, end: usize) -> Range {
        Range::new(self.position(text, start), self.position(text, end))
    }

    /// The byte offset of the start of line `line` (0-based).
    pub fn line_start(&self, line: usize) -> Option<usize> {
        self.starts.get(line).copied()
    }
}

fn floor_char_boundary(text: &str, mut offset: usize) -> usize {
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// The identifier-ish word around `offset`, as a byte span. What counts as a
/// word is the union of what the three sections call a name: CSS property and
/// class names (`-`), directives (`r-for`), event attributes (`@tap`), bound
/// attributes (`:class`) are handled by the callers, which look one character
/// either side of the span this returns.
pub fn word_at(text: &str, offset: usize) -> Option<(usize, usize)> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let offset = floor_char_boundary(text, offset.min(text.len()));
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(offset, |(i, _)| i);
    let end = text[offset..]
        .char_indices()
        .find(|(_, c)| !is_word(*c))
        .map_or(text.len(), |(i, _)| offset + i);
    (start < end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16_not_bytes() {
        // `€` is three bytes and one code unit; `𝄞` is four bytes and two.
        let text = "a€b\n𝄞c";
        let index = LineIndex::new(text);
        let b = text.find('b').unwrap();
        assert_eq!(index.position(text, b), Position::new(0, 2));
        let c = text.find('c').unwrap();
        assert_eq!(index.position(text, c), Position::new(1, 2));
        assert_eq!(index.offset(text, Position::new(1, 2)), c);
        assert_eq!(index.offset(text, Position::new(0, 2)), b);
    }

    #[test]
    fn out_of_range_positions_clamp_rather_than_panic() {
        let text = "ab\ncd";
        let index = LineIndex::new(text);
        assert_eq!(index.offset(text, Position::new(0, 99)), 2);
        assert_eq!(index.offset(text, Position::new(9, 0)), text.len());
        assert_eq!(index.position(text, 999), Position::new(1, 2));
    }

    #[test]
    fn crlf_is_not_part_of_the_line() {
        let text = "ab\r\ncd";
        let index = LineIndex::new(text);
        assert_eq!(index.line(text, 0), "ab");
        assert_eq!(index.offset(text, Position::new(0, 9)), 2);
    }

    #[test]
    fn words_take_hyphens_so_css_names_are_whole() {
        let text = "  flex-direction: row;";
        let at = text.find("direction").unwrap();
        let (s, e) = word_at(text, at).unwrap();
        assert_eq!(&text[s..e], "flex-direction");
        assert_eq!(word_at(text, 0), None);
    }
}
