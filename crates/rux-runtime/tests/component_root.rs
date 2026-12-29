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

/// Whether `change` built the whole document, by either way of doing it.
fn built_whole(doc: &mut Document, change: &str) -> bool {
    let was = (doc.whole_builds(), doc.splice_builds());
    assert!(doc.apply_handler(change), "{change} changed something");
    (doc.whole_builds(), doc.splice_builds()) != was
}

fn page(card: &str, script: &str) -> Document {
    let dir = project(&[
        ("components/card.rux", card),
        (
            "app.rux",
            &format!(
                "<template><screen><card :view=\"view\" /><text>{{{{ view.note }}}}</text></screen></template>\n\
                 <script>\nuse components::card;\n{script}\n</script>"
            ),
        ),
    ]);
    Document::load(dir.join("app.rux")).expect("loads")
}

/// Mava's MS-063: what a root's `r-if` read built the whole document again
/// whenever it moved, with the same answer or not. In Mava that is one large
/// value which every key moves.
#[test]
fn a_root_r_if_that_answers_the_same_builds_nothing_whole() {
    let mut doc = page(
        "<template><view r-if=\"view.open\"><text>{{ view.title }}</text></view></template>\n<script>\nprop view: any;\n</script>",
        "let view = signal({open: true, title: \"t\", note: \"a\"});",
    );
    assert_eq!(shown(&doc), "t|a");
    assert!(!built_whole(&mut doc, "view.note = \"b\""));
    assert_eq!(shown(&doc), "t|b");
    assert!(!built_whole(&mut doc, "view.title = \"u\""));
    assert_eq!(shown(&doc), "u|b");
}

/// A changed answer expands that instance and nothing else, and what it reads
/// is followed when it stops at another name.
#[test]
fn a_root_r_if_that_changes_builds_only_its_component() {
    let mut doc = page(
        "<template><view r-if=\"view.open && ready\"><text>{{ view.title }}</text></view></template>\n\
         <script>\nprop view: any;\nlet ready = signal(true);\n</script>",
        "let view = signal({open: false, title: \"t\", note: \"a\"});",
    );
    assert_eq!(shown(&doc), "a");
    assert!(!built_whole(&mut doc, "view.open = true"));
    assert_eq!(shown(&doc), "t|a");
    assert!(!built_whole(&mut doc, "view.open = false"));
    assert_eq!(shown(&doc), "a");
}

/// The condition on a store's signal, which is neither a prop nor its own
/// state, and on two names of which only one is read at first.
#[test]
fn a_root_r_if_on_a_store_follows_it() {
    let dir = project(&[
        ("stores/ui.rux", "<script>\nexport let a = signal(false);\nexport let b = signal(false);\nexport fn setA(v: bool) {\n\ta = v;\n}\nexport fn setB(v: bool) {\n\tb = v;\n}\n</script>"),
        (
            "components/card.rux",
            "<template><view r-if=\"ui.a && ui.b\"><text>inside {{ n }}</text><view @tap=\"n = n + 1\"><text>more</text></view></view></template>\n\
             <script>\nuse stores::ui;\nlet n = signal(0);\n</script>",
        ),
        (
            "app.rux",
            "<template><screen><card /><text>after</text></screen></template>\n<script>\nuse components::card;\nuse stores::ui;\n</script>",
        ),
    ]);
    let mut doc = Document::load(dir.join("app.rux")).expect("loads");
    assert_eq!(shown(&doc), "after");
    assert!(!built_whole(&mut doc, "ui.setA(true)"), "still hidden");
    assert_eq!(shown(&doc), "after");
    doc.apply_handler("ui.setB(true)");
    assert_eq!(shown(&doc), "inside 0|more|after", "b is followed though the first answer never read it");
    tap(&mut doc, "more");
    doc.apply_handler("ui.setA(false)");
    assert_eq!(shown(&doc), "after");
    doc.apply_handler("ui.setA(true)");
    assert_eq!(shown(&doc), "inside 1|more|after", "its state is kept while it is hidden");
}

/// In a list, each instance answers for itself, and what it is moved by its
/// place in the list stays right.
#[test]
fn root_r_ifs_in_a_list_are_told_apart() {
    let dir = project(&[
        (
            "components/card.rux",
            "<template><view r-if=\"open == id\"><text>{{ id }}</text></view></template>\n<script>\nprop id: string;\nprop open: string;\n</script>",
        ),
        (
            "app.rux",
            "<template><screen><view r-for=\"r in rows\" r-key=\"r\"><card :id=\"r\" :open=\"open\" /></view></screen></template>\n\
             <script>\nuse components::card;\nlet rows = signal([\"a\", \"b\", \"c\"]);\nlet open = signal(\"a\");\n</script>",
        ),
    ]);
    let mut doc = Document::load(dir.join("app.rux")).expect("loads");
    assert_eq!(shown(&doc), "a");
    doc.apply_handler("open = \"c\"");
    assert_eq!(shown(&doc), "c");
    doc.apply_handler("rows = [\"c\", \"b\", \"a\"]");
    assert_eq!(shown(&doc), "c");
    doc.apply_handler("open = \"b\"");
    assert_eq!(shown(&doc), "b");
}
