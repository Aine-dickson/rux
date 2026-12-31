//! `r-keep`: what a closed `r-if` holds stays alive. Debug builds build the
//! document again reusing nothing and panic on any difference, so every test
//! here is also that proof.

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
        "rux_keep_{}_{}",
        std::process::id(),
        unique()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, source) in files {
        std::fs::create_dir_all(dir.join(name).parent().unwrap()).unwrap();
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

fn all(doc: &Document) -> Vec<String> {
    let mut out = Vec::new();
    texts(&doc.root, &mut out);
    out
}

/// What is on screen, without the log, which each test shows first.
fn shown(doc: &Document) -> String {
    all(doc)[1..].join("|")
}

/// What was mounted and unmounted, in order.
fn log(doc: &Document) -> String {
    all(doc)[0].trim_end_matches(';').to_string()
}

/// The first tap handler in the tree, with the instance it runs in.
fn tap(doc: &mut Document) {
    fn find(n: &Node, inside: Option<&str>) -> Option<(rux_layout::Handler, Option<String>)> {
        let inside = n.instance.as_deref().or(inside);
        if let Some(h) = &n.on_tap {
            return Some((h.clone(), inside.map(str::to_string)));
        }
        n.children.iter().find_map(|c| find(c, inside))
    }
    let (handler, instance) = find(&doc.root, None).expect("something to tap");
    doc.apply_handler_in(&handler, instance.as_deref());
}

fn warnings(doc: &Document) -> String {
    doc.diagnostics().warnings.iter().map(|w| w.message.clone()).collect::<Vec<_>>().join("\n")
}

/// What the components' effects read: a store, which they can see.
const CLOCK: &str = "<script>\nexport let beats = signal(0);\nexport let log = signal(\"\");\n</script>";

const COUNTER: &str = r#"<template><view>
  <view @tap="count += 1"><text>{{ name }} {{ count }} {{ seen }}</text></view>
  <text r-for="n in names" r-key="n">{{ n }}</text>
</view></template>
<script>
use stores::clock;
prop name: string;
prop names: any;
let count = signal(0);
let seen = signal(0);
effect { seen = clock.beats; }
mounted { clock.log += `in ${name};`; }
unmounted { clock.log += `out ${name};`; }
</script>"#;

fn app(body: &str) -> Document {
    let app = format!(
        r#"<template><screen><text>{{{{ clock.log }}}}</text>{body}</screen></template>
<script>
use counter;
use stores::clock;
let open = signal(true);
let outer = signal(true);
let title = signal("a");
let names = signal(["x", "y"]);
let rows = signal(["one", "two"]);
</script>"#
    );
    load(&[("app.rux", &app), ("counter.rux", COUNTER), ("stores/clock.rux", CLOCK)])
}

#[test]
fn state_stays_and_nothing_is_mounted_again() {
    let mut d = app(r#"<counter :name="title" :names="names" r-if="open" r-keep />"#);
    assert_eq!(log(&d), "in a", "{}", warnings(&d));
    tap(&mut d);
    assert_eq!(shown(&d), "a 1 0|x|y");
    assert!(d.apply_handler("open = false;"));
    assert_eq!(shown(&d), "");
    assert!(d.apply_handler("open = true;"));
    assert_eq!(shown(&d), "a 1 0|x|y", "{}", warnings(&d));
    assert_eq!(log(&d), "in a", "{}", warnings(&d));
}

#[test]
fn without_it_state_is_lost() {
    let mut d = app(r#"<counter :name="title" :names="names" r-if="open" />"#);
    tap(&mut d);
    d.apply_handler("open = false;");
    d.apply_handler("open = true;");
    assert_eq!(shown(&d), "a 0 0|x|y");
    assert_eq!(log(&d), "in a;out a;in a", "{}", warnings(&d));
}

#[test]
fn what_moved_while_it_was_closed_is_there_when_it_opens() {
    let mut d = app(r#"<counter :name="title" :names="names" r-if="open" r-keep />"#);
    d.apply_handler("open = false;");
    d.apply_handler(r#"title = "b";"#);
    d.apply_handler(r#"names = ["y", "z"];"#);
    d.apply_handler("clock.beats = 3;");
    d.apply_handler("open = true;");
    assert_eq!(shown(&d), "b 0 3|y|z", "{}", warnings(&d));
}

#[test]
fn it_goes_with_the_element_around_it() {
    let mut d = app(r#"<view r-if="outer"><counter :name="title" :names="names" r-if="open" r-keep /></view>"#);
    d.apply_handler("open = false;");
    assert_eq!(log(&d), "in a", "{}", warnings(&d));
    d.apply_handler("outer = false;");
    assert_eq!(log(&d), "in a;out a", "{}", warnings(&d));
    d.apply_handler("outer = true; open = true;");
    assert_eq!(log(&d), "in a;out a;in a", "{}", warnings(&d));
}

#[test]
fn it_holds_what_is_inside_a_plain_element() {
    let mut d = app(
        r#"<view r-if="open" r-keep><counter :name="title" :names="names" /></view><text r-else>shut</text>"#,
    );
    tap(&mut d);
    d.apply_handler("open = false;");
    assert_eq!(shown(&d), "shut");
    d.apply_handler("open = true;");
    assert_eq!(shown(&d), "a 1 0|x|y", "{}", warnings(&d));
    assert_eq!(log(&d), "in a", "{}", warnings(&d));
}

#[test]
fn each_row_keeps_its_own_and_a_row_that_leaves_takes_it() {
    let mut d = app(
        r#"<view r-for="row in rows" r-key="row"><counter :name="row" :names="names" r-if="open" r-keep /></view>"#,
    );
    tap(&mut d);
    d.apply_handler("open = false;");
    d.apply_handler(r#"rows = ["one"];"#);
    assert_eq!(log(&d), "in one;in two;out two", "{}", warnings(&d));
    d.apply_handler("open = true;");
    assert_eq!(shown(&d), "one 1 0|x|y");
    assert_eq!(log(&d), "in one;in two;out two", "{}", warnings(&d));
}

#[test]
fn a_component_holding_one_takes_it_when_it_leaves() {
    let holder = r#"<template><view><counter name="in-holder" :names="[]" r-if="open" r-keep /></view></template>
<script>
use counter;
prop open: bool;
</script>"#;
    let app = r#"<template><screen><text>{{ clock.log }}</text><holder :open="open" r-if="outer" /></screen></template>
<script>
use holder;
use stores::clock;
let open = signal(true);
let outer = signal(true);
</script>"#;
    let mut d = load(&[("app.rux", app), ("counter.rux", COUNTER), ("holder.rux", holder), ("stores/clock.rux", CLOCK)]);
    assert_eq!(log(&d), "in in-holder", "{}", warnings(&d));
    d.apply_handler("open = false;");
    assert_eq!(log(&d), "in in-holder", "{}", warnings(&d));
    d.apply_handler("outer = false;");
    assert_eq!(log(&d), "in in-holder;out in-holder", "{}", warnings(&d));
}

#[test]
fn it_says_when_it_does_nothing() {
    let d = app(r#"<counter :name="title" :names="names" r-keep />"#);
    assert!(warnings(&d).contains("`r-keep` on <counter> does nothing"), "{}", warnings(&d));
}
