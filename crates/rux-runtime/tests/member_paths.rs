//! What reads one member of a record is left alone when another moves, so
//! what it reads has to be found in every way it can be written. Each form
//! here reads `name` of a record whose rows did not move, and has to follow
//! it. Debug builds also build the document again reusing nothing and panic
//! on any difference.

use rux_layout::Node;
use rux_runtime::Document;

fn load(files: &[(&str, &str)]) -> Document {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rux_member_paths_{}_{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, source) in files {
        std::fs::write(dir.join(name), source).unwrap();
    }
    let d = Document::load(dir.join("app.rux"));
    let _ = std::fs::remove_dir_all(&dir);
    let d = d.unwrap_or_else(|e| panic!("{e:?}\n{}", files[1].1));
    assert!(d.diagnostics().warnings.is_empty(), "{:?}\n{}", d.diagnostics().warnings, files[1].1);
    d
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

const APP: &str = r#"<template><screen><pane :view="view" /></screen></template>
<script>
use pane;
let view: { name: string, rows: string[], other: int } = signal({ name: "a", rows: ["x", "y"], other: 0 });
fn rename() { let v = view; v.name = `${v.name}'`; view = v; }
fn aside() { let v = view; v.other = v.other + 1; view = v; }
fn row() { let v = view; v.rows[0] = `${v.rows[0]}'`; view = v; }
</script>"#;

/// Ways to read `R.name`: an expression, and what it needs in the script.
const FORMS: &[(&str, &str)] = &[
    ("R.name", ""),
    ("R?.name ?? \"\"", ""),
    ("R[\"name\"]", ""),
    ("`${R.name}`", ""),
    ("label()", "fn label(): string { return R.name; }"),
    ("outer()", "fn label(): string { return R.name; }\nfn outer(): string { return label(); }"),
    ("label()", "fn label(): string { let t = R; return t.name; }"),
    ("nameOf(R)", "fn nameOf(v: View): string { return v.name; }"),
    ("nameOf(R)", "fn nameOf(R: View): string { return R.name; }"),
    ("label()", "fn label(): string { let t = { held: R }; return t.held.name; }"),
    ("label()", "fn label(): string { let R2 = [R]; return R2[0].name; }"),
];

const TYPE: &str = "type View = { name: string, rows: string[], other: int };";

fn follows(pane: &str, first: &str) {
    let mut d = load(&[("app.rux", APP), ("pane.rux", pane)]);
    let expect = |name: &str, row: &str| vec![format!("{first}{name}"), format!("{first}{name}")]
        .into_iter()
        .zip([row, "y"])
        .map(|(n, r)| format!("{r} {n}"))
        .collect::<Vec<_>>();
    assert_eq!(all_text(&d), expect("a", "x"), "{pane}");
    for (change, name, row) in [
        ("aside()", "a", "x"),
        ("rename()", "a'", "x"),
        ("aside()", "a'", "x"),
        ("row()", "a'", "x'"),
        ("rename()", "a''", "x'"),
        ("rename()", "a'''", "x'"),
    ] {
        assert!(d.apply_handler(change));
        assert_eq!(all_text(&d), expect(name, row), "after {change} in\n{pane}");
    }
}

#[test]
fn a_row_follows_a_computed_however_it_reads_it() {
    for (read, script) in FORMS {
        let (read, script) = (read.replace('R', "tab"), script.replace('R', "tab"));
        follows(
            &format!(
                "<template><view><text r-for=\"r in tab.rows\" r-key=\"r\">{{{{ r }}}} {{{{ {read} }}}}</text></view></template>\n\
                 <script>\n{TYPE}\nprop view: View;\ncomputed tab: View = view;\n{script}\n</script>"
            ),
            "",
        );
    }
}

#[test]
fn a_computed_follows_a_prop_however_it_reads_it() {
    for (read, script) in FORMS {
        let (read, script) = (read.replace('R', "view"), script.replace('R', "view"));
        follows(
            &format!(
                "<template><view><text r-for=\"r in view.rows\" r-key=\"r\">{{{{ r }}}} {{{{ shown }}}}</text></view></template>\n\
                 <script>\n{TYPE}\nprop view: View;\ncomputed first: string = {read};\ncomputed shown: string = `-${{first}}`;\n{script}\n</script>"
            ),
            "-",
        );
    }
}

/// A computed is worked out once for a change to the prop it reads, and what
/// is built from it is built once.
#[test]
fn an_instance_with_a_computed_is_expanded_once() {
    let pane = format!(
        "<template><view><text>{{{{ first }}}}</text></view></template>\n\
         <script>\n{TYPE}\nprop view: View;\ncomputed first: string = view.name;\n</script>"
    );
    let mut d = load(&[("app.rux", APP), ("pane.rux", &pane)]);
    for _ in 0..3 {
        assert!(d.apply_handler("rename()"));
    }
    let _ = d.take_work();
    assert!(d.apply_handler("rename()"));
    assert_eq!(d.take_work().0.expanded, 1);
    assert_eq!(all_text(&d), ["a''''"]);
}

/// An effect that reads the computed hears of it, though the build that took
/// the prop had already moved it.
#[test]
fn an_effect_on_the_computed_still_wakes() {
    let pane = format!(
        "<template><view><text>{{{{ seen }}}}</text></view></template>\n\
         <script>\n{TYPE}\nprop view: View;\nlet seen: string = signal(\"\");\n\
         computed first: string = view.name;\neffect {{ seen = first; }}\n</script>"
    );
    let mut d = load(&[("app.rux", APP), ("pane.rux", &pane)]);
    for name in ["a'", "a''"] {
        assert!(d.apply_handler("rename()"));
        assert_eq!(all_text(&d), [name]);
    }
}
