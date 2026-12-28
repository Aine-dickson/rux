//! The rarely set text properties as the engine shapes them: `text-indent`
//! and `text-transform`.

use rux_layout::{TextLook, TextTransform};
use rux_text::{TextEngine, TextStyle, Wrap};

fn style(look: Option<&TextLook>) -> TextStyle<'_> {
    TextStyle { look, ..TextStyle::new(16.0, 400, Wrap::Normal) }
}

/// The first line starts `text-indent` further in, so a line that does not
/// wrap is that much wider; a percentage is of the width it is set in.
#[test]
fn an_indent_moves_the_first_line_in() {
    let mut te = TextEngine::new();
    let plain = te.measure("indented", &style(None), None).0;
    let look = TextLook { indent: 40.0, ..Default::default() };
    let indented = te.measure("indented", &style(Some(&look)), None).0;
    assert!((indented - plain - 40.0).abs() < 1.0, "{plain} then {indented}");
    let pct = TextLook { indent_pct: Some(10.0), ..Default::default() };
    let w = te.measure("indented", &style(Some(&pct)), Some(400.0)).0;
    assert!((w - plain - 40.0).abs() < 1.0, "10% of 400 is 40: {w}");
}

/// `hanging` indents every line but the first: one line is not moved.
#[test]
fn a_hanging_indent_leaves_one_line_alone() {
    let mut te = TextEngine::new();
    let plain = te.measure("one line", &style(None), None).0;
    let look = TextLook { indent: 40.0, indent_hanging: true, ..Default::default() };
    let hung = te.measure("one line", &style(Some(&look)), None).0;
    assert!((hung - plain).abs() < 1.0, "{plain} then {hung}");
}

/// Capitals are wider than small letters, so an uppercased word measures
/// wider: the transform reaches the shaping, not only the drawing.
#[test]
fn a_transform_is_shaped() {
    let mut te = TextEngine::new();
    let lower = te.measure("rux", &style(None), None).0;
    let look = TextLook { transform: TextTransform::Uppercase, ..Default::default() };
    let upper = te.measure("rux", &style(Some(&look)), None).0;
    assert!(upper > lower, "{lower} then {upper}");
    assert_eq!(upper, te.measure("RUX", &style(None), None).0);
}

/// `tab-size`: a tab runs to the next multiple of that many spaces from the
/// start of the line, 8 with none written as in CSS, or of the length given;
/// and the text keeps its tab, so a caret's index is still the one it was.
#[test]
fn a_tab_is_tab_size_wide() {
    let mut te = TextEngine::new();
    let w = |te: &mut TextEngine, text: &str, look: Option<&TextLook>| te.measure(text, &style(look), None).0;
    let four = TextLook { tab_size: Some(rux_layout::TabSize::Spaces(4.0)), ..Default::default() };
    let px = TextLook { tab_size: Some(rux_layout::TabSize::Px(40.0)), ..Default::default() };
    let near = |a: f32, b: f32| (a - b).abs() <= 2.0;
    // A tab runs to the next stop, so what follows it stands at the same place
    // whatever came before. Stops are in spaces of the font, which is not a
    // letter's width.
    let xx = w(&mut te, "xx", None);
    let (s4, s8) = (w(&mut te, "x    x", None) - xx, w(&mut te, "x        x", None) - xx);
    let b = w(&mut te, "b", None);
    assert!(near(w(&mut te, "a\tb", Some(&four)), s4 + b), "to the stop at 4");
    assert!(near(w(&mut te, "m\tb", Some(&four)), s4 + b), "a wider letter, the same stop");
    // How wide letters are against a space is the font's, so a text past the
    // first stop is one measured to be so.
    let past = "b".repeat(3);
    let pw = w(&mut te, &past, None);
    assert!(pw > s4 && pw < s8, "{pw} between {s4} and {s8}");
    assert!(near(w(&mut te, &format!("{past}\tb"), Some(&four)), s8 + b), "past the first stop, the next");
    assert!(near(w(&mut te, "a\tb", None), s8 + b), "8 by default");
    assert!(near(w(&mut te, "x\tb", Some(&px)), 40.0 + b), "a length");
    assert!(near(w(&mut te, "a\tb\tc", Some(&four)), s8 + w(&mut te, "c", None)), "two tabs");
    // Past the first stop the next one is taken: a line longer than a tab is
    // not stretched to the same width.
    let long = w(&mut te, "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx", None);
    assert!(w(&mut te, "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\tb", Some(&four)) > long + b, "a tab after a long run still has width");
}
