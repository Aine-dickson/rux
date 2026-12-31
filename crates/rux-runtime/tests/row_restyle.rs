//! A keyed row in which only what its own `:style` reads moved is restyled
//! where it is: the element is styled again and everything under it is kept.
//! Debug builds build the document again reusing nothing and panic on any
//! difference, so every test here is also that proof.

use rux_layout::Node;
use rux_runtime::Document;

/// A number no other test here has: the clock ticks too slowly for its
/// nanoseconds to differ between two tests that start together.
fn unique() -> usize {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn load(files: &[(&str, &str)]) -> Document {
    let dir = std::env::temp_dir().join(format!(
        "rux_row_restyle_{}_{}",
        std::process::id(),
        unique()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, source) in files {
        std::fs::write(dir.join(name), source).unwrap();
    }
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

fn all_text(doc: &Document) -> Vec<String> {
    let mut out = Vec::new();
    texts(&doc.root, &mut out);
    out
}

/// The shape of Mava's preview: a row element whose `:style` reads the item,
/// holding a component behind an `r-if`, in a box whose own `:style` reads
/// the same signal as the list.
const APP: &str = r#"<template><screen :style="frame.theme">
  <view class="page" :style="`width: ${frame.width}px`">
    <view class="item" r-for="it in frame.items" r-key="it.id" :style="`left: ${it.x}px; ${it.extra}`">
      <item-body r-if="it.at < bodies.length" :it="bodies[it.at]" />
    </view>
  </view>
</screen></template>
<script>
use item_body;
let bodies = signal([#{ name: "a" }, #{ name: "b" }]);
let frame = signal(#{ width: 100, theme: "", items: [
  #{ id: "1", at: 0, x: 1, extra: "" },
  #{ id: "2", at: 1, x: 2, extra: "" },
] });
</script>"#;

const BODY: &str = r#"<template><view><text>{{ it.name }} {{ count }}</text></view></template>
<script>
prop it: any;
let count = signal(0);
</script>"#;

/// Move every item, as a timeline's tick does.
const MOVE: &str = "let next = []; for i in frame.items { i.x += 10; next.push(i); } \
    frame = #{ width: frame.width, theme: frame.theme, items: next };";

fn preview() -> Document {
    load(&[("app.rux", APP), ("item-body.rux", BODY)])
}

#[test]
fn a_row_holding_a_component_is_kept_when_nothing_in_it_moved() {
    let mut d = preview();
    let same = "frame = #{ width: frame.width + 1, theme: frame.theme, items: frame.items };";
    assert!(d.apply_handler(same));
    // The screen and the box around the rows read it: the rows are not
    // looked at.
    let _ = d.take_work();
    assert!(d.apply_handler(same));
    let (work, _) = d.take_work();
    assert_eq!((work.elements_restyled, work.rows_built, work.rows_kept), (2, 0, 0), "{:?}", d.diagnostics().warnings);
    // One more item: every row is looked at, and those there are kept.
    let more = "let next = []; for i in frame.items { next.push(i); } \
        next.push(#{ id: `${next.length + 1}`, at: 9, x: 0, extra: \"\" }); \
        frame = #{ width: frame.width, theme: frame.theme, items: next };";
    // The first has nothing kept.
    assert!(d.apply_handler(more));
    let _ = d.take_work();
    assert!(d.apply_handler(more));
    let (work, _) = d.take_work();
    assert_eq!((work.rows_built, work.rows_kept), (1, 3));
    assert_eq!(all_text(&d), ["a 0", "b 0"]);
}

fn counts(d: &Document) -> (usize, usize, usize) {
    let (hits, misses) = d.row_reuse();
    (hits, misses, d.rows_restyled())
}

fn find<'a>(node: &'a Node, pred: &dyn Fn(&Node) -> bool) -> Option<&'a Node> {
    if pred(node) {
        return Some(node);
    }
    node.children.iter().find_map(|c| find(c, pred))
}

#[test]
fn moved_rows_are_restyled_and_keep_what_is_in_them() {
    let mut d = preview();
    // The first reconcile has nothing kept.
    assert!(d.apply_handler(MOVE));
    assert_eq!(counts(&d), (0, 2, 0));
    let before = format!("{:?}", d.root);
    assert!(d.apply_handler(MOVE));
    assert_eq!(counts(&d), (2, 0, 2), "{:?}", d.diagnostics().warnings);
    assert_ne!(format!("{:?}", d.root), before, "the boxes moved");
    // And again, from a kept row that was itself restyled.
    assert!(d.apply_handler(MOVE));
    assert_eq!(counts(&d), (2, 0, 2));
    assert_eq!(all_text(&d), ["a 0", "b 0"]);
}

#[test]
fn rows_that_changed_places_and_moved_are_restyled() {
    let mut d = preview();
    let swap = "let a = frame.items[0]; let b = frame.items[1]; a.x += 1; b.x += 1; \
        frame = #{ width: frame.width, theme: frame.theme, items: [b, a] };";
    assert!(d.apply_handler(swap));
    assert!(d.apply_handler(swap));
    assert_eq!(counts(&d), (2, 0, 2));
    assert_eq!(all_text(&d), ["a 0", "b 0"]);
}

#[test]
fn a_style_that_changes_what_the_children_inherit_builds_the_row() {
    let mut d = preview();
    assert!(d.apply_handler(MOVE));
    assert!(d.apply_handler(MOVE));
    let red = "let a = frame.items[0]; a.extra = \"color: red\"; \
        frame = #{ width: frame.width, theme: frame.theme, items: [a, frame.items[1]] };";
    assert!(d.apply_handler(red));
    assert_eq!(counts(&d), (1, 1, 0));
}

/// A list with nothing around it that reads its signal, so it is built on its
/// own and a kept row is moved from the live tree rather than copied.
fn list(row: &str) -> Document {
    let app = format!(
        r#"<template><screen><view>
  <view r-for="it in items" r-key="it.id" :style="`left: ${{it.x}}px`">{row}</view>
</view></screen></template>
<script>
use item_body;
let tick = signal(0);
let picked = signal("");
let items = signal([#{{ id: "1", x: 1, name: "a", body: #{{ name: "A" }} }}, #{{ id: "2", x: 2, name: "b", body: #{{ name: "B" }} }}]);
</script>"#
    );
    load(&[("app.rux", &app), ("item-body.rux", BODY)])
}

const SHIFT: &str = "let next = []; for i in items { i.x += 10; next.push(i); } items = next;";

#[test]
fn a_list_built_alone_restyles_and_its_bindings_still_follow() {
    let mut d = list(r#"<text>{{ it.name }} {{ tick }}</text><item-body :it="it.body" />"#);
    assert!(d.apply_handler(SHIFT));
    assert!(d.apply_handler(SHIFT));
    assert_eq!(counts(&d), (2, 0, 2), "{:?}", d.diagnostics().warnings);
    assert!(d.lists_built_alone() > 0);
    assert!(d.apply_handler("tick = 5;"));
    assert_eq!(all_text(&d)[0], "a 5");
    // Every row read `tick`, so each is built once, and restyled after that.
    assert!(d.apply_handler(SHIFT));
    assert_eq!(counts(&d), (0, 2, 0));
    assert!(d.apply_handler(SHIFT));
    assert_eq!(counts(&d), (2, 0, 2));
}

#[test]
fn a_changed_field_read_inside_builds_the_row() {
    let mut d = list(r#"<text>{{ it.name }} {{ it.x }}</text>"#);
    assert!(d.apply_handler(SHIFT));
    assert!(d.apply_handler(SHIFT));
    assert_eq!(counts(&d), (0, 2, 0));
    assert_eq!(all_text(&d), ["a 21", "b 22"]);
}

#[test]
fn an_item_handed_on_whole_builds_the_row() {
    let mut d = list(r#"<item-body :it="it" />"#);
    assert!(d.apply_handler(SHIFT));
    assert!(d.apply_handler(SHIFT));
    assert_eq!(counts(&d), (0, 2, 0));
}

#[test]
fn a_row_with_a_handler_of_its_own_is_built() {
    let mut d = list(r#"<view @tap="picked = it.name"><text>{{ it.name }}</text></view>"#);
    assert!(d.apply_handler(SHIFT));
    assert!(d.apply_handler(SHIFT));
    assert_eq!(counts(&d), (0, 2, 0));
    let tap = find(&d.root, &|n| n.on_tap.is_some()).and_then(|n| n.on_tap.clone()).expect("a row");
    assert!(d.apply_handler(&tap));
}

#[test]
fn a_nested_list_of_styled_rows_restyles_the_row_that_moved() {
    let mut d = list(
        r#"<view r-for="n in [1, 2]" r-key="n" :style="`top: ${n}px`"><text>{{ n }}</text></view>"#,
    );
    assert!(d.apply_handler(SHIFT));
    assert!(d.apply_handler(SHIFT));
    assert_eq!(d.rows_restyled(), 2, "{:?}", counts(&d));
}
