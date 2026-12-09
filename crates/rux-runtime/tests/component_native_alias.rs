//! A component's own `let` of a native resource a store exports keeps the
//! resource's methods (Mava's MS-015): `studio.setEditing("compact")` is the
//! resource's, as `session.studio.setEditing("compact")` is.

extern crate rux_native as rux;

use rux_runtime::Document;

pub mod ms15 {
    use std::sync::Mutex;

    #[rux::resource]
    pub struct Studio {
        mode: Mutex<String>,
    }

    #[rux::export]
    impl Studio {
        pub fn set_editing(&self, name: String) -> String {
            *self.mode.lock().unwrap() = name.clone();
            format!("editing {name}")
        }
    }

    #[rux::export]
    pub fn open_studio() -> Studio {
        Studio { mode: Mutex::new(String::new()) }
    }
}

fn texts(node: &rux_layout::Node, out: &mut Vec<String>) {
    if let Some(t) = &node.text {
        out.push(t.text.clone());
    }
    for child in &node.children {
        texts(child, out);
    }
}

fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut m = rux::Module::new("ms15");
        for e in [ms15::Studio::__rux_type(), ms15::Studio::__rux_methods(), ms15::__rux_export_open_studio()]
            .into_iter()
            .flatten()
        {
            m.add(e);
        }
        m.install();
    });
}

fn run(component_script: &str) -> (String, Vec<String>) {
    install();
    let store = "<script>\nuse native::ms15;\nexport let studio = ms15.openStudio();\n</script>";
    let comp = format!(
        "<template><view><text>[{{{{ out }}}}]</text></view></template>\n<script>\n\
         use stores::session;\nlet out = signal(\"\");\n{component_script}\n</script>"
    );
    let app = "<template><screen><panel /></screen></template>\n<script>\nuse components::panel;\n</script>";
    let dir = std::env::temp_dir().join(format!("rux_ms15_{}_{:x}", std::process::id(), component_script.len()));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, body) in [("app.rux", app.to_string()), ("components/panel.rux", comp), ("stores/session.rux", store.to_string())] {
        std::fs::create_dir_all(dir.join(&rel).parent().unwrap()).unwrap();
        std::fs::write(dir.join(&rel), body).unwrap();
    }
    let doc = Document::load(dir.join("app.rux")).expect("loads");
    let errors: Vec<String> =
        doc.diagnostics().warnings.iter().filter(|w| w.is_error()).map(|w| w.message.clone()).collect();
    let mut out = Vec::new();
    texts(&doc.root, &mut out);
    (out.join("|"), errors)
}

#[test]
fn a_component_may_call_the_resource_through_the_store() {
    let (shown, errors) = run("mounted { out = session.studio.setEditing(\"compact\"); }");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(shown.contains("[editing compact]"), "{shown}");
}

#[test]
fn a_components_let_alias_of_the_resource_keeps_its_methods() {
    let (shown, errors) = run("let studio = session.studio;\nmounted { out = studio.setEditing(\"compact\"); }");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(shown.contains("[editing compact]"), "{shown}");
}

#[test]
fn an_alias_called_from_a_fn_keeps_the_methods_too() {
    let (shown, errors) =
        run("let studio = session.studio;\nfn go() { out = studio.setEditing(\"x\"); }\nmounted { go(); }");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(shown.contains("[editing x]"), "{shown}");
}
