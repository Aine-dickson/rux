//! The pointer moving between component rows, and a list of components
//! changing one row, build only what they reach, not the whole document.
//! Debug builds build the whole document anyway, to check, and panic on any
//! difference in the tree or the bindings.

use rux_layout::{Background, Node};
use rux_runtime::{Document, InteractionState};

/// A number no other test here has: the clock ticks too slowly for its
/// nanoseconds to differ between two tests that start together.
fn unique() -> usize {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A document with a component file beside it, loaded from disk.
fn with_component(app: &str, name: &str, component: &str) -> Document {
    let dir = std::env::temp_dir().join(format!(
        "rux_batch_alone_{}_{}",
        std::process::id(),
        unique()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.rux"), app).unwrap();
    std::fs::write(dir.join(format!("{name}.rux")), component).unwrap();
    let d = Document::load(dir.join("app.rux"));
    let _ = std::fs::remove_dir_all(&dir);
    d.expect("loads")
}

fn texts(node: &Node, out: &mut Vec<String>) {
    if let Some(t) = &node.text {
        out.push(t.text.clone());
    }
    for c in &node.children {
        texts(c, out);
    }
}

fn all_text(d: &Document) -> Vec<String> {
    let mut out = Vec::new();
    texts(&d.root, &mut out);
    out
}

fn reds(node: &Node, out: &mut Vec<f32>) {
    if let Some(Background::Color(c)) = &node.style.background {
        out.push(c.r);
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

fn hovering(path: &[usize]) -> InteractionState {
    InteractionState { hovered: Some(path.to_vec()), ..InteractionState::default() }
}

const LIST_APP: &str = "<template><screen>\
       <text>{{ title }}</text>\
       <view class=\"list\"><item-row r-for=\"item in items\" r-key=\"item.id\" :name=\"item.name\" /></view>\
     </screen></template>\n\
     <script>\nuse item_row;\nlet title = signal(\"list\");\n\
     let items = signal([#{ id: 1, name: \"a\" }, #{ id: 2, name: \"b\" }, #{ id: 3, name: \"c\" }]);\n</script>";

const ROW: &str = "<template><view class=\"row\" @tap=\"count++\"><text>{{ name }} {{ count }}</text></view></template>\n\
     <style>.row { background: #000000; } .row:hover { background: #ff0000; }</style>\n\
     <script>\nprop name: string;\nlet count = signal(0);\nmounted { print(`in ${name}`); }\nunmounted { print(`out ${name}`); }\n</script>";

/// Moving the pointer from one row to the next restyles those two rows,
/// each expanded on its own, and nothing else.
#[test]
fn hover_between_rows_builds_only_those_rows() {
    let mut d = with_component(LIST_APP, "item-row", ROW);
    let row = |i: usize| [1, i];
    assert!(d.set_interaction(hovering(&row(0))));
    assert_eq!(all_reds(&d), [1.0, 0.0, 0.0]);
    let whole = d.splice_builds();
    assert!(d.set_interaction(hovering(&row(1))));
    assert_eq!(all_reds(&d), [0.0, 1.0, 0.0]);
    assert!(d.set_interaction(hovering(&[1, 2, 0])), "onto the row's text");
    assert_eq!(all_reds(&d), [0.0, 0.0, 1.0]);
    assert_eq!(d.splice_builds(), whole, "no whole build");
    assert_eq!(d.restyled_alone(), 2);
}

/// A row's own state survives being expanded again for a hover.
#[test]
fn a_hovered_row_keeps_its_state() {
    let mut d = with_component(LIST_APP, "item-row", ROW);
    let first = d.root.children[1].children[0].on_tap.clone().unwrap();
    let instance = d.root.children[1].children[0].instance.clone();
    d.apply_handler_in(&first, instance.as_deref());
    assert!(d.set_interaction(hovering(&[1, 0])));
    assert!(d.set_interaction(hovering(&[1, 1])));
    assert_eq!(all_text(&d), ["list", "a 1", "b 0", "c 0"]);
}

/// A rule that reads a sibling's state builds the whole document.
#[test]
fn a_sibling_rule_on_hover_builds_the_whole_document() {
    let row = ROW.replace(".row:hover { background: #ff0000; }", ".row:hover { background: #ff0000; } .row:hover + .row { background: #800000; }");
    let mut d = with_component(LIST_APP, "item-row", &row);
    assert!(d.set_interaction(hovering(&[1, 0])));
    assert!(d.set_interaction(hovering(&[1, 1])));
    assert_eq!(d.restyled_alone(), 0);
}

/// One row of a list of components changing builds only that list, and
/// reuses the rows that held.
#[test]
fn a_changed_row_of_components_builds_only_its_list() {
    let mut d = with_component(LIST_APP, "item-row", ROW);
    let whole = d.splice_builds();
    assert!(d.apply_handler("let xs = items; xs[1] = #{ id: 2, name: \"B\" }; items = xs;"));
    assert_eq!(all_text(&d), ["list", "a 0", "B 0", "c 0"]);
    assert!(d.apply_handler("let xs = items; xs[1] = #{ id: 2, name: \"bb\" }; items = xs;"));
    assert_eq!(all_text(&d), ["list", "a 0", "bb 0", "c 0"]);
    assert_eq!(d.splice_builds(), whole, "no whole build");
    assert!(d.lists_built_alone() >= 2);
}

/// Rows that come and go mount and unmount their instances, as a whole
/// build does, and the rest keep their state.
#[test]
fn rows_that_come_and_go_mount_and_unmount() {
    let mut d = with_component(LIST_APP, "item-row", ROW);
    let first = d.root.children[1].children[0].on_tap.clone().unwrap();
    let instance = d.root.children[1].children[0].instance.clone();
    d.apply_handler_in(&first, instance.as_deref());
    assert!(d.apply_handler("items = [items[0], items[2], #{ id: 4, name: \"d\" }];"));
    assert_eq!(all_text(&d), ["list", "a 1", "c 0", "d 0"]);
    let prints = d.diagnostics().prints.join("|");
    assert!(prints.contains("out b"), "{prints}");
    assert!(prints.contains("in d"), "{prints}");
    assert!(d.apply_handler("items = [items[2], items[0]];"));
    assert_eq!(all_text(&d), ["list", "d 0", "a 1"]);
}
