//! A keyed row is kept past what it cannot see: a value of its component's
//! own that it never names, and an interaction state above it that no rule
//! tests from below. Debug builds build the document again reusing nothing
//! and panic on any difference, so every test here is also that proof.

use rux_layout::Node;
use rux_runtime::{Document, InteractionState};

/// A number no other test here has: the clock ticks too slowly for its
/// nanoseconds to differ between two tests that start together.
fn unique() -> usize {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn load(files: &[(&str, &str)]) -> Document {
    let dir = std::env::temp_dir().join(format!(
        "rux_row_unread_{}_{}",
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

/// A pane with a computed of its own, as Mava's properties pane has the
/// selected layer, and rows that do not all name it.
fn app(style: &str) -> String {
    format!(
        r#"<template><screen><view class="pane"><pane :view="view" /></view></screen></template>
<script>
use pane;
let view = signal(#{{ title: "a", names: ["x", "y"] }});
</script>
<style>{style}</style>"#
    )
}

fn pane(row: &str) -> String {
    format!(
        r#"<template><view>
  <text>{{{{ shouted }}}}</text>
  <view class="item" r-for="n in view.names" r-key="n">{row}</view>
</view></template>
<script>
prop view: any;
computed shouted = view.title + "!";
fn label(n) {{ return n + shouted; }}
</script>"#
    )
}

fn open(style: &str, row: &str) -> Document {
    let mut d = load(&[("app.rux", &app(style)), ("pane.rux", &pane(row))]);
    // The first reconcile has nothing kept.
    assert!(d.apply_handler(r#"view = #{ title: "b", names: view.names };"#));
    d
}

const RENAME: &str = r#"view = #{ title: "c", names: view.names };"#;

#[test]
fn a_value_the_rows_never_name_keeps_them() {
    let mut d = open("", "<text>{{ n }}</text>");
    assert!(d.apply_handler(RENAME));
    assert_eq!(d.row_reuse(), (2, 0), "{:?}", d.diagnostics().warnings);
    assert_eq!(all_text(&d), ["c!", "x", "y"]);
}

#[test]
fn a_value_a_row_names_builds_it() {
    let mut d = open("", "<text>{{ n }} {{ shouted }}</text>");
    assert!(d.apply_handler(RENAME));
    assert_eq!(d.row_reuse(), (0, 2), "{:?}", d.diagnostics().warnings);
    assert_eq!(all_text(&d), ["c!", "x c!", "y c!"]);
}

#[test]
fn a_value_read_by_a_fn_a_row_names_builds_it() {
    let mut d = open("", "<text>{{ label(n) }}</text>");
    assert!(d.apply_handler(RENAME));
    assert_eq!(d.row_reuse(), (0, 2), "{:?}", d.diagnostics().warnings);
    assert_eq!(all_text(&d), ["c!", "xc!", "yc!"]);
}

/// The pointer on the box around the pane, not on a row.
fn hover_pane(d: &mut Document) {
    d.set_interaction(InteractionState { hovered: Some(vec![0]), ..Default::default() });
}

#[test]
fn a_hover_above_that_a_rule_tests_builds_the_rows() {
    let mut d = open(".pane:hover .item { width: 10px; }", "<text>{{ n }}</text>");
    hover_pane(&mut d);
    assert_eq!(d.row_reuse(), (0, 2), "{:?}", d.diagnostics().warnings);
}

/// A `:style` and a list reading one signal, which the whole document is
/// built for, beside a pane in a box of its own.
fn open_whole(style: &str) -> Document {
    let app = format!(
        r#"<template><screen :style="page.theme">
  <view class="pane"><pane :view="view" /></view>
  <view r-for="t in page.tabs" r-key="t"><text>{{{{ t }}}}</text></view>
</screen></template>
<script>
use pane;
let page = signal(#{{ theme: "", tabs: ["one"] }});
let view = signal(#{{ title: "a", names: ["x", "y"] }});
</script>
<style>{style}</style>"#
    );
    let mut d = load(&[("app.rux", &app), ("pane.rux", &pane("<text>{{ n }}</text>"))]);
    assert!(d.apply_handler(r#"view = #{ title: "b", names: view.names };"#));
    d
}

const WHOLE: &str = r#"page = #{ theme: "width: 300px", tabs: ["one", "two"] };"#;

/// The pane is kept by that build, and so does not ask for its rows. They are
/// still there when it is next expanded.
#[test]
fn a_kept_instance_keeps_its_rows_through_a_whole_build() {
    let mut d = open_whole("");
    assert!(d.apply_handler(WHOLE));
    assert_eq!(d.component_reuse(), (1, 0), "the pane was kept");
    assert!(d.apply_handler(r#"view = #{ title: "b", names: ["x", "y", "z"] };"#));
    assert_eq!(d.row_reuse(), (2, 1), "{:?}", d.diagnostics().warnings);
    assert_eq!(all_text(&d), ["b!", "x", "y", "z", "one", "two"]);
}

/// The pointer is over the box around the pane when the document is built.
/// The rules test a hover from below, but not on that box.
#[test]
fn a_hover_above_that_no_rule_can_test_keeps_the_instance() {
    let mut d = open_whole(".item:hover { color: red; } .pane:hover { width: 10px; } .other:hover .item { width: 1px; }");
    // The pane's own rule restyles for the pointer, by a whole build.
    hover_pane(&mut d);
    assert_eq!(d.component_reuse(), (1, 0), "{:?}", d.diagnostics().warnings);
    assert!(d.apply_handler(WHOLE));
    assert_eq!(all_text(&d), ["b!", "x", "y", "one", "two"]);
}

/// A pane whose rows call a `fn` that reads one field of a prop.
fn through_fn(body: &str) -> String {
    format!(
        r#"<template><view>
  <text>{{{{ view.title }}}}</text>
  <view class="item" r-for="n in view.names" r-key="n"><text>{{{{ label(n) }}}}</text></view>
</view></template>
<script>
prop view: any;
{body}
</script>"#
    )
}

fn open_fn(body: &str) -> Document {
    let app = r#"<template><screen><pane :view="view" /></screen></template>
<script>
use pane;
let view = signal(#{ title: "a", mark: "?", names: ["x", "y"] });
</script>"#;
    let mut d = load(&[("app.rux", app), ("pane.rux", &through_fn(body))]);
    assert!(d.apply_handler(r#"view = #{ title: "b", mark: view.mark, names: view.names };"#));
    d
}

const RETITLE: &str = r#"view = #{ title: "c", mark: view.mark, names: view.names };"#;
const REMARK: &str = r#"view = #{ title: view.title, mark: "!", names: view.names };"#;

#[test]
fn a_fn_the_rows_call_is_compared_on_the_fields_it_reads() {
    let mut d = open_fn("fn label(n: string) { return n + mark(); }\nfn mark() { return view.mark; }");
    assert!(d.apply_handler(RETITLE));
    assert_eq!(d.row_reuse(), (2, 0), "{:?}", d.diagnostics().warnings);
    assert_eq!(all_text(&d), ["c", "x?", "y?"]);
    assert!(d.apply_handler(REMARK));
    assert_eq!(all_text(&d), ["c", "x!", "y!"]);
}

#[test]
fn a_fn_that_takes_the_prop_whole_is_compared_whole() {
    let mut d = open_fn("fn label(n: string) { return n + end(view); }\nfn end(v: any) { return v.title; }");
    assert!(d.apply_handler(RETITLE));
    assert_eq!(all_text(&d), ["c", "xc", "yc"]);
}
