//! End-to-end tests for `rux lsp`, speaking the protocol to the real binary.
//!
//! The unit tests in `src/lsp` cover what each feature answers. These cover the
//! part an editor actually depends on and a unit test cannot see: that the
//! server starts, frames its messages, publishes diagnostics for an unsaved
//! edit without being asked, answers requests, and exits when told to.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{json, Value};

const RUX: &str = env!("CARGO_BIN_EXE_rux");

struct Client {
    child: Child,
    stdin: ChildStdin,
    incoming: mpsc::Receiver<Value>,
    next_id: i64,
}

fn read_message(reader: &mut BufReader<ChildStdout>) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(n) = line.strip_prefix("Content-Length: ") {
            length = n.parse::<usize>().ok();
        }
    }
    let mut body = vec![0; length?];
    reader.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

impl Client {
    fn start() -> Self {
        let mut child = Command::new(RUX)
            .args(["lsp", "--stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("start rux lsp");
        let stdin = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let (tx, incoming) = mpsc::channel();
        std::thread::spawn(move || {
            while let Some(message) = read_message(&mut reader) {
                if tx.send(message).is_err() {
                    break;
                }
            }
        });
        Self { child, stdin, incoming, next_id: 1 }
    }

    fn send(&mut self, message: Value) {
        let body = message.to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.stdin.flush().unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// Send a request and wait for its response, setting aside anything else.
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let message = self.recv();
            if message["id"] == json!(id) {
                return message;
            }
        }
    }

    fn recv(&self) -> Value {
        self.incoming.recv_timeout(Duration::from_secs(20)).expect("the server answered in time")
    }

    /// The next diagnostics published for `uri`.
    fn diagnostics_for(&self, uri: &str) -> Vec<Value> {
        loop {
            let message = self.recv();
            if message["method"] == "textDocument/publishDiagnostics" && message["params"]["uri"] == uri {
                return message["params"]["diagnostics"].as_array().cloned().unwrap_or_default();
            }
        }
    }
}

fn uri_of(path: &Path) -> String {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = path.to_string_lossy();
    // Windows answers with a verbatim path, `\\?\C:\...`. An editor never sends
    // one, and in a URI its `?` would start a query.
    let mut s = s.strip_prefix(r"\\?\").unwrap_or(&s).replace('\\', "/");
    if !s.starts_with('/') {
        s.insert(0, '/');
    }
    format!("file://{s}")
}

#[test]
fn a_session_from_initialize_to_exit() {
    let mut client = Client::start();
    let init = client.request("initialize", json!({ "capabilities": {}, "processId": null, "rootUri": null }));
    let caps = &init["result"]["capabilities"];
    assert_eq!(caps["hoverProvider"], json!(true), "{init}");
    assert_eq!(caps["documentFormattingProvider"], json!(true), "{init}");
    assert_eq!(init["result"]["serverInfo"]["name"], "rux");
    client.notify("initialized", json!({}));

    // A real example that imports components, opened as it is on disk.
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/slots.rux");
    let uri = uri_of(&path);
    let text = std::fs::read_to_string(&path).unwrap();
    client.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "rux", "version": 1, "text": text } }),
    );
    let found = client.diagnostics_for(&uri);
    assert!(found.is_empty(), "the example is clean on disk: {found:#?}");

    // An unsaved edit that breaks the template is reported without a save.
    let broken = text.replacen("</template>", "<view>\n</template>", 1);
    client.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": broken }] }),
    );
    let found = client.diagnostics_for(&uri);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0]["severity"], json!(1), "an error: {found:#?}");
    assert_eq!(found[0]["source"], "rux");

    // Put it back, and ask for something.
    client.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 3 }, "contentChanges": [{ "text": text }] }),
    );
    assert!(client.diagnostics_for(&uri).is_empty());

    let line = text.lines().position(|l| l.contains("<style")).expect("slots.rux has a style section");
    let completion = client.request(
        "textDocument/completion",
        json!({ "textDocument": { "uri": uri }, "position": { "line": line + 1, "character": 0 } }),
    );
    // Between rules is selector level, which offers nothing; the request
    // still has to be answered rather than dropped.
    assert!(completion.get("result").is_some(), "{completion}");

    let symbols = client.request("textDocument/documentSymbol", json!({ "textDocument": { "uri": uri } }));
    let names: Vec<&str> =
        symbols["result"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"template") && names.contains(&"style"), "{names:?}");

    let folds = client.request("textDocument/foldingRange", json!({ "textDocument": { "uri": uri } }));
    let folds = folds["result"].as_array().cloned().unwrap_or_default();
    assert!(folds.len() >= 3, "at least the three sections fold: {folds:?}");

    let unknown = client.request("textDocument/rename", json!({}));
    assert_eq!(unknown["error"]["code"], json!(-32601), "{unknown}");

    client.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
    assert!(client.diagnostics_for(&uri).is_empty(), "closing clears the file's diagnostics");

    let shutdown = client.request("shutdown", Value::Null);
    assert!(shutdown.get("error").is_none(), "{shutdown}");
    client.notify("exit", Value::Null);
    let status = client.child.wait().expect("the server exits");
    assert!(status.success(), "{status:?}");
}

/// VS Code writes the drive in lower case and its colon escaped. The imports
/// still resolve, and the answer carries the address as it was sent.
#[cfg(windows)]
#[test]
fn an_editors_spelling_of_a_drive_is_understood() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/slots.rux");
    let plain = uri_of(&path);
    let (drive, rest) = plain.strip_prefix("file:///").unwrap().split_once(':').unwrap();
    let uri = format!("file:///{}%3A{rest}", drive.to_lowercase());
    let text = std::fs::read_to_string(&path).unwrap();

    let mut client = Client::start();
    client.request("initialize", json!({ "capabilities": {}, "processId": null, "rootUri": null }));
    client.notify("initialized", json!({}));
    client.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "rux", "version": 1, "text": text } }),
    );
    let found = client.diagnostics_for(&uri);
    assert!(found.is_empty(), "the imports resolve: {found:#?}");
    client.request("shutdown", Value::Null);
    client.notify("exit", Value::Null);
    let _ = client.child.wait();
}

#[test]
fn an_unknown_option_is_refused() {
    let out = Command::new(RUX).args(["lsp", "--tcp"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("stdio"));
}

/// Format Document gives exactly what `rux fmt` gives, so the editor and
/// `rux fmt --check` in CI cannot disagree.
#[test]
fn formatting_matches_rux_fmt() {
    let messy = "<template>\n<view>\n<text>hi</text>\n      </view>\n</template>\n\n<style>\n.a{display:flex;gap:4px}\n</style>\n";
    let mut fmt = Command::new(RUX).args(["fmt", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    fmt.stdin.take().unwrap().write_all(messy.as_bytes()).unwrap();
    let expected = String::from_utf8(fmt.wait_with_output().unwrap().stdout).unwrap();
    assert_ne!(expected, messy, "the fixture should need formatting");

    let mut client = Client::start();
    client.request("initialize", json!({ "capabilities": {}, "processId": null, "rootUri": null }));
    client.notify("initialized", json!({}));
    let uri = uri_of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/lsp-format-fixture.rux"));
    client.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "rux", "version": 1, "text": messy } }),
    );
    let edits = client.request(
        "textDocument/formatting",
        json!({ "textDocument": { "uri": uri }, "options": { "tabSize": 4, "insertSpaces": true } }),
    );
    let edits = edits["result"].as_array().cloned().unwrap_or_default();
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!(edits[0]["newText"].as_str().unwrap(), expected);
    client.request("shutdown", Value::Null);
    client.notify("exit", Value::Null);
    let _ = client.child.wait();
}
