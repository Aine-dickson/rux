//! A component built again on its own keeps the rows and instances that read
//! nothing that moved (Mava's MS-068). Debug builds check every such build
//! against a whole build, so a row kept when it should not be panics here.

use rux_runtime::Document;

fn project(files: &[(&str, &str)]) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rux_reuse_alone_{}_{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, body) in files {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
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

/// A pane handed one large value, listing part of it in keyed rows with a
/// component in each, as Mava's stage does.
fn load(pane: &str) -> Document {
    let app = "<template><screen>\
          <view @tap=\"first()\"><text>first</text></view>\
          <view @tap=\"title()\"><text>title</text></view>\
          <view @tap=\"other()\"><text>other</text></view>\
          <pane :view=\"view\" />\
        </screen></template>\n\
        <script>\nuse components::pane;\n\
        let view = signal(#{ title: \"t0\", other: 0, items: [#{ id: 1, text: \"one\" }, #{ id: 2, text: \"two\" }, #{ id: 3, text: \"three\" }] });\n\
        fn first() { view = #{ title: view.title, other: view.other, items: [#{ id: 1, text: view.items[0].text + \"!\" }, view.items[1], view.items[2]] }; }\n\
        fn title() { view = #{ title: view.title + \"!\", other: view.other, items: view.items }; }\n\
        fn other() { view = #{ title: view.title, other: view.other + 1, items: view.items }; }\n\
        </script>";
    let line = "<template><view><text>line {{ text }}</text></view></template>\n<script>\nprop text: string;\n</script>";
    let dir = project(&[("app.rux", app), ("components/pane.rux", pane), ("components/line.rux", line)]);
    Document::load(dir.join("app.rux")).expect("loads")
}

fn pane(row: &str, script: &str) -> String {
    format!(
        "<template><view>\
           <text>{{{{ view.title }}}}</text><text>{{{{ view.other }}}}</text>\
           <view r-for=\"it in view.items\" r-key=\"it.id\">{row}</view>\
         </view></template>\n<script>\nuse components::line;\nprop view: any;\n{script}\n</script>"
    )
}

#[test]
fn rows_that_read_nothing_that_moved_are_kept() {
    let mut doc = load(&pane("<line :text=\"it.text\" />", ""));
    // The first change fills the cache; the next ones take from it.
    tap(&mut doc, "first");
    tap(&mut doc, "first");
    assert_eq!(doc.row_reuse(), (2, 1), "one row of three changed");
    assert!(texts(&doc.root).contains(&"line one!!".to_string()), "{:?}", texts(&doc.root));
    tap(&mut doc, "title");
    assert_eq!(doc.row_reuse(), (3, 0), "no row reads the title");
    assert!(texts(&doc.root).contains(&"t0!".to_string()), "{:?}", texts(&doc.root));
}

#[test]
fn a_row_that_reads_the_moved_field_is_built() {
    let mut doc = load(&pane("<text>{{ view.title }} {{ it.text }}</text>", ""));
    tap(&mut doc, "title");
    tap(&mut doc, "title");
    assert_eq!(doc.row_reuse(), (0, 3));
    assert!(texts(&doc.root).contains(&"t0!! two".to_string()), "{:?}", texts(&doc.root));
    tap(&mut doc, "other");
    assert_eq!(doc.row_reuse(), (3, 0), "nothing reads `other`");
}

#[test]
fn a_row_that_calls_a_function_reading_the_prop_is_built() {
    let mut doc = load(&pane("<text>{{ heading() }} {{ it.text }}</text>", "fn heading() { view.title }"));
    tap(&mut doc, "title");
    tap(&mut doc, "title");
    assert!(texts(&doc.root).contains(&"t0!! two".to_string()), "{:?}", texts(&doc.root));
}

#[test]
fn a_prop_handed_on_in_a_row_is_followed() {
    let app = "<template><screen><view @tap=\"title()\"><text>title</text></view>\
          <view @tap=\"other()\"><text>other</text></view><pane :view=\"view\" /></screen></template>\n\
        <script>\nuse components::pane;\nlet view = signal(#{ title: \"t0\", other: 0, items: [#{ id: 1 }, #{ id: 2 }] });\n\
        fn title() { view = #{ title: view.title + \"!\", other: view.other, items: view.items }; }\n\
        fn other() { view = #{ title: view.title, other: view.other + 1, items: view.items }; }\n</script>";
    let pane = "<template><view><text>{{ view.other }}</text><view r-for=\"it in view.items\" r-key=\"it.id\"><head :view=\"view\" /></view></view></template>\n\
        <script>\nuse components::head;\nprop view: any;\n</script>";
    let head = "<template><view><text>head {{ view.title }}</text></view></template>\n<script>\nprop view: any;\n</script>";
    let dir = project(&[("app.rux", app), ("components/pane.rux", pane), ("components/head.rux", head)]);
    let mut doc = Document::load(dir.join("app.rux")).expect("loads");
    tap(&mut doc, "title");
    tap(&mut doc, "title");
    assert!(texts(&doc.root).contains(&"head t0!!".to_string()), "{:?}", texts(&doc.root));
    tap(&mut doc, "other");
    assert_eq!(doc.row_reuse(), (2, 0), "the hand-on reads only the title");
    assert!(texts(&doc.root).contains(&"head t0!!".to_string()), "{:?}", texts(&doc.root));
}

/// A handler in a row reads the prop as it is when tapped, and a row kept
/// past a move of the prop is still one a later move builds.
#[test]
fn a_rows_handler_reads_the_prop_now() {
    let row = "<view @tap=\"said = view.title + it.text\"><text>say {{ it.id }}</text></view><text>{{ said }}</text>";
    let mut doc = load(&pane(row, "let said = signal(\"\");"));
    tap(&mut doc, "other");
    tap(&mut doc, "title");
    tap(&mut doc, "say 2");
    assert!(texts(&doc.root).contains(&"t0!two".to_string()), "{:?}", texts(&doc.root));
}

/// A component that is the whole of a row is kept with it, and takes its props
/// from the prop as it is when it is next built.
#[test]
fn a_component_that_is_a_row_is_kept_with_it() {
    let app = "<template><screen><view @tap=\"title()\"><text>title</text></view>\
          <view @tap=\"other()\"><text>other</text></view><pane :view=\"view\" /></screen></template>\n\
        <script>\nuse components::pane;\nlet view = signal(#{ title: \"t0\", other: 0, items: [#{ id: 1 }, #{ id: 2 }] });\n\
        fn title() { view = #{ title: view.title + \"!\", other: view.other, items: view.items }; }\n\
        fn other() { view = #{ title: view.title, other: view.other + 1, items: view.items }; }\n</script>";
    let pane = "<template><view><text>{{ view.other }}</text><head r-for=\"it in view.items\" r-key=\"it.id\" :view=\"view\" /></view></template>\n\
        <script>\nuse components::head;\nprop view: any;\n</script>";
    let head = "<template><view @tap=\"open = !open\"><text>head {{ view.title }} {{ open }}</text></view></template>\n\
        <script>\nprop view: any;\nlet open = signal(false);\n</script>";
    let dir = project(&[("app.rux", app), ("components/pane.rux", pane), ("components/head.rux", head)]);
    let mut doc = Document::load(dir.join("app.rux")).expect("loads");
    tap(&mut doc, "title");
    tap(&mut doc, "other");
    tap(&mut doc, "other");
    tap(&mut doc, "head t0! false");
    assert!(texts(&doc.root).contains(&"head t0! true".to_string()), "{:?}", texts(&doc.root));
    tap(&mut doc, "title");
    assert!(texts(&doc.root).contains(&"head t0!! true".to_string()), "{:?}", texts(&doc.root));
}

/// A row whose focused field is inside a component in it is built, not taken
/// from before the focus.
#[test]
fn a_row_holding_focus_in_a_child_component_is_built() {
    let app = "<template><screen><pane /></screen></template>\n<script>\nuse components::pane;\n</script>";
    let pane = "<template><view><view r-for=\"n in [1, 2, 3]\" r-key=\"n\"><entry /></view></view></template>\n\
        <script>\nuse components::entry;\n</script>";
    let entry = "<template><view><view r-for=\"b in [7]\" r-key=\"b\"><input r-model=\"note\" /></view></view></template>\n\
        <style>input { opacity: 1; } input:focus { opacity: 0.5; }</style>\n\
        <script>\nlet note = signal(\"\");\n</script>";
    let dir = project(&[("app.rux", app), ("components/pane.rux", pane), ("components/entry.rux", entry)]);
    let mut doc = Document::load(dir.join("app.rux")).expect("loads");
    fn fields<'a>(n: &'a rux_layout::Node, out: &mut Vec<&'a rux_layout::Node>) {
        if n.model.as_deref() == Some("note") {
            out.push(n);
        }
        n.children.iter().for_each(|c| fields(c, out));
    }
    // A first change of state builds the whole document and keeps its rows.
    let mut at = doc.interaction().clone();
    at.hovered = Some(vec![0]);
    doc.set_interaction(at.clone());
    let mut found = Vec::new();
    fields(&doc.root, &mut found);
    assert_eq!(found.len(), 3);
    at.focused_model = Some("note".into());
    at.focused_instance = found[1].instance.as_deref().map(str::to_string);
    fn row_of(n: &rux_layout::Node, instance: &str, row: Option<String>) -> Option<Option<String>> {
        let row = n.key.clone().or(row);
        if n.model.is_some() && n.instance.as_deref() == Some(instance) {
            return Some(row);
        }
        n.children.iter().find_map(|c| row_of(c, instance, row.clone()))
    }
    at.focused_row = row_of(&doc.root, at.focused_instance.as_deref().expect("in an instance"), None).flatten();
    eprintln!("focus: row {:?} instance {:?}", at.focused_row, at.focused_instance);
    doc.set_interaction(at);
    let mut found = Vec::new();
    fields(&doc.root, &mut found);
    assert_eq!(found[1].style.opacity, 0.5);
}
