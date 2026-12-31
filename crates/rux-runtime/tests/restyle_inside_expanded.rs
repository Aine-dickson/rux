//! A change that both expands an instance again and reaches a `:class` inside
//! it, read from a store and not from the instance, restyles once: what was
//! expanded already holds the new class. Debug builds build the whole document
//! anyway, to check, and panic on any difference.

use std::fs;

use rux_runtime::Document;

const CHIP: &str = "<template><view><view :class=\"{ on: ui.text }\"><text>chip</text></view></view></template>\n\
    <script>\nuse stores::ui;\n</script>";

fn load(name: &str, part: &str) -> Document {
    let dir = std::env::temp_dir().join(format!("rux_restyle_inside_{}_{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (rel, body) in [
        ("stores/ui.rux", "<script>\nexport let text: bool = signal(false);\n</script>"),
        ("components/part.rux", part),
        ("components/chip.rux", CHIP),
        (
            "app.rux",
            "<template><screen><part :shown=\"ui.text\" /></screen></template>\n\
             <style>.on { background: #ff0000; }</style>\n\
             <script>\nuse components::part;\nuse stores::ui;\n</script>",
        ),
    ] {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    Document::load(dir.join("app.rux")).expect("loads")
}

fn texts(n: &rux_layout::Node) -> Vec<String> {
    let mut out: Vec<String> = n.text.iter().map(|t| t.text.trim().to_string()).collect();
    for c in &n.children {
        out.extend(texts(c));
    }
    out
}

/// The element with the `:class` goes away with the change.
#[test]
fn a_class_that_leaves_with_the_change() {
    let mut d = load(
        "leaves",
        "<template><view>\
           <view r-if=\"!shown\"><view :class=\"{ on: ui.text }\"><text>bars</text></view></view>\
           <text r-else>words</text>\
         </view></template>\n<script>\nuse stores::ui;\nprop shown: bool;\n</script>",
    );
    assert!(d.apply_handler("ui.text = true;"));
    assert_eq!(texts(&d.root), ["words"]);
}

/// The element stays, inside an instance expanded again.
#[test]
fn a_class_that_stays_through_the_change() {
    let mut d = load(
        "stays",
        "<template><view>\
           <view :class=\"{ on: ui.text }\"><text>bars</text></view>\
           <text r-if=\"shown\">words</text>\
         </view></template>\n<script>\nuse stores::ui;\nprop shown: bool;\n</script>",
    );
    assert!(d.apply_handler("ui.text = true;"));
    assert_eq!(texts(&d.root), ["bars", "words"]);
}

/// The element is in a component inside the instance, and both leave.
#[test]
fn a_class_in_a_component_that_leaves_with_the_change() {
    let mut d = load(
        "nested",
        "<template><view>\
           <chip r-if=\"!shown\" />\
           <text r-else>words</text>\
         </view></template>\n<script>\nuse components::chip;\nprop shown: bool;\n</script>",
    );
    assert!(d.apply_handler("ui.text = true;"));
    assert_eq!(texts(&d.root), ["words"]);
}
