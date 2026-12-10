//! `el.indexAt`, `el.rectsOf` and `el.caretAt` (Mava's MS-024, P2): where the
//! characters of a laid-out text are, read in a handler from the frame on
//! screen, through the shell's own text engine.

use rux_runtime::Document;

const PAGE: &str = r##"<template>
  <screen>
    <text id="plain" class="mono">hello world</text>
    <text id="wide" class="mono">héllo wörld</text>
    <text id="pad" class="mono pad">hello</text>
    <view id="wrap"><text id="wrapped" class="mono">aaa bbb ccc ddd eee</text></view>
    <text id="tab" class="mono pre">a	b</text>
    <view id="box"></view>
    <text>{{ report }}</text>
  </screen>
</template>

<style>
  .mono { font-family: monospace; font-size: 16px; }
  .pad { padding-left: 10px; }
  .pre { white-space: pre; tab-size: 4; }
  #wrap { width: 60px; }
</style>

<script>
  let report = signal("none");
  fn caret_then_back() {
    let t = query("#plain")[0];
    let c = t.caretAt(5);
    report = "" + t.indexAt(c.x + 0.5, c.y + 1) + " " + t.indexAt(5000, 2) + " " + t.indexAt(-30, 2);
  }
  fn characters_not_bytes() {
    let t = query("#wide")[0];
    report = "" + t.indexAt(5000, 2) + " " + t.rectsOf(0, 11).length;
  }
  fn padded() {
    let t = query("#pad")[0];
    report = "" + t.caretAt(0).x + " " + t.rectsOf(0, 5)[0].x + " " + t.indexAt(10.5, 2);
  }
  fn wrapped() {
    let t = query("#wrapped")[0];
    let rows = t.rectsOf(0, 19);
    report = "" + rows.length + " " + (rows[1].y > rows[0].y) + " " + (t.caretAt(19).y > t.caretAt(0).y)
      + " " + t.indexAt(1, rows[1].y + 2) + " " + t.indexAt(1, rows[2].y + 2);
  }
  fn tabbed() {
    let t = query("#tab")[0];
    let a = t.caretAt(1).x;
    let b = t.caretAt(2).x;
    report = "" + (b - a > 2 * a && b - a < 4 * a) + " " + t.indexAt(b + 0.5, 2) + " " + t.indexAt(a + 2, 2);
  }
  fn not_a_text() {
    let b = query("#box")[0];
    report = "" + b.indexAt(1, 1);
  }
</script>
"##;

fn laid_out() -> Document {
    let shared = rux_shell::new_text_engine();
    let mut doc = Document::from_source(PAGE).expect("load");
    let layout = rux_layout::LayoutState::new().lay_out_text(
        &doc.root,
        400.0,
        600.0,
        &[],
        &mut rux_paint::EngineMeasure(&mut shared.borrow_mut()),
    );
    doc.set_metrics(layout.metrics.clone());
    doc
}

fn said(doc: &Document) -> String {
    fn all(node: &rux_layout::Node, out: &mut Vec<String>) {
        out.extend(node.text.iter().map(|t| t.text.clone()));
        for c in &node.children {
            all(c, out);
        }
    }
    let mut out = Vec::new();
    all(&doc.root, &mut out);
    out.into_iter().find(|t| t != "hello world" && t != "héllo wörld" && t != "hello" && t != "a\tb" && !t.starts_with("aaa")).unwrap_or_default()
}

#[test]
fn a_caret_and_a_point_answer_each_other() {
    let mut doc = laid_out();
    assert!(doc.apply_handler("caret_then_back()"));
    // Back to 5 where the caret was; the end and past the start clamp.
    assert_eq!(said(&doc), "5 11 0");
}

#[test]
fn indexes_count_characters_not_bytes() {
    let mut doc = laid_out();
    assert!(doc.apply_handler("characters_not_bytes()"));
    assert_eq!(said(&doc), "11 1", "11 characters in 13 bytes, on one row");
}

#[test]
fn positions_are_from_the_elements_corner_and_so_include_its_padding() {
    let mut doc = laid_out();
    assert!(doc.apply_handler("padded()"));
    assert_eq!(said(&doc), "10 10 0");
}

#[test]
fn a_wrapped_text_has_a_rect_for_each_row_and_a_point_finds_its_row() {
    let mut doc = laid_out();
    assert!(doc.apply_handler("wrapped()"));
    let said = said(&doc);
    let parts: Vec<&str> = said.split(' ').collect();
    assert!(parts[0].parse::<usize>().unwrap() >= 2, "{said}");
    assert_eq!(&parts[1..3], ["true", "true"], "{said}");
    // The start of the second row is after the first row's words.
    assert!(parts[3].parse::<usize>().unwrap() >= 4, "{said}");
    assert!(parts[4].parse::<usize>().unwrap() > parts[3].parse::<usize>().unwrap(), "{said}");
}

#[test]
fn an_element_with_no_text_says_so() {
    let mut doc = laid_out();
    assert!(!doc.apply_handler("not_a_text()") || said(&doc) == "none");
    let d = doc.diagnostics();
    let all = format!("{:?}", d);
    assert!(all.contains("indexAt reads a text"), "{all}");
}

#[test]
fn a_tab_is_as_wide_as_the_text_draws_it() {
    let mut doc = laid_out();
    assert!(doc.apply_handler("tabbed()"));
    // The tab after one character runs to the stop at four cells, so it is
    // three cells wide, and a point inside it lands on the nearer side of it.
    assert_eq!(said(&doc), "true 2 1");
}
