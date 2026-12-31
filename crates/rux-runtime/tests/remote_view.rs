//! `<view r-remote>`: a document from an address, shown inside a page. These
//! drive the page's side with no network: what it asks the shell to fetch, and
//! what it does with the answer (`Document::remote_fetched`).

use rux_runtime::Document;

fn texts(node: &rux_layout::Node, out: &mut Vec<String>) {
    if let Some(t) = &node.text {
        out.push(t.text.clone());
    }
    for child in &node.children {
        texts(child, out);
    }
}

fn shown(doc: &Document) -> String {
    let mut out = Vec::new();
    texts(&doc.root, &mut out);
    out.join("|")
}

fn page(body: &str, script: &str) -> Document {
    let src = format!("<template><screen>{body}</screen></template>\n<script>\n{script}\n</script>");
    Document::from_source(&src).expect("loads")
}

const CARD: &str = r#"<template><view><text>card says {{ greeting }}</text></view></template>
<script>
let greeting = "hello";
</script>"#;

const VIEW: &str = r#"<view r-remote src="https://example.com/card.rux"><text>Loading</text></view>"#;

/// A view with an `@error` that writes what it was told into `why`, and a
/// line that shows it.
fn watched(attrs: &str) -> Document {
    page(
        &format!(
            r#"<view r-remote src="https://example.com/card.rux" {attrs} @error="why = event.kind + ':' + event.message"><text>Loading</text></view>
<text>[{{{{ why }}}}]</text>"#
        ),
        r#"let why = "";"#,
    )
}

#[test]
fn a_remote_view_asks_for_its_document_once_and_shows_its_children_meanwhile() {
    let mut doc = page(VIEW, "");
    assert!(shown(&doc).contains("Loading"), "{}", shown(&doc));
    let keys = doc.remote_keys();
    assert_eq!(keys.len(), 1, "{keys:?}");
    assert_eq!(doc.remote_state(&keys[0]), Some("waiting"));
    let asked = doc.take_remote_fetches();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].url, "https://example.com/card.rux");
    assert_eq!(asked[0].key, keys[0]);
    assert!(doc.take_remote_fetches().is_empty(), "it is asked for once");
    // A rebuild with the same address asks for nothing more.
    doc.rebuild();
    assert!(doc.take_remote_fetches().is_empty(), "{:?}", doc.remote_keys());
    assert_eq!(doc.remote_state(&keys[0]), Some("waiting"));
}

#[test]
fn the_document_that_comes_is_a_document_of_its_own() {
    let mut doc = page(VIEW, "");
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(CARD.to_string()));
    assert_eq!(doc.remote_state(&ask.key), Some("shown"));
    let child = doc.remote_document(&ask.key).expect("shown");
    assert!(shown(child).contains("card says hello"), "{}", shown(child));
    assert!(child.terms().is_some(), "it runs sandboxed");
}

#[test]
fn an_answer_to_an_older_asking_is_ignored() {
    let mut doc = page(VIEW, "");
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation + 7, Ok(CARD.to_string()));
    assert_eq!(doc.remote_state(&ask.key), Some("waiting"));
    doc.remote_fetched("no such view", ask.generation, Ok(CARD.to_string()));
    assert_eq!(doc.remote_state(&ask.key), Some("waiting"));
}

#[test]
fn a_failed_fetch_fails_the_nearest_boundary() {
    let mut doc = page(
        &format!(
            r#"<boundary>{VIEW}<fallback><text>failed: {{{{ error.kind }}}}: {{{{ error.message }}}}</text></fallback></boundary>"#
        ),
        "",
    );
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Err("could not reach example.com".to_string()));
    let s = shown(&doc);
    assert!(s.contains("failed: fetch: could not reach example.com"), "{s}");
    assert!(!s.contains("Loading"), "{s}");
    assert!(doc.remote_keys().is_empty(), "the view is not in the tree, so it is closed");
}

#[test]
fn without_a_boundary_error_runs_and_the_children_stay() {
    let mut doc = watched("");
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Err("too big".to_string()));
    let s = shown(&doc);
    assert!(s.contains("Loading") && s.contains("[fetch:too big]"), "{s}");
    assert_eq!(doc.remote_state(&ask.key), Some("failed"));
    assert_eq!(doc.remote_error(&ask.key), Some("too big"));
}

#[test]
fn a_document_that_does_not_load_is_a_failure_of_kind_load() {
    let mut doc = watched("");
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok("<template><view></template>".to_string()));
    assert!(shown(&doc).contains("[load:"), "{}", shown(&doc));
}

#[test]
fn a_grant_that_may_not_be_made_fails_before_anything_is_fetched() {
    let mut doc = watched(r#":sandbox='["nonsense"]'"#);
    assert!(doc.take_remote_fetches().is_empty());
    assert!(shown(&doc).contains("[grant:"), "{}", shown(&doc));
}

#[test]
fn an_address_that_is_not_https_fails_as_an_address() {
    let mut doc = page(
        r#"<view r-remote src="http://example.com/card.rux" @error="why = event.kind"><text>Loading</text></view>
<text>[{{ why }}]</text>"#,
        r#"let why = "";"#,
    );
    assert!(doc.take_remote_fetches().is_empty());
    assert!(shown(&doc).contains("[address]"), "{}", shown(&doc));
}

#[test]
fn the_fifth_document_shown_at_once_fails_with_kind_limit() {
    let views: String = (0..5)
        .map(|i| format!(r#"<view r-remote src="https://example.com/{i}.rux" @error="why = event.kind"><text>Loading</text></view>"#))
        .collect();
    let mut doc = page(&format!("{views}<text>[{{{{ why }}}}]</text>"), r#"let why = "";"#);
    let asked = doc.take_remote_fetches();
    assert_eq!(asked.len(), 5);
    for ask in &asked {
        doc.remote_fetched(&ask.key, ask.generation, Ok(CARD.to_string()));
    }
    let states: Vec<_> = doc.remote_keys().iter().map(|k| doc.remote_state(k).unwrap()).collect();
    assert_eq!(states.iter().filter(|s| **s == "shown").count(), 4, "{states:?}");
    assert!(shown(&doc).contains("[limit]"), "{}", shown(&doc));
}

#[test]
fn props_are_handed_to_the_documents_that_declare_them_and_checked() {
    let card = r#"<template><view><text>{{ city }}</text></view></template>
<script>
prop city: string;
</script>"#;
    let mut doc = page(
        r#"<view r-remote src="https://example.com/card.rux" :props="{ city: place }" @error="why = event.kind"><text>Loading</text></view>
<text>[{{ why }}]</text>"#,
        "let place = \"Lagos\";\nlet why = \"\";",
    );
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(card.to_string()));
    assert_eq!(doc.remote_state(&ask.key), Some("shown"), "{}", shown(&doc));
    assert!(shown(doc.remote_document(&ask.key).unwrap()).contains("Lagos"));

    // A name the document does not declare is a document that did not load.
    let mut doc = watched(r#":props='{ town: "x" }'"#);
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(card.to_string()));
    assert!(shown(&doc).contains("[load:"), "{}", shown(&doc));
}

#[test]
fn a_view_that_leaves_the_tree_is_closed_and_its_place_is_free() {
    let mut doc = page(&format!(r#"<view r-if="on">{VIEW}</view>"#), "let on = true;");
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(CARD.to_string()));
    assert_eq!(doc.remote_state(&ask.key), Some("shown"));
    doc.apply_handler_in("on = false", None);
    assert!(doc.remote_keys().is_empty(), "{:?}", doc.remote_keys());
    doc.apply_handler_in("on = true", None);
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(CARD.to_string()));
    assert_eq!(doc.remote_state(&ask.key), Some("shown"));
}

// ---- the graft and the routing (step 3) ----

const TAPPER: &str = r#"<template><view><view class="b" @tap='greeting = "tapped"'><text>{{ greeting }}</text></view></view></template>
<script>
let greeting = "hello";
</script>"#;

/// A page with a view, which a card was fetched into, and a signal of the
/// same name the card has.
fn with_card(card: &str, attrs: &str) -> (Document, String) {
    let mut doc = page(
        &format!(r#"<view r-remote src="https://example.com/card.rux" {attrs}><text>Loading</text></view><text>page says {{{{ greeting }}}}</text>"#),
        r#"let greeting = "page";"#,
    );
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(card.to_string()));
    assert_eq!(doc.remote_state(&ask.key), Some("shown"), "{}", shown(&doc));
    (doc, ask.key)
}

fn first_tap(node: &rux_layout::Node) -> Option<(rux_layout::Handler, Option<String>)> {
    if let Some(h) = &node.on_tap {
        return Some((h.clone(), node.instance.clone()));
    }
    node.children.iter().find_map(first_tap)
}

#[test]
fn the_document_that_comes_is_drawn_in_the_view_in_place_of_its_children() {
    let (doc, _) = with_card(CARD, "");
    let s = shown(&doc);
    assert!(s.contains("card says hello"), "{s}");
    assert!(!s.contains("Loading"), "{s}");
    assert!(s.contains("page says page"), "the page's own is still there: {s}");
}

#[test]
fn a_tap_in_the_view_runs_the_documents_handler_not_the_pages_of_the_same_name() {
    let (mut doc, key) = with_card(TAPPER, "");
    let (handler, instance) = first_tap(&doc.root).expect("the card has a tap");
    assert!(handler.src().starts_with('\u{1}'), "its handler is not the page's to run: {handler:?}");
    assert!(doc.apply_handler_in(&handler, instance.as_deref()));
    let s = shown(&doc);
    assert!(s.contains("tapped") && s.contains("page says page"), "{s}");
    assert_eq!(doc.remote_state(&key), Some("shown"));
}

#[test]
fn a_handler_of_a_view_that_has_gone_runs_nothing() {
    let mut doc = page(
        &format!(r#"<view r-if="on">{VIEW}</view><text>[{{{{ greeting }}}}]</text>"#),
        "let on = true;\nlet greeting = \"page\";",
    );
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(TAPPER.to_string()));
    let (handler, instance) = first_tap(&doc.root).expect("the card has a tap");
    doc.apply_handler_in("on = false", None);
    assert!(doc.remote_keys().is_empty());
    assert!(!doc.apply_handler_in(&handler, instance.as_deref()));
    // And the page's own `greeting` was not written by the document's handler.
    assert!(shown(&doc).contains("[page]"), "{}", shown(&doc));
}

#[test]
fn the_document_cannot_read_what_the_page_holds() {
    let card = r#"<template><view><text>[{{ secret }}]</text></view></template>"#;
    let mut doc = page(&format!("{VIEW}"), r#"let secret = "the page's";"#);
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(card.to_string()));
    assert!(!shown(&doc).contains("the page's"), "{}", shown(&doc));
}

#[test]
fn a_field_in_the_view_edits_the_document_and_not_the_page() {
    let card = r#"<template><view><input r-model="name" /></view></template>
<script>
let name = "child";
</script>"#;
    let mut doc = page(
        &format!(r#"{VIEW}<text>[{{{{ name }}}}]</text>"#),
        r#"let name = "page";"#,
    );
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(card.to_string()));
    fn input(node: &rux_layout::Node) -> Option<(String, Option<String>)> {
        if let Some(m) = &node.model {
            return Some((m.clone(), node.instance.clone()));
        }
        node.children.iter().find_map(input)
    }
    let (model, instance) = input(&doc.root).expect("the card has a field");
    assert_eq!(doc.value_in(&model, None, instance.as_deref()), "child");
    doc.apply_edit_in(&model, None, instance.as_deref(), "typed");
    assert_eq!(doc.value_in(&model, None, instance.as_deref()), "typed");
    assert!(shown(&doc).contains("[page]"), "{}", shown(&doc));
}

#[test]
fn what_the_document_emits_runs_the_listener_the_page_wrote_and_nothing_else() {
    let card = r#"<template><view><view @tap='emit("done", 7)'><text>go</text></view><view class="n" @press='emit("other", 1)'><text>x</text></view></view></template>"#;
    let mut doc = page(
        &format!(r#"<view r-remote src="https://example.com/card.rux" @done="got = event"><text>Loading</text></view><text>[{{{{ got }}}}]</text>"#),
        "let got = signal(0);",
    );
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(card.to_string()));
    let (handler, instance) = first_tap(&doc.root).expect("a tap");
    assert!(doc.apply_handler_in(&handler, instance.as_deref()));
    assert!(shown(&doc).contains("[7]"), "{}", shown(&doc));
}

#[test]
fn an_image_the_documents_terms_do_not_allow_is_not_left_in_the_tree() {
    fn images(node: &rux_layout::Node, n: &mut usize) {
        *n += node.image.is_some() as usize;
        for c in &node.children {
            images(c, n);
        }
    }
    let card = r#"<template><view><image src="https://cdn.example.com/a.png" /></view></template>"#;
    let (doc, _) = with_card(card, "");
    let mut n = 0;
    images(&doc.root, &mut n);
    assert_eq!(n, 0, "no `images` grant, no picture");
    let (doc, _) = with_card(card, r#":sandbox='["images@cdn.example.com"]'"#);
    let mut n = 0;
    images(&doc.root, &mut n);
    assert_eq!(n, 1, "granted for that host");
}

#[test]
fn everything_a_grafted_node_can_run_is_the_documents_text_behind_a_tag() {
    let card = r#"<template><view @tap="m_tap = 1" @key="m_key = 1" @press="m_press = 1" @scroll="m_scroll = 1" @scrollend="m_end = 1">
<input r-model="name" @input="m_input = 1" @change="m_change = 1" @focus="m_focus = 1" @blur="m_blur = 1" @select="m_select = 1" />
<view role="form" @submit="m_submit = 1" @invalid="m_invalid = 1"><input r-model="name" name="n" /></view>
<image src="https://cdn.example.com/a.png" @load="m_load = 1" @error="m_err = 1" />
</view></template>
<script>
let name = "x";
let m_tap = 0;
</script>"#;
    let (doc, _) = with_card(card, r#":sandbox='["images@cdn.example.com"]'"#);
    let dbg = format!("{:?}", doc.root);
    for marker in [
        "m_tap = 1", "m_key = 1", "m_press = 1", "m_scroll = 1", "m_end = 1", "m_input = 1", "m_change = 1",
        "m_focus = 1", "m_blur = 1", "m_select = 1", "m_submit = 1", "m_invalid = 1", "m_load = 1", "m_err = 1",
    ] {
        let at: Vec<_> = dbg.match_indices(marker).map(|(i, _)| i).collect();
        assert!(!at.is_empty(), "{marker} is not in the tree at all");
        for i in at {
            assert!(dbg[..i].ends_with("\\u{1}"), "{marker} is there with no tag before it");
        }
    }
}

#[test]
fn a_rebuild_of_the_page_keeps_the_document_and_what_it_holds() {
    let mut doc = page(
        &format!(r#"{VIEW}<text>{{{{ n }}}}</text>"#),
        "let n = 0;",
    );
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(TAPPER.to_string()));
    let (handler, instance) = first_tap(&doc.root).unwrap();
    doc.apply_handler_in(&handler, instance.as_deref());
    doc.apply_handler_in("n = n + 1", None);
    doc.rebuild();
    assert!(doc.take_remote_fetches().is_empty());
    let s = shown(&doc);
    assert!(s.contains("tapped"), "it kept what it held: {s}");
}

#[test]
fn a_timer_the_document_started_runs_when_the_page_is_stepped() {
    let card = r#"<template><view><text>n={{ n }}</text></view></template>
<script>
let n = signal(0);
mounted { setInterval(10) { n += 1; } }
</script>"#;
    let (mut doc, _) = with_card(card, "");
    assert_eq!(doc.timer_deadline(0.0), Some(10.0));
    assert!(doc.fire_timers(10.0));
    assert!(shown(&doc).contains("n=1"), "{}", shown(&doc));
}

fn path_of(node: &rux_layout::Node, at: &mut Vec<usize>, found: &dyn Fn(&rux_layout::Node) -> bool) -> Option<Vec<usize>> {
    if found(node) {
        return Some(at.clone());
    }
    for (i, c) in node.children.iter().enumerate() {
        at.push(i);
        if let Some(p) = path_of(c, at, found) {
            return Some(p);
        }
        at.pop();
    }
    None
}

#[test]
fn focus_and_the_pointer_reach_the_document_in_its_own_paths_and_instances() {
    let card = r#"<template><view><view class="b" @tap="n = 1"><text>b</text></view><input r-model="name" /></view></template>
<script>
let n = 0;
let name = "x";
</script>"#;
    let (mut doc, key) = with_card(card, "");
    // The pointer is over the tap box, at the page's path to it.
    let at = path_of(&doc.root, &mut Vec::new(), &|n| n.on_tap.is_some()).expect("a tap box");
    let mut next = doc.interaction().clone();
    next.hovered = Some(at.clone());
    doc.set_interaction(next);
    let theirs = doc.remote_document(&key).unwrap().interaction().hovered.clone().expect("the document is told");
    assert!(at.ends_with(&theirs) && theirs.len() < at.len(), "{at:?} is under the box, {theirs:?} is its own");
    // A field's focus is the document's, with its own instance.
    let input = path_of(&doc.root, &mut Vec::new(), &|n| n.model.is_some()).expect("a field");
    let node = input.iter().fold(&*doc.root, |n, i| &n.children[*i]);
    let focus = rux_runtime::Focus::at_row_in(node.model.clone().unwrap(), None, node.instance.clone(), 1);
    doc.set_focus(Some(focus));
    let theirs = doc.remote_document(&key).unwrap().focus().cloned().expect("the document holds the caret");
    assert_eq!(theirs.instance, None, "its own page level");
    doc.set_focus(None);
    assert!(doc.remote_document(&key).unwrap().focus().is_none());
}

#[test]
fn an_event_the_page_does_not_listen_for_is_dropped() {
    let card = r#"<template><view @tap='emit("other", 1)'><text>x</text></view></template>"#;
    let mut doc = page(
        &format!(r#"<view r-remote src="https://example.com/card.rux" @done="got = event"><text>Loading</text></view><text>[{{{{ got }}}}]</text>"#),
        "let got = signal(0);",
    );
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(card.to_string()));
    let (handler, instance) = first_tap(&doc.root).expect("a tap");
    doc.apply_handler_in(&handler, instance.as_deref());
    assert!(shown(&doc).contains("[0]"), "{}", shown(&doc));
}

/// What one shown document costs, to settle `MAX_REMOTE_VIEWS`. Run with
/// `cargo test -p rux-runtime --test remote_view --release -- --ignored --nocapture`
/// on Windows; it prints the working set before and after holding 100 of them.
#[test]
#[ignore]
fn measure_what_a_shown_document_holds() {
    fn working_set() -> u64 {
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &format!("(Get-Process -Id {}).WorkingSet64", std::process::id())])
            .output()
            .expect("powershell");
        String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0)
    }
    let before = working_set();
    let held: Vec<Document> = (0..100)
        .map(|_| Document::from_source_sandboxed(TAPPER, rux_runtime::Sandbox::new()).expect("loads"))
        .collect();
    let after = working_set();
    println!("100 documents: {} KiB each", (after.saturating_sub(before)) / 100 / 1024);
    drop(held);
}

fn taps(node: &rux_layout::Node, out: &mut Vec<(rux_layout::Handler, Option<String>)>) {
    if let Some(h) = &node.on_tap {
        out.push((h.clone(), node.instance.clone()));
    }
    for c in &node.children {
        taps(c, out);
    }
}

fn measure_text(tc: &rux_layout::TextContent, max: Option<f32>) -> (f32, f32) {
    let w = tc.text.chars().count() as f32 * 7.0;
    let cap = max.unwrap_or(f32::INFINITY);
    (w.min(cap), (w / cap).ceil().max(1.0) * 18.0)
}

#[test]
fn a_scroller_in_the_document_is_read_and_moved_in_the_pages_terms() {
    let card = r#"<template><view>
  <view class="r" @tap="read()"><text>read</text></view>
  <view class="g" @tap="go()"><text>go</text></view>
  <view class="list"><view class="row"><text>one</text></view><view class="row"><text>two</text></view><view class="row"><text>three</text></view><view class="row"><text>four</text></view></view>
  <text>{{ report }}</text>
</view></template>
<style>.list { max-height: 50px; overflow-y: auto; } .row { height: 30px; }</style>
<script>
let report = signal("none");
fn read() {
  let list = query(".list")[0];
  report = "top " + list.scrollTop + " of " + list.scrollHeight + " in " + list.clientHeight;
}
fn go() { query(".list")[0].scrollTo(0, 40); }
</script>"#;
    let (mut doc, _) = with_card(card, "");
    let mut m = measure_text;
    let layout = rux_layout::layout(&doc.root, 400.0, 600.0, &mut m);
    assert_eq!(layout.scrolls.len(), 1, "the page's layout finds the document's scroller");
    let r = &layout.scrolls[0];
    doc.set_metrics(layout.metrics.clone());
    doc.set_scroll_regions(vec![rux_runtime::ScrollSnapshot {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        left: 0.0,
        top: 30.0,
        content_width: r.content_width,
        content_height: r.content_height,
    }]);
    let mut all = Vec::new();
    taps(&doc.root, &mut all);
    assert!(doc.apply_handler_in(&all[0].0, all[0].1.as_deref()));
    assert!(shown(&doc).contains("top 30 of 120 in 50"), "{}", shown(&doc));
    assert!(doc.apply_handler_in(&all[1].0, all[1].1.as_deref()));
    let asked = doc.take_scrolls();
    assert_eq!(asked.len(), 1, "{asked:?}");
    // The request names the scroller in the page's tree, where the shell finds it.
    let scroller = layout.scrolls[0].path.clone();
    assert_eq!(asked[0].path, scroller.to_vec(), "{:?} vs {:?}", asked[0].path, scroller);
    assert_eq!((asked[0].x, asked[0].y), (0.0, 40.0));
}

fn width_around(node: &rux_layout::Node, word: &str) -> Option<String> {
    if node.children.iter().any(|c| c.text.as_ref().is_some_and(|t| t.text == word)) {
        return Some(format!("{:?}", node.style.width));
    }
    node.children.iter().find_map(|c| width_around(c, word))
}

#[test]
fn a_document_in_a_view_answers_its_media_queries_at_the_size_of_the_view() {
    let card = r#"<template><view class="box"><text>card</text></view></template>
<style>.box { width: 10px; } @media (max-width: 400px) { .box { width: 20px; } }</style>"#;
    // The window is wide; the view is narrow.
    let (mut doc, _) = with_card(card, r#"style="width: 300px; height: 100px""#);
    doc.set_viewport(rux_style::Viewport { width: 1000.0, height: 800.0 });
    let before = width_around(&doc.root, "card").expect("the card is drawn");
    let mut m = measure_text;
    let layout = rux_layout::layout(&doc.root, 1000.0, 800.0, &mut m);
    doc.set_metrics(layout.metrics.clone());
    let after = width_around(&doc.root, "card").expect("the card is still drawn");
    assert_ne!(before, after, "the document saw the view's 300px, not the window's 1000px");
    assert!(after.contains("20"), "{after}");
}

fn dnd_of(node: &rux_layout::Node, found: &mut Vec<rux_layout::Dnd>) {
    if let Some(d) = node.style.rare.as_ref().and_then(|r| r.dnd.as_ref()) {
        found.push((**d).clone());
    }
    for c in &node.children {
        dnd_of(c, found);
    }
}

const DRAGGY: &str = r#"<template><view>
  <view class="src" drag-data="7" drag-group="photos" @dragstart='seen = "start " + event.group + " " + event.data' ><text>drag me</text></view>
  <view class="dst" drop-group="photos" @drop='seen = "drop"' ><text>{{ seen }}</text></view>
</view></template>
<script>
let seen = signal("none");
fn steal() { stolen = "yes"; }
</script>"#;

#[test]
fn a_drag_inside_the_document_runs_its_handlers_with_its_data_and_its_own_group() {
    let (mut doc, _) = with_card(DRAGGY, "");
    let mut found = Vec::new();
    dnd_of(&doc.root, &mut found);
    let source = found.iter().find(|d| d.data.is_some()).expect("the source is kept");
    // Its data, evaluated where it came from.
    let data = doc.eval_literal(source.data.as_deref().unwrap()).expect("the document's own value");
    assert!(format!("{data:?}").contains('7'), "{data:?}");
    // The handler runs in the document, and the group it hears is its own.
    let start = source.handler(rux_layout::DragEvent::Start).expect("start").clone();
    let event = rux_reactive::Value::map(vec![
        ("group".to_string(), rux_reactive::Value::Text(source.group.clone().unwrap())),
        ("data".to_string(), data),
    ].into_iter().collect());
    let all: Vec<_> = {
        let mut taps = Vec::new();
        fn walk(n: &rux_layout::Node, out: &mut Vec<(String, Option<String>)>) {
            if n.style.rare.as_ref().is_some_and(|r| r.dnd.as_ref().is_some_and(|d| d.data.is_some())) {
                out.push((String::new(), n.instance.clone()));
            }
            n.children.iter().for_each(|c| walk(c, out));
        }
        walk(&doc.root, &mut taps);
        taps
    };
    doc.apply_handler_with_event(&start, all[0].1.as_deref(), &event);
    assert!(shown(&doc).contains("start photos 7"), "{}", shown(&doc));
}

#[test]
fn a_pages_source_never_drops_on_a_documents_target_and_the_other_way_round() {
    let (doc, _) = with_card(DRAGGY, "");
    let mut found = Vec::new();
    dnd_of(&doc.root, &mut found);
    let source = found.iter().find(|d| d.data.is_some()).unwrap();
    let target = found.iter().find(|d| d.data.is_none()).unwrap();
    // The page's own group is written "photos"; the document's is not.
    assert_ne!(source.group.as_deref(), Some("photos"));
    assert_ne!(target.accepts.as_deref(), Some("photos"));
    assert_eq!(source.group, target.accepts, "inside the document they still match");
}

#[test]
fn a_documents_drag_data_never_runs_in_the_page() {
    let card = r#"<template><view><view :drag-data="steal()" @dragstart="x = 1"><text>go</text></view></view></template>
<script>
let x = 0;
fn steal() { return 1; }
</script>"#;
    let src = format!(
        "<template><screen>{VIEW}<text>{{{{ stolen }}}}</text></screen></template>
<script>
let stolen = 0;
fn steal() {{ stolen = 1; return 2; }}
</script>"
    );
    let mut doc = Document::from_source(&src).expect("loads");
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(card.to_string()));
    let mut found = Vec::new();
    dnd_of(&doc.root, &mut found);
    let literal = found[0].data.clone().expect("data");
    let value = doc.eval_literal(&literal);
    assert_eq!(format!("{value:?}"), "Some(Number(1.0))", "the document's own steal ran");
    assert!(shown(&doc).contains('0') && !shown(&doc).contains('1'), "the page's was not: {}", shown(&doc));
}

fn media_of(node: &rux_layout::Node, out: &mut Vec<rux_layout::Media>) {
    if let Some(m) = node.field.as_ref().and_then(|f| f.media.as_ref()) {
        out.push((**m).clone());
    }
    for c in &node.children {
        media_of(c, out);
    }
}

#[test]
fn a_sound_stays_only_where_its_address_was_granted_and_is_never_the_pages() {
    let card = r#"<template><view><audio controls src="https://cdn.example.com/a.mp3" /><audio src="assets/local.mp3" /><audio src="https://other.example.org/b.mp3" /></view></template>"#;
    let (doc, _) = with_card(card, "");
    let mut found = Vec::new();
    media_of(&doc.root, &mut found);
    assert!(found.is_empty(), "no `media` grant, no sound: {found:?}");
    let (doc, _) = with_card(card, r#":sandbox='["media@cdn.example.com"]'"#);
    let mut found = Vec::new();
    media_of(&doc.root, &mut found);
    assert_eq!(found.len(), 1, "only the granted host: {found:?}");
    assert_eq!(found[0].src, "https://cdn.example.com/a.mp3");
    assert!(found[0].key.starts_with("remote-"), "keyed apart from the page's: {}", found[0].key);
    // A relative one is on the document's own host, which then has to be granted.
    let rel = r#"<template><view><audio src="sounds/a.mp3" /></view></template>"#;
    let (doc, _) = with_card(rel, r#":sandbox='["media@example.com"]'"#);
    let mut found = Vec::new();
    media_of(&doc.root, &mut found);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].src, "https://example.com/sounds/a.mp3");
}

#[test]
fn a_play_from_the_documents_script_reaches_its_own_sound() {
    let card = r#"<template><view><audio src="https://example.com/a.mp3" /><view @tap="go()"><text>play</text></view></view></template>
<script>
fn go() { query("audio")[0].play(); }
</script>"#;
    let (mut doc, _) = with_card(card, r#":sandbox='["media"]'"#);
    let mut found = Vec::new();
    media_of(&doc.root, &mut found);
    let key = found[0].key.clone();
    let mut all = Vec::new();
    taps(&doc.root, &mut all);
    assert!(doc.apply_handler_in(&all[0].0, all[0].1.as_deref()));
    assert_eq!(doc.take_media_requests(), [(key, rux_script::MediaAsk::Play)]);
}

#[test]
fn a_document_has_room_for_four_sounds() {
    let card = r#"<template><view><audio src="https://example.com/1.mp3" /><audio src="https://example.com/2.mp3" /><audio src="https://example.com/3.mp3" /><audio src="https://example.com/4.mp3" /><audio src="https://example.com/5.mp3" /></view></template>"#;
    let (doc, _) = with_card(card, r#":sandbox='["media"]'"#);
    let mut found = Vec::new();
    media_of(&doc.root, &mut found);
    assert_eq!(found.len(), 4);
}

#[test]
fn props_the_page_changes_reach_the_document_under_the_same_checks() {
    let card = r#"<template><view><text>{{ city }}</text></view></template>
<script>
prop city: string;
</script>"#;
    let mut doc = page(
        r#"<view r-remote src="https://example.com/card.rux" :props="{ city: place }"><text>Loading</text></view>"#,
        "let place = signal(\"Lagos\");",
    );
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched(&ask.key, ask.generation, Ok(card.to_string()));
    assert!(shown(&doc).contains("Lagos"), "{}", shown(&doc));
    doc.apply_handler_in("place = \"Accra\"", None);
    assert!(shown(&doc).contains("Accra") && !shown(&doc).contains("Lagos"), "{}", shown(&doc));
    assert!(doc.take_remote_fetches().is_empty(), "a new value is not a new fetch");
    // A value of the wrong type is refused and the document keeps what it had.
    doc.apply_handler_in("place = 7", None);
    assert!(shown(&doc).contains("Accra"), "{}", shown(&doc));
}
