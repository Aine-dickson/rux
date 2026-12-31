//! The controls `type=` names beyond a text field: `number`, `switch`,
//! `slider` and `date`. What the build and the document do with each; the
//! keystrokes, the drag and the platform's picker are the shell's, and are
//! driven by hand (see `docs/08-user-tests.md`).

use rux_layout::{InputKind, Node};
use rux_reactive::Value;
use rux_runtime::{Document, Focus};

fn doc(template: &str, script: &str) -> Document {
    Document::from_source(&format!(
        "<template><screen>{template}</screen></template>\n<script>\n{script}</script>"
    ))
    .expect("loads")
}

fn find<'a>(node: &'a Node, pred: &dyn Fn(&Node) -> bool) -> Option<&'a Node> {
    if pred(node) {
        return Some(node);
    }
    node.children.iter().find_map(|c| find(c, pred))
}

fn input<'a>(doc: &'a Document, model: &str) -> &'a Node {
    find(&doc.root, &|n| n.model.as_deref() == Some(model)).expect("the input is built")
}

/// What an input shows: the text of its first child.
fn shown(doc: &Document, model: &str) -> String {
    input(doc, model).children[0].text.as_ref().expect("a text child").text.clone()
}

fn problems(doc: &Document) -> String {
    format!("{:?}", doc.diagnostics()).replace('\\', "")
}

#[test]
fn a_number_field_is_its_own_kind() {
    let d = doc(r#"<input type="number" r-model="qty" />"#, "let qty = signal(3);");
    assert!(!problems(&d).contains("level: Error"), "{}", problems(&d));
    assert_eq!(input(&d, "qty").kind, InputKind::Number);
    assert_eq!(shown(&d, "qty"), "3");
}

/// The signal is written as a number, not as the text of one, so script
/// arithmetic on it is arithmetic and not concatenation.
#[test]
fn a_number_field_writes_a_number() {
    let mut d = doc(
        r#"<input type="number" r-model="qty" /><text>{{ qty + 1 }}</text>"#,
        "let qty = signal(3);",
    );
    d.apply_value_in("qty", None, None, &Value::Number(41.0));
    assert_eq!(d.typed_value_in("qty", None, None), Some(Value::Number(41.0)));
    assert!(find(&d.root, &|n| n.text.as_ref().is_some_and(|t| t.text == "42")).is_some());
}

/// `1.` is on its way to a number. The field shows what was typed while the
/// signal keeps the number it had, and leaving the field shows the number.
#[test]
fn a_number_draft_shows_while_focused_and_ends_with_focus() {
    let mut d = doc(
        r#"<input type="number" r-model="qty" /><input r-model="name" />"#,
        "let qty = signal(1); let name = signal(\"\");",
    );
    d.set_focus(Some(Focus::at("qty", 2)));
    d.set_draft(Some("1.".to_string()));
    assert_eq!(shown(&d, "qty"), "1.");
    assert_eq!(d.typed_value_in("qty", None, None), Some(Value::Number(1.0)));
    // The caret indexes the draft, so it may sit past the number's text.
    assert_eq!(input(&d, "qty").children[0].text.as_ref().unwrap().caret, Some(2));

    d.set_focus(Some(Focus::at("name", 0)));
    assert_eq!(shown(&d, "qty"), "1", "the field shows its number again");
}

/// A signal change while a draft is up still paints the draft, because the
/// shell writes the draft and the number together.
#[test]
fn a_patch_does_not_paint_over_a_draft() {
    // A `float`: a number field bound to an `int` writes a whole number.
    let mut d = doc(r#"<input type="number" r-model="qty" />"#, "let qty = signal(1.0);");
    d.set_focus(Some(Focus::at("qty", 4)));
    d.apply_value_in("qty", None, None, &Value::Number(1.5));
    d.set_draft(Some("1.50".to_string()));
    assert_eq!(shown(&d, "qty"), "1.50");
    d.apply_value_in("qty", None, None, &Value::Number(1.25));
    assert_eq!(shown(&d, "qty"), "1.50", "the draft stands until the shell drops it");
    d.set_draft(None);
    assert_eq!(shown(&d, "qty"), "1.25");
}

/// An emptied field shows its placeholder, even though the signal still
/// holds the last number.
#[test]
fn an_empty_draft_shows_the_placeholder() {
    let mut d = doc(
        r#"<input type="number" r-model="qty" placeholder="How many" />"#,
        "let qty = signal(7);",
    );
    d.set_focus(Some(Focus::at("qty", 0)));
    d.set_draft(Some(String::new()));
    assert_eq!(shown(&d, "qty"), "How many");
    assert_eq!(d.typed_value_in("qty", None, None), Some(Value::Number(7.0)));
}

/// A number field inside a component writes its instance's own state, as a
/// number.
#[test]
fn a_number_field_in_a_component_writes_a_number() {
    let dir = std::env::temp_dir().join(format!("rux_number_instance_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("components")).unwrap();
    std::fs::write(
        dir.join("components/counter.rux"),
        "<template><view><input type=\"number\" r-model=\"n\" /><text>{{ n * 2 }}</text></view></template>\
         <script>let n = signal(1);</script>",
    )
    .unwrap();
    std::fs::write(
        dir.join("app.rux"),
        "<template><screen><counter /></screen></template><script>use components::counter;</script>",
    )
    .unwrap();
    let mut d = Document::load(dir.join("app.rux")).expect("loads");
    let _ = std::fs::remove_dir_all(&dir);
    let instance = input(&d, "n").instance.clone().expect("in an instance");
    d.apply_value_in("n", None, Some(&instance), &Value::Number(21.0));
    assert_eq!(d.typed_value_in("n", None, Some(&instance)), Some(Value::Number(21.0)));
    assert!(
        find(&d.root, &|n| n.text.as_ref().is_some_and(|t| t.text == "42")).is_some(),
        "{}",
        problems(&d)
    );
}

fn laid_out(doc: &Document) -> rux_layout::Layout {
    rux_layout::layout(&doc.root, 400.0, 800.0, &mut |_, _| (10.0, 10.0))
}

/// A switch is a checkbox that looks and announces itself differently: a tap
/// flips the bound bool, `@change` sees the new value, and the thumb moves to
/// the end the value points to.
#[test]
fn a_switch_toggles_like_a_checkbox() {
    let mut d = doc(
        r#"<input type="switch" r-model="wifi" @change="seen = event.value" />"#,
        "let wifi = signal(false); let seen = signal(\"never\");",
    );
    assert!(!problems(&d).contains("level: Error"), "{}", problems(&d));
    let node = input_by_role(&d);
    assert_eq!(node.access.role, rux_layout::AccessRole::Switch);
    assert_eq!(node.access.checked, Some(false));
    assert_eq!(node.children.len(), 1, "a thumb, on or off");
    let tap = node.on_tap.clone().expect("a tap toggles it");

    let off = thumb_x(&d);
    assert!(d.apply_handler(&tap));
    assert_eq!(d.typed_value_in("wifi", None, None), Some(Value::Bool(true)));
    assert_eq!(d.typed_value_in("seen", None, None), Some(Value::Bool(true)));
    assert_eq!(input_by_role(&d).access.checked, Some(true));
    assert!(thumb_x(&d) > off + 10.0, "the thumb moved to the far end");
}

/// An unstyled switch has a size, so it is not a box with nothing in it.
#[test]
fn an_unstyled_switch_has_a_size() {
    let d = doc(r#"<input type="switch" r-model="on" />"#, "let on = signal(true);");
    let layout = laid_out(&d);
    let hit = layout.hits.iter().find(|h| h.on_tap.is_some() && h.width > 0.0).expect("something to tap");
    assert_eq!((hit.width, hit.height), (44.0, 24.0));
}

/// A disabled switch shows its state and cannot be flipped.
#[test]
fn a_disabled_switch_does_not_flip() {
    let d = doc(r#"<input type="switch" r-model="on" disabled />"#, "let on = signal(true);");
    assert!(input_by_role(&d).on_tap.is_none());
}

fn input_by_role(doc: &Document) -> &Node {
    find(&doc.root, &|n| n.access.role == rux_layout::AccessRole::Switch).expect("a switch")
}

/// Where the switch's thumb sits: the painted box that is round and small.
fn thumb_x(doc: &Document) -> f32 {
    let layout = laid_out(doc);
    let hit = layout.hits.iter().find(|h| h.on_tap.is_some() && h.width > 0.0).expect("the switch");
    // The thumb is the second box painted inside the track's bounds.
    layout
        .paints
        .iter()
        .filter_map(|p| match p {
            rux_layout::Paint::Rect(r) if r.width < hit.width => Some(r.x),
            _ => None,
        })
        .next()
        .expect("a thumb is painted")
}

fn slider(doc: &Document) -> &Node {
    find(&doc.root, &|n| n.access.role == rux_layout::AccessRole::Slider).expect("a slider")
}

/// A pointer event the way the shell builds one: `x` across an element of
/// `width`.
fn pointer(x: f64, width: f64, phase: Option<&str>) -> Value {
    let mut fields = vec![
        ("x".to_string(), Value::Number(x)),
        ("y".to_string(), Value::Number(16.0)),
        ("width".to_string(), Value::Number(width)),
        ("height".to_string(), Value::Number(32.0)),
    ];
    if let Some(phase) = phase {
        fields.push(("phase".to_string(), Value::Text(phase.to_string())));
    }
    Value::map(fields)
}

fn number(doc: &mut Document, name: &str) -> f64 {
    match doc.typed_value_in(name, None, None) {
        Some(Value::Number(n)) => n,
        other => panic!("{name} is not a number: {other:?}"),
    }
}

/// A tap sets the value from where it lands, snapped to the step: the thumb
/// rests between x = 10 and x = width - 10, so on a 220-wide slider the
/// middle of the range is x = 110.
#[test]
fn a_tap_on_a_slider_sets_the_value_where_it_lands() {
    let mut d = doc(
        r#"<input type="slider" r-model="vol" min="0" max="10" step="1" />"#,
        "let vol = signal(0);",
    );
    assert!(!problems(&d).contains("level: Error"), "{}", problems(&d));
    let tap = slider(&d).on_tap.clone().expect("a tap handler");
    d.apply_handler_with_event(&tap, None, &pointer(110.0, 220.0, None));
    assert_eq!(number(&mut d, "vol"), 5.0);
    // Past either end is the end, not beyond it.
    d.apply_handler_with_event(&tap, None, &pointer(-40.0, 220.0, None));
    assert_eq!(number(&mut d, "vol"), 0.0);
    d.apply_handler_with_event(&tap, None, &pointer(400.0, 220.0, None));
    assert_eq!(number(&mut d, "vol"), 10.0);
    // Snapped: 0.62 of the way is 6.2, which the step makes 6.
    d.apply_handler_with_event(&tap, None, &pointer(10.0 + 0.62 * 200.0, 220.0, None));
    assert_eq!(number(&mut d, "vol"), 6.0);
    assert_eq!(slider(&d).access.value.as_deref(), Some("6"));
}

/// A tap with no pointer (Space on a focused slider, `tap()` from script)
/// has nowhere to put the thumb, and leaves the value alone rather than
/// failing.
#[test]
fn a_tap_without_a_pointer_leaves_a_slider_alone() {
    let mut d = doc(r#"<input type="slider" r-model="vol" />"#, "let vol = signal(40);");
    let tap = slider(&d).on_tap.clone().unwrap();
    d.apply_handler_with_event(&tap, None, &Value::map(vec![]));
    assert_eq!(number(&mut d, "vol"), 40.0);
    assert!(!problems(&d).contains("failed"), "{}", problems(&d));
}

/// A fractional step lands on the step, not on the float next to it.
#[test]
fn a_fractional_step_reads_as_written() {
    let mut d = doc(
        r#"<input type="slider" r-model="t" min="0" max="1" step="0.1" />"#,
        "let t = signal(0);",
    );
    let tap = slider(&d).on_tap.clone().unwrap();
    d.apply_handler_with_event(&tap, None, &pointer(10.0 + 0.3 * 200.0, 220.0, None));
    assert_eq!(number(&mut d, "t"), 0.3);
    d.apply_handler_with_event(&tap, None, &pointer(10.0 + 0.7 * 200.0, 220.0, None));
    assert_eq!(number(&mut d, "t"), 0.7);
}

/// A drag moves the value as it goes, fires `@input` on every change and
/// `@change` once, when the hand lets go.
#[test]
fn a_drag_fires_input_as_it_moves_and_change_at_the_end() {
    let mut d = doc(
        r#"<input type="slider" r-model="v" @input="inputs += 1" @change="changed = event.value" />"#,
        "let v = signal(0); let inputs = signal(0); let changed = signal(-1);",
    );
    let (_, drag) = slider(&d)
        .gestures
        .iter()
        .find(|(g, _)| *g == rux_layout::Gesture::Drag)
        .cloned()
        .expect("a drag handler");
    for (x, phase) in [(60.0, "start"), (110.0, "move"), (110.0, "move"), (160.0, "move")] {
        d.apply_handler_with_event(&drag, None, &pointer(x, 220.0, Some(phase)));
    }
    assert_eq!(number(&mut d, "v"), 75.0);
    assert_eq!(number(&mut d, "inputs"), 3.0, "one per change, none for the still move");
    assert_eq!(number(&mut d, "changed"), -1.0, "not yet");
    d.apply_handler_with_event(&drag, None, &pointer(160.0, 220.0, Some("end")));
    assert_eq!(number(&mut d, "changed"), 75.0);
}

/// The fill and the rest share the track in the value's proportion, so the
/// thumb moves with the value and never overhangs an end.
#[test]
fn the_thumb_sits_where_the_value_is() {
    let thumb = |value: f64| {
        let d = doc(
            r#"<input type="slider" r-model="v" style="width: 220px" />"#,
            &format!("let v = signal({value});"),
        );
        let layout = laid_out(&d);
        layout
            .paints
            .iter()
            .find_map(|p| match p {
                rux_layout::Paint::Rect(r) if r.width == 20.0 && r.height == 20.0 => Some(r.x),
                _ => None,
            })
            .expect("a thumb")
    };
    assert_eq!(thumb(0.0), 0.0);
    assert_eq!(thumb(50.0), 100.0);
    assert_eq!(thumb(100.0), 200.0);
}

/// A disabled slider shows its value and takes no finger.
#[test]
fn a_disabled_slider_takes_no_finger() {
    let d = doc(r#"<input type="slider" r-model="v" disabled />"#, "let v = signal(3);");
    assert!(slider(&d).on_tap.is_none() && slider(&d).gestures.is_empty());
}

/// A date field shows `YYYY-MM-DD` and is announced as a date.
#[test]
fn a_date_field_is_its_own_kind() {
    let d = doc(
        r#"<input type="date" r-model="due" min="2026-01-01" max="2026-12-31" />"#,
        "let due = signal(\"2026-09-23\");",
    );
    assert!(!problems(&d).contains("level: Error"), "{}", problems(&d));
    let field = input(&d, "due");
    assert_eq!(field.kind, InputKind::Date);
    assert_eq!(field.access.role, rux_layout::AccessRole::DateInput);
    assert_eq!(field.field().min, Some((2026, 1, 1, 0, 0)));
    assert_eq!(field.field().max, Some((2026, 12, 31, 0, 0)));
    assert_eq!(shown(&d, "due"), "2026-09-23");
}

/// A `min` that is not a date is an error, not a picker that offers every
/// day there is.
#[test]
fn a_date_range_that_is_not_dates_is_an_error() {
    let d = doc(r#"<input type="date" r-model="due" min="yesterday" />"#, "let due = signal(\"\");");
    assert!(problems(&d).contains("is not a date written `YYYY-MM-DD`"), "{}", problems(&d));
}

/// A date and time, and a time of day, are their own kinds with their own
/// ranges (Urbandrop's UD-013).
#[test]
fn a_datetime_and_a_time_field_are_their_own_kinds() {
    let d = doc(
        r#"<input type="datetime-local" r-model="when" min="2026-11-24T08:00" max="2026-12-08T18:30" />"#,
        "let when = signal(\"2026-11-24T09:30\");",
    );
    assert!(!problems(&d).contains("level: Error"), "{}", problems(&d));
    let field = input(&d, "when");
    assert_eq!(field.kind, InputKind::DateTimeLocal);
    assert_eq!(field.access.role, rux_layout::AccessRole::DateInput);
    assert_eq!(field.field().min, Some((2026, 11, 24, 8, 0)));
    assert_eq!(field.field().max, Some((2026, 12, 8, 18, 30)));
    assert_eq!(shown(&d, "when"), "2026-11-24T09:30");

    let d = doc(r#"<input type="time" r-model="at" min="08:00" max="18:00" />"#, "let at = signal(\"09:30\");");
    assert!(!problems(&d).contains("level: Error"), "{}", problems(&d));
    let field = input(&d, "at");
    assert_eq!(field.kind, InputKind::Time);
    assert_eq!(field.field().min, Some((0, 0, 0, 8, 0)));
    assert_eq!(shown(&d, "at"), "09:30");
}

/// A range that is not in the field's own format is an error naming the
/// format, as a date's is.
#[test]
fn a_datetime_range_in_the_wrong_format_is_an_error() {
    let d = doc(r#"<input type="datetime-local" r-model="when" min="2026-11-24" />"#, "let when = signal(\"\");");
    assert!(problems(&d).contains("is not a date and time written `YYYY-MM-DDTHH:mm`"), "{}", problems(&d));
    let d = doc(r#"<input type="time" r-model="at" max="6pm" />"#, "let at = signal(\"\");");
    assert!(problems(&d).contains("is not a time written `HH:mm`"), "{}", problems(&d));
}

/// A slider's bad range is an error too, and a date's range is not read as
/// a slider's.
#[test]
fn a_slider_range_that_is_not_numbers_is_an_error() {
    let d = doc(r#"<input type="slider" r-model="v" max="loud" />"#, "let v = signal(0);");
    assert!(problems(&d).contains("`max=\"loud\"` is not a number"), "{}", problems(&d));
    let d = doc(r#"<input type="slider" r-model="v" min="5" max="5" />"#, "let v = signal(5);");
    assert!(problems(&d).contains("is not above `min`"), "{}", problems(&d));
    let d = doc(r#"<input type="slider" r-model="v" step="0" />"#, "let v = signal(5);");
    assert!(problems(&d).contains("`step=\"0\"` is not a number above zero"), "{}", problems(&d));
}

/// A slider's range may be data (Mava's MS-020): `:min`, `:max` and `:step`
/// are read when the slider is built and again when what they read changes,
/// so the handler a tap runs works on the current range.
#[test]
fn a_sliders_range_may_be_bound_and_is_read_again_when_it_changes() {
    let mut d = doc(
        r#"<input type="slider" r-model="v" :min="lo" :max="hi" :step="by" />"#,
        "let v = signal(0);\nlet lo = signal(10);\nlet hi = signal(20);\nlet by = signal(5);",
    );
    assert!(!problems(&d).contains("level: Error"), "{}", problems(&d));
    let tap = slider(&d).on_tap.clone().expect("a tap handler");
    d.apply_handler_with_event(&tap, None, &pointer(110.0, 220.0, None));
    assert_eq!(number(&mut d, "v"), 15.0, "the middle of 10 to 20");
    d.apply_handler("lo = 0; hi = 40;");
    let tap = slider(&d).on_tap.clone().expect("a tap handler");
    d.apply_handler_with_event(&tap, None, &pointer(110.0, 220.0, None));
    assert_eq!(number(&mut d, "v"), 20.0, "the middle of 0 to 40, in steps of 5");
    d.apply_handler("by = 0.5;");
    let tap = slider(&d).on_tap.clone().expect("a tap handler");
    d.apply_handler_with_event(&tap, None, &pointer(10.0 + 0.3 * 200.0, 220.0, None));
    assert_eq!(number(&mut d, "v"), 12.0, "0.3 of 0 to 40 in steps of one half");
}

/// A range that moves away from the value leaves the signal as it was (the
/// thumb is drawn at the end it is past); the next move of the thumb writes
/// a value inside the range.
#[test]
fn a_bound_range_that_leaves_the_value_out_leaves_the_value_alone() {
    let mut d = doc(
        r#"<input type="slider" r-model="v" :min="0" :max="hi" />"#,
        "let v = signal(80);\nlet hi = signal(100);",
    );
    assert_eq!(slider(&d).access.value.as_deref(), Some("80"));
    d.apply_handler("hi = 50;");
    assert_eq!(slider(&d).access.value.as_deref(), Some("80"), "the value is the signal's, not clamped behind its back");
    assert!(!problems(&d).contains("level: Error"), "{}", problems(&d));
}

/// Only a slider reads a bound range; on another input it would be thrown away.
#[test]
fn a_bound_range_on_another_input_is_refused() {
    let d = doc(r#"<input type="number" r-model="n" :max="hi" />"#, "let n = signal(1);\nlet hi = signal(9);");
    assert!(problems(&d).contains("reads a bound range"), "{}", problems(&d));
}

/// A slider inside `r-for` writes through the row's place (Mava's MS-021): a
/// tap and a drag worked on `it.v` where the handler once named `it`, which
/// does not exist when the handler runs.
#[test]
fn a_slider_in_a_row_writes_through_the_loop_variable() {
    let mut d = doc(
        r#"<view r-for="it in items" r-key="it.id"><input type="slider" min="0" max="1" step="any" r-model="it.v" :max="it.top" /></view>"#,
        "let items = signal([{ id: \"a\", v: 0.5, top: 1 }, { id: \"b\", v: 0.5, top: 10 }]);\n\
         let probe = signal(0.0);\n\
         fn first(): float { return items[0].v; }\n\
         fn second(): float { return items[1].v; }",
    );
    assert!(!problems(&d).contains("level: Error"), "{}", problems(&d));
    let tap = |d: &Document, row: usize| {
        let mut found = Vec::new();
        fn walk(n: &Node, out: &mut Vec<rux_layout::Handler>) {
            if n.access.role == rux_layout::AccessRole::Slider {
                out.push(n.on_tap.clone().expect("a tap handler"));
            }
            for c in &n.children {
                walk(c, out);
            }
        }
        walk(&d.root, &mut found);
        found[row].clone()
    };
    let (a, b) = (tap(&d, 0), tap(&d, 1));
    d.apply_handler_with_event(&a, None, &pointer(10.0 + 0.25 * 200.0, 220.0, None));
    d.apply_handler_with_event(&b, None, &pointer(10.0 + 0.5 * 200.0, 220.0, None));
    assert!(!problems(&d).contains("not defined"), "{}", problems(&d));
    assert_eq!(show_fn(&mut d, "first()"), 0.25);
    assert_eq!(show_fn(&mut d, "second()"), 5.0, "the second row's own range, 0 to 10");
}

fn show_fn(doc: &mut Document, call: &str) -> f64 {
    doc.apply_handler(&format!("probe = {call};"));
    number(doc, "probe")
}

/// MS-045: a slider inside a component, itself inside a component, writes the
/// component's own signal. The handler has to run in the owning instance, as
/// a text field's and a button's do.
#[test]
fn a_slider_in_a_nested_component_writes_that_components_signal() {
    let dir = std::env::temp_dir().join(format!("rux_ms045_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("components")).unwrap();
    let files = [
        (
            "components/slider_field.rux",
            "<template><view><input type=\"slider\" min=\"0\" max=\"10\" step=\"1\" r-model=\"pos\" /><text>pos {{ pos }}</text></view></template>\n<script>\nlet pos: float = signal(0);\n</script>",
        ),
        (
            "components/pane.rux",
            "<template><view><slider-field /></view></template>\n<script>\nuse components::slider_field;\n</script>",
        ),
        (
            "app.rux",
            "<template><screen><pane /></screen></template>\n<script>\nuse components::pane;\n</script>",
        ),
    ];
    for (rel, body) in files {
        std::fs::write(dir.join(rel), body).unwrap();
    }
    let mut d = Document::load(dir.join("app.rux")).expect("loads");
    let node = slider(&d).clone();
    assert!(node.instance.is_some(), "the slider node names its component instance");
    let tap = node.on_tap.clone().expect("a tap handler");
    d.apply_handler_with_event(&tap, node.instance.as_deref(), &pointer(110.0, 220.0, None));
    assert!(
        find(&d.root, &|n| n.text.as_ref().is_some_and(|t| t.text.trim() == "pos 5")).is_some(),
        "the component's own signal moved to 5",
    );
}

/// MS-044: custom properties a root `:style` sets at run time are not
/// reported undefined while that text is still empty, and a name the text
/// does not define is still reported once it holds some.
#[test]
fn a_root_style_that_will_set_custom_properties_is_not_warned_about() {
    let src = |vars: &str| {
        format!(
            "<template><screen :style=\"vars\"><view class=\"b\"><text class=\"t\">x</text></view></screen></template>\n\
             <style>.b {{ background: var(--brand); }} .t {{ color: var(--ink); }}</style>\n\
             <script>\nlet vars: string = signal(\"{vars}\");\n</script>"
        )
    };
    let empty = Document::from_source(&src("")).expect("loads");
    let text = problems(&empty);
    assert!(!text.contains("not defined") && !text.contains("not an image"), "{text}");
    let set = Document::from_source(&src("--brand: #1f6f4a;")).expect("loads");
    let text = problems(&set);
    assert!(text.contains("--ink") && !text.contains("--brand"), "{text}");
}

/// MS-043 follow-up: a positioned node whose containing block sits inside a
/// scroll container does not take taps below that container's edge, where a
/// later sibling pane is.
#[test]
fn a_positioned_node_in_a_scroller_does_not_take_taps_in_the_pane_below() {
    let d = doc(
        r#"<view style="display: flex; flex-direction: column; width: 400px; height: 700px">
             <view style="overflow: auto; height: 300px; width: 400px">
               <view style="position: relative; height: 1200px; width: 400px">
                 <view style="position: absolute; left: 0px; top: 100px; width: 200px; height: 800px" @tap="on_node = 1"></view>
               </view>
             </view>
             <view style="height: 400px; width: 400px" @tap="on_pane = 1"></view>
           </view>"#,
        "let on_node = signal(0); let on_pane = signal(0);",
    );
    let layout = laid_out(&d);
    let at = |y: f32| rux_layout::tap_at(&layout.hits, 50.0, y).and_then(|h| h.on_tap.clone());
    // Inside the scroller, at the node: the node.
    assert!(at(150.0).is_some_and(|t| t.src().contains("on_node")), "{:?}", at(150.0));
    // Below the scroller's edge (y = 300), where the pane is: the pane.
    assert!(at(500.0).is_some_and(|t| t.src().contains("on_pane")), "{:?}", at(500.0));
}

// Mava MS-043 follow-up: the same shape, the node carrying a `transform`
// (an identity one too). The clip outside it is in window coordinates.
#[test]
fn a_transformed_positioned_node_in_a_scroller_does_not_take_taps_in_the_pane_below() {
    let d = doc(
        r#"<view style="display: flex; flex-direction: column; width: 400px; height: 700px">
             <view style="overflow: auto; height: 300px; width: 400px">
               <view style="position: relative; height: 1200px; width: 400px">
                 <view style="position: absolute; left: 0px; top: 100px; width: 200px; height: 800px; transform: rotate(0deg) scale(1)" @tap="on_node = 1"><view style="width: 200px; height: 800px"></view></view>
               </view>
             </view>
             <view style="height: 400px; width: 400px" @tap="on_pane = 1"></view>
           </view>"#,
        "let on_node = signal(0); let on_pane = signal(0);",
    );
    let layout = laid_out(&d);
    let at = |y: f32| rux_layout::tap_at(&layout.hits, 50.0, y).and_then(|h| h.on_tap.clone());
    assert!(at(150.0).is_some_and(|t| t.src().contains("on_node")), "{:?}", at(150.0));
    assert!(at(500.0).is_some_and(|t| t.src().contains("on_pane")), "{:?}", at(500.0));
}

/// Mava L-056: `border-radius: var(--r)` is not called "not a length" while
/// the root `:style` that will set `--r` is still empty, and a variable that
/// is set to something that is not a length is still reported as one.
#[test]
fn a_radius_from_a_run_time_variable_is_not_reported_as_not_a_length() {
    let src = |vars: &str| {
        format!(
            "<template><screen :style=\"vars\"><view class=\"b\"><text>x</text></view></screen></template>\n\
             <style>.b {{ border-radius: var(--r); background: #f00; width: 40px; height: 40px; }}</style>\n\
             <script>\nlet vars: string = signal(\"{vars}\");\n</script>"
        )
    };
    let empty = Document::from_source(&src("")).expect("loads");
    let text = problems(&empty);
    assert!(!text.contains("not a length"), "{text}");
    // And once set, the radius is drawn.
    let set = Document::from_source(&src("--r: 12px;")).expect("loads");
    let layout = laid_out(&set);
    let drawn = layout.paints.iter().any(|p| matches!(p, rux_layout::Paint::Rect(r) if r.radius.iter().any(|c| *c == 12.0)));
    assert!(drawn, "{:?}", layout.paints);
}
