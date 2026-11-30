//! A document shown in a `<view r-remote>` that is more than one file: what it
//! imports comes from beside it, and nothing it names is read from the app.

use rux_runtime::bundle::{Bundle, ENTRY};
use rux_runtime::Document;

const URL: &str = "https://example.com/apps/card.rux";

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

fn page() -> Document {
    let src = r#"<template><screen><view r-remote src="https://example.com/apps/card.rux" @error="why = event.kind + ':' + event.message"><text>Loading</text></view><text>[{{ why }}]</text></screen></template>
<script>
let why = "";
</script>"#;
    Document::from_source(src).expect("loads")
}

fn show(bundle: Bundle) -> Document {
    let mut doc = page();
    let ask = doc.take_remote_fetches().remove(0);
    doc.remote_fetched_bundle(&ask.key, ask.generation, Ok(bundle));
    doc
}

fn bundle(files: &[(&str, &str)]) -> Bundle {
    let mut b = Bundle { url: URL.to_string(), ..Default::default() };
    for (path, text) in files {
        b.files.insert(path.to_string(), text.to_string());
    }
    b
}

const MAIN: &str = r#"<template><view><card /></view></template>
<script>
use components::card;
</script>"#;

const CARD: &str = r#"<template><view><text>card from beside</text></view></template>"#;

#[test]
fn a_view_document_uses_a_component_beside_it() {
    let doc = show(bundle(&[(ENTRY, MAIN), ("components/card.rux", CARD)]));
    assert!(shown(&doc).contains("card from beside"), "{}", shown(&doc));
}

#[test]
fn a_component_that_was_not_there_fails_the_view_and_says_which() {
    let doc = show(bundle(&[(ENTRY, MAIN)]));
    let s = shown(&doc);
    assert!(s.contains("[load:") && s.contains("card.rux"), "{s}");
}

#[test]
fn a_component_in_a_folder_finds_its_own_from_the_entrys_folder() {
    let main = r#"<template><view><home /></view></template>
<script>
use pages::home;
</script>"#;
    let home = r#"<template><view><card /></view></template>
<script>
use components::card;
</script>"#;
    let doc = show(bundle(&[(ENTRY, main), ("pages/home.rux", home), ("components/card.rux", CARD)]));
    assert!(shown(&doc).contains("card from beside"), "{}", shown(&doc));
}

#[test]
fn a_relative_image_is_the_documents_own_address_and_never_the_apps_folder() {
    fn srcs(node: &rux_layout::Node, out: &mut Vec<String>) {
        if let Some(i) = &node.image {
            out.push(i.src.clone());
        }
        for c in &node.children {
            srcs(c, out);
        }
    }
    let main = r#"<template><view><image src="assets/logo.png" /><image src="https://other.example.org/x.png" /></view></template>"#;
    let doc = show(bundle(&[(ENTRY, main)]));
    let mut found = Vec::new();
    srcs(&doc.root, &mut found);
    assert_eq!(found, vec!["https://example.com/apps/assets/logo.png".to_string()], "the same host needs no grant, another does");
}

#[test]
fn a_documents_own_files_are_the_providers_only_while_it_runs() {
    let doc = show(bundle(&[(ENTRY, MAIN), ("components/card.rux", CARD)]));
    let now = rux_runtime::set_source(std::rc::Rc::new(rux_runtime::MemorySource::new()));
    assert!(!now.exists(std::path::Path::new("components/card.rux")), "the page reads its own files, not the document's");
    rux_runtime::set_source(now);
    drop(doc);
}
