//! Typing held back: while keys are still coming, an edit and its `@input` move
//! the values at once and the tree waits, to be brought up to date once
//! (Mava's MS-064). A burst has to end as the same keys do with an update
//! after each.

use std::fs;
use std::path::PathBuf;

use rux_reactive::Value;
use rux_runtime::Document;

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn load(files: &[(&str, &str)]) -> Document {
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "rux_deferred_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
    ));
    let _ = fs::remove_dir_all(&dir);
    for (rel, body) in files {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    let doc = Document::load(dir.join("app.rux")).expect("loads");
    let _ = fs::remove_dir_all(&dir);
    doc
}

fn texts(n: &rux_layout::Node) -> Vec<String> {
    let mut out: Vec<String> = n.text.iter().map(|t| t.text.trim().to_string()).collect();
    for c in &n.children {
        out.extend(texts(c));
    }
    out
}

fn shown(doc: &Document) -> String {
    texts(&doc.root).join("|")
}

/// What the shell knows of the field it is typing in, as the last frame had
/// it: its model, row, instance and `@input`.
#[derive(Clone, Debug)]
struct Field {
    model: String,
    row: Option<String>,
    instance: Option<String>,
    on_input: Option<rux_layout::Handler>,
}

fn field(doc: &Document, model: &str) -> Field {
    fn find(n: &rux_layout::Node, model: &str, row: Option<&str>) -> Option<Field> {
        let row = n.key.as_deref().or(row);
        if n.model.as_deref() == Some(model) {
            return Some(Field {
                model: model.to_string(),
                row: row.map(str::to_string),
                instance: n.instance.clone(),
                on_input: n.field().on_input.clone(),
            });
        }
        n.children.iter().find_map(|c| find(c, model, row))
    }
    find(&doc.root, model, None).unwrap_or_else(|| panic!("no field bound to {model}"))
}

fn value(doc: &mut Document, f: &Field) -> String {
    doc.value_in(&f.model, f.row.as_deref(), f.instance.as_deref())
}

/// One key, as the shell handles it: the character goes on the end of what the
/// field holds now, and `@input` runs once the edit is complete.
fn key(doc: &mut Document, f: &Field, c: char) {
    let mut text = value(doc, f);
    text.push(c);
    doc.apply_edit_in(&f.model, f.row.as_deref(), f.instance.as_deref(), &text);
    if let Some(body) = &f.on_input {
        let event = Value::map(vec![
            ("value".to_string(), Value::Text(text)),
            ("data".to_string(), Value::Text(c.to_string())),
        ]);
        doc.apply_handler_with_event(body, f.instance.as_deref(), &event);
    }
}

/// One key while more are waiting.
fn held_key(doc: &mut Document, f: &Field, c: char) {
    let held = doc.hold_typing_in(&f.model, f.row.as_deref(), f.instance.as_deref(), f.on_input.as_ref());
    assert!(held, "{} may be held", f.model);
    key(doc, f, c);
}

/// Type `keys` with an update after each, and again held back to one, and
/// have both show and hold the same. Returns the held document.
fn both(files: &[(&str, &str)], model: &str, keys: &str) -> Document {
    let mut slow = load(files);
    let f = field(&slow, model);
    for c in keys.chars() {
        key(&mut slow, &f, c);
    }
    let mut fast = load(files);
    let f = field(&fast, model);
    for c in keys.chars() {
        held_key(&mut fast, &f, c);
    }
    fast.hold_updates(false);
    fast.flush_held();
    assert!(!fast.has_held_update());
    assert_eq!(shown(&fast), shown(&slow), "a burst shows what slow typing shows");
    let (a, b) = (value(&mut fast, &f), value(&mut slow, &f));
    assert_eq!(a, b, "and holds it");
    fast
}

const NAME: &str = "<template><screen><input r-model=\"name\" /><text>{{ loud }}</text><text r-if=\"name.length > 2\">long</text></screen></template>\n\
     <script>\nlet name = signal(\"\");\ncomputed loud = name + \"!\";\n</script>";

#[test]
fn a_document_field() {
    let doc = both(&[("app.rux", NAME)], "name", "abcd");
    assert!(shown(&doc).contains("abcd!"), "{}", shown(&doc));
    assert!(shown(&doc).contains("long"), "{}", shown(&doc));
}

#[test]
fn the_tree_waits_and_the_value_does_not() {
    let mut doc = load(&[("app.rux", NAME)]);
    let f = field(&doc, "name");
    let was = shown(&doc);
    held_key(&mut doc, &f, 'a');
    assert_eq!(value(&mut doc, &f), "a");
    assert_eq!(shown(&doc), was, "the tree is as it was");
    doc.hold_updates(false);
    doc.flush_held();
    assert!(shown(&doc).contains("a!"));
}

/// The stored scope of a field starts with a copy of its component's state,
/// after the live one: left as it was, the second key read the text from
/// before the first.
#[test]
fn a_component_field_reads_its_own_last_key() {
    let doc = both(
        &[
            ("app.rux", "<template><screen><field /></screen></template>\n<script>\nuse field;\n</script>"),
            (
                "field.rux",
                "<template><view><input r-model=\"mine\" /><text>{{ twice }}</text></view></template>\n\
                 <script>\nlet mine = signal(\"\");\ncomputed twice = mine + mine;\n</script>",
            ),
        ],
        "mine",
        "abc",
    );
    assert!(shown(&doc).contains("abcabc"), "{}", shown(&doc));
}

/// A field written in a row is read through a copy of the row, which only the
/// tree's update renews, so it is not held. One in a component in the row is.
#[test]
fn a_field_in_a_row() {
    let rows = "<script>\nlet rows = signal([{id: \"a\", name: \"x\"}, {id: \"b\", name: \"y\"}]);";
    let mut plain = load(&[(
        "app.rux",
        &format!(
            "<template><screen><view r-for=\"r in rows\" r-key=\"r.id\"><input r-model=\"r.name\" /></view></screen></template>\n{rows}\n</script>"
        ),
    )]);
    let f = field(&plain, "r.name");
    assert!(!plain.hold_typing_in(&f.model, f.row.as_deref(), f.instance.as_deref(), None));

    let mut doc = both(
        &[
            (
                "app.rux",
                &format!(
                    "<template><screen><view r-for=\"(r, i) in rows\" r-key=\"r.id\"><editor :value=\"r.name\" @typed=\"rows[i].name = event + r.id\" /></view></screen></template>\n{rows}\nuse editor;\n</script>"
                ),
            ),
            ("editor.rux", EDITOR),
        ],
        "draft",
        "123",
    );
    assert_eq!(doc.eval_literal("rows[0].name"), Some(Value::Text("x1a2a3a".to_string())));
    assert_eq!(doc.eval_literal("rows[1].name"), Some(Value::Text("y".to_string())), "the other row is as it was");
}

const EDITOR: &str = "<template><view><input r-model=\"draft\" @input='emit(\"typed\", event.value)' /><text>{{ value }}</text></view></template>\n\
     <script>\nprop value: string = \"\";\nlet draft: string = signal(\"\");\neffect {\n\tdraft = value;\n}\n</script>";

/// Mava's rich text field: the document takes what is typed, hands it back as
/// a prop, and an effect writes that over the draft.
#[test]
fn an_effect_that_writes_the_prop_over_the_draft_loses_nothing() {
    let doc = both(
        &[
            (
                "app.rux",
                "<template><screen><editor :value=\"text\" @typed=\"text = event\" /></screen></template>\n\
                 <script>\nuse editor;\nlet text = signal(\"\");\n</script>",
            ),
            ("editor.rux", EDITOR),
        ],
        "draft",
        "abcdef",
    );
    assert!(shown(&doc).contains("abcdef"), "{}", shown(&doc));
}

/// Mava's code editor: the field only takes the key, and its `@input` empties
/// it again.
#[test]
fn an_input_that_empties_its_field() {
    let doc = both(
        &[
            ("app.rux", "<template><screen><cap /></screen></template>\n<script>\nuse cap;\n</script>"),
            (
                "cap.rux",
                "<template><view><input r-model=\"cap\" @input=\"take(event)\" /><text>{{ all }}</text></view></template>\n\
                 <script>\nlet cap = signal(\"\");\nlet all = signal(\"\");\nfn take(e) {\n\tall = all + e.data;\n\tcap = \"\";\n}\n</script>",
            ),
        ],
        "cap",
        "hello",
    );
    assert!(shown(&doc).contains("hello"), "{}", shown(&doc));
}

/// A handler that reads a prop the key before it moved sees it moved: counted
/// from the old one, every key of a burst but one was lost.
#[test]
fn an_input_that_reads_a_prop_loses_no_update() {
    for body in ["emit(\"set\", n + 1)", "bump()", "emit(\"set\", next)"] {
        let child = format!(
            "<template><view><input r-model=\"t\" @input='{body}' /><text>{{{{ n }}}}</text></view></template>\n\
             <script>\nprop n: int;\nlet t = signal(\"\");\ncomputed next = n + 1;\nfn bump() {{\n\temit(\"set\", n + 1);\n}}\n</script>"
        );
        let doc = both(
            &[
                (
                    "app.rux",
                    "<template><screen><counter :n=\"count\" @set=\"count = event\" /></screen></template>\n\
                     <script>\nuse counter;\nlet count = signal(0);\n</script>",
                ),
                ("counter.rux", &child),
            ],
            "t",
            "abcde",
        );
        assert!(texts(&doc.root).iter().any(|t| t == "5"), "{body}: {}", shown(&doc));
    }
}

/// The same through a caller between the two, which hands on a prop of its own.
#[test]
fn a_prop_two_levels_down_is_not_stale_either() {
    let doc = both(
        &[
            (
                "app.rux",
                "<template><screen><outer :n=\"count\" @set=\"count = event\" /></screen></template>\n\
                 <script>\nuse outer;\nlet count = signal(0);\n</script>",
            ),
            (
                "outer.rux",
                "<template><view><inner :m=\"n\" @set='emit(\"set\", event)' /></view></template>\n\
                 <script>\nuse inner;\nprop n: int;\n</script>",
            ),
            (
                "inner.rux",
                "<template><view><input r-model=\"t\" @input='emit(\"set\", m + 1)' /><text>{{ m }}</text></view></template>\n\
                 <script>\nprop m: int;\nlet t = signal(\"\");\n</script>",
            ),
        ],
        "t",
        "abcd",
    );
    assert!(texts(&doc.root).iter().any(|t| t == "4"), "{}", shown(&doc));
}

/// A document effect runs at each key; a component's, woken by a prop, once
/// for the update.
#[test]
fn effects_of_components_run_once_an_update() {
    let files: &[(&str, &str)] = &[
        (
            "app.rux",
            "<template><screen><input r-model=\"text\" /><watcher :value=\"text\" /><text>{{ copy }}</text></screen></template>\n\
             <script>\nuse watcher;\nlet text = signal(\"\");\nlet copy = signal(\"\");\neffect {\n\tcopy = text;\n}\n</script>",
        ),
        (
            "watcher.rux",
            "<template><text>{{ last }}:{{ runs.length }}</text></template>\n\
             <script>\nprop value: string;\nlet last = signal(\"\");\nlet runs = signal([]);\nlet log = [];\neffect {\n\tlast = value;\n\tlog.push(value);\n\truns = [...log];\n}\n</script>",
        ),
    ];
    let mut doc = load(files);
    let f = field(&doc, "text");
    for c in "abc".chars() {
        held_key(&mut doc, &f, c);
    }
    assert_eq!(doc.eval_literal("copy"), Some(Value::Text("abc".to_string())), "a document effect does not wait");
    doc.hold_updates(false);
    doc.flush_held();
    let text = shown(&doc);
    assert!(text.contains("abc:"), "the component's effect saw the last value: {text}");
}

#[test]
fn a_change_from_elsewhere_brings_the_tree_up_to_date() {
    let mut doc = load(&[("app.rux", NAME)]);
    let f = field(&doc, "name");
    held_key(&mut doc, &f, 'a');
    doc.hold_updates(false);
    assert!(doc.apply_handler("name = name + \"z\";"));
    assert!(!doc.has_held_update());
    assert!(shown(&doc).contains("az!"), "{}", shown(&doc));
}

#[test]
fn a_navigation_does_not_wait() {
    let mut doc = load(&[
        (
            "app.rux",
            "<template><screen><input r-model=\"t\" @input=\"go(event)\" /><router><route path=\"/\" view=\"home\" /><route path=\"/b\" view=\"other\" /></router></screen></template>\n\
             <script>\nuse home;\nuse other;\nlet t = signal(\"\");\nfn go(e: InputEvent) {\n\tif e.value == \"ab\" {\n\t\tnavigate(\"/b\");\n\t}\n}\n</script>",
        ),
        ("home.rux", "<template><text>home</text></template>"),
        ("other.rux", "<template><text>other</text></template>"),
    ]);
    let f = field(&doc, "t");
    held_key(&mut doc, &f, 'a');
    assert!(doc.has_held_update());
    held_key(&mut doc, &f, 'b');
    assert_eq!(doc.route(), "/b");
    assert!(shown(&doc).contains("other"), "{}", shown(&doc));
    doc.hold_updates(false);
}

/// The key that closes the field, and one after it: as with an update after
/// each, the field's component is gone and nothing else is written.
#[test]
fn a_field_that_closes_in_the_middle() {
    let files: &[(&str, &str)] = &[
        (
            "app.rux",
            "<template><screen><field r-if=\"open\" @typed='open = event != \"ab\"' /><text>{{ word }}</text></screen></template>\n\
             <script>\nuse field;\nlet open = signal(true);\ncomputed word = if open { \"open\" } else { \"closed\" };\n</script>",
        ),
        (
            "field.rux",
            "<template><view><input r-model=\"t\" @input='emit(\"typed\", event.value)' /></view></template>\n\
             <script>\nlet t = signal(\"\");\n</script>",
        ),
    ];
    let mut doc = load(files);
    let f = field(&doc, "t");
    held_key(&mut doc, &f, 'a');
    held_key(&mut doc, &f, 'b');
    doc.hold_updates(false);
    doc.flush_held();
    assert!(shown(&doc).contains("closed"), "{}", shown(&doc));
    key(&mut doc, &f, 'c');
    assert!(shown(&doc).contains("closed"), "{}", shown(&doc));
}

/// One tree update for the whole burst.
#[test]
fn a_burst_builds_the_changed_part_once() {
    let files: &[(&str, &str)] = &[
        (
            "app.rux",
            "<template><screen><editor :value=\"text\" @typed=\"text = event\" /></screen></template>\n\
             <script>\nuse editor;\nlet text = signal(\"\");\n</script>",
        ),
        ("editor.rux", EDITOR),
    ];
    let count = |d: &Document| d.components_built_alone() + d.splice_builds() + d.whole_builds();
    let run = |keys: &str| {
        let mut doc = load(files);
        let f = field(&doc, "draft");
        let was = count(&doc);
        for c in keys.chars() {
            held_key(&mut doc, &f, c);
        }
        assert_eq!(count(&doc), was, "nothing is built while keys come");
        doc.hold_updates(false);
        doc.flush_held();
        count(&doc) - was
    };
    assert_eq!(run("abcdefgh"), run("a"), "eight keys cost what one does");
}
