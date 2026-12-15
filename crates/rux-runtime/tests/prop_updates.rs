//! A prop the parent changes after mount reaches a component's `computed`
//! (read by a template `r-for`) and its `effect` (Mava's MS-040 and MS-041).

use std::fs;
use std::path::PathBuf;

use rux_runtime::Document;

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn project(files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rux_propupd_{}_{}",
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

fn texts(n: &rux_layout::Node) -> Vec<String> {
    let mut out: Vec<String> = n.text.iter().map(|t| t.text.trim().to_string()).collect();
    for c in &n.children {
        out.extend(texts(c));
    }
    out
}

fn tap(doc: &mut Document, label: &str) {
    fn find<'a>(n: &'a rux_layout::Node, l: &str) -> Option<&'a rux_layout::Node> {
        if n.on_tap.is_some() && texts(n).iter().any(|t| t == l) {
            return Some(n);
        }
        n.children.iter().find_map(|c| find(c, l))
    }
    let node = find(&doc.root, label).unwrap_or_else(|| panic!("nothing says {label}")).clone();
    assert!(doc.apply_handler_in(&node.on_tap.clone().unwrap(), node.instance.as_deref()));
}

fn shown(doc: &Document) -> String {
    texts(&doc.root).join("|")
}

#[test]
fn a_computed_built_from_a_prop_is_current_in_an_r_for() {
    let dir = project(&[
        (
            "components/list.rux",
            "<template><view><text r-for=\"p in items\" r-key=\"p\">item {{ p }}</text></view></template>\n\
             <script>\nprop all: int[];\ncomputed items: int[] = all.filter(a => a > 1);\n</script>",
        ),
        (
            "app.rux",
            "<template><screen><view @tap=\"drop()\"><text>drop</text></view><list :all=\"all\" /></screen></template>\n\
             <script>\nuse components::list;\nlet all = signal([1, 2, 3]);\nfn drop() { all = all.filter(a => a != 2); }\n</script>",
        ),
    ]);
    let mut doc = Document::load(dir.join("app.rux")).expect("loads");
    let s = shown(&doc);
    assert!(s.contains("item 2") && s.contains("item 3"), "{s}");
    tap(&mut doc, "drop");
    let s = shown(&doc);
    assert!(!s.contains("item 2") && s.contains("item 3"), "after the first removal: {s}");
}

#[test]
fn a_components_effect_runs_again_when_the_parent_changes_a_prop() {
    let dir = project(&[
        (
            "components/child.rux",
            "<template><text>{{ asset }} {{ probe }}</text></template>\n\
             <script>\nprop asset: string;\nlet probe = signal(\"\");\neffect { let pa = asset; probe = pa; }\n</script>",
        ),
        (
            "app.rux",
            "<template><screen><view @tap=\"id = `b`\"><text>go</text></view><child :asset=\"id\" /></screen></template>\n\
             <script>\nuse components::child;\nlet id = signal(\"a\");\n</script>",
        ),
    ]);
    let mut doc = Document::load(dir.join("app.rux")).expect("loads");
    assert!(shown(&doc).contains("a a"), "{}", shown(&doc));
    tap(&mut doc, "go");
    assert!(shown(&doc).contains("b b"), "{}", shown(&doc));
}
