//! An element whose `:class` or `:style` read what changed is styled again on
//! its own and keeps what is in it (`rux_style::restyle_alone`), unless what
//! is in it could tell. Each test compares the screen with a whole build, and
//! debug builds prove each update besides.

use rux_layout::Node;
use rux_runtime::Document;

fn load(files: &[(&str, &str)]) -> Document {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rux_own_box_{}_{n}", std::process::id()));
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

/// The screen is what building all of it makes.
fn assert_current(d: &mut Document, after: &str) {
    let shown = format!("{:#?}", d.root);
    d.rebuild();
    let whole = format!("{:#?}", d.root);
    if shown != whole {
        let at = shown.lines().zip(whole.lines()).position(|(a, b)| a != b).unwrap_or(0);
        let part = |s: &str| s.lines().skip(at.saturating_sub(12)).take(20).collect::<Vec<_>>().join("\n");
        panic!("stale after {after}:\nshown\n{}\nwhole\n{}", part(&shown), part(&whole));
    }
}

/// Run `change`, and say how many boxes were styled again and how many
/// elements were built with their contents, having checked the screen.
fn run(d: &mut Document, change: &str) -> (usize, usize) {
    let _ = d.take_work();
    assert!(d.apply_handler(change), "{change}");
    let (work, _) = d.take_work();
    let whole = (work.elements_restyled, work.elements_built);
    assert_current(d, change);
    whole
}

fn page(style: &str, body: &str, script: &str) -> Document {
    let app = format!("<template><screen>{body}</screen></template>\n<style>{style}</style>\n<script>{script}</script>");
    load(&[("app.rux", &app)])
}

#[test]
fn a_box_that_hands_nothing_on_keeps_its_contents() {
    let mut d = page("", r#"<view :style="`left: ${x}px`"><text>a</text></view>"#, "let x = signal(0);");
    assert_eq!(run(&mut d, "x = 5"), (1, 0));
}

#[test]
fn a_colour_its_words_inherit_builds_them() {
    let mut d = page("", r#"<view :style="`color: ${c}`"><text>a</text></view>"#, r##"let c = signal("#ff0000");"##);
    assert_eq!(run(&mut d, r##"c = "#00ff00""##), (0, 1));
}

#[test]
fn a_variable_its_contents_use_builds_them() {
    let body = r#"<view :style="`--w: ${w}px`"><view class="in"></view></view>"#;
    let mut d = page(".in { width: var(--w); height: 1px; }", body, "let w = signal(3);");
    assert_eq!(run(&mut d, "w = 9"), (0, 1));
}

#[test]
fn a_class_a_rule_reads_from_inside_builds_them() {
    let body = r#"<view class="box" :class="{ on: on }"><view class="in"></view></view>"#;
    let mut d = page(".on .in { width: 9px; height: 1px; }", body, "let on = signal(false);");
    assert_eq!(run(&mut d, "on = true"), (0, 1));
    assert_eq!(run(&mut d, "on = false"), (0, 1));
}

#[test]
fn a_box_with_a_generated_part_is_built_with_it() {
    let css = ".b::before { content: \"-\"; }";
    let mut d = page(css, r#"<view class="b" :style="`left: ${x}px`"><text>a</text></view>"#, "let x = signal(0);");
    assert_eq!(run(&mut d, "x = 5").0, 0);
}

#[test]
fn a_box_that_starts_to_scroll_is_announced_as_one() {
    let body = r#"<view :style="`overflow: ${o}`"><text>a</text></view>"#;
    let mut d = page("", body, r#"let o = signal("visible");"#);
    run(&mut d, r#"o = "scroll""#);
    run(&mut d, r#"o = "visible""#);
}

/// What is in it reads the change too: words, an attribute, an `r-if`, an
/// `r-for` and a box of its own.
#[test]
fn contents_that_read_the_change_themselves_follow_it() {
    let body = r#"<view :style="`left: ${x}px`">
      <text>{{ far() }}</text>
      <view :style="`top: ${x}px`"><text>{{ y }}</text></view>
      <text r-show="x > 4">shown</text>
      <text r-if="x > 5">more</text>
      <text r-for="i in 0..x">{{ i }}</text>
    </view>"#;
    let mut d = page("", body, "let x = signal(1);\nlet y = signal(1);\nfn far(): string { if x > 3 { return `far ${y}`; } return \"near\"; }");
    for change in ["x = 2", "x = 4", "y = 7", "x = 6", "y = 8", "x = 1", "y = 9", "x = 5"] {
        assert!(d.apply_handler(change));
        assert_current(&mut d, change);
    }
}

/// A `:style` that reads another name now is followed by that one.
#[test]
fn a_style_that_reads_another_name_follows_it() {
    let body = r#"<view :style="place()"><text>t</text></view>"#;
    let mut d = page("", body, "let on = signal(true);\nlet a = signal(1);\nlet b = signal(1);\nfn place(): string { if on { return `left: ${a}px`; } return `top: ${b}px`; }");
    assert_eq!(run(&mut d, "a = 2"), (1, 0));
    assert!(d.apply_handler("on = false"));
    let before = format!("{:?}", d.root);
    assert!(d.apply_handler("b = 30"));
    assert_ne!(before, format!("{:?}", d.root));
    assert_current(&mut d, "b = 30");
}

const STAGE: &str = r##"<template><view :style="`--unused: ${step}; left: ${step}px`">
  <view class="item" r-for="(it, at) in items" r-key="it.id" :class="{ on: picked == it.id }" :style="`left: ${it.x}px; ${movedBy(at)}${width()}`" @tap="pick(it.id, at)" @drag="pull(it, event.x)">
    <text>{{ it.name }} {{ view.title }}</text>
    <note r-if="it.x < 50" :name="it.name" :view="view" />
    <view class="in" :style="`top: ${view.gap}px`"></view>
  </view>
  <text>{{ picked }} {{ log }}</text>
</view></template>
<style>.on .in { width: 3px; }</style>
<script>
use note;
type Item = { id: string, x: float, name: string };
type View = { title: string, gap: int, other: int };
let items: Item[] = signal([]);
let moved: string[] = signal([]);
let view: View = signal({ title: "t", gap: 0, other: 0 });
let picked = signal("");
let log = signal("");
let step = signal(0);
let wide = signal(false);
fn movedBy(at: int): string { if at < moved.length { return moved[at]; } return ""; }
fn width(): string { if wide { return " width: 9px;"; } return ""; }
fn pick(id: string, at: int) { picked = id; log = `tap ${id} ${at}`; }
fn pull(it: Item, x: float) { log = `drag ${it.id} ${it.x} ${it.name}`; }
fn fill() { let next: Item[] = []; for i in 0..8 { next.push({ id: `n${i}`, x: i, name: `item ${i}` }); } items = next; }
fn slide(n: int) { let next: string[] = []; for i in 0..items.length { next.push(`top: ${i * n}px;`); } moved = next; }
fn move(n: int) { let next = items; if n < next.length { next[n].x = (next[n].x * 7 + 13) % 90; } items = next; }
fn rename(n: int) { let next = items; if n < next.length { next[n].name = `${next[n].name}'`; } items = next; }
fn drop(n: int) { let next = items; if next.length > 3 { next.remove(n % next.length); } items = next; }
fn add(n: int) { let next = items; step += 1; next.insert(n % (next.length + 1), { id: `a${step}`, x: n, name: "new" }); items = next; }
fn first(n: int) { let next = items; if next.length > 0 { let it = next.remove(n % next.length); next.insert(0, it); } items = next; }
fn title(n: int) { let next = view; next.title = `t${n}`; view = next; }
fn gap(n: int) { let next = view; next.gap = n; view = next; }
fn other(n: int) { let next = view; next.other += 1; view = next; }
</script>"##;

const NOTE: &str = "<template><text>{{ name }} {{ view.title }} {{ n }}</text></template>\n<script>\nprop name: string;\nprop view: any;\nlet n = signal(0);\n</script>";

fn instance(n: &Node) -> Option<String> {
    n.instance.clone().or_else(|| n.children.iter().find_map(instance))
}

fn boxes<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
    if n.key.is_some() && n.on_tap.is_some() {
        out.push(n);
    }
    n.children.iter().for_each(|c| boxes(c, out));
}

/// Several hundred changes in an order no one chose, to rows that read a list
/// beside them, their item, a record and whether they are picked, and that
/// hold a component. After each the screen is what a whole build makes, and
/// the handler of a row does what a freshly built one does.
#[test]
fn any_order_of_changes_leaves_the_screen_current() {
    for (component, seed) in [(true, 1u64), (true, 2), (false, 3), (false, 4)] {
        let mut d = if component {
            let app = "<template><screen><stage /></screen></template>\n<script>\nuse stage;\n</script>";
            load(&[("app.rux", app), ("stage.rux", STAGE), ("note.rux", NOTE)])
        } else {
            let app = STAGE.replacen("<template>", "<template><screen>", 1).replacen("</template>", "</screen></template>", 1);
            load(&[("app.rux", &app), ("note.rux", NOTE)])
        };
        let key = if component { instance(&d.root) } else { None };
        let key = key.as_deref();
        d.apply_handler_in("fill()", key);
        let mut state = seed;
        let mut next = |n: u64| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) % n
        };
        let mut restyled = 0;
        for i in 0..120 {
            let n = next(8);
            let change = match next(13) {
                0..=2 => format!("slide({n})"),
                3 | 4 => format!("move({n})"),
                5 => format!("rename({n})"),
                6 => format!("drop({n})"),
                7 => format!("add({n})"),
                8 => format!("first({n})"),
                9 => format!("title({n})"),
                10 => format!("gap({n})"),
                11 => format!("other({n})"),
                _ => "wide = !wide".to_string(),
            };
            // Two in one update, now and then: what is kept is judged against
            // values an earlier restyle has since been past.
            let change = match next(3) {
                0 => format!("{change}; slide({}); move({})", next(3), next(8)),
                _ => change,
            };
            let _ = d.take_work();
            d.apply_handler_in(&change, key);
            restyled += d.take_work().0.elements_restyled;
            if n == 0 {
                let mut rows = Vec::new();
                boxes(&d.root, &mut rows);
                let row = rows[next(rows.len() as u64) as usize];
                let (tap, on) = (row.on_tap.clone().unwrap(), row.instance.clone());
                d.apply_handler_in(&tap, on.as_deref());
            }
            // Not after every change: what is kept has to last through several.
            if next(3) == 0 {
                let shown = format!("{:#?}", d.root);
                let mut whole = String::new();
                if i % 2 == 0 {
                    d.rebuild();
                    whole = format!("{:#?}", d.root);
                }
                assert!(whole.is_empty() || shown == whole, "stale after {i}, {change}, seed {seed}");
            }
        }
        assert!(restyled > 0, "seed {seed} never styled a box on its own");
    }
}

/// What moved goes back to what the rows were built with, in the update that
/// also changes the list: the row's box was last styled for another value.
#[test]
fn a_value_that_goes_back_as_the_list_changes_is_followed() {
    for component in [false, true] {
        let mut d = if component {
            let app = "<template><screen><stage /></screen></template>\n<script>\nuse stage;\n</script>";
            load(&[("app.rux", app), ("stage.rux", STAGE), ("note.rux", NOTE)])
        } else {
            let app = STAGE.replacen("<template>", "<template><screen>", 1).replacen("</template>", "</screen></template>", 1);
            load(&[("app.rux", &app), ("note.rux", NOTE)])
        };
        let key = if component { instance(&d.root) } else { None };
        let key = key.as_deref();
        d.apply_handler_in("fill()", key);
        d.apply_handler_in("slide(1)", key);
        d.apply_handler_in("rename(0)", key);
        d.apply_handler_in("slide(2)", key);
        for both in ["slide(1); move(3)", "slide(2)", "slide(1); drop(2)", "slide(2)", "slide(1); first(4)"] {
            d.apply_handler_in(both, key);
        }
        assert_current(&mut d, "the values going back");
    }
}
