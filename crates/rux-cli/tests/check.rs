//! End-to-end tests for `rux check`, driving the real binary.
//!
//! The exit code is the contract: CI and an editor both act on it, and it is not
//! observable from a unit test of the formatting functions. So these run the
//! command the way a user does.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Cargo builds the binary for us and hands over its path.
const RUX: &str = env!("CARGO_BIN_EXE_rux");

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Write `source` to a fresh directory under the target dir and return it.
/// Named per test so parallel runs cannot collide.
fn fixture(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/check-fixtures")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create fixture dir");
    for (file, source) in files {
        let path = dir.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create fixture subdir");
        }
        std::fs::write(path, source).expect("write fixture");
    }
    dir
}

fn check(args: &[&str]) -> Output {
    Command::new(RUX)
        .arg("check")
        .args(args)
        .output()
        .expect("run rux check")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).replace('\\', "/")
}

const GOOD: &str = r#"<template><screen class="a"><text>hi</text></screen></template>
<style>.a { display: flex; }</style>"#;

/// A closing tag that does not match its opening one: the parser knows exactly
/// where this is, so the diagnostic must carry a line and a column.
const BROKEN: &str = r#"<template>
  <screen class="a">
    <text>hi</view>
  </screen>
</template>"#;

/// `float` is parsed and not honored, which is a warning rather than an error:
/// the document still loads and still renders.
const WARNS: &str = r#"<template><screen class="a"><text>hi</text></screen></template>
<style>.a { display: flex; float: left; }</style>"#;

#[test]
fn a_clean_document_says_so_and_exits_zero() {
    let dir = fixture("clean", &[("app.rux", GOOD)]);
    let out = check(&[dir.to_str().unwrap()]);
    assert!(out.status.success(), "expected exit 0, got {:?}", out.status.code());
    assert_eq!(stdout(&out), "", "a clean run prints no diagnostics");
}

#[test]
fn a_parse_error_is_located_and_exits_one() {
    let dir = fixture("broken", &[("app.rux", BROKEN)]);
    let out = check(&[dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    let text = stdout(&out);
    assert!(text.contains("app.rux:3:"), "expected a line number in: {text}");
    assert!(text.contains(": error: "), "expected an error severity in: {text}");
}

/// Warnings are not failures by default: a document that renders should not
/// break someone's build over a property Rux has not got to yet.
#[test]
fn warnings_alone_do_not_fail_unless_asked() {
    let dir = fixture("warns", &[("app.rux", WARNS)]);
    let path = dir.to_str().unwrap();

    let out = check(&[path]);
    assert!(out.status.success(), "warnings alone should exit 0");
    assert!(stdout(&out).contains(": warning: "), "{}", stdout(&out));

    let denied = check(&["--deny-warnings", path]);
    assert_eq!(denied.status.code(), Some(1), "--deny-warnings should fail");
}

/// A component is checked on its own when walking, as it is when named: what
/// its `prop`s declare is what its template may use. A declared prop is owed by
/// the caller and says nothing; a name nobody declared is an error.
///
/// What makes it a component is that something **uses** it. It used to be that
/// its template root was not `<screen>`, which let a layout choice decide
/// whether a file was ever opened.
#[test]
fn a_component_is_checked_on_its_own_when_walking() {
    let dir = fixture(
        "components",
        &[
            (
                "app.rux",
                r#"<template><screen class="a"><row :label="greeting" /></screen></template>
<style>.a { display: flex; }</style>
<script>
  use components::row;
  let greeting = signal("hi");
</script>"#,
            ),
            (
                "components/row.rux",
                "<template><view><text>{{ label }}</text></view></template>\n\
                 <script>\n  prop label: string;\n</script>",
            ),
        ],
    );
    let path = dir.to_str().unwrap();

    let walked = check(&[path]);
    assert!(walked.status.success(), "{}", stdout(&walked));
    assert_eq!(stdout(&walked), "", "a declared prop is owed, not a finding");
    let said = String::from_utf8_lossy(&walked.stderr);
    assert!(said.contains("1 component"), "the summary counts it: {said}");

    // Named, it is checked the same way.
    let named = check(&[dir.join("components/row.rux").to_str().unwrap()]);
    let said = stdout(&named);
    assert!(!said.contains("`label` is not defined"), "a declared prop is not a finding: {said}");

    // A name it never declared is wrong, and found by walking, once.
    std::fs::write(
        dir.join("components/row.rux"),
        "<template><view><text>{{ label }}{{ lable }}</text></view></template>
         <script>
  prop label: string;
</script>",
    )
    .unwrap();
    let broken = check(&[path]);
    assert_eq!(broken.status.code(), Some(1), "{}", stdout(&broken));
    let said = stdout(&broken);
    assert!(said.contains("row.rux:1: error: ") && said.contains("`lable`"), "{said}");
    assert_eq!(said.lines().filter(|l| l.contains("`lable`")).count(), 1, "reported once, not once per way of reading it: {said}");
}

/// A required prop has its declared type inside the component, without any
/// caller to hand it a value.
#[test]
fn a_components_prop_is_held_to_its_declared_type() {
    let dir = fixture(
        "component-prop-type",
        &[
            (
                "app.rux",
                r#"<template><screen class="a"><row :n="3" /></screen></template>
<style>.a { display: flex; }</style>
<script>
  use components::row;
</script>"#,
            ),
            (
                "components/row.rux",
                "<template><view><text>{{ n * \"a\" }}</text></view></template>
                 <script>
  prop n: int;
</script>",
            ),
        ],
    );
    let out = check(&[dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
    assert!(stdout(&out).contains("row.rux"), "{}", stdout(&out));

    // A method a number does not have is said in the template too, where the
    // call was once left unchecked; the ones it has are silent.
    for (call, ok) in [("n.trim()", false), ("n.toFixed(1)", true), ("n.ceil()", true)] {
        std::fs::write(
            dir.join("components/row.rux"),
            format!("<template><view><text>{{{{ {call} }}}}</text></view></template>\n<script>\n  prop n: int;\n</script>"),
        )
        .unwrap();
        let out = check(&[dir.to_str().unwrap()]);
        assert_eq!(out.status.success(), ok, "{call}: {}", stdout(&out));
        if !ok {
            assert!(stdout(&out).contains("an `int` has no method `trim`"), "{}", stdout(&out));
        }
    }
}

/// A component that loads on its own and fails inside its caller is reported:
/// walking the project once called this clean while `rux check app.rux` and
/// `rux run` failed. Its own read has only the prop's default; the caller's
/// value is what breaks it.
#[test]
fn a_component_that_fails_only_inside_its_caller_is_reported() {
    let dir = fixture(
        "component-fails-in-caller",
        &[
            (
                "app.rux",
                r#"<template><screen><row amount="ten" /></screen></template>
<script>
  use components::row;
</script>"#,
            ),
            (
                "components/row.rux",
                "<template><view><text>{{ amount.toFixed(2) }}</text></view></template>\n<script>\n  prop amount = 0;\n</script>",
            ),
        ],
    );
    let out = check(&[dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
    assert!(stdout(&out).contains("components/row.rux:1: error"), "{}", stdout(&out));
    assert!(stdout(&out).contains("toFixed"), "{}", stdout(&out));
}

/// A `<fallback>` shows only after a failure, so `rux check` builds it once
/// anyway: a name it never declares is found now, not on the worst day.
#[test]
fn a_hidden_fallback_is_checked() {
    let page = |fallback: &str| {
        format!(
            "<template><screen><boundary><text>{{{{ fine() }}}}</text><fallback>{fallback}</fallback></boundary></screen></template>
             <script>
fn fine(): string {{ return \"fine\"; }}
</script>"
        )
    };
    // A name that is declared nowhere.
    let dir = fixture("hidden-fallback-bad", &[("app.rux", &page("<text>{{ eror.message }}</text>"))]);
    let out = check(&[dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
    assert!(stdout(&out).contains("eror"), "{}", stdout(&out));

    // What every error has, a field only a native error adds, and `retry()`.
    let good = page(
        "<text>{{ error.message }} {{ error.kind }} {{ error.status }}</text>         <view @tap=\"retry()\"><text>again</text></view>",
    );
    let dir = fixture("hidden-fallback-good", &[("app.rux", &good)]);
    let out = check(&[dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
}

/// A field of `error` one letter off a field an error has is a typo, found
/// before the fallback shows. A field no error is seen to have is left alone:
/// the app's Rust can add it.
#[test]
fn a_misspelt_error_field_in_a_fallback_is_found() {
    let page = |fallback: &str| {
        format!(
            "<template><screen><boundary><text>{{{{ fine() }}}}</text><fallback>{fallback}</fallback></boundary></screen></template>
<script>
fn fine(): string {{ return \"fine\"; }}
fn fail() {{ throw {{ message: \"no\", kind: \"input\", status: 4 }}; }}
</script>"
        )
    };
    let bad = |name: &str, field: &str| {
        let dir = fixture(name, &[("app.rux", &page(&format!("<text>{{{{ error.{field} }}}}</text>")))]);
        let out = check(&[dir.to_str().unwrap()]);
        (out.status.code(), stdout(&out))
    };
    let (code, out) = bad("typo-message", "mesage");
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("did you mean `message`"), "{out}");
    // A field a `throw` in the app adds.
    let (code, out) = bad("typo-status", "stauts");
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("did you mean `status`"), "{out}");
    let (code, out) = bad("known-status", "status");
    assert_eq!(code, Some(0), "{out}");
    // No known field is near it.
    let (code, out) = bad("unseen-field", "details");
    assert_eq!(code, Some(0), "{out}");
}

/// `retry()` builds a boundary's children again, and only a handler written in
/// a `<fallback>` knows which boundary. Anywhere else it does nothing, which
/// `rux check` says; an app's own function of the name is not the builtin.
#[test]
fn retry_outside_a_fallback_is_warned() {
    let doc = |template: &str, script: &str| {
        format!("<template><screen>{template}</screen></template>
<script>
{script}
</script>")
    };
    let warned = |name: &str, template: &str, script: &str| {
        let dir = fixture(name, &[("app.rux", &doc(template, script))]);
        let out = check(&[dir.to_str().unwrap()]);
        assert_eq!(out.status.code(), Some(0), "{name}: warnings do not fail: {}", stdout(&out));
        stdout(&out).contains("`retry()` outside a `<fallback>`")
    };
    let boundary = |inside: &str| {
        format!("<boundary><text>x</text><fallback>{inside}</fallback></boundary>")
    };
    // Outside every fallback.
    assert!(warned("retry-outside", "<view @tap=\"retry()\"><text>go</text></view>", ""));
    // In a boundary's children, not its fallback.
    assert!(warned(
        "retry-in-children",
        "<boundary><view @tap=\"retry()\"><text>go</text></view><fallback><text>f</text></fallback></boundary>",
        "",
    ));
    // In a fallback, however deep.
    assert!(!warned("retry-in-fallback", &boundary("<view><view @tap=\"retry()\"><text>go</text></view></view>"), ""));
    // In a script function a fallback's handler calls.
    assert!(!warned("retry-in-script", &boundary("<view @tap=\"again()\"><text>go</text></view>"), "fn again() { retry(); }"));
    // The app's own function of that name is not the builtin.
    assert!(!warned(
        "retry-own",
        "<view @tap=\"retry()\"><text>go</text></view>",
        "fn retry() { print(\"mine\"); }",
    ));
}

/// A store nothing imports is still a script with a scope, and is checked.
#[test]
fn a_store_nothing_imports_is_checked() {
    let dir = fixture(
        "lonely-store",
        &[
            ("app.rux", GOOD),
            ("stores/lonely.rux", "<script>
  export let n: int = signal(\"text\");
</script>"),
        ],
    );
    let out = check(&[dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
    assert!(stdout(&out).contains("lonely.rux"), "{}", stdout(&out));
}

/// A file nothing uses is a document, and it is checked like one.
///
/// This is the cost of classifying by who imports what, and it is deliberate:
/// there is nobody to supply a name the file never declares, so a name it never
/// declares is wrong. The old root-tag test filed such a file as a component
/// whatever else was true and never looked at it again.
#[test]
fn a_file_nothing_uses_is_checked_like_a_document() {
    let dir = fixture(
        "unused-component",
        &[
            ("app.rux", GOOD),
            (
                "components/orphan.rux",
                r#"<template><view><text>{{ label }}</text></view></template>"#,
            ),
        ],
    );

    let out = check(&[dir.to_str().unwrap()]);
    assert!(
        stdout(&out).contains("orphan.rux") && stdout(&out).contains("label"),
        "a component with no caller is looked at: {}",
        stdout(&out)
    );
}

/// A page is not a component, and the router is what says so.
///
/// It is also the whole of watchlist item 2: `pages/home.rux` opens with a
/// `<view>`, so it was filed as a component and skipped, although `app.rux`
/// names it under `<route view=>`. The project reported "checked 1 file, no
/// problems found" over a page with a mistake in it.
#[test]
fn a_routed_page_is_checked_through_the_document_that_routes_to_it() {
    let dir = fixture(
        "routed-pages",
        &[
            (
                "app.rux",
                r#"<template><screen class="a">
  <router>
    <route path="/" view="home" />
    <route path="/other" view="other" />
  </router>
</screen></template>
<style>.a { display: flex; }</style>
<script>
  use pages::home;
  use pages::other;
</script>"#,
            ),
            // The app's state, in a store every page can import.
            ("stores/counts.rux", "export let tally = signal(3);"),
            (
                "pages/home.rux",
                "<template><view><text>{{ counts.tally }}</text></view></template>\n<script>\n  use stores::counts;\n</script>",
            ),
            // Not the route the document opens at, so nothing ever built it.
            (
                "pages/other.rux",
                r#"<template><view><text>{{ never_declared }}</text></view></template>"#,
            ),
        ],
    );

    let walked = check(&[dir.to_str().unwrap()]);
    assert!(
        stdout(&walked).contains("other.rux") && stdout(&walked).contains("never_declared"),
        "the page behind a second route is built and checked: {}",
        stdout(&walked)
    );
    assert!(
        !stdout(&walked).contains("tally"),
        "and the store's signal is in scope in the page that imports it: {}",
        stdout(&walked)
    );

    // Naming the page asks the same question and must get the same answer,
    // rather than reporting the app's state as undefined in it (watchlist 12).
    let named = check(&[dir.join("pages/home.rux").to_str().unwrap()]);
    assert!(named.status.success(), "{}", stdout(&named));
    assert!(
        !stdout(&named).contains("tally"),
        "a page named on the command line is checked through its app: {}",
        stdout(&named)
    );
}

/// A file that will not parse is never mistaken for a component and skipped:
/// its parse error is the entire reason to run the checker.
#[test]
fn an_unparseable_file_is_still_reported_when_walking() {
    let dir = fixture("unparseable", &[("app.rux", BROKEN)]);
    let out = check(&[dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
}

#[test]
fn json_output_is_parseable_and_keeps_absent_positions_null() {
    let dir = fixture("json", &[("app.rux", WARNS)]);
    let out = check(&["--format", "json", dir.to_str().unwrap()]);
    let text = String::from_utf8_lossy(&out.stdout);

    // Parsed rather than pattern-matched: the point of this format is that a
    // machine can read it, so the test reads it as a machine would.
    let value: serde_json_lite::Value = serde_json_lite::parse(&text)
        .unwrap_or_else(|e| panic!("not valid JSON ({e}): {text}"));
    let items = value.as_array().expect("top level is an array");
    assert!(!items.is_empty(), "expected at least one diagnostic: {text}");
    for item in items {
        assert!(item.get("file").is_some(), "every diagnostic names a file");
        assert!(item.get("severity").is_some(), "every diagnostic has a severity");
        // Present-and-null, not absent: a consumer should not have to tell the
        // difference between "no position" and "field missing".
        assert!(item.get("line").is_some(), "line is present even when unlocated");
    }
}

#[test]
fn a_missing_path_is_a_usage_error_not_a_finding() {
    let out = check(&["definitely/not/here"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn the_shipped_examples_check_clean() {
    let examples = workspace_root().join("examples");
    let out = check(&[examples.to_str().unwrap()]);
    // `examples/learn/` is /learn's code, which is written against the last
    // release, so what only this build asks for (a prop's type) is left until
    // /learn is lifted. Errors there still count.
    let noisy: Vec<String> = stdout(&out)
        .lines()
        .filter(|l| !(l.replace('\\', "/").contains("examples/learn/") && l.contains(": warning: ")))
        .map(str::to_string)
        .collect();
    assert!(
        out.status.success() && noisy.is_empty(),
        "examples/ must stay clean under `rux check`:\n{}",
        noisy.join("\n")
    );
}

/// A very small JSON reader, so the test above can parse rather than
/// pattern-match without the CLI gaining a dependency it does not need.
mod serde_json_lite {
    #[derive(Debug, Clone, PartialEq)]
    pub enum Value {
        Null,
        Bool(bool),
        Number(f64),
        String(String),
        Array(Vec<Value>),
        Object(Vec<(String, Value)>),
    }

    impl Value {
        pub fn as_array(&self) -> Option<&Vec<Value>> {
            match self {
                Value::Array(v) => Some(v),
                _ => None,
            }
        }

        pub fn get(&self, key: &str) -> Option<&Value> {
            match self {
                Value::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
                _ => None,
            }
        }
    }

    pub fn parse(input: &str) -> Result<Value, String> {
        let bytes: Vec<char> = input.chars().collect();
        let mut pos = 0;
        let value = parse_value(&bytes, &mut pos)?;
        skip_ws(&bytes, &mut pos);
        if pos != bytes.len() {
            return Err(format!("trailing input at {pos}"));
        }
        Ok(value)
    }

    fn skip_ws(b: &[char], pos: &mut usize) {
        while *pos < b.len() && b[*pos].is_whitespace() {
            *pos += 1;
        }
    }

    fn parse_value(b: &[char], pos: &mut usize) -> Result<Value, String> {
        skip_ws(b, pos);
        match b.get(*pos) {
            Some('[') => parse_array(b, pos),
            Some('{') => parse_object(b, pos),
            Some('"') => Ok(Value::String(parse_string(b, pos)?)),
            Some('t') => lit(b, pos, "true", Value::Bool(true)),
            Some('f') => lit(b, pos, "false", Value::Bool(false)),
            Some('n') => lit(b, pos, "null", Value::Null),
            Some(_) => parse_number(b, pos),
            None => Err("unexpected end".into()),
        }
    }

    fn lit(b: &[char], pos: &mut usize, word: &str, value: Value) -> Result<Value, String> {
        if b[*pos..].starts_with(word.chars().collect::<Vec<_>>().as_slice()) {
            *pos += word.len();
            Ok(value)
        } else {
            Err(format!("expected {word} at {pos}"))
        }
    }

    fn parse_number(b: &[char], pos: &mut usize) -> Result<Value, String> {
        let start = *pos;
        while *pos < b.len() && (b[*pos].is_ascii_digit() || "+-.eE".contains(b[*pos])) {
            *pos += 1;
        }
        b[start..*pos]
            .iter()
            .collect::<String>()
            .parse()
            .map(Value::Number)
            .map_err(|e| format!("bad number at {start}: {e}"))
    }

    fn parse_string(b: &[char], pos: &mut usize) -> Result<String, String> {
        if b.get(*pos) != Some(&'"') {
            return Err(format!("expected a string at {pos}"));
        }
        *pos += 1;
        let mut out = String::new();
        while let Some(&ch) = b.get(*pos) {
            *pos += 1;
            match ch {
                '"' => return Ok(out),
                '\\' => {
                    let esc = b.get(*pos).copied().ok_or("unterminated escape")?;
                    *pos += 1;
                    out.push(match esc {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        'u' => {
                            let hex: String = b[*pos..*pos + 4].iter().collect();
                            *pos += 4;
                            char::from_u32(
                                u32::from_str_radix(&hex, 16).map_err(|e| e.to_string())?,
                            )
                            .ok_or("bad \\u escape")?
                        }
                        other => other,
                    });
                }
                other => out.push(other),
            }
        }
        Err("unterminated string".into())
    }

    fn parse_array(b: &[char], pos: &mut usize) -> Result<Value, String> {
        *pos += 1; // '['
        let mut items = Vec::new();
        loop {
            skip_ws(b, pos);
            if b.get(*pos) == Some(&']') {
                *pos += 1;
                return Ok(Value::Array(items));
            }
            items.push(parse_value(b, pos)?);
            skip_ws(b, pos);
            match b.get(*pos) {
                Some(',') => *pos += 1,
                Some(']') => {}
                _ => return Err(format!("expected , or ] at {pos}")),
            }
        }
    }

    fn parse_object(b: &[char], pos: &mut usize) -> Result<Value, String> {
        *pos += 1; // '{'
        let mut fields = Vec::new();
        loop {
            skip_ws(b, pos);
            if b.get(*pos) == Some(&'}') {
                *pos += 1;
                return Ok(Value::Object(fields));
            }
            let key = parse_string(b, pos)?;
            skip_ws(b, pos);
            if b.get(*pos) != Some(&':') {
                return Err(format!("expected : at {pos}"));
            }
            *pos += 1;
            fields.push((key, parse_value(b, pos)?));
            skip_ws(b, pos);
            match b.get(*pos) {
                Some(',') => *pos += 1,
                Some('}') => {}
                _ => return Err(format!("expected , or }} at {pos}")),
            }
        }
    }
}

/// Three ways an icon is wrong, all of which draw nothing.
///
/// Together in one fixture because the point is that they are told apart: a
/// typo, artwork that does not exist, and no name at all are different
/// mistakes, and an author who sees only a gap in a row cannot tell which they
/// made. `abacus` is outline-only in Tabler, which is what makes it the fair
/// case for the filled message.
const BAD_ICONS: &str = r#"<template>
  <screen>
    <icon name="heart" size="1em" />
    <icon name="hart" size="1em" />
    <icon name="abacus" variant="filled" size="1em" />
    <icon size="1em" />
  </screen>
</template>"#;

#[test]
fn a_misspelled_icon_is_named_and_located() {
    let dir = fixture("icon-misspelled", &[("app.rux", BAD_ICONS)]);
    let out = check(&[dir.join("app.rux").to_str().unwrap()]);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(1), "{text}");
    assert!(text.contains("app.rux:4:"), "no position on the bad name: {text}");
    assert!(text.contains("no icon called `hart`"), "{text}");
}

#[test]
fn a_filled_variant_that_does_not_exist_is_refused_rather_than_swapped() {
    // The design call this protects: a silent fallback to the outline would be
    // the usual case rather than the exception, since about four icons in five
    // are outline only, and nobody would learn their icon was never filled.
    let dir = fixture("icon-filled", &[("app.rux", BAD_ICONS)]);
    let out = check(&[dir.join("app.rux").to_str().unwrap()]);
    let text = stdout(&out);
    assert!(text.contains("app.rux:5:"), "no position on the filled variant: {text}");
    assert!(text.contains("`abacus` has no filled artwork"), "{text}");
    assert!(text.contains("does not fall back"), "{text}");
}

#[test]
fn an_icon_with_no_name_says_so() {
    let dir = fixture("icon-nameless", &[("app.rux", BAD_ICONS)]);
    let out = check(&[dir.join("app.rux").to_str().unwrap()]);
    let text = stdout(&out);
    assert!(text.contains("app.rux:6:"), "no position on the nameless icon: {text}");
    assert!(text.contains("needs a `name`"), "{text}");
}

#[test]
fn icons_that_are_right_are_silent() {
    // The half that matters as much: `heart` exists and has filled artwork, so
    // neither form may be reported. A checker that cried about valid icons
    // would be turned off within a day.
    const GOOD_ICONS: &str = r#"<template>
  <screen>
    <icon name="heart" size="1em" />
    <icon name="heart" variant="filled" size="24px" />
    <icon name="circle-check" />
  </screen>
</template>"#;
    let dir = fixture("icon-good", &[("app.rux", GOOD_ICONS)]);
    let out = check(&[dir.join("app.rux").to_str().unwrap()]);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    // A clean run prints no diagnostics; the summary goes to stderr.
    assert_eq!(text, "", "valid icons were reported: {text}");
}

#[test]
fn a_bound_name_is_not_reported_because_it_is_not_known_yet() {
    // `:name` is resolved when the app runs, so there is nothing to check here.
    // Reporting it would make the binding unusable; the build says separately
    // that it costs tree-shaking.
    const BOUND: &str = r#"<template>
  <screen>
    <icon :name="chosen" size="1em" />
  </screen>
</template>
<script>
  let chosen = signal("heart");
</script>"#;
    let dir = fixture("icon-bound", &[("app.rux", BOUND)]);
    let out = check(&[dir.join("app.rux").to_str().unwrap()]);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
}

/// The seam between a `.rux` file and the app's Rust is `rux check`'s to own: the
/// module a `use native::x` names must exist, a call must match the exported
/// signature, and `use type native::...` must resolve. The bodies are `rustc`'s.
mod the_native_seam {
    use super::*;

    const SHOP: &str = r#"
#[rux::export]
pub fn greet(name: String) -> String { name }

#[rux::export]
pub fn add(a: i64, b: i64) -> i64 { a + b }

#[rux::export]
pub async fn fetch(id: i64) -> String { id.to_string() }

pub struct Refused(pub String);

impl rux::IntoError for Refused {
    const KINDS: &'static [&'static str] = &["phone_required", "quote_expired"];
    fn into_error(self) -> rux::Error { rux::Error::new(self.0, "refused").with("status", 409) }
}

#[rux::export]
pub fn refuse() -> Result<i64, Refused> { Err(Refused("phone_required".into())) }

#[rux::export]
pub async fn upload(file: rux::File) -> Result<i64, rux::Error> { Ok(file.bytes().await?.len() as i64) }

#[rux::export]
pub fn organ(id: String) -> rux::gpu::Surface { todo!() }

#[rux::export]
pub fn orbit(view: &rux::gpu::Surface, dx: f64) { }
"#;

    /// A project whose `native/` crate exports [`SHOP`] and whose `app.rux` runs
    /// `script`. Returns what `rux check` printed and its exit code.
    fn checked(name: &str, script: &str) -> (i32, String) {
        let app = format!(
            "<template><screen><text>x</text></screen></template>\n<script>\n{script}\n</script>"
        );
        let dir = fixture(
            name,
            &[
                ("rux.toml", "[app]\nname = \"seam\"\n"),
                ("app.rux", &app),
                ("native/Cargo.toml", "[package]\nname = \"seam-native\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
                ("native/src/lib.rs", "pub mod shop;\n"),
                ("native/src/shop.rs", SHOP),
            ],
        );
        let out = check(&[dir.to_str().unwrap()]);
        (out.status.code().unwrap_or(-1), stdout(&out))
    }

    #[test]
    fn a_right_use_is_silent() {
        let (code, said) = checked(
            "seam-clean",
            "use native::shop;\nlet s: string = shop.greet(\"a\");\nlet n: int = shop.add(1, 2);\nasync fn f(): string { await shop.fetch(1) }",
        );
        assert_eq!((code, said.as_str()), (0, ""), "{said}");
    }

    /// UD-001: the kinds an app's error type lists are what `catch e` can see
    /// of a call to it, so a misspelt one is found before the app runs.
    #[test]
    fn a_caught_kind_is_checked_against_the_kinds_the_rust_lists() {
        let body = |kind: &str| {
            format!("use native::shop;\nfn f() {{ try {{ shop.refuse(); }} catch e {{ if e.kind == \"{kind}\" {{ print(e.status); }} }} }}")
        };
        let (code, said) = checked("seam-kind-typo", &body("phone_requird"));
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("did you mean \"phone_required\""), "{said}");
        let (code, said) = checked("seam-kind-right", &body("quote_expired"));
        assert_eq!((code, said.as_str()), (0, ""), "{said}");
        // The language's own kinds are always possible.
        let (code, said) = checked("seam-kind-language", &body("overflow"));
        assert_eq!((code, said.as_str()), (0, ""), "{said}");
    }

    /// UD-015: two apps share one source file of exports with `#[path]`.
    #[test]
    fn an_export_in_a_file_named_by_path_is_seen() {
        let app = "<template><screen><text>x</text></screen></template>\n<script>\nuse native::session;\nlet ok: bool = session.restore(\"t\");\nlet bad: bool = session.restore(1);\n</script>";
        let dir = fixture(
            "seam-path",
            &[
                ("rux.toml", "[app]\nname = \"seam\"\n"),
                ("app.rux", app),
                ("native/Cargo.toml", "[package]\nname = \"seam-native\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
                ("native/src/lib.rs", "#[path = \"../../shared/session.rs\"]\npub mod session;\n"),
                ("shared/session.rs", "#[rux::export]\npub fn restore(token: String) -> bool { !token.is_empty() }\n"),
            ],
        );
        let out = check(&[dir.to_str().unwrap()]);
        let said = stdout(&out);
        assert_eq!(out.status.code(), Some(1), "{said}");
        assert!(said.contains("app.rux:5") && said.contains("expected"), "only the wrong call is reported: {said}");
        assert!(!said.contains("app.rux:4"), "{said}");
    }

    /// UD-004: an export can take the `File` a script holds.
    #[test]
    fn a_file_is_passed_to_an_export_that_takes_one() {
        let (code, said) = checked(
            "seam-file-right",
            "use native::shop;
async fn send(f: File): int { await shop.upload(f) }",
        );
        assert_eq!((code, said.as_str()), (0, ""), "{said}");
        let (code, said) = checked("seam-file-wrong", "use native::shop;
async fn send() { let n = await shop.upload(\"a.png\"); }");
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("File"), "{said}");
    }

    /// MS-035: an export returns a `rux::gpu::Surface` for a `<canvas>`, and
    /// takes one back.
    #[test]
    fn a_surface_is_returned_by_an_export_and_passed_back() {
        let (code, said) = checked(
            "seam-surface-right",
            "use native::shop;\nlet view: Surface = shop.organ(\"heart\");\nfn turn(dx: float) { shop.orbit(view, dx); }",
        );
        assert_eq!((code, said.as_str()), (0, ""), "{said}");
        let (code, said) = checked("seam-surface-wrong", "use native::shop;\nfn turn() { shop.orbit(\"heart\", 1.0); }");
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("Surface"), "{said}");
    }

    #[test]
    fn a_wrong_use_is_an_error_where_it_is_written() {
        for (case, script, needle) in [
            ("module", "use native::nope;", "no native module"),
            ("export", "use native::shop;\nlet a = shop.missing(1);", "missing"),
            ("arity", "use native::shop;\nlet a = shop.add(1);", "takes 2 arguments"),
            ("type", "use native::shop;\nlet a = shop.add(\"a\", 2);", "expected"),
            ("async", "use native::shop;\nfn f() { shop.fetch(1); }", "`async` in Rust"),
            ("type-import", "use type native::shop::Nope;", "Nope"),
        ] {
            let (code, said) = checked(&format!("seam-{case}"), script);
            assert_eq!(code, 1, "{case}: {said}");
            assert!(said.contains("app.rux:") && said.contains(needle), "{case}: {said}");
        }
    }
}

/// `--native` hands the Rust to `cargo check`. Ignored by default because it
/// runs cargo and compiles a crate; run it with `-- --ignored`.
#[test]
#[ignore = "runs cargo check on a fixture crate"]
fn native_runs_cargo_check_and_reports_the_rust() {
    let cargo = format!(
        "[package]\nname = \"seam-native\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n\n\
         [dependencies]\nrux = {{ package = \"rux-native\", version = \"{}\" }}\n",
        env!("CARGO_PKG_VERSION")
    );
    let lib = |body: &str| format!("#[rux::export]\npub fn five() -> i64 {{ {body} }}\n");
    let dir = fixture(
        "native-cargo",
        &[
            ("rux.toml", "[app]\nname = \"seam\"\n"),
            ("app.rux", GOOD),
            ("native/Cargo.toml", &cargo),
            ("native/src/lib.rs", &lib("5")),
        ],
    );
    let clean = check(&["--native", dir.to_str().unwrap()]);
    assert!(clean.status.success(), "{}\n{}", stdout(&clean), String::from_utf8_lossy(&clean.stderr));

    std::fs::write(dir.join("native/src/lib.rs"), lib("\"five\"")).unwrap();
    let broken = check(&["--native", dir.to_str().unwrap()]);
    assert_eq!(broken.status.code(), Some(1), "{}", stdout(&broken));
    assert!(stdout(&broken).contains("native/src/lib.rs:2:"), "{}", stdout(&broken));
    assert!(String::from_utf8_lossy(&broken.stderr).contains("can take several minutes"));
}

/// A post to a channel `rux.toml` does not declare, and a background service in
/// an app with no `[background]`, are found before the app runs (UD-003).
#[test]
fn a_notification_channel_or_service_the_manifest_lacks_is_warned() {
    let app = r#"<template><screen><text>hi</text></screen></template>
<script>
fn alert() {
  notifications.post({ id: "a", channel: "shift", title: "Hi" });
  background.start({ channel: "jobs", title: "On" });
}
</script>"#;
    let dir = fixture(
        "notification_channels",
        &[
            ("app.rux", app),
            (
                "rux.toml",
                "[app]\nname = \"A\"\nid = \"dev.example.a\"\nversion = \"0.1.0\"\n\n[permissions.notifications]\nwhy = \"Job alerts\"\n\n[channels.jobs]\nname = \"Jobs\"\nimportance = \"high\"\n",
            ),
        ],
    );
    let out = check(&[dir.join("app.rux").to_str().unwrap()]);
    let text = stdout(&out);
    assert!(text.contains("[channels.shift]") && text.contains("it declares jobs"), "{text}");
    assert!(text.contains("no `[background]`"), "{text}");
    assert_eq!(out.status.code(), Some(0), "warnings alone do not fail: {text}");
}

// ----- --sandbox ----------------------------------------------------------------

const COPIES: &str = "<template><screen><text>hi</text></screen></template>\n<script>\nfn copy() { clipboard.writeText(\"x\"); }\n</script>";

#[test]
fn check_sandbox_reports_a_module_the_document_was_not_granted() {
    let dir = fixture("sandbox_ungranted", &[("app.rux", COPIES)]);
    let file = dir.join("app.rux");
    let file = file.to_str().unwrap();
    let out = check(&["--sandbox", file]);
    assert_eq!(out.status.code(), Some(1), "{}{}", stdout(&out), String::from_utf8_lossy(&out.stderr));
    assert!(stdout(&out).contains("`clipboard`"), "{}", stdout(&out));
    // Granted, it is clean; and with no flag it never was a problem.
    assert_eq!(check(&["--sandbox=clipboard", file]).status.code(), Some(0));
    assert_eq!(check(&[file]).status.code(), Some(0));
}

/// A function or a written-out address the grant leaves out is reported where
/// the call is, not only when it runs.
#[test]
fn check_sandbox_reports_a_call_the_grant_leaves_out() {
    let doc = "<template><screen><text>hi</text></screen></template>
<script>
let url = signal(\"https://evil.com\");
fn a() { links.dial(\"123\"); }
fn b() { links.open(\"https://evil.com\"); }
fn c() { links.open(\"https://example.com/x\"); }
fn d() { links.open(url); }
</script>";
    let dir = fixture("sandbox_calls", &[("app.rux", doc)]);
    let file = dir.join("app.rux");
    let file = file.to_str().unwrap();
    let out = check(&["--sandbox=links.open@example.com", file]);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(1), "{text}");
    assert!(text.contains("app.rux:4") && text.contains("`links.dial`"), "{text}");
    assert!(text.contains("app.rux:5") && text.contains("example.com"), "{text}");
    assert!(!text.contains("app.rux:6") && !text.contains("app.rux:7"), "a granted or computed address is left to the run: {text}");
    assert_eq!(check(&["--sandbox=links", file]).status.code(), Some(0));
    assert_eq!(check(&[file]).status.code(), Some(0), "no sandbox, nothing to report");
}

/// A fetched document is refused before a window opens: a plain `http` address
/// that is not this machine's, a server that is not there, a flag that has no
/// meaning with an address.
#[test]
fn run_an_address_says_why_it_cannot_fetch_it() {
    let run = |args: &[&str]| Command::new(RUX).arg("run").args(args).output().expect("run");
    let said = |o: &std::process::Output| String::from_utf8_lossy(&o.stderr).to_string();
    let out = run(&["http://example.com/app.rux"]);
    assert_eq!(out.status.code(), Some(2), "{}", said(&out));
    assert!(said(&out).contains("https"), "{}", said(&out));
    let out = run(&["http://127.0.0.1:1/app.rux"]);
    assert_eq!(out.status.code(), Some(1), "{}", said(&out));
    assert!(said(&out).contains("could not fetch"), "{}", said(&out));
    let out = run(&["https://example.com/app.rux", "--route", "/x"]);
    assert_eq!(out.status.code(), Some(2), "{}", said(&out));
    assert!(said(&out).contains("--route"), "{}", said(&out));
    let out = run(&["https://example.com/app.rux", "--sandbox=links@example.com"]);
    assert_eq!(out.status.code(), Some(2), "{}", said(&out));
    assert!(said(&out).contains("links.open@example.com"), "{}", said(&out));
}

#[test]
fn run_sandbox_needs_a_known_grant_name_list() {
    let dir = fixture("sandbox_flag", &[("app.rux", COPIES)]);
    let file = dir.join("app.rux");
    let out = Command::new(RUX).arg("run").arg(&file).arg("--sandbox=").output().expect("run");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--sandbox"), "{}", String::from_utf8_lossy(&out.stderr));
    // A name nothing can be granted under is said, not silently ignored.
    let out = Command::new(RUX).arg("run").arg(&file).arg("--sandbox=clipbord").output().expect("run");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("`clipbord`"), "{}", String::from_utf8_lossy(&out.stderr));
    // A grant for one function or one host is a grant; a host on a function that
    // has none to take is said, with the forms.
    let out = Command::new(RUX).arg("run").arg(&file).arg("--sandbox=links@example.com").output().expect("run");
    assert_eq!(out.status.code(), Some(2));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("links@example.com") && said.contains("links.open@example.com"), "{said}");
    assert_eq!(check(&["--sandbox=clipboard.writeText,links.open@example.com", file.to_str().unwrap()]).status.code(), Some(0));
}

/// `r-remote` on a view: written well it checks clean, and each way of writing
/// it that nothing could read is an error at its line.
#[test]
fn a_remote_view_is_checked_where_it_is_written() {
    let page = |body: &str| format!("<template><screen><view>\n{body}\n</view></screen></template>\n");
    let run = |name: &str, body: &str| {
        let dir = fixture(name, &[("app.rux", &page(body))]);
        let out = check(&[dir.join("app.rux").to_str().unwrap()]);
        (out.status.code(), stdout(&out))
    };
    let good = r#"<view r-remote src="https://example.com/card.rux" :sandbox='["links.open@example.com"]' :props='{ city: "Lagos" }' @done="x" @error="y"><text>Loading</text></view>"#;
    let (code, text) = run("remote_view_good", good);
    assert_eq!(code, Some(0), "{text}");
    let (code, text) = run("remote_view_no_src", r#"<view r-remote><text>x</text></view>"#);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("needs the address"), "{text}");
    let (code, text) = run("remote_view_http", r#"<view r-remote src="http://example.com/card.rux"></view>"#);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("https"), "{text}");
    let (code, text) = run("remote_view_bound_http", r#"<view r-remote :src='"ftp://example.com/c.rux"'></view>"#);
    assert_eq!(code, Some(1), "{text}");
    let (code, text) = run("remote_view_secrets", r#"<view r-remote src="https://example.com/c.rux" :sandbox='["secrets"]'></view>"#);
    assert_eq!(code, Some(0), "a document keeps secrets of its own: {text}");
    let (code, text) = run("remote_view_nonsense", r#"<view r-remote src="https://example.com/c.rux" :sandbox='["nonsense"]'></view>"#);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("cannot grant"), "{text}");
    let (code, text) = run("remote_view_no_directive", r#"<view src="https://example.com/c.rux"></view>"#);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("does nothing without `r-remote`"), "{text}");
    let (code, text) = run("remote_view_value", r#"<view r-remote="yes" src="https://example.com/c.rux"></view>"#);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("takes no value"), "{text}");
    let (code, text) = run("remote_view_on_text", r#"<text r-remote src="https://example.com/c.rux">x</text>"#);
    assert_eq!(code, Some(1), "{text}");
}

/// MS-041: a component read on its own has no value for the prop it passes
/// on (`node.fill` of a prop nobody handed it), so the prop it hands the
/// component below used to be left out and that one reported `value` as not
/// defined, a prop it was in fact given.
#[test]
fn a_prop_passed_on_from_one_read_alone_is_not_reported_undefined_below() {
    let dir = fixture(
        "passed_on",
        &[
            (
                "app.rux",
                "<template><screen><field :node=\"n\" /></screen></template>\n\
                 <script>\n  use components::field;\n  let n = signal({fill: \"red\"});\n</script>",
            ),
            (
                "components/field.rux",
                "<template><view><swatch :value=\"node.fill\" /></view></template>\n\
                 <script>\n  use components::swatch;\n  prop node: any;\n</script>",
            ),
            (
                "components/swatch.rux",
                "<template><text>{{ value }}</text></template>\n<script>\n  prop value: string;\n</script>",
            ),
        ],
    );
    let out = check(&[dir.to_str().unwrap()]);
    assert!(out.status.success(), "{}{}", stdout(&out), String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout(&out), "");
}
