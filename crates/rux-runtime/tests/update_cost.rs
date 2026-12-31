//! What an update costs, counted: the rows and components built, and the
//! bindings read again. The counts do not depend on the machine, so they are
//! the budget; the time is printed beside them and never tested:
//!
//! `cargo test -p rux-runtime --release --test update_cost -- --nocapture`
//!
//! Each case is ordinary code on a page of 100 rows, changed in one place.

use rux_runtime::Document;
use rux_style::Work;

fn load(files: &[(&str, &str)]) -> Document {
    // The reasons a row was built are gathered only while profiling.
    std::env::set_var("RUX_PROFILE", "1");
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rux_update_cost_{}_{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, source) in files {
        std::fs::write(dir.join(name), source).unwrap();
    }
    let d = Document::load(dir.join("app.rux"));
    let _ = std::fs::remove_dir_all(&dir);
    let d = d.expect("loads");
    assert!(d.diagnostics().warnings.is_empty(), "{:?}", d.diagnostics().warnings);
    d
}

const NOTHING: Work = Work { rows_built: 0, rows_kept: 0, rows_restyled: 0, elements_built: 0, elements_restyled: 0, expanded: 0, copied: 0 };

/// What one update did.
#[derive(Debug, PartialEq)]
struct Cost {
    work: Work,
    /// Bindings read again in place.
    bindings: usize,
    /// Times the whole document was built.
    whole: usize,
}

fn instance_of(n: &rux_layout::Node, class: &str) -> Option<String> {
    let found = n.instance.as_deref().filter(|i| i.contains(class)).map(str::to_string);
    found.or_else(|| n.children.iter().find_map(|c| instance_of(c, class)))
}

/// The work of one `change` run in `instance`, once the rows are kept: the
/// first builds of a page have nothing to keep from.
fn cost(d: &mut Document, name: &str, instance: Option<&str>, change: &str) -> Cost {
    for _ in 0..3 {
        assert!(d.apply_handler_in(change, instance), "the change changes something");
    }
    let whole = d.whole_builds() + d.splice_builds();
    let _ = d.take_work();
    let _ = rux_script::profile::take();
    let start = std::time::Instant::now();
    assert!(d.apply_handler_in(change, instance));
    let took = start.elapsed();
    let (work, bindings) = d.take_work();
    let why = rux_script::profile::take().built_again;
    eprintln!("{name}: {work:?}, {bindings} bindings in {:.2} ms, {why:?}", took.as_secs_f64() * 1e3);
    Cost { work, bindings, whole: d.whole_builds() + d.splice_builds() - whole }
}

const STAGE: &str = r#"<view>
  <view class="item" r-for="(it, at) in items" r-key="it.id" :style="`left: ${it.x}px; ${movedBy(at)}`" @tap="pick(it.id)" @drag="pull(it, event.x)">
    <text>{{ it.name }}</text>
    CONTENTS
  </view>
  <text>{{ picked }}</text>
</view>"#;

const STAGE_SCRIPT: &str = r#"
type Item = { id: string, x: float, name: string };
fn make(): Item[] { let made: Item[] = []; for i in 0..100 { made.push({ id: `n${i}`, x: i, name: `item ${i}` }); } return made; }
let items = signal(make());
let picked = signal("");
let moved: string[] = signal([]);
let step = signal(0);
fn movedBy(at: int): string { if at < moved.length { return moved[at]; } return ""; }
fn pick(id: string) { picked = id; }
fn pull(it: Item, x: float) { picked = `${it.id} ${x}`; }
fn slide() { step += 1; let next: string[] = []; for i in 0..100 { next.push(`top: ${i + step}px;`); } moved = next; }
fn rename() { step += 1; let next = items; next[50].name = `renamed ${step}`; items = next; }
fn shift() { step += 1; let next = items; next[50].x = 500 + step; items = next; }
"#;

/// The stage as the page's own markup, or as a component on it, with a
/// component in each row or without.
fn stage(component: bool, holding: bool) -> (Document, Option<String>) {
    let (uses, contents) = if holding { ("use note;\n", r#"<note r-if="it.x < 1000" :name="it.name" />"#) } else { ("", "") };
    let markup = STAGE.replace("CONTENTS", contents);
    let note = "<template><text>{{ name }}</text></template>\n<script>\nprop name: string;\n</script>";
    if !component {
        let app = format!("<template><screen>{markup}</screen></template>\n<script>{uses}{STAGE_SCRIPT}</script>");
        return (load(&[("app.rux", &app), ("note.rux", note)]), None);
    }
    let app = "<template><screen><stage /></screen></template>\n<script>\nuse stage;\n</script>";
    let stage = format!("<template>{markup}</template>\n<script>{uses}{STAGE_SCRIPT}</script>");
    let d = load(&[("app.rux", app), ("stage.rux", &stage), ("note.rux", note)]);
    let key = instance_of(&d.root, "");
    assert!(key.is_some(), "the stage has an instance");
    (d, key)
}

/// (a) Mava's stage (MS-076): what moves is held beside the rows and read
/// through a `fn` by each row's `:style`. The rows have handlers.
#[test]
fn a_list_beside_the_rows_read_by_each_style() {
    for component in [false, true] {
        for holding in [false, true] {
            let (mut d, key) = stage(component, holding);
            let name = format!("a, component {component}, holding {holding}");
            let budget = Cost { work: Work { elements_restyled: 100, ..NOTHING }, bindings: 0, whole: 0 };
            assert_eq!(cost(&mut d, &name, key.as_deref(), "slide()"), budget, "{name}");
        }
    }
}

/// (b) One field of one item of 100: shown in the row, then read only by its
/// `:style`.
#[test]
fn one_field_of_one_item() {
    for component in [false, true] {
        for (what, change) in [("shown", "rename()"), ("styled", "shift()")] {
            let (mut d, key) = stage(component, true);
            let name = format!("b, component {component}, {what}");
            // The row's own component, when its name changed, and the stage.
            let expanded = usize::from(what == "shown") + usize::from(component);
            let budget = Cost { work: Work { rows_built: 1, rows_kept: 99, expanded, ..NOTHING }, bindings: 0, whole: 0 };
            assert_eq!(cost(&mut d, &name, key.as_deref(), change), budget, "{name}");
        }
    }
}

/// (c) One field of a large record handed whole to six components, one of
/// which reads it.
#[test]
fn one_field_of_a_record_handed_to_components() {
    let pane = |field: &str| {
        format!(
            "<template><view><text>{{{{ view.{field} }}}}</text><text r-for=\"l in view.layers\" r-key=\"l.id\">{{{{ l.name }}}}</text></view></template>\n<script>\nprop view: any;\n</script>"
        )
    };
    let app = r#"<template><screen>
  <pane-a :view="view" /><pane-b :view="view" /><pane-c :view="view" />
  <pane-d :view="view" /><pane-e :view="view" /><pane-f :view="view" />
  <text>{{ view.a }}</text>
</screen></template>
<script>
use pane_a; use pane_b; use pane_c; use pane_d; use pane_e; use pane_f;
type Layer = { id: string, name: string };
fn layers(): Layer[] { let made: Layer[] = []; for i in 0..100 { made.push({ id: `l${i}`, name: `layer ${i}` }); } return made; }
let view = signal({ a: 0, b: 0, c: 0, d: 0, e: 0, f: 0, layers: layers() });
fn bump() { let next = view; next.b += 1; view = next; }
</script>"#;
    let panes: Vec<(String, String)> =
        ["a", "b", "c", "d", "e", "f"].iter().map(|f| (format!("pane-{f}.rux"), pane(f))).collect();
    let mut files: Vec<(&str, &str)> = vec![("app.rux", app)];
    files.extend(panes.iter().map(|(n, s)| (n.as_str(), s.as_str())));
    let mut d = load(&files);
    let budget = Cost { work: Work { rows_kept: 100, expanded: 1, ..NOTHING }, bindings: 7, whole: 0 };
    assert_eq!(cost(&mut d, "c", None, "bump()"), budget);
}

/// An item changes just after what is beside the rows moved, as an element is
/// dragged on a page that was scrubbed.
#[test]
fn an_item_after_the_list_beside_it() {
    for component in [false, true] {
        let (mut d, key) = stage(component, true);
        for _ in 0..3 {
            d.apply_handler_in("slide()", key.as_deref());
            d.apply_handler_in("shift()", key.as_deref());
        }
        d.apply_handler_in("slide()", key.as_deref());
        let _ = d.take_work();
        d.apply_handler_in("shift()", key.as_deref());
        let (work, _) = d.take_work();
        // Styling the boxes again brings what each row kept up to date, so the
        // change to the list builds only the row it changed.
        assert_eq!((work.rows_built, work.rows_kept, work.rows_restyled), (1, 99, 0), "component {component}");
        d.apply_handler_in("shift()", key.as_deref());
        let (work, _) = d.take_work();
        assert_eq!((work.rows_built, work.rows_kept), (1, 99), "component {component}");
    }
}

/// Mava's timeline: a computed record of the component's own holds the rows
/// and a name, and each row's handler goes through a `fn` that reads the
/// name. Renaming one row builds that row.
#[test]
fn one_row_of_a_computed_whose_rows_read_another_field() {
    let app = "<template><screen><tab-pane :view=\"view\" /></screen></template>\n<script>\nuse tab_pane;\n\
        type Row = { id: string, name: string, bars: int[] };\n\
        let view: Row[] = signal(fill());\n\
        fn fill(): Row[] { let out: Row[] = []; for i in 0..100 { out.push({ id: `n${i}`, name: `row ${i}`, bars: [i] }); } return out; }\n\
        fn rename() { let next = view; next[3].name = `${next[3].name}'`; view = next; }\n</script>";
    let pane = r#"<template><view>
  <view r-for="r in tab?.rows ?? []" r-key="r.id">
    <view r-for="b in r.bars" r-key="b" @drag="dragBar(b, event.totalX)"><text>{{ r.name }}</text></view>
  </view>
  <text>{{ log }}</text>
</view></template>
<script>
type Row = { id: string, name: string, bars: int[] };
type Tab = { name: string, rows: Row[] };
prop view: Row[];
let log = signal("");
computed tab: Tab = { name: "timeline", rows: view };
fn dragBar(b: int, x: float) { log = `${tab.name} ${b} ${x}`; }
</script>"#;
    let mut d = load(&[("app.rux", app), ("tab-pane.rux", pane)]);
    let got = cost(&mut d, "d", None, "rename()");
    // The row and the bar in it, and the pane once, not once for the prop and
    // again for the computed.
    assert_eq!((got.work.rows_built, got.work.expanded, got.whole), (2, 1, 0), "{got:?}");
}

/// A pane that changes on every update is not copied for a next build that
/// will not take the copy, and is copied again once one would have.
#[test]
fn a_copy_nothing_takes_is_not_made() {
    // The list reads `pick` with an `r-if` beside its `r-for`, so a pick
    // builds the whole document.
    let app = "<template><screen><text r-for=\"p in [pick]\" r-if=\"p >= 0\">{{ p }}</text><pane :n=\"n\" /></screen></template>\n\
        <script>\nuse pane;\nlet n: int = signal(0);\nlet pick: int = signal(0);\n</script>";
    let pane = "<template><view><text>{{ n }}</text></view></template>\n<script>\nprop n: int;\n</script>";
    let mut d = load(&[("app.rux", app), ("pane.rux", pane)]);
    let mut did = |change: &str| {
        let _ = d.take_work();
        assert!(d.apply_handler(change));
        let work = d.take_work().0;
        (work.expanded, work.copied)
    };
    for _ in 0..4 {
        did("n += 1");
    }
    assert_eq!(did("n += 1"), (1, 0), "changed every time, so not copied");
    assert_eq!(did("pick += 1"), (1, 1), "a copy would have been taken here, so one is made");
    assert_eq!(did("pick += 1"), (0, 0), "and is taken");
    // Changed now and then between builds that leave it alone: copied.
    for _ in 0..3 {
        assert_eq!(did("n += 1"), (1, 1));
        assert_eq!(did("pick += 1"), (0, 0));
    }
}
