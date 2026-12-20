//! A `:class` or `:style` in the document's own markup that reads a signal is
//! built again on its own when that signal changes, not by building the whole
//! document. Debug builds build the whole document anyway, to check, and panic
//! on any difference in the tree or the bindings, so every test here is also a
//! proof that the element came out as a whole build makes it.

use rux_layout::{Background, Node};
use rux_runtime::Document;

fn doc(template: &str, style: &str, script: &str) -> Document {
    Document::from_source(&format!(
        "<template><screen>{template}</screen></template>\n<style>{style}</style>\n<script>\n{script}\n</script>"
    ))
    .expect("loads")
}

fn find<'a>(node: &'a Node, pred: &dyn Fn(&Node) -> bool) -> Option<&'a Node> {
    if pred(node) {
        return Some(node);
    }
    node.children.iter().find_map(|c| find(c, pred))
}

fn red(node: &Node) -> f32 {
    match &node.style.background {
        Some(Background::Color(c)) => c.r,
        _ => -1.0,
    }
}

fn reds(node: &Node, out: &mut Vec<f32>) {
    if node.style.background.is_some() {
        out.push(red(node));
    }
    for c in &node.children {
        reds(c, out);
    }
}

fn all_reds(d: &Document) -> Vec<f32> {
    let mut out = Vec::new();
    reds(&d.root, &mut out);
    out
}

const TOOLS: &str = "<view class=\"bar\">\
       <view class=\"tool\" r-for=\"t in tools\" r-key=\"t\" :class=\"{ on: tool == t }\" @tap=\"tool = t\">\
         <text>{{ t }}</text>\
       </view>\
     </view>\
     <view class=\"head\" :style=\"`left: ${time}px`\"></view>";
const TOOL_STYLE: &str = ".tool { background: #000000; } .tool.on { background: #ff0000; } .head { position: absolute; }";
const TOOL_SCRIPT: &str = "let tools = signal([\"a\", \"b\", \"c\"]);\nlet tool = signal(\"a\");\nlet time = signal(0);";

/// Switching the tool restyles the two rows whose class moved, each built on
/// its own, and builds nothing else.
#[test]
fn a_class_in_a_row_is_built_alone() {
    let mut d = doc(TOOLS, TOOL_STYLE, TOOL_SCRIPT);
    assert_eq!(all_reds(&d), [1.0, 0.0, 0.0]);
    let (whole, spliced) = (d.whole_builds(), d.splice_builds());
    assert!(d.apply_handler("tool = \"b\";"));
    assert_eq!(all_reds(&d), [0.0, 1.0, 0.0]);
    assert!(d.apply_handler("tool = \"c\";"));
    assert_eq!(all_reds(&d), [0.0, 0.0, 1.0]);
    assert_eq!((d.whole_builds(), d.splice_builds()), (whole, spliced), "no whole build");
    assert_eq!(d.styled_built_alone(), 2);
}

/// A `:style` outside any list is built alone too, and the node keeps the
/// place it had.
#[test]
fn a_style_is_built_alone() {
    let mut d = doc(TOOLS, TOOL_STYLE, TOOL_SCRIPT);
    let spliced = d.splice_builds();
    for t in 1..5 {
        assert!(d.apply_handler(&format!("time = {};", t * 10)));
    }
    assert_eq!(d.splice_builds(), spliced, "no whole build");
    assert_eq!(d.styled_built_alone(), 4);
    let head = find(&d.root, &|n| n.style.inset[3].is_some()).expect("the head");
    assert!(format!("{:?}", head.style.inset[3]).contains("40"), "{:?}", head.style.inset);
}

/// A row that moved is built by the whole build of its list once, and then
/// alone again from where it is now.
#[test]
fn a_row_that_moved_is_built_alone_where_it_is() {
    let mut d = doc(TOOLS, TOOL_STYLE, TOOL_SCRIPT);
    assert!(d.apply_handler("tools = [\"c\", \"a\", \"b\"];"));
    assert_eq!(all_reds(&d), [0.0, 1.0, 0.0]);
    assert!(d.apply_handler("tool = \"c\";"));
    assert_eq!(all_reds(&d), [1.0, 0.0, 0.0]);
    assert!(d.apply_handler("tool = \"b\";"));
    assert_eq!(all_reds(&d), [0.0, 0.0, 1.0]);
}

/// A custom property a `:style` sets is read by what is inside the element,
/// which is built with it.
#[test]
fn a_custom_property_reaches_inside() {
    let mut d = doc(
        "<view :style=\"`--accent: ${c}`\"><view class=\"swatch\"></view></view>",
        ".swatch { background: var(--accent); }",
        "let c = signal(\"#000000\");",
    );
    let spliced = d.splice_builds();
    assert!(d.apply_handler("c = \"#ff0000\";"));
    assert_eq!(all_reds(&d), [1.0]);
    assert_eq!(d.splice_builds(), spliced, "no whole build");
    assert_eq!(d.styled_built_alone(), 1);
}

/// A rule that reads the element before, like `.on + .tool`, can restyle the
/// next row when this one's class moves, so the whole document is built.
#[test]
fn a_rule_on_siblings_builds_the_whole_document() {
    let mut d = doc(TOOLS, &format!("{TOOL_STYLE} .on + .tool {{ background: #800000; }}"), TOOL_SCRIPT);
    let spliced = d.splice_builds();
    assert!(d.apply_handler("tool = \"b\";"));
    assert_eq!(all_reds(&d)[1], 1.0);
    assert_eq!(d.splice_builds(), spliced + 1);
    assert_eq!(d.styled_built_alone(), 0);
}

/// An `r-if` inside the element comes with it.
#[test]
fn what_shows_inside_comes_with_it() {
    let mut d = doc(
        "<view :class=\"{ open: n > 0 }\"><text r-if=\"n > 1\">many</text><text>{{ n }}</text></view>",
        ".open { background: #ff0000; }",
        "let n = signal(0);",
    );
    let spliced = d.splice_builds();
    assert!(d.apply_handler("n = 1;"));
    assert!(d.apply_handler("n = 2;"));
    let many = find(&d.root, &|n| n.text.as_ref().is_some_and(|t| t.text == "many"));
    assert!(many.is_some());
    assert_eq!(d.splice_builds(), spliced, "no whole build");
}

/// The words a button is named by follow a patch of its text, with nothing
/// built: a screen reader heard the count from before.
#[test]
fn a_patched_text_renames_its_button() {
    let mut d = doc("<view @tap=\"count++\"><text>tapped {{ count }}</text></view>", "", "let count = signal(0);");
    let builds = d.whole_builds();
    assert!(d.apply_handler("count = 3;"));
    let button = find(&d.root, &|n| n.on_tap.is_some()).expect("the button");
    assert_eq!(button.access.label.as_deref(), Some("tapped 3"));
    assert_eq!(button.children[0].access.label.as_deref(), Some("tapped 3"));
    assert_eq!(d.whole_builds(), builds);
}
