//! `rux lsp`: a language server for `.rux` files, over stdio.
//!
//! The roadmap's Tier 2. It is a subcommand rather than a crate of its own so
//! that it is the same binary, and so the same version, as the `rux check`,
//! `rux fmt` and `rux vocab` it is built from: an editor pointed at `rux` gets a
//! server that cannot disagree with the tools CI runs. What it serves:
//!
//! - **Diagnostics as you type**, from the runtime's own loader run over the
//!   unsaved buffer at the file's real path, so `use` imports still resolve.
//!   `rux check` reads the disk, which is why squiggles used to wait for a save.
//! - **Completion and hover** from the vocabulary `rux vocab` prints: elements,
//!   imported components, directives, attributes and their closed value sets,
//!   honored CSS properties and their values, pseudo-classes, script globals.
//! - **Document symbols**, the same outline the VS Code extension draws.
//! - **Go to definition** on a `use` path and on the component tag it brings in.
//! - **Folding** from the structure rather than the indentation: each element
//!   that spans lines, each CSS rule and script block, and each comment.
//! - **Formatting**, by `rux fmt`'s own re-indenter at its own default indent,
//!   so the editor and `rux fmt --check` agree.
//!
//! Requests are answered on the server thread. The diagnostics check, which
//! reloads the whole project and takes a second on a large page, runs on a
//! worker thread of its own, so a hover or completion sent while it runs is not
//! kept waiting. The loader's warning sinks and source are thread-local, so a
//! check is set up and drained entirely on the worker.

mod context;
mod diagnostics;
mod features;
mod folding;
mod symbols;
mod text;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use lsp_types::notification::{
    DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument,
    Notification as _, PublishDiagnostics,
};
use lsp_types::request::{
    Completion, DocumentSymbolRequest, FoldingRangeRequest, Formatting, GotoDefinition, HoverRequest,
    Request as _,
};
use lsp_types::{
    CompletionOptions, CompletionResponse, CompletionTextEdit, DocumentSymbolResponse,
    GotoDefinitionResponse, OneOf, PositionEncodingKind, PublishDiagnosticsParams,
    ServerCapabilities, ServerInfo, TextDocumentSyncCapability, TextDocumentSyncKind, TextEdit, Url,
};

use text::LineIndex;

/// How long typing must pause before the document is loaded again. A load
/// builds the whole styled tree and runs the script, which is too much to do
/// per keystroke and too little to notice after a pause this short.
const SETTLE: Duration = Duration::from_millis(250);

struct Doc {
    text: String,
    version: Option<i32>,
}

struct Server {
    docs: HashMap<Url, Doc>,
    /// Documents whose diagnostics are owed, and when.
    due: HashMap<Url, Instant>,
    /// Sends checks to the worker.
    jobs: crossbeam_channel::Sender<Job>,
    /// The check the worker is running, if any. One at a time, so a burst of
    /// edits costs one check of the newest text and not a queue of stale ones.
    running: Option<Url>,
}

/// One diagnostics check for the worker.
struct Job {
    uri: Url,
    version: Option<i32>,
    text: String,
    path: PathBuf,
    overlay: diagnostics::Overlay,
}

/// A finished check.
struct Done {
    uri: Url,
    version: Option<i32>,
    found: Vec<lsp_types::Diagnostic>,
}

/// The worker: checks one job at a time until the server drops its sender.
fn check_worker(jobs: crossbeam_channel::Receiver<Job>, done: crossbeam_channel::Sender<Done>) {
    rux_runtime::set_stderr_echo(false);
    crate::iconset::install();
    for job in jobs {
        let found = diagnostics::check(&job.text, &job.path, job.overlay);
        let sent = done.send(Done { uri: job.uri, version: job.version, found });
        if sent.is_err() {
            return;
        }
    }
}

/// Run the server until the editor says to stop. Returns the exit code.
pub fn run(args: &[String]) -> i32 {
    // `--stdio` is what most clients pass; stdio is the only transport, so it
    // changes nothing and is accepted so that those clients work unconfigured.
    if let Some(other) = args.iter().find(|a| a.as_str() != "--stdio") {
        eprintln!("rux lsp: unknown option `{other}` (the server speaks over stdio)");
        return 2;
    }
    // Warnings become diagnostics; mirroring them to stderr as prose as well
    // would fill the editor's output panel with every one, every keystroke.
    rux_runtime::set_stderr_echo(false);

    // On a thread of its own, for the reason `rux check` gives in `main.rs`:
    // the style builders recurse once per level of a page, and the main
    // thread's stack is one frame from the end on the larger scaffolds. The
    // icon hook is per thread, so it is installed there.
    let worker = std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(|| {
            crate::iconset::install();
            serve_stdio()
        });
    match worker.ok().and_then(|t| t.join().ok()) {
        Some(code) => code,
        None => {
            eprintln!("rux lsp: the server thread stopped unexpectedly");
            1
        }
    }
}

fn serve_stdio() -> i32 {
    let (connection, io_threads) = Connection::stdio();
    let capabilities = serde_json::to_value(capabilities()).expect("capabilities serialise");
    let initialize = serde_json::json!({
        "capabilities": capabilities,
        "serverInfo": ServerInfo { name: "rux".into(), version: Some(env!("CARGO_PKG_VERSION").into()) },
    });
    let code = match connection.initialize_start() {
        Ok((id, _params)) => match connection.initialize_finish(id, initialize) {
            Ok(()) => match serve(&connection) {
                Ok(()) => 0,
                Err(err) => {
                    eprintln!("rux lsp: {err}");
                    1
                }
            },
            Err(err) => {
                eprintln!("rux lsp: initialize failed: {err}");
                1
            }
        },
        Err(err) => {
            eprintln!("rux lsp: initialize failed: {err}");
            1
        }
    };
    drop(connection);
    let _ = io_threads.join();
    code
}

fn capabilities() -> ServerCapabilities {
    ServerCapabilities {
        // UTF-16 is the protocol's default and the one every client supports;
        // `text::LineIndex` converts.
        position_encoding: Some(PositionEncodingKind::UTF16),
        // Whole-document sync. A `.rux` file is a screen of markup, and the
        // loader wants the whole text anyway.
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(
                ["<", "/", " ", ":", "@", ".", "\""].iter().map(|s| s.to_string()).collect(),
            ),
            ..CompletionOptions::default()
        }),
        hover_provider: Some(lsp_types::HoverProviderCapability::Simple(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        definition_provider: Some(OneOf::Left(true)),
        document_formatting_provider: Some(OneOf::Left(true)),
        folding_range_provider: Some(lsp_types::FoldingRangeProviderCapability::Simple(true)),
        ..ServerCapabilities::default()
    }
}

fn serve(connection: &Connection) -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
    let (job_tx, job_rx) = crossbeam_channel::unbounded::<Job>();
    let (done_tx, done_rx) = crossbeam_channel::unbounded::<Done>();
    // The same large stack as the server thread, for the same recursion.
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || check_worker(job_rx, done_tx))?;
    let mut server =
        Server { docs: HashMap::new(), due: HashMap::new(), jobs: job_tx, running: None };
    loop {
        // While a check runs, nothing more is started, so the next wake-up is
        // for the worker's answer or a message, not for a document that is due.
        let next_due = if server.running.is_some() { None } else { server.due.values().min().copied() };
        let wait = next_due.map(|when| when.saturating_duration_since(Instant::now()));
        let message = crossbeam_channel::select! {
            recv(connection.receiver) -> m => match m {
                Ok(m) => m,
                Err(_) => return Ok(()),
            },
            recv(done_rx) -> d => {
                if let Ok(done) = d {
                    server.finish(connection, done)?;
                }
                server.start_due()?;
                continue;
            },
            recv(match wait {
                Some(w) => crossbeam_channel::after(w),
                None => crossbeam_channel::never(),
            }) -> _ => {
                server.start_due()?;
                continue;
            },
        };
        match message {
            Message::Request(req) => {
                if connection.handle_shutdown(&req)? {
                    return Ok(());
                }
                let response = server.handle_request(req);
                connection.sender.send(Message::Response(response))?;
            }
            Message::Notification(note) => server.handle_notification(connection, note)?,
            Message::Response(_) => {}
        }
    }
}

impl Server {
    fn handle_notification(
        &mut self,
        connection: &Connection,
        note: Notification,
    ) -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
        match note.method.as_str() {
            DidOpenTextDocument::METHOD => {
                let p: lsp_types::DidOpenTextDocumentParams = serde_json::from_value(note.params)?;
                let uri = p.text_document.uri;
                self.docs.insert(
                    uri.clone(),
                    Doc { text: p.text_document.text, version: Some(p.text_document.version) },
                );
                // Opening a file is a moment to answer at once, not after a pause.
                self.due.insert(uri, Instant::now());
            }
            DidChangeTextDocument::METHOD => {
                let p: lsp_types::DidChangeTextDocumentParams = serde_json::from_value(note.params)?;
                // Full sync: the last change is the whole new text.
                if let Some(change) = p.content_changes.into_iter().last() {
                    let uri = p.text_document.uri;
                    self.docs.insert(
                        uri.clone(),
                        Doc { text: change.text, version: Some(p.text_document.version) },
                    );
                    self.due.insert(uri, Instant::now() + SETTLE);
                }
            }
            DidSaveTextDocument::METHOD => {
                // A save can change what *other* open files see, since they
                // read their components from disk. Recheck everything open.
                let now = Instant::now();
                for uri in self.docs.keys() {
                    self.due.insert(uri.clone(), now);
                }
            }
            DidCloseTextDocument::METHOD => {
                let p: lsp_types::DidCloseTextDocumentParams = serde_json::from_value(note.params)?;
                let uri = p.text_document.uri;
                self.docs.remove(&uri);
                self.due.remove(&uri);
                publish(connection, uri, Vec::new(), None)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Hand the worker the next document that is due, if it is idle.
    fn start_due(&mut self) -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
        if self.running.is_some() {
            return Ok(());
        }
        let now = Instant::now();
        let next = self
            .due
            .iter()
            .filter(|(_, when)| **when <= now)
            .min_by_key(|(_, when)| **when)
            .map(|(u, _)| u.clone());
        let Some(uri) = next else { return Ok(()) };
        self.due.remove(&uri);
        let Some(doc) = self.docs.get(&uri) else { return self.start_due() };
        // Every open buffer, not just this one: a component being edited is
        // read by the page being checked.
        let job = Job {
            uri: uri.clone(),
            version: doc.version,
            text: doc.text.clone(),
            path: path_of(&uri),
            overlay: self.overlay(),
        };
        self.running = Some(uri);
        self.jobs.send(job)?;
        Ok(())
    }

    /// Publish a finished check, unless its document has moved on or closed
    /// since: a newer check is then already owed, and a stale answer would
    /// draw squiggles at lines that are no longer there.
    fn finish(
        &mut self,
        connection: &Connection,
        done: Done,
    ) -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
        self.running = None;
        if let Some(doc) = self.docs.get(&done.uri) {
            if doc.version == done.version {
                publish(connection, done.uri, done.found, done.version)?;
            }
        }
        Ok(())
    }

    fn handle_request(&mut self, req: Request) -> Response {
        let id = req.id.clone();
        match self.answer(req) {
            Ok(value) => Response::new_ok(id, value),
            Err(Answer::Unknown(method)) => Response::new_err(
                id,
                ErrorCode::MethodNotFound as i32,
                format!("rux lsp does not handle `{method}`"),
            ),
            Err(Answer::Bad(message)) => {
                Response::new_err(id, ErrorCode::InvalidParams as i32, message)
            }
        }
    }

    fn answer(&mut self, req: Request) -> Result<serde_json::Value, Answer> {
        fn params<R: lsp_types::request::Request>(req: Request) -> Result<(RequestId, R::Params), Answer> {
            req.extract::<R::Params>(R::METHOD).map_err(|e| Answer::Bad(format!("{e:?}")))
        }
        let json = |v: serde_json::Result<serde_json::Value>| v.map_err(|e| Answer::Bad(e.to_string()));
        match req.method.as_str() {
            Completion::METHOD => {
                let (_, p) = params::<Completion>(req)?;
                let at = p.text_document_position;
                let Some((text, offset)) = self.locate(&at.text_document.uri, at.position) else {
                    return Ok(serde_json::Value::Null);
                };
                let components = self.components_of(&at.text_document.uri);
                let mut items = features::complete(text, offset, &components);
                if let Some(range) = features::completion_range(text, offset) {
                    for item in &mut items {
                        let new_text = item.insert_text.take().unwrap_or_else(|| item.label.clone());
                        item.text_edit = Some(CompletionTextEdit::Edit(TextEdit { range, new_text }));
                    }
                }
                json(serde_json::to_value(CompletionResponse::Array(items)))
            }
            HoverRequest::METHOD => {
                let (_, p) = params::<HoverRequest>(req)?;
                let at = p.text_document_position_params;
                let Some((text, offset)) = self.locate(&at.text_document.uri, at.position) else {
                    return Ok(serde_json::Value::Null);
                };
                let components = self.components_of(&at.text_document.uri);
                json(serde_json::to_value(features::hover(text, offset, &components)))
            }
            DocumentSymbolRequest::METHOD => {
                let (_, p) = params::<DocumentSymbolRequest>(req)?;
                let Some(doc) = self.docs.get(&p.text_document.uri) else {
                    return Ok(serde_json::Value::Null);
                };
                json(serde_json::to_value(DocumentSymbolResponse::Nested(symbols::outline(&doc.text))))
            }
            GotoDefinition::METHOD => {
                let (_, p) = params::<GotoDefinition>(req)?;
                let at = p.text_document_position_params;
                let uri = at.text_document.uri.clone();
                let Some((text, offset)) = self.locate(&uri, at.position) else {
                    return Ok(serde_json::Value::Null);
                };
                let found = diagnostics::with_overlay(self.overlay(), || {
                    symbols::definition(text, offset, &path_of(&uri))
                });
                json(serde_json::to_value(found.map(GotoDefinitionResponse::Scalar)))
            }
            FoldingRangeRequest::METHOD => {
                let (_, p) = params::<FoldingRangeRequest>(req)?;
                let Some(doc) = self.docs.get(&p.text_document.uri) else {
                    return Ok(serde_json::Value::Null);
                };
                json(serde_json::to_value(folding::ranges(&doc.text)))
            }
            Formatting::METHOD => {
                let (_, p) = params::<Formatting>(req)?;
                let Some(doc) = self.docs.get(&p.text_document.uri) else {
                    return Ok(serde_json::Value::Null);
                };
                // `rux fmt`'s default indent, not the editor's tab size: an
                // editor that formats differently from `rux fmt --check` is the
                // disagreement `rux.format.indent: auto` exists to prevent.
                // And `rux fmt`'s import spelling, from the nearest `rux.toml`
                // above the file. A manifest that will not read leaves the
                // buffer alone, as `rux fmt` refuses to format then too.
                let dir = path_of(&p.text_document.uri);
                let dir = dir.parent().unwrap_or_else(|| std::path::Path::new("."));
                let imports = match crate::fmt::imports_for(dir) {
                    Ok(imports) => imports,
                    Err(e) => return Err(Answer::Bad(e)),
                };
                let formatted =
                    rux_fmt::reindent_with(&doc.text, crate::fmt::Indent::default().as_str(), imports);
                if formatted == doc.text {
                    return json(serde_json::to_value(Vec::<TextEdit>::new()));
                }
                let index = LineIndex::new(&doc.text);
                let range = index.range(&doc.text, 0, doc.text.len());
                json(serde_json::to_value(vec![TextEdit { range, new_text: formatted }]))
            }
            other => Err(Answer::Unknown(other.to_string())),
        }
    }

    /// Every open buffer, in front of the disk, for the runtime to read.
    fn overlay(&self) -> diagnostics::Overlay {
        diagnostics::Overlay::new(self.docs.iter().map(|(u, d)| (path_of(u), d.text.as_str())))
    }

    /// The tags this document's imports make writable in its template. See
    /// [`components_of`].
    fn components_of(&self, uri: &Url) -> Vec<String> {
        components_of(&path_of(uri), self.overlay())
    }

    /// The text of an open document and the byte offset of `pos` in it.
    fn locate(&self, uri: &Url, pos: lsp_types::Position) -> Option<(&str, usize)> {
        let doc = self.docs.get(uri)?;
        let index = LineIndex::new(&doc.text);
        Some((doc.text.as_str(), index.offset(&doc.text, pos)))
    }
}

enum Answer {
    Unknown(String),
    Bad(String),
}

fn publish(
    connection: &Connection,
    uri: Url,
    diagnostics: Vec<lsp_types::Diagnostic>,
    version: Option<i32>,
) -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
    let params = PublishDiagnosticsParams { uri, diagnostics, version };
    let note = Notification::new(PublishDiagnostics::METHOD.to_string(), params);
    connection.sender.send(Message::Notification(note))?;
    Ok(())
}

/// The tags `path`'s imports make writable in its template, as the runtime
/// resolves them: a `use` of a component, and not of a script module (which
/// has no template) or of the app's Rust (which names no file).
pub(crate) fn components_of(path: &std::path::Path, overlay: diagnostics::Overlay) -> Vec<String> {
    diagnostics::with_overlay(overlay, || {
        rux_runtime::imports_of(path)
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, file)| !rux_runtime::is_module_file(file))
            .map(|(tag, _)| tag.replace('_', "-"))
            .collect()
    })
}

/// The path a document is checked at. An unsaved buffer (`untitled:`) has
/// none, so it is checked as though it sat in the working directory, where its
/// `use` lines resolve if they resolve anywhere.
fn path_of(uri: &Url) -> PathBuf {
    uri.to_file_path().unwrap_or_else(|_| {
        std::env::current_dir().unwrap_or_default().join("untitled.rux")
    })
}
