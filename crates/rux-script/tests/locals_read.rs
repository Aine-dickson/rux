//! An expression is handed only the locals its text names, unless it calls a
//! function, which may read any of them.

use rux_reactive::Value;
use rux_script::Builder;

fn map(fields: &[(&str, Value)]) -> Value {
    Value::Map(fields.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

#[test]
fn a_binding_reads_its_row_beside_a_large_local() {
    let mut e = Builder::new().build("let x = signal(0);").expect("builds");
    let view = map(&[("title", Value::Text("Course".into())), ("count", Value::Number(3.0))]);
    let row = map(&[("a", Value::Number(1.0))]);
    let locals = vec![("view".to_string(), view), ("it".to_string(), row)];
    assert_eq!(e.eval_display("it.a", &locals), "1");
    assert_eq!(e.eval_display("view.title", &locals), "Course");
    assert_eq!(e.eval_display("`${it.a} of ${view.count}`", &locals), "1 of 3");
    assert_eq!(e.eval_display("`rotate(${it.a}deg)`", &locals), "rotate(1deg)");
    assert_eq!(e.eval_display("[1, 2].map(n => n + it.a)[1]", &locals), "3");
}

#[test]
fn a_function_called_from_a_binding_still_finds_the_locals_it_reads() {
    let mut e = Builder::new().build("fn pick() { return row.x; }").expect("builds");
    let locals = vec![
        ("other".to_string(), Value::Text("unread".into())),
        ("row".to_string(), map(&[("x", Value::Number(5.0))])),
    ];
    assert_eq!(e.eval_display("pick()", &locals), "5");
}
