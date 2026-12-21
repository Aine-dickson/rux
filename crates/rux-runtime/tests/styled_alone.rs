//! A `:class` or `:style` in the document's own markup or in a component's own
//! template that reads a signal is built again on its own when that signal
//! changes, not by building the whole document. Debug builds build the whole document anyway, to check, and panic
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

mod in_components {
    use std::fs;
    use std::path::PathBuf;

    use rux_runtime::Document;

    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn project(files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rux_styled_in_comp_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ));
        let _ = fs::remove_dir_all(&dir);
        for (rel, body) in files {
            let path = dir.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, body).unwrap();
        }
        dir
    }

    fn texts(n: &rux_layout::Node) -> Vec<String> {
        let mut out: Vec<String> = n.text.iter().map(|t| t.text.trim().to_string()).collect();
        for c in &n.children {
            out.extend(texts(c));
        }
        out
    }

    fn lefts(n: &rux_layout::Node, out: &mut Vec<String>) {
        if let Some(left) = n.style.inset[3] {
            out.push(format!("{left:?}"));
        }
        for c in &n.children {
            lefts(c, out);
        }
    }

    fn tap_first(doc: &mut Document, label: &str) {
        fn find<'a>(n: &'a rux_layout::Node, l: &str) -> Option<&'a rux_layout::Node> {
            if n.on_tap.is_some() && texts(n).iter().any(|t| t == l) {
                return Some(n);
            }
            n.children.iter().find_map(|c| find(c, l))
        }
        let node = find(&doc.root, label).unwrap_or_else(|| panic!("nothing says {label}")).clone();
        assert!(doc.apply_handler_in(&node.on_tap.clone().unwrap(), node.instance.as_deref()));
    }

    const UI: &str = "<script>\nexport let x: int = signal(0);\nexport fn setX(v: int) { x = v; }\n</script>";
    const PANE: &str = "<template><view class=\"pane\">\
        <view @tap=\"n = n + 1\"><text>inc {{ label }}</text></view>\
        <view class=\"ghost\" :style=\"`left: ${ui.x}px`\"><text>{{ label }} {{ n }}</text></view>\
        </view></template>\n\
        <style>\n.ghost { position: absolute; }\n</style>\n\
        <script>\nuse stores::ui;\nprop label: string;\nlet n = signal(0);\n</script>";
    const APP: &str = "<template><screen><pane label=\"a\" /><pane label=\"b\" /></screen></template>\n\
        <script>\nuse components::pane;\nuse stores::ui;\n</script>";

    /// A `:style` in a component's own template that reads a store's signal
    /// is built again on its own, in each instance, with no whole build.
    #[test]
    fn a_style_in_a_component_is_built_alone() {
        let dir = project(&[("stores/ui.rux", UI), ("components/pane.rux", PANE), ("app.rux", APP)]);
        let mut d = Document::load(dir.join("app.rux")).expect("loads");
        let (whole, spliced, alone) = (d.whole_builds(), d.splice_builds(), d.styled_built_alone());
        for v in 1..4 {
            assert!(d.apply_handler(&format!("ui.setX({});", v * 10)));
        }
        assert_eq!((d.whole_builds(), d.splice_builds()), (whole, spliced), "no whole build");
        assert_eq!(d.styled_built_alone() - alone, 3);
        let mut out = Vec::new();
        lefts(&d.root, &mut out);
        assert_eq!(out.len(), 2, "{out:?}");
        assert!(out.iter().all(|l| l.contains("30")), "{out:?}");
    }

    /// Built alone, it reads the instance's state as it is now, not as it
    /// was when the element was last built: the text inside moved with its
    /// own patch in between.
    #[test]
    fn a_style_in_a_component_reads_the_state_as_it_is_now() {
        let dir = project(&[("stores/ui.rux", UI), ("components/pane.rux", PANE), ("app.rux", APP)]);
        let mut d = Document::load(dir.join("app.rux")).expect("loads");
        tap_first(&mut d, "inc b");
        tap_first(&mut d, "inc b");
        assert!(texts(&d.root).iter().any(|t| t == "b 2"), "{:?}", texts(&d.root));
        assert!(d.apply_handler("ui.setX(5);"));
        let shown = texts(&d.root);
        assert!(shown.iter().any(|t| t == "b 2") && shown.iter().any(|t| t == "a 0"), "{shown:?}");
    }
}
