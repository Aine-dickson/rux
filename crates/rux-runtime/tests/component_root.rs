//! An `r-if` on a component's own root element (Mava's MS-052), and `r-show`
//! against a class that sets `display` (MS-051).

use std::fs;
use std::path::PathBuf;

use rux_runtime::Document;

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn project(files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rux_comproot_{}_{}",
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

fn shown(doc: &Document) -> String {
    texts(&doc.root).join("|")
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

fn load(card: &str, tag: &str) -> Document {
    let dir = project(&[
        ("components/card.rux", card),
        (
            "app.rux",
            &format!(
                "<template><screen><view @tap=\"on = !on\"><text>flip</text></view>{tag}<text>after</text></screen></template>\n\
                 <script>\nuse components::card;\nlet on = signal(false);\n</script>"
            ),
        ),
    ]);
    Document::load(dir.join("app.rux")).expect("loads")
}

#[test]
fn a_false_r_if_on_a_components_root_hides_it() {
    let doc = load(
        "<template><view r-if=\"false\"><text>inside</text></view></template>",
        "<card />",
    );
    assert_eq!(shown(&doc), "flip|after");
}

#[test]
fn a_root_r_if_on_a_prop_follows_it() {
    let mut doc = load(
        "<template><view r-if=\"open\"><text>inside</text></view></template>\n<script>\nprop open: bool;\n</script>",
        "<card :open=\"on\" />",
    );
    assert_eq!(shown(&doc), "flip|after");
    tap(&mut doc, "flip");
    assert_eq!(shown(&doc), "flip|inside|after");
    tap(&mut doc, "flip");
    assert_eq!(shown(&doc), "flip|after");
}

#[test]
fn a_root_r_if_on_the_components_own_state_follows_it() {
    let mut doc = load(
        "<template><view r-if=\"open\"><text>inside</text></view></template>\n\
         <script>\nprop flag: bool;\nlet open = signal(false);\neffect { open = flag; }\n</script>",
        "<card :flag=\"on\" />",
    );
    assert_eq!(shown(&doc), "flip|after");
    tap(&mut doc, "flip");
    assert_eq!(shown(&doc), "flip|inside|after");
    tap(&mut doc, "flip");
    assert_eq!(shown(&doc), "flip|after");
}
