//! A layout told what the document changed builds only that, and takes the
//! rest from the frame before (`LayoutState::lay_out_touched`). Debug builds
//! lay every frame out again whole and panic on any difference in paints,
//! regions or metrics, so each test here is also a proof that what was taken
//! is what a whole layout makes.

use rux_layout::{LayoutState, Node};
use rux_runtime::Document;

fn doc(template: &str, style: &str, script: &str) -> Document {
    Document::from_source(&format!(
        "<template><screen>{template}</screen></template>\n<style>{style}</style>\n<script>\n{script}\n</script>"
    ))
    .expect("loads")
}

/// One frame, as the shell lays it out: told what changed since the last.
fn frame(d: &Document, layout: &mut LayoutState, text: &mut rux_text::TextEngine) -> rux_layout::Layout {
    let touched = layout.laid_out_revision().and_then(|r| Some((r, d.root.touched_since(r)?)));
    layout.lay_out_touched(&d.root, d.root.revision(), touched, 800.0, 600.0, &[], &mut rux_paint::EngineMeasure(text))
}

fn texts(node: &Node, out: &mut Vec<String>) {
    if let Some(t) = &node.text {
        out.push(t.text.clone());
    }
    for c in &node.children {
        texts(c, out);
    }
}

const LIST: &str = "<view class=\"bar\">\
       <view class=\"tool\" r-for=\"t in tools\" r-key=\"t\" :class=\"{ on: tool == t }\"><text>{{ t }}</text></view>\
     </view>\
     <view class=\"rows\"><view class=\"row\" r-for=\"r in rows\" r-key=\"r\"><text>row {{ r }}</text></view></view>\
     <text class=\"title\">{{ title }}</text>\
     <view class=\"dock\"><view class=\"head\" :style=\"`left: ${time}px`\"></view><view class=\"free\"></view></view>";
const STYLE: &str = ".tool { padding: 4px; } .tool.on { background: #ff0000; } .dock { position: relative; height: 40px; } \
                     .head { position: absolute; top: 0; width: 2px; height: 40px; background: #00ff00; } \
                     .free { position: absolute; width: 4px; height: 4px; }";
const SCRIPT: &str = "let tools = signal([\"a\", \"b\", \"c\"]);\nlet tool = signal(\"a\");\nlet time = signal(0);\n\
                      let title = signal(\"hello\");\nlet rows = signal([1, 2, 3, 4]);";

/// A moved playhead, a switched tool and a new title each build only what
/// they reach, and everything else is taken whole.
#[test]
fn a_change_builds_only_what_it_reaches() {
    let mut d = doc(LIST, STYLE, SCRIPT);
    let (mut layout, mut text) = (LayoutState::new(), rux_text::TextEngine::new());
    frame(&d, &mut layout, &mut text);
    assert_eq!(layout.taken_whole(), 0, "the first frame builds everything");
    for (i, change) in ["time = 10;", "tool = \"b\";", "title = \"world\";", "time = 20; tool = \"c\";"].iter().enumerate() {
        assert!(d.apply_handler(*change));
        frame(&d, &mut layout, &mut text);
        assert!(layout.taken_whole() > 0, "change {i} took nothing whole");
    }
    let mut out = Vec::new();
    texts(&d.root, &mut out);
    assert!(out.contains(&"world".to_string()));
}

/// Rows that move, come and go are built where they changed, and the
/// layout still matches a whole one.
#[test]
fn rows_that_move_come_and_go() {
    let mut d = doc(LIST, STYLE, SCRIPT);
    let (mut layout, mut text) = (LayoutState::new(), rux_text::TextEngine::new());
    frame(&d, &mut layout, &mut text);
    for change in [
        "rows = [4, 1, 2, 3];",
        "rows = [4, 1, 2, 3, 5];",
        "rows = [1, 3];",
        "title = \"after\";",
        "rows = [];",
        "rows = [7, 8];",
    ] {
        assert!(d.apply_handler(change));
        frame(&d, &mut layout, &mut text);
    }
}

/// An absolutely positioned box with no inset sits where it would have been
/// in the flow, which is worked out after the build, and so it is built
/// again on every frame that builds anything, with what it sits after.
#[test]
fn a_box_at_its_static_place_follows_what_moves_before_it() {
    let mut d = doc(
        "<view class=\"wrap\"><view class=\"grow\" :style=\"`height: ${h}px`\"></view><view class=\"pin\"></view></view><text>{{ n }}</text>",
        ".wrap { position: relative; } .pin { position: absolute; width: 5px; height: 5px; }",
        "let h = signal(10);\nlet n = signal(0);",
    );
    let (mut layout, mut text) = (LayoutState::new(), rux_text::TextEngine::new());
    frame(&d, &mut layout, &mut text);
    for change in ["h = 30;", "n = 1;", "h = 5;", "n = 2;"] {
        assert!(d.apply_handler(change));
        frame(&d, &mut layout, &mut text);
    }
}

/// A frame laid out without being told, or told about a revision it did not
/// lay out, builds everything, and the next told one picks up from there.
#[test]
fn not_told_builds_everything() {
    let mut d = doc(LIST, STYLE, SCRIPT);
    let (mut layout, mut text) = (LayoutState::new(), rux_text::TextEngine::new());
    frame(&d, &mut layout, &mut text);
    assert!(d.apply_handler("time = 5;"));
    let r = d.root.revision();
    layout.lay_out_revision(&d.root, r, 800.0, 600.0, &[], &mut rux_paint::EngineMeasure(&mut text));
    assert!(d.apply_handler("tool = \"c\";"));
    // Told about a revision this layout never saw.
    layout.lay_out_touched(&d.root, d.root.revision(), Some((1, Vec::new())), 800.0, 600.0, &[], &mut rux_paint::EngineMeasure(&mut text));
    assert_eq!(layout.taken_whole(), 0);
    assert!(d.apply_handler("time = 9;"));
    frame(&d, &mut layout, &mut text);
    assert!(layout.taken_whole() > 0);
}

/// A write the document cannot place, like a focus move, says so, and the
/// frame after it builds everything.
#[test]
fn a_write_anywhere_builds_everything() {
    let mut d = doc(LIST, STYLE, SCRIPT);
    let (mut layout, mut text) = (LayoutState::new(), rux_text::TextEngine::new());
    frame(&d, &mut layout, &mut text);
    let r = layout.laid_out_revision().expect("laid out");
    d.root.get_mut();
    assert!(d.root.touched_since(r).is_none());
    frame(&d, &mut layout, &mut text);
    assert_eq!(layout.taken_whole(), 0);
}
