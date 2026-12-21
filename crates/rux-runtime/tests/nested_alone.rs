//! An instance whose template holds other components is expanded again on
//! its own, with what is inside it, and the ones it no longer shows leave.
//! Debug builds build the whole document anyway, to check, and panic on any
//! difference in the tree or the bindings.

use std::fs;
use std::path::PathBuf;

use rux_runtime::Document;

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn project(files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rux_nested_alone_{}_{}",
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

const BADGE: &str = "<template><text>badge {{ label }}</text></template>\n\
    <script>\nprop label: string;\nunmounted { log.gone = log.gone + 1; }\nuse stores::log;\n</script>";
const LOG: &str = "<script>\nexport let gone: int = signal(0);\nexport let open: bool = signal(true);\n</script>";
const CARD: &str = "<template><view class=\"card\">\
    <text>card {{ title }} {{ twice }}</text>\
    <badge r-if=\"title != &quot;none&quot;\" :label=\"title\" />\
    <text r-if=\"log.open\">open</text><text r-else>closed</text>\
    </view></template>\n\
    <script>\nuse components::badge;\nuse stores::log;\nprop title: string;\ncomputed twice: string = title + title;\n</script>";
const APP: &str = "<template><screen>\
    <text r-if=\"name != &quot;&quot;\">named</text>\
    <card :title=\"name\" />\
    <text>left {{ log.gone }}</text>\
    </screen></template>\n\
    <script>\nuse components::card;\nuse stores::log;\nlet name = signal(\"a\");\n</script>";

fn load() -> Document {
    let dir = project(&[
        ("stores/log.rux", LOG),
        ("components/badge.rux", BADGE),
        ("components/card.rux", CARD),
        ("app.rux", APP),
    ]);
    Document::load(dir.join("app.rux")).expect("loads")
}

/// A prop of an instance with another component inside moves: the instance
/// is expanded alone, its computed and the one inside with it, and nothing
/// else is built. The document's own `r-if` beside it reads the same signal,
/// and its branch held.
#[test]
fn an_instance_with_components_inside_is_expanded_alone() {
    let mut d = load();
    let (whole, spliced) = (d.whole_builds(), d.splice_builds());
    assert!(d.apply_handler("name = \"b\";"));
    let shown = texts(&d.root);
    assert!(shown.contains(&"card b bb".to_string()) && shown.contains(&"badge b".to_string()), "{shown:?}");
    assert!(shown.contains(&"named".to_string()), "{shown:?}");
    assert_eq!((d.whole_builds(), d.splice_builds()), (whole, spliced), "no whole build");
}

/// What the instance no longer shows leaves, its `unmounted` run.
#[test]
fn an_instance_inside_that_is_no_longer_shown_unmounts() {
    let mut d = load();
    let (whole, spliced) = (d.whole_builds(), d.splice_builds());
    assert!(d.apply_handler("name = \"none\";"));
    let shown = texts(&d.root);
    assert!(!shown.iter().any(|t| t.starts_with("badge")), "{shown:?}");
    assert!(shown.contains(&"left 1".to_string()), "{shown:?}");
    assert_eq!((d.whole_builds(), d.splice_builds()), (whole, spliced), "no whole build");
    assert!(d.apply_handler("name = \"c\";"));
    assert!(texts(&d.root).contains(&"badge c".to_string()), "{:?}", texts(&d.root));
}

/// An `r-if` inside an instance that reads a store's signal, not the
/// instance's own, has the instance expanded again on its own.
#[test]
fn an_r_if_on_a_store_in_an_instance_expands_it_alone() {
    let mut d = load();
    let (whole, spliced) = (d.whole_builds(), d.splice_builds());
    assert!(d.apply_handler("log.open = false;"));
    let shown = texts(&d.root);
    assert!(shown.contains(&"closed".to_string()) && !shown.contains(&"open".to_string()), "{shown:?}");
    assert_eq!((d.whole_builds(), d.splice_builds()), (whole, spliced), "no whole build");
}
