//! A keyed `r-for` row that has not changed is reused, not built again.
//!
//! A reconcile builds the whole document, so a list of 300 rows restyled all
//! 300 when one of them moved. Rows are now kept between builds (see
//! `rux_style::RowCache`). What these check is that a reused row is always
//! the row a build would have made: debug builds also build again without
//! reusing anything and panic on any difference, so every test here, and
//! every other test that reconciles a keyed list, is a proof of that as well.

use rux_layout::Node;
use rux_runtime::Document;

/// A number no other test here has: the clock ticks too slowly for its
/// nanoseconds to differ between two tests that start together.
fn unique() -> usize {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn doc(template: &str, script: &str) -> Document {
    Document::from_source(&format!(
        "<template><screen>{template}</screen></template>\n<script>\n{script}\n</script>"
    ))
    .expect("loads")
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

fn find<'a>(node: &'a Node, pred: &dyn Fn(&Node) -> bool) -> Option<&'a Node> {
    if pred(node) {
        return Some(node);
    }
    node.children.iter().find_map(|c| find(c, pred))
}

const ITEMS: &str = "let items = signal([#{ id: 1, name: \"a\" }, #{ id: 2, name: \"b\" }, #{ id: 3, name: \"c\" }]);";
const ROTATE: &str = "let first = items[0]; let rest = items.slice(1, items.length); rest.push(first); items = rest;";

#[test]
fn a_list_that_moves_reuses_its_rows() {
    let mut d = doc(
        r#"<view r-for="item in items" r-key="item.id"><text>{{ item.name }}</text></view>"#,
        ITEMS,
    );
    assert!(d.apply_handler(ROTATE));
    assert_eq!(all_text(&d), ["b", "c", "a"]);
    // The first reconcile had nothing kept; the second reuses every row.
    assert!(d.apply_handler(ROTATE));
    assert_eq!(all_text(&d), ["c", "a", "b"]);
    assert_eq!(d.row_reuse(), (3, 0));
}

#[test]
fn a_row_whose_item_changed_is_built_again() {
    let mut d = doc(
        r#"<view r-for="item in items" r-key="item.id"><text>{{ item.name }}</text></view>"#,
        ITEMS,
    );
    assert!(d.apply_handler(ROTATE));
    assert!(d.apply_handler("items[1].name = \"changed\";"));
    assert_eq!(all_text(&d), ["b", "changed", "a"]);
    assert_eq!(d.row_reuse(), (2, 1));
}

/// A row reads a signal the list does not: a change to it restyles the row.
#[test]
fn a_row_that_read_a_signal_follows_it() {
    let mut d = doc(
        r##"<view r-for="item in items" r-key="item.id" :class="#{ on: item.id == picked }">
             <text>{{ item.name }}</text>
           </view>"##,
        &format!("{ITEMS} let picked = signal(1);"),
    );
    assert!(d.apply_handler(ROTATE));
    assert!(d.apply_handler(ROTATE));
    assert_eq!(d.row_reuse(), (3, 0), "{:?}", d.diagnostics().warnings);
    // Every row read `picked`, so every row is built again.
    assert!(d.apply_handler("picked = 2;"));
    assert_eq!(d.row_reuse(), (0, 3));
    assert!(d.apply_handler(ROTATE));
    assert_eq!(d.row_reuse(), (3, 0));
}

/// An `r-model` writes through the row's place in its list, and a moved row's
/// place is its new one.
#[test]
fn a_moved_row_writes_to_where_it_now_is() {
    let mut d = doc(
        r#"<view r-for="item in items" r-key="item.id"><input r-model="item.name" /></view>
           <text>{{ items[0].name }}</text>"#,
        ITEMS,
    );
    assert!(d.apply_handler(ROTATE));
    assert!(d.apply_handler(ROTATE));
    assert_eq!(d.row_reuse().0, 3, "every row was reused, at a new place");
    // Row 3 is now first in the list.
    d.apply_edit_in("item.name", Some("3"), None, "typed");
    assert_eq!(d.value_in("item.name", Some("3"), None), "typed");
    assert!(all_text(&d).contains(&"typed".to_string()), "items[0] is the row typed into");
}

/// A handler is baked with the row's place inside it, so a row that has one
/// and moved is built again rather than tapping the wrong item.
#[test]
fn a_moved_row_with_a_handler_taps_its_own_item() {
    let mut d = doc(
        r#"<view r-for="item in items" r-key="item.id" @tap="picked = item.name"><text>{{ item.name }}</text></view>
           <text>{{ picked }}</text>"#,
        &format!("{ITEMS} let picked = signal(\"\");"),
    );
    assert!(d.apply_handler(ROTATE));
    assert!(d.apply_handler(ROTATE));
    let tap = find(&d.root, &|n| n.on_tap.is_some()).and_then(|n| n.on_tap.clone()).expect("a row");
    assert!(d.apply_handler(&tap));
    assert!(all_text(&d).iter().filter(|t| *t == "c").count() == 2, "the first row is c, and it said so");
}

#[test]
fn a_nested_list_is_reused_and_still_writes_inside() {
    let mut d = doc(
        r#"<view r-for="group in groups" r-key="group.id">
             <view r-for="task in group.tasks" r-key="task.id"><input r-model="task.title" /></view>
           </view>
           <text>{{ groups[0].tasks[0].title }}</text>"#,
        "let groups = signal([#{ id: 1, tasks: [#{ id: 10, title: \"a\" }] }, #{ id: 2, tasks: [#{ id: 20, title: \"b\" }] }]);",
    );
    let swap = "let g = groups[0]; groups = [groups[1], g];";
    assert!(d.apply_handler(swap));
    assert!(d.apply_handler(swap));
    assert!(d.apply_handler(swap));
    d.apply_edit_in("task.title", Some("20"), None, "written");
    assert!(all_text(&d).contains(&"written".to_string()), "groups[0].tasks[0] is task 20");
}

/// Hover is matched by path, and a hovered row is built, not reused.
#[test]
fn a_hovered_row_is_restyled() {
    let mut d = doc(
        r#"<view class="row" r-for="item in items" r-key="item.id"><text>{{ item.name }}</text></view>"#,
        ITEMS,
    );
    assert!(d.apply_handler(ROTATE));
    let mut state = d.interaction().clone();
    state.hovered = Some(vec![1, 0]);
    d.set_interaction(state);
    assert!(d.apply_handler(ROTATE));
    let (hits, misses) = d.row_reuse();
    assert!(misses >= 1, "the hovered row was built");
    assert_eq!(hits + misses, 3);
}

/// A binding that fails in a row keeps saying so on every build.
#[test]
fn a_row_with_a_failing_binding_keeps_its_warning() {
    let mut d = doc(
        r#"<view r-for="item in items" r-key="item.id"><text>{{ item.name.nope() }}</text></view>"#,
        ITEMS,
    );
    assert!(d.apply_handler(ROTATE));
    let before = d.diagnostics().warnings.len();
    assert!(before > 0, "the binding fails");
    assert!(d.apply_handler(ROTATE));
    assert_eq!(d.diagnostics().warnings.len(), before);
    assert_eq!(d.row_reuse().0, 0, "a row that warned is never kept");
}

/// A component row is reused too, and its instance is touched again by the
/// replay, so the build still finds it on screen and keeps its state.
#[test]
fn a_row_of_components_keeps_its_instances() {
    let dir = std::env::temp_dir().join(format!(
        "rux_row_reuse_{}_{}",
        std::process::id(),
        unique()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("app.rux"),
        "<template><screen>\
           <item-row r-for=\"item in items\" r-key=\"item.id\" :name=\"item.name\" />\
         </screen></template>\n\
         <script>\nuse item_row;\nlet items = signal([#{ id: 1, name: \"a\" }, #{ id: 2, name: \"b\" }]);\n</script>",
    )
    .unwrap();
    std::fs::write(
        dir.join("item-row.rux"),
        "<template><view><text>{{ name }} {{ count }}</text></view></template>\n\
         <script>\nprop name: string;\nlet count = 7;\n</script>",
    )
    .unwrap();
    let d = Document::load(dir.join("app.rux"));
    let _ = std::fs::remove_dir_all(&dir);
    let mut d = d.expect("loads");
    assert!(d.apply_handler("items = [items[1], items[0]];"));
    assert!(d.apply_handler("items = [items[1], items[0]];"));
    assert_eq!(d.row_reuse(), (2, 0), "a row whose instance held is reused");
    assert_eq!(all_text(&d), ["a 7", "b 7"]);
    assert!(d.apply_handler("items = [items[1], items[0]];"));
    assert_eq!(all_text(&d), ["b 7", "a 7"], "the instances outlived the replay");
}

/// A document with a component file beside it, loaded from disk.
fn with_component(app: &str, name: &str, component: &str) -> Document {
    let dir = std::env::temp_dir().join(format!(
        "rux_comp_reuse_{}_{}",
        std::process::id(),
        unique()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.rux"), app).unwrap();
    std::fs::write(dir.join(format!("{name}.rux")), component).unwrap();
    let d = Document::load(dir.join("app.rux"));
    let _ = std::fs::remove_dir_all(&dir);
    d.expect("loads")
}

// The list on the document's own text reads `pick` too, with an `r-if`
// beside its `r-for` that only building it can answer, so every pick builds
// the whole document: these are about what a whole build reuses. A `:class`
// there used to do the same, and is now built on its own, and so is a plain
// `r-if` whose branch held.
const PICK_APP: &str = "<template><screen>\
       <text r-for=\"p in [pick]\" r-if=\"p >= 0\">picked {{ p }}</text>\
       <item-row r-for=\"item in items\" r-key=\"item.id\" :name=\"item.name\" :on=\"item.id == pick\" />\
     </screen></template>\n\
     <script>\nuse item_row;\nlet pick = signal(1);\n\
     let items = signal([#{ id: 1, name: \"a\" }, #{ id: 2, name: \"b\" }, #{ id: 3, name: \"c\" }]);\n</script>";

const PICK_ROW: &str = "<template><view :class=\"{ on: on }\" @tap=\"count++\">\
       <text>{{ name }} {{ count }}</text><text r-if=\"on\">picked</text>\
     </view></template>\n\
     <script>\nprop name: string;\nprop on: bool;\nlet count = signal(0);\n</script>";

/// A component instance whose props and state are as they were is taken
/// from the last build, not expanded again, and one whose prop moved is
/// expanded: picking another row expands the two rows whose `on` changed.
/// Debug builds build the document again reusing nothing, and any
/// difference panics.
#[test]
fn an_instance_whose_props_held_is_reused() {
    let mut d = with_component(PICK_APP, "item-row", PICK_ROW);
    assert!(d.apply_handler("pick = 2;"));
    assert_eq!(all_text(&d), ["picked 2", "a 0", "b 0", "picked", "c 0"]);
    assert!(d.apply_handler("pick = 3;"));
    assert_eq!(all_text(&d), ["picked 3", "a 0", "b 0", "c 0", "picked"]);
    assert_eq!(d.component_reuse(), (1, 2), "the row that stayed unpicked is reused");
}

/// An instance's own state is part of what it is built from: a count its
/// own handler moved shows in the next build, though its props held.
#[test]
fn an_instance_whose_own_state_moved_is_expanded() {
    let mut d = with_component(PICK_APP, "item-row", PICK_ROW);
    assert!(d.apply_handler("pick = 2;"));
    let first = find(&d.root, &|n| n.on_tap.is_some() && n.instance.is_some()).expect("a row");
    let (body, instance) = (first.on_tap.clone().unwrap(), first.instance.clone());
    d.apply_handler_in(&body, instance.as_deref());
    assert_eq!(all_text(&d)[1], "a 1");
    assert!(d.apply_handler("pick = 3;"));
    assert_eq!(all_text(&d), ["picked 3", "a 1", "b 0", "c 0", "picked"]);
}

/// Rows that swap places move their instances with them, reused where they
/// now are.
#[test]
fn a_reused_instance_follows_its_row() {
    let mut d = with_component(PICK_APP, "item-row", PICK_ROW);
    assert!(d.apply_handler("pick = 2;"));
    assert!(d.apply_handler("items = [items[2], items[0], items[1]]; pick = 0;"));
    assert_eq!(all_text(&d), ["picked 0", "c 0", "a 0", "b 0"]);
    assert!(d.apply_handler("pick = 1;"));
    assert_eq!(all_text(&d), ["picked 1", "c 0", "a 0", "picked", "b 0"]);
    assert!(d.component_reuse().0 > 0, "{:?}", d.component_reuse());
}

/// An instance its own handler gave new state keeps it through builds that
/// reuse what did not change around it.
#[test]
fn a_reused_row_keeps_its_instances_state() {
    let mut d = with_component(PICK_APP, "item-row", PICK_ROW);
    assert!(d.apply_handler("pick = 2;"));
    let first = find(&d.root, &|n| n.on_tap.is_some() && n.instance.is_some()).expect("a row");
    let (body, instance) = (first.on_tap.clone().unwrap(), first.instance.clone());
    d.apply_handler_in(&body, instance.as_deref());
    d.apply_handler_in(&body, instance.as_deref());
    assert!(d.apply_handler("pick = 3;"));
    assert!(d.apply_handler("pick = 2;"));
    assert_eq!(all_text(&d), ["picked 2", "a 2", "b 0", "picked", "c 0"]);
    // Every row reads `pick`, so each is built; the instance whose props
    // held is reused inside it.
    assert_eq!(d.component_reuse(), (1, 2));
}

/// A row whose own reads and item held, but whose instance's state its own
/// handler moved, is built again: what the instance shows is not something
/// the row read. Reusing it showed the count from before the tap.
#[test]
fn a_row_whose_instance_moved_its_own_state_is_built_again() {
    let app = "<template><screen>\
           <text r-if=\"pick >= 0\">picked {{ pick }}</text>\
           <item-row r-for=\"item in items\" r-key=\"item.id\" :name=\"item.name\" :on=\"false\" />\
         </screen></template>\n\
         <script>\nuse item_row;\nlet pick = signal(1);\n\
         let items = signal([#{ id: 1, name: \"a\" }, #{ id: 2, name: \"b\" }]);\n</script>";
    let mut d = with_component(app, "item-row", PICK_ROW);
    assert!(d.apply_handler("pick = 2;"));
    let first = find(&d.root, &|n| n.on_tap.is_some() && n.instance.is_some()).expect("a row");
    let (body, instance) = (first.on_tap.clone().unwrap(), first.instance.clone());
    d.apply_handler_in(&body, instance.as_deref());
    assert_eq!(all_text(&d), ["picked 2", "a 1", "b 0"]);
    assert!(d.apply_handler("pick = 3;"));
    assert_eq!(all_text(&d), ["picked 3", "a 1", "b 0"], "the tapped row shows its own count");
    assert_eq!(d.row_reuse(), (1, 1), "the untouched row is reused, the tapped one built");
}

const ALONE_APP: &str = "<template><screen>\
       <text>picked {{ pick }}</text>\
       <item-row r-for=\"item in items\" r-key=\"item.id\" :name=\"item.name\" :on=\"item.id == pick\" />\
     </screen></template>\n\
     <script>\nuse item_row;\nlet pick = signal(1);\n\
     let items = signal([#{ id: 1, name: \"a\" }, #{ id: 2, name: \"b\" }, #{ id: 3, name: \"c\" }]);\n</script>";

/// A change that reaches only instances' props looks at each instance on its
/// own: the ones whose props held are left as they are, the ones whose props
/// moved are expanded again alone, and the document is not built. Debug
/// builds build it anyway, to check, and panic on any difference.
#[test]
fn a_pick_expands_only_the_instances_it_changes() {
    let mut d = with_component(ALONE_APP, "item-row", PICK_ROW);
    let (whole, spliced) = (d.whole_builds(), d.splice_builds());
    assert!(d.apply_handler("pick = 2;"));
    assert_eq!(all_text(&d), ["picked 2", "a 0", "b 0", "picked", "c 0"]);
    assert!(d.apply_handler("pick = 3;"));
    assert_eq!(all_text(&d), ["picked 3", "a 0", "b 0", "c 0", "picked"]);
    assert_eq!((d.whole_builds(), d.splice_builds()), (whole, spliced), "no whole build");
    assert_eq!(d.components_built_alone(), 2);
}

/// An instance expanded again alone keeps its own state.
#[test]
fn an_instance_expanded_alone_keeps_its_state() {
    let mut d = with_component(ALONE_APP, "item-row", PICK_ROW);
    let first = find(&d.root, &|n| n.on_tap.is_some() && n.instance.is_some()).expect("a row");
    let (body, instance) = (first.on_tap.clone().unwrap(), first.instance.clone());
    d.apply_handler_in(&body, instance.as_deref());
    d.apply_handler_in(&body, instance.as_deref());
    assert!(d.apply_handler("pick = 2;"));
    assert_eq!(all_text(&d), ["picked 2", "a 2", "b 0", "picked", "c 0"]);
    d.apply_handler_in(&body, instance.as_deref());
    assert!(d.apply_handler("pick = 1;"));
    assert_eq!(all_text(&d), ["picked 1", "a 3", "picked", "b 0", "c 0"]);
}

/// A pick that changes no instance's props leaves every one as it is.
#[test]
fn a_change_no_instance_shows_changes_nothing() {
    let mut d = with_component(ALONE_APP, "item-row", PICK_ROW);
    assert!(d.apply_handler("pick = 7;"));
    let before = format!("{:?}", d.root);
    assert!(d.apply_handler("pick = 8;"));
    assert_eq!(format!("{:?}", d.root).replace("picked 8", "picked 7"), before);
    assert_eq!(all_text(&d), ["picked 8", "a 0", "b 0", "c 0"]);
}
