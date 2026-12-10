//! Where the characters of a laid-out text are, for `el.indexAt`, `el.rectsOf`
//! and `el.caretAt`.
//!
//! The runtime does not own a text engine, the shell does, so the shell hands
//! one in ([`install_text_shaper`]) and a handle's probe asks it at the moment
//! a handler calls. The text and style come from the frame on screen
//! ([`rux_layout::NodeMetrics::text`]), so an answer describes what the person
//! sees, as `el.x` does.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use rux_layout::{MetricText, TextContent};

/// What the shell's text engine is asked for. Byte indexes into the text, and
/// positions from the top-left of the text's own box.
pub trait TextShaper {
    fn index_at(&mut self, text: &TextContent, width: f32, x: f32, y: f32) -> usize;
    fn rects_of(&mut self, text: &TextContent, width: f32, start: usize, end: usize) -> Vec<(f32, f32, f32, f32)>;
    fn caret_at(&mut self, text: &TextContent, width: f32, index: usize) -> (f32, f32, f32);
}

type Shaper = Rc<RefCell<dyn TextShaper>>;

thread_local! {
    static SHAPER: RefCell<Option<Shaper>> = const { RefCell::new(None) };
}

/// Give this thread's handlers a text engine to ask. The shell does this once,
/// on the thread that runs handlers.
pub fn install_text_shaper(shaper: Shaper) {
    SHAPER.with(|s| *s.borrow_mut() = Some(shaper));
}

fn shaper() -> Option<Shaper> {
    SHAPER.with(|s| s.borrow().clone())
}

/// One text as the last frame laid it out.
pub(crate) struct LaidText(pub Arc<MetricText>);

impl LaidText {
    fn byte(&self, chars: usize) -> usize {
        let t = &self.0.content.text;
        t.char_indices().nth(chars).map_or(t.len(), |(i, _)| i)
    }

    fn chars(&self, byte: usize) -> usize {
        let t = &self.0.content.text;
        t.get(..byte.min(t.len())).map_or_else(|| t.chars().count(), |s| s.chars().count())
    }
}

impl rux_script::TextGeometry for LaidText {
    fn index_at(&self, x: f32, y: f32) -> usize {
        let Some(shaper) = shaper() else { return 0 };
        let m = &self.0;
        let at = shaper.borrow_mut().index_at(&m.content, m.width, x - m.dx, y - m.dy);
        self.chars(at)
    }

    fn rects_of(&self, start: usize, end: usize) -> Vec<(f32, f32, f32, f32)> {
        let Some(shaper) = shaper() else { return Vec::new() };
        let m = &self.0;
        let rects = shaper.borrow_mut().rects_of(&m.content, m.width, self.byte(start), self.byte(end));
        rects.into_iter().map(|(x, y, w, h)| (x + m.dx, y + m.dy, w, h)).collect()
    }

    fn caret_at(&self, index: usize) -> (f32, f32, f32) {
        let Some(shaper) = shaper() else { return (0.0, 0.0, 0.0) };
        let m = &self.0;
        let (x, y, h) = shaper.borrow_mut().caret_at(&m.content, m.width, self.byte(index));
        (x + m.dx, y + m.dy, h)
    }
}
