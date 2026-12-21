//! A whole screen's state passed to several components as one prop, as Mava
//! Studio passes its `view`: what one change to it costs. A timing, so
//! ignored by default:
//!
//! ```text
//! cargo test --release -p rux-runtime --test view_prop_cost -- --ignored --nocapture
//! ```

use std::time::Instant;

use rux_runtime::Document;

const APP: &str = r##"<template><screen>
  <pane :view="view" /><pane :view="view" /><pane :view="view" /><pane :view="view" /><pane :view="view" /><pane :view="view" />
</screen></template>
<script>
use pane;
fn make(sel) {
  let items = [];
  let i = 0;
  while i < 12 {
    items.push(#{ id: "n" + i, x: i * 10, y: i * 5, width: 80, height: 30, fill: "#336699", border: "#000000",
      radius: "4px", rotation: 0, zoom: 1, style: "opacity: 1; ", text: "Item " + i, fontSize: 14,
      textStyle: "font-weight: 400; ", kind: "shape", caption: "", src: "", selected: ("n" + i) == sel });
    i++;
  }
  let v = #{ items: items, selected: sel, pageWidth: 800, pageHeight: 600, pageTheme: "--mava-a: 1px; --mava-b: 2px; --mava-c: 3px;" };
  let k = 0;
  while k < 40 { v.set("field" + k, "value " + k); k++; }
  return v;
}
let view = signal(make("n0"));
let n = signal(0);
</script>"##;

const PANE: &str = r#"<template><view class="pane">
  <text>{{ view.selected }}</text>
  <view class="item" r-for="it in view.items" r-key="it.id" :class="{ selected: it.selected }"
    :style="`left: ${it.x}px; top: ${it.y}px; width: ${it.width}px; height: ${it.height}px; background: ${it.fill}; border-color: ${it.border}; border-radius: ${it.radius}; transform: rotate(${it.rotation}deg) scale(${it.zoom}); ${it.style}`">
    <text :style="`font-size: ${it.fontSize}px; ${it.textStyle}`">{{ it.text }}</text>
    <text r-if="it.caption != &quot;&quot;">{{ it.caption }}</text>
  </view>
</view></template>
<script>
prop view: any;
</script>"#;

fn load() -> Document {
    let dir = std::env::temp_dir().join(format!("rux_view_prop_cost_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.rux"), APP).unwrap();
    std::fs::write(dir.join("pane.rux"), PANE).unwrap();
    let d = Document::load(dir.join("app.rux"));
    let _ = std::fs::remove_dir_all(&dir);
    d.expect("loads")
}

/// Selecting the next item makes a new view, as Mava does after every
/// native call.
#[test]
#[ignore]
fn selecting_with_a_whole_view_prop() {
    let mut d = load();
    for _ in 0..5 {
        assert!(d.apply_handler("n++; view = make(\"n\" + (n % 12));"));
    }
    let runs = 30;
    let t = Instant::now();
    for _ in 0..runs {
        assert!(d.apply_handler("n++; view = make(\"n\" + (n % 12));"));
    }
    eprintln!("select with a whole view prop: {:.2} ms a change", t.elapsed().as_secs_f64() * 1e3 / runs as f64);
}
