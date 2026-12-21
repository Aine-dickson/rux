//! An instance whose prop moved only in fields nothing in it reads is left as
//! it is, and one whose read fields moved is expanded again. Debug builds
//! build the whole document after each, to check, and panic on any
//! difference in the tree or the bindings.

use std::fs;
use std::path::PathBuf;

use rux_runtime::Document;

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn project(files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rux_field_props_{}_{}",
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

fn texts(n: &rux_layout::Node) -> String {
    let mut out: Vec<String> = n.text.iter().map(|t| t.text.trim().to_string()).collect();
    for c in &n.children {
        out.push(texts(c));
    }
    out.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
}

const STORE: &str = "<script>\n\
    export let rec = signal({a: 1, b: 1, c: 1});\n\
    export let runs: int = signal(0);\n\
    export fn set(k: string, v: int) { if k == \"a\" { rec = {a: v, b: rec.b, c: rec.c}; } else if k == \"b\" { rec = {a: rec.a, b: v, c: rec.c}; } else { rec = {a: rec.a, b: rec.b, c: v}; } }\n\
    </script>";
// Reads `a` itself and hands the record on whole to `inner`, which reads `c`.
const PANE: &str = "<template><view><text>a {{ rec.a }}</text><inner :rec=\"rec\" /></view></template>\n\
    <script>\nuse components::inner;\nuse stores::st;\nprop rec: any;\neffect { let v = rec.a; st.runs = st.runs + 1; }\n</script>";
const INNER: &str = "<template><text>c {{ rec?.c }}</text></template>\n<script>\nprop rec: any;\n</script>";
// Hands the record to a function, so reads all of it.
const WHOLE: &str = "<template><text>sum {{ total(rec) }}</text></template>\n\
    <script>\nprop rec: any;\nfn total(r: any): int { return r.a + r.b + r.c; }\n</script>";
const APP: &str = "<template><screen><pane :rec=\"st.rec\" /><whole :rec=\"st.rec\" /><text>runs {{ st.runs }}</text></screen></template>\n\
    <script>\nuse components::pane;\nuse components::whole;\nuse stores::st;\n</script>";

fn load() -> Document {
    let dir = project(&[
        ("stores/st.rux", STORE),
        ("components/pane.rux", PANE),
        ("components/inner.rux", INNER),
        ("components/whole.rux", WHOLE),
        ("app.rux", APP),
    ]);
    Document::load(dir.join("app.rux")).expect("loads")
}

fn runs(doc: &Document) -> String {
    let all = texts(&doc.root);
    all.split("runs ").nth(1).unwrap_or("").to_string()
}

#[test]
fn a_field_nothing_reads_leaves_the_instance_as_it_is() {
    let mut doc = load();
    assert_eq!(texts(&doc.root), "a 1 c 1 sum 3 runs 1");
    // `b` is read by `whole` alone: `pane` and `inner` are left, and the
    // effect in `pane`, which reads `a`, does not run.
    doc.apply_handler("st.set(\"b\", 5);");
    assert_eq!(texts(&doc.root), "a 1 c 1 sum 7 runs 1");
    assert_eq!(runs(&doc), "1");
}

#[test]
fn a_field_read_inside_what_it_hands_on_expands_it() {
    let mut doc = load();
    // `c` is read by `inner`, which `pane` hands the record to.
    doc.apply_handler("st.set(\"c\", 4);");
    assert!(texts(&doc.root).starts_with("a 1 c 4 sum 6 runs"), "{}", texts(&doc.root));
    doc.apply_handler("st.set(\"a\", 2);");
    assert!(texts(&doc.root).starts_with("a 2 c 4 sum 7 runs"), "{}", texts(&doc.root));
}

#[test]
fn after_being_left_it_still_shows_what_it_reads() {
    let mut doc = load();
    doc.apply_handler("st.set(\"b\", 5);");
    doc.apply_handler("st.set(\"b\", 6);");
    assert_eq!(texts(&doc.root), "a 1 c 1 sum 8 runs 1");
    doc.apply_handler("st.set(\"c\", 9);");
    assert!(texts(&doc.root).starts_with("a 1 c 9 sum 16 runs"), "{}", texts(&doc.root));
}
