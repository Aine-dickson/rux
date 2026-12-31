//! A handler reads its row when it runs, through one scope the row's handlers
//! share, instead of carrying the row's values in its text.
//!
//! Debug builds build again without reusing anything and compare, handlers
//! and the values they would read included, so every change here is also a
//! proof that no handler was left with a scope nothing updates.

extern crate rux_native as rux;

use rux_layout::{Gesture, Handler, Node};
use rux_reactive::Value;
use rux_runtime::native as rn;
use rux_runtime::Document;

fn load(files: &[(&str, &str)]) -> Document {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rux_live_handlers_{}_{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, source) in files {
        std::fs::write(dir.join(name), source).unwrap();
    }
    let d = Document::load(dir.join("app.rux"));
    let _ = std::fs::remove_dir_all(&dir);
    let d = d.expect("loads");
    clean(&d);
    d
}

/// `markup` and `script` as the page, or as a component the page shows.
fn open(markup: &str, script: &str, component: bool) -> Document {
    if component {
        let app = "<template><screen><stage /></screen></template>\n<script>\nuse stage;\n</script>";
        let stage = format!("<template><view>{markup}</view></template>\n<script>\n{script}\n</script>");
        load(&[("app.rux", app), ("stage.rux", &stage)])
    } else {
        load(&[("app.rux", &format!("<template><screen><view>{markup}</view></screen></template>\n<script>\n{script}\n</script>"))])
    }
}

fn clean(d: &Document) {
    let errors: Vec<&str> =
        d.diagnostics().warnings.iter().filter(|w| w.is_error()).map(|w| w.message.as_str()).collect();
    assert!(errors.is_empty(), "{errors:?}");
}

fn texts(node: &Node, out: &mut Vec<String>) {
    if let Some(t) = &node.text {
        out.push(t.text.clone());
    }
    node.children.iter().for_each(|c| texts(c, out));
}

fn shown(doc: &Document) -> String {
    let mut out = Vec::new();
    texts(&doc.root, &mut out);
    out.join("|")
}

/// Every node with a `@tap`, in order: what a tap on it runs, and where.
fn taps(doc: &Document) -> Vec<(Handler, Option<String>)> {
    fn walk(n: &Node, out: &mut Vec<(Handler, Option<String>)>) {
        if let Some(h) = &n.on_tap {
            out.push((h.clone(), n.instance.clone()));
        }
        n.children.iter().for_each(|c| walk(c, out));
    }
    let mut out = Vec::new();
    walk(&doc.root, &mut out);
    out
}

fn tap(doc: &mut Document, at: usize) {
    let (handler, instance) = taps(doc)[at].clone();
    doc.apply_handler_in(&handler, instance.as_deref());
    clean(doc);
}

fn settle(doc: &mut Document) {
    assert!(doc.has_waiting_tasks(), "it is waiting: {}", shown(doc));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !doc.settle_tasks() {
        assert!(std::time::Instant::now() < deadline, "no answer came");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    clean(doc);
}

const ITEMS: &str = "type Item = { id: int, name: string, x: int };\n\
    let items: Item[] = signal([{ id: 1, name: \"a\", x: 0 }, { id: 2, name: \"b\", x: 0 }, { id: 3, name: \"c\", x: 0 }]);\n";

/// A row's variable may be called what the state around it is. The handler
/// means the row, a `fn` it calls means the state, and the row's value is not
/// written back into the state.
#[test]
fn a_row_variable_named_like_a_state_leaves_it_alone() {
    for component in [false, true] {
        let mut d = open(
            r#"<view r-for="mine in items" r-key="mine.id" @tap="rename(); got = mine.name"><text>{{ mine.name }}</text></view>
               <view r-for="mine in items" r-key="mine.id" @tap="got = mine.name"><text>{{ mine.name }}</text></view>
               <text>state {{ mine }} got {{ got }}</text>"#,
            &format!("{ITEMS}let mine = signal(\"state\");\nlet got = signal(\"\");\nfn rename() {{ mine = mine + \"!\"; }}"),
            component,
        );
        tap(&mut d, 4);
        assert!(shown(&d).contains("state state got b"), "component {component}: {}", shown(&d));
        tap(&mut d, 1);
        assert!(shown(&d).contains("state state! got b"), "component {component}: {}", shown(&d));
        tap(&mut d, 0);
        assert!(shown(&d).contains("state state!! got a"), "component {component}: {}", shown(&d));
    }
}

/// Assigning to the loop variable changes the copy the handler has, and
/// neither the list, the state of that name nor what the next handler reads.
#[test]
fn assigning_to_a_loop_variable_changes_only_the_copy() {
    for component in [false, true] {
        let mut d = open(
            r#"<view r-for="mine in items" r-key="mine.id" @tap="got = got + mine.name; mine = { id: 9, name: `z`, x: 0 }; got = got + mine.name"><text>{{ mine.name }}</text></view>
               <text>got {{ got }} state {{ mine }} first {{ items[0].name }}</text>"#,
            &format!("{ITEMS}let mine = signal(\"state\");\nlet got = signal(\"\");"),
            component,
        );
        tap(&mut d, 0);
        tap(&mut d, 0);
        assert!(shown(&d).contains("got azaz state state first a"), "component {component}: {}", shown(&d));
    }
}

/// An `async fn` goes on with the row it was started from, as that was, also
/// when the row changed or went while it waited.
#[test]
fn an_async_fn_has_its_row_after_an_await() {
    let call = rn::Call::future(|_| async {
        std::thread::sleep(std::time::Duration::from_millis(30));
        Ok(rn::Any::Str("ok".into()))
    });
    rn::Module::new("live_handlers_save").export(rn::Export::function("save", &[], "string", call)).install();
    for component in [false, true] {
        for meanwhile in ["note = \"\"", "rename(1, \"new\")", "items = [items[0], items[2]]"] {
            let mut d = open(
                r#"<view r-for="it in items" r-key="it.id" @tap="save(it.name)"><text>{{ it.name }}</text></view><text>[{{ note }}]</text>"#,
                &format!(
                    "use native::live_handlers_save;\n{ITEMS}let note = signal(\"\");\n\
                     fn rename(at: int, to: string) {{ items[at].name = to; }}\n\
                     async fn save(before) {{ let r = await live_handlers_save.save(); note = `${{r}} ${{before}} ${{it.name}}`; }}"
                ),
                component,
            );
            let instance = taps(&d)[1].1.clone();
            tap(&mut d, 1);
            d.apply_handler_in(meanwhile, instance.as_deref());
            settle(&mut d);
            assert!(shown(&d).contains("[ok b b]"), "component {component}, {meanwhile}: {}", shown(&d));
        }
    }
}

/// A row in which only what its handlers read moved is kept, and every
/// handler of it reads the new value, one copied before the change included.
#[test]
fn a_row_is_kept_when_only_its_handlers_read_what_moved() {
    for component in [false, true] {
        let mut d = open(
            r#"<view r-for="it in items" r-key="it.id" @tap="got = it.x" @drag="slide(it.id, it.x + 1)"><text>{{ it.name }}</text></view><text>got {{ got }}</text>"#,
            &format!(
                "{ITEMS}let got = signal(0);\n\
                 fn slide(id: int, to: int) {{ for i in 0..items.length {{ if items[i].id == id {{ items[i].x = to; }} }} }}"
            ),
            component,
        );
        fn drag(n: &Node) -> Option<(Handler, Option<String>)> {
            let own = n.gestures.iter().find(|(g, _)| *g == Gesture::Drag).map(|(_, h)| (h.clone(), n.instance.clone()));
            own.or_else(|| n.children.iter().find_map(drag))
        }
        // Held from the first frame, as the shell holds it through a drag.
        let (held, instance) = drag(&d.root).expect("a drag");
        let (tapped, _) = taps(&d)[0].clone();
        for step in 1..=3 {
            assert!(d.apply_handler_in(&held, instance.as_deref()));
            // The first change to a list builds what the next ones keep.
            if !component && step > 1 {
                assert_eq!(d.row_reuse().1, 0, "step {step}: no row is built");
            }
        }
        d.apply_handler_in(&tapped, instance.as_deref());
        clean(&d);
        assert!(shown(&d).contains("got 3"), "component {component}: {}", shown(&d));
    }
}

/// Two handlers of one gesture: the second reads what the first did.
#[test]
fn a_later_handler_of_a_gesture_reads_the_updated_row() {
    let mut d = open(
        r#"<view r-for="(it, i) in items" r-key="it.id" @press="items[i].name = `pressed`" @tap="got = it.name"><text>row</text></view><text>got {{ got }}</text>"#,
        &format!("{ITEMS}let got = signal(\"\");"),
        false,
    );
    let row = d.root.children[0].children[1].clone();
    let press = row.gestures.iter().find(|(g, _)| *g == Gesture::Press).map(|(_, h)| h.clone()).expect("a press");
    d.apply_handler(&press);
    d.apply_handler(row.on_tap.as_ref().unwrap());
    clean(&d);
    assert!(shown(&d).contains("got pressed"), "{}", shown(&d));
}

/// An inner row's handler reads both rows, and an outer variable the inner
/// one hides is the inner one's.
#[test]
fn a_nested_row_reads_every_row_around_it() {
    let mut d = open(
        r#"<view r-for="(group, i) in groups" r-key="group.id"><view r-for="(it, j) in group.items" r-key="it.id" @tap="got = `${group.name}${i}${it.name}${j}`"><text>{{ it.name }}</text></view>
             <view r-for="group in group.items" r-key="group.id" @tap="got = `inner ${group.name}`"><text>x</text></view></view><text>got {{ got }}</text>"#,
        "let groups = signal([{ id: 1, name: \"g\", items: [{ id: 10, name: \"a\" }, { id: 11, name: \"b\" }] }, { id: 2, name: \"h\", items: [{ id: 20, name: \"c\" }] }]);\nlet got = signal(\"\");",
        false,
    );
    tap(&mut d, 1);
    assert!(shown(&d).contains("got g0b1"), "{}", shown(&d));
    assert!(d.apply_handler("groups[0].name = \"new\"; groups[0].items = [groups[0].items[1], groups[0].items[0]];"));
    tap(&mut d, 0);
    assert!(shown(&d).contains("got new0b0"), "{}", shown(&d));
    assert!(d.apply_handler("groups = [groups[1], groups[0]];"));
    tap(&mut d, 2);
    assert!(shown(&d).contains("got new1b0"), "{}", shown(&d));
    tap(&mut d, 1);
    assert!(shown(&d).contains("got inner c"), "{}", shown(&d));
}

/// The controls Rux writes the handler of write to where the row is now.
#[test]
fn a_checkbox_in_a_row_that_moved_writes_to_its_own_item() {
    for change in ["", r#"@change="heard = `${it.id}${event.value}`""#] {
        let mut d = open(
            &format!(r#"<view r-for="it in items" r-key="it.id"><input type="checkbox" r-model="it.on" {change} /></view><text>{{{{ marks() }}}} {{{{ heard }}}}</text>"#),
            "type Item = { id: int, on: bool };\n\
             let items: Item[] = signal([{ id: 1, on: false }, { id: 2, on: false }, { id: 3, on: false }]);\nlet heard = signal(\"\");\n\
             fn marks(): string { let out = \"\"; for it in items { if it.on { out += `${it.id}`; } } return `marks:${out}.`; }",
            false,
        );
        let first = taps(&d)[0].0.clone();
        for _ in 0..2 {
            assert!(d.apply_handler("items = [items[1], items[2], items[0]];"));
        }
        tap(&mut d, 0);
        assert!(shown(&d).contains("marks:3."), "{}", shown(&d));
        if !change.is_empty() {
            assert!(shown(&d).contains("3true"), "{}", shown(&d));
        }
        // One held since before the move is still row 1's.
        d.apply_handler(&first);
        clean(&d);
        assert!(shown(&d).contains("marks:31."), "{}", shown(&d));
        tap(&mut d, 0);
        assert!(shown(&d).contains("marks:1."), "{}", shown(&d));
    }
}

#[test]
fn a_submit_button_in_a_row_that_moved_asks_for_its_own_form() {
    let mut d = open(
        r#"<view role="form" r-for="it in items" r-key="it.id" @submit="got = it.name"><input r-model="it.name" /><button type="submit"><text>Save</text></button></view><text>{{ got }}</text>"#,
        &format!("{ITEMS}let got = signal(\"\");"),
        false,
    );
    for _ in 0..2 {
        assert!(d.apply_handler("items = [items[1], items[2], items[0]];"));
    }
    for (at, name) in ["c", "a", "b"].iter().enumerate() {
        tap(&mut d, at);
        let asked = d.take_submits();
        assert_eq!(asked.len(), 1);
        let report = d.check_form(&asked[0]).expect("a form is at that path");
        d.apply_handler(report.form.on_submit.as_ref().expect("a submit"));
        assert!(shown(&d).ends_with(name), "row {at}: {}", shown(&d));
    }
}

/// A listener on a component in a row reads the row as it is by then, with
/// typing held or not.
#[test]
fn held_typing_gives_a_listener_its_row() {
    let page = format!(
        "<template><screen><view r-for=\"(it, i) in items\" r-key=\"it.id\"><editor :value=\"it.name\" @typed=\"add(i, it.name, event)\" /></view><text>{{{{ log }}}}</text></screen></template>\n\
         <script>\n{ITEMS}let log = signal(\"\");\nfn add(i: int, was: string, now: string) {{ log = `${{log}}${{was}}>${{now}};`; items[i].name = now; }}\nuse editor;\n</script>"
    );
    let editor = "<template><view><input r-model=\"draft\" @input='emit(\"typed\", event.value)' /></view></template>\n\
                  <script>\nprop value = \"\";\nlet draft = signal(\"\");\n</script>";
    let mut logs = Vec::new();
    for hold in [false, true] {
        let mut d = load(&[("app.rux", &page), ("editor.rux", editor)]);
        fn field(n: &Node) -> Option<(Handler, Option<String>)> {
            let own = n.model.is_some().then(|| (n.field().on_input.clone().unwrap(), n.instance.clone()));
            own.or_else(|| n.children.iter().find_map(field))
        }
        for typed in ["1", "12", "123"] {
            let (input, instance) = field(&d.root).expect("a field");
            if hold {
                d.hold_typing_in("draft", None, instance.as_deref(), Some(&input));
            }
            d.apply_edit_in("draft", None, instance.as_deref(), typed);
            let event = Value::map(vec![("value".to_string(), Value::Text(typed.into()))]);
            d.apply_handler_with_event(&input, instance.as_deref(), &event);
        }
        d.hold_updates(false);
        d.flush_held();
        clean(&d);
        logs.push(shown(&d));
    }
    assert!(logs[0].contains("a>1;1>12;12>123;"), "{logs:?}");
    assert_eq!(logs[0], logs[1]);
}

/// A handler in a row of a document shown in a view keeps its row when the
/// page takes it over.
#[test]
fn a_row_in_a_remote_view_keeps_its_scope() {
    let card = "<template><view><view r-for=\"it in items\" r-key=\"it.id\" @tap=\"got = it.name\"><text>{{ it.name }}</text></view><view @tap=\"items[1].name = `new`\"><text>got {{ got }}</text></view></view></template>\n\
                <script>\nlet items = signal([{ id: 1, name: \"a\" }, { id: 2, name: \"b\" }]);\nlet got = signal(\"\");\n</script>";
    let mut d = load(&[("app.rux", "<template><screen><view r-remote src=\"https://example.com/card.rux\"><text>Loading</text></view></screen></template>\n<script>\n</script>")]);
    let ask = d.take_remote_fetches().remove(0);
    d.remote_fetched(&ask.key, ask.generation, Ok(card.to_string()));
    assert_eq!(d.remote_state(&ask.key), Some("shown"), "{}", shown(&d));
    let row = taps(&d)[1].clone();
    assert!(row.0.src().starts_with('\u{1}') && rux_style::handler_in_row(&row.0), "{row:?}");
    tap(&mut d, 1);
    assert!(shown(&d).contains("got b"), "{}", shown(&d));
    tap(&mut d, 2);
    d.apply_handler_in(&row.0, row.1.as_deref());
    assert!(shown(&d).contains("got new"), "{}", shown(&d));
}

pub mod lamps {
    use std::sync::atomic::{AtomicU32, Ordering};

    #[rux::resource]
    pub struct Lamp {
        lit: AtomicU32,
    }

    #[rux::export]
    impl Lamp {
        pub fn light(&self) -> u32 {
            self.lit.fetch_add(1, Ordering::Relaxed) + 1
        }
    }

    #[rux::export]
    pub fn open_lamp() -> Lamp {
        Lamp { lit: AtomicU32::new(0) }
    }
}

/// A native resource in a row is itself in the row's handlers, with its
/// methods, which its text was not.
#[test]
fn a_resource_in_a_loop_variable_works_in_a_handler() {
    let mut m = rux::Module::new("live_lamps");
    for e in [lamps::Lamp::__rux_type(), lamps::Lamp::__rux_methods(), lamps::__rux_export_open_lamp()].into_iter().flatten() {
        m.add(e);
    }
    m.install();
    let mut d = open(
        r#"<view r-for="lamp in all" @tap="got = lamp.light()"><text>lamp</text></view><text>got {{ got }}</text>"#,
        "use native::live_lamps;\nlet all = signal([live_lamps.openLamp(), live_lamps.openLamp()]);\nlet got = signal(0);",
        false,
    );
    tap(&mut d, 1);
    tap(&mut d, 1);
    assert!(shown(&d).contains("got 2"), "{}", shown(&d));
    tap(&mut d, 0);
    assert!(shown(&d).contains("got 1"), "{}", shown(&d));
}
