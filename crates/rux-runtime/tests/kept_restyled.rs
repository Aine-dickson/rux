//! A kept row is brought up to date when its own box is styled again, so the
//! next change to its list keeps it. A row that could not be brought up to
//! date whole must not be kept stale.
//!
//! The debug proofs are off here: one runs between styling the boxes and
//! patching what is in them, and reports the words not yet patched. The
//! finished screen is compared instead, with a twin that is built whole.

use rux_layout::Node;
use rux_runtime::Document;
use rux_style::InteractionState;

fn load(files: &[(&str, &str)]) -> Document {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rux_kept_restyled_{}_{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, source) in files {
        std::fs::write(dir.join(name), source).unwrap();
    }
    let d = Document::load(dir.join("app.rux"));
    let _ = std::fs::remove_dir_all(&dir);
    let d = d.expect("loads");
    assert!(d.diagnostics().warnings.is_empty(), "{:?}", d.diagnostics().warnings);
    d
}

fn instance_of(n: &Node) -> Option<String> {
    n.instance.as_deref().map(str::to_string).or_else(|| n.children.iter().find_map(instance_of))
}

/// A kept row is brought up to date when its box alone is styled again. One
/// that shows what moved as well, or whose `:style` read something new, must
/// still come out as a whole build does on the next change to the list, also
/// when the value goes back to what the row was built from.
#[test]
fn a_restyled_row_is_not_kept_stale() {
    rux_layout::set_self_checks(false);
    for words in ["", "{{ movedBy(1) }}", "{{ moved.length }}"] {
        for component in [false, true] {
            let markup = format!(
                r#"<view><view r-for="it in items" r-key="it.id" :style="`${{movedBy(it.id)}}`" @tap="pick(it.id)"><text>{{{{ it.name }}}} {words}</text></view><text>{{{{ picked }}}}</text></view>"#
            );
            let script = r#"
type Item = { id: int, name: string };
let items: Item[] = signal([]);
let moved: string[] = signal([]);
let tall = signal(false);
let high = signal(7);
let picked = signal(0);
fn movedBy(at: int): string { if tall { return `height: ${high}px;`; } if at < moved.length { return moved[at]; } return ""; }
fn pick(id: int) { picked = id; }
fn fill() { let next: Item[] = []; for i in 0..6 { next.push({ id: i, name: `item ${i}` }); } items = next; }
fn slide(n: int) { let next: string[] = []; for i in 0..6 { next.push(`left: ${i * n}px;`); } moved = next; }
fn rename(at: int, to: string) { let next = items; next[at].name = to; items = next; }
"#;
            let open = || if component {
                let app = "<template><screen><stage /></screen></template>\n<script>\nuse stage;\n</script>";
                let stage = format!("<template>{markup}</template>\n<script>{script}</script>");
                load(&[("app.rux", app), ("stage.rux", &stage)])
            } else {
                let app = format!("<template><screen>{markup}</screen></template>\n<script>{script}</script>");
                load(&[("app.rux", &app)])
            };
            // The twin is built whole after each change. The one under test is
            // left alone, so its rows stay as they were kept.
            let (mut d, mut twin) = (open(), open());
            let key = component.then(|| instance_of(&d.root)).flatten();
            for change in [
                "fill()",
                "slide(3)",
                r#"rename(1, "a")"#,
                "slide(5)",
                r#"rename(2, "b")"#,
                "slide(9)",
                "slide(5)",
                r#"rename(3, "c")"#,
                "tall = true",
                r#"rename(4, "d")"#,
                "high = 11",
                r#"rename(5, "e")"#,
                "tall = false",
                r#"rename(0, "f")"#,
            ] {
                assert!(d.apply_handler_in(change, key.as_deref()), "{change}");
                // A pointer over the page and off it again builds it from the
                // kept rows: a build of one list takes them from the screen.
                d.set_interaction(InteractionState { hovered: Some(vec![0]), ..Default::default() });
                d.set_interaction(InteractionState::default());
                assert!(twin.apply_handler_in(change, key.as_deref()), "{change}");
                twin.rebuild();
                assert_eq!(
                    format!("{:#?}", d.root),
                    format!("{:#?}", twin.root),
                    "stale after {change}, component {component}, words {words:?}"
                );
            }
        }
    }
}
