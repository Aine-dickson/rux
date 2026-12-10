//! `window.size`, `window.position`, `window.resizeTo` and `window.moveTo`
//! (Mava's MS-022): a document may read and call them, and a wrong use is
//! caught when the document loads.

use rux_runtime::Document;

fn source(body: &str, script: &str) -> String {
    format!("<template><screen>{body}</screen></template>\n<script>\n{script}\n</script>")
}

fn problems(doc: &Document) -> String {
    let d = doc.diagnostics();
    let mut all: Vec<String> = d.warnings.iter().map(|w| w.message.clone()).collect();
    all.extend(d.error.clone());
    all.join("; ")
}

#[test]
fn a_document_reads_and_sets_the_windows_geometry() {
    let src = source(
        "<text>{{ window.size?.width }} {{ window.position?.x }}</text>",
        "fn fit() { window.resizeTo(800, 600); window.moveTo(40, 40); }\n\
         fn keep() { let s = window.size; if s != none { let w = s.width; let h = s.height; } }",
    );
    let doc = Document::from_source(&src).expect("loads");
    assert_eq!(problems(&doc), "", "no complaint");
}

#[test]
fn a_document_reads_the_screens() {
    let src = source(
        "<text>{{ window.screen?.width }} {{ window.screens?.length }}</text>",
        "fn inside() {\n\
           let screens = window.screens;\n\
           let one = window.screen;\n\
           if screens != none && one != none { let n = screens.length; let w = one.width; let p = one.primary; }\n\
         }",
    );
    let doc = Document::from_source(&src).expect("loads");
    assert_eq!(problems(&doc), "", "no complaint");
}
