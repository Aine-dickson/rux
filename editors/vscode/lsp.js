// A language-server client for `rux lsp`, in plain JavaScript.
//
// The usual way to talk to a language server from VS Code is the
// `vscode-languageclient` package, which means a `node_modules` folder, a
// bundler, and a build step. This extension has none of those and has said why
// (see "Tier 1" in `docs/06-roadmap.md`: the toolchain that looked unavoidable
// was not). The protocol it needs here is small: start the server, tell it what
// is open and what changed, and draw the diagnostics it publishes. That is a
// framing parser and a few messages, and it is all this file does.
//
// Completion, hover, the outline and go-to-definition stay with the
// extension's own providers in VS Code, which are older, richer and tested
// against this editor. The server offers them too, for every other editor
// (Neovim, Helix, Zed); VS Code takes the two things it could not do before:
// checking the buffer as you type rather than the file when you save, and
// folding by the file's structure rather than its indentation.

/**
 * Split a byte stream into protocol messages.
 *
 * Each message is `Content-Length: N\r\n\r\n` followed by N bytes of JSON.
 * Data arrives in arbitrary chunks, so `push` keeps whatever is left over and
 * returns only the messages that are complete. Pure, so it can be tested
 * without a process.
 */
class FrameReader {
  constructor() {
    this.buffer = Buffer.alloc(0);
  }

  /** Add a chunk; return every complete message, parsed. */
  push(chunk) {
    this.buffer = Buffer.concat([this.buffer, Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk)]);
    const messages = [];
    for (;;) {
      const headerEnd = this.buffer.indexOf('\r\n\r\n');
      if (headerEnd === -1) break;
      const header = this.buffer.slice(0, headerEnd).toString('ascii');
      const match = /Content-Length:\s*(\d+)/i.exec(header);
      if (!match) {
        // Not a header this client understands. Drop it rather than stall on
        // it forever.
        this.buffer = this.buffer.slice(headerEnd + 4);
        continue;
      }
      const length = Number(match[1]);
      const start = headerEnd + 4;
      // Content-Length counts bytes, not characters: a `€` in a message is
      // three of them. Slicing a string here would cut a message short.
      if (this.buffer.length < start + length) break;
      const body = this.buffer.slice(start, start + length).toString('utf8');
      this.buffer = this.buffer.slice(start + length);
      try {
        messages.push(JSON.parse(body));
      } catch (e) {
        // A body that is not JSON is the server's bug, and skipping it keeps
        // the rest of the stream readable.
      }
    }
    return messages;
  }
}

/** Frame one message for the wire. */
function frame(message) {
  const body = Buffer.from(JSON.stringify(message), 'utf8');
  return Buffer.concat([Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, 'ascii'), body]);
}

/**
 * Start `command lsp --stdio` and speak to it.
 *
 * `spawn` is `child_process.spawn`, passed in so a test can hand over a fake.
 * `onDiagnostics(uri, diagnostics)` receives what the server publishes, in
 * protocol form. `onExit(code)` is called once if the server goes away, which
 * is the caller's cue to fall back to `rux check`.
 *
 * Returns `{ ready, open, change, close, stop }`. Documents are identified by
 * URI string and sent whole on every change, which is the sync the server asks
 * for.
 */
function start({ spawn, command, cwd, onDiagnostics, onExit, log }) {
  const say = log || (() => {});
  let child;
  try {
    child = spawn(command, ['lsp', '--stdio'], { cwd, stdio: ['pipe', 'pipe', 'pipe'] });
  } catch (e) {
    // A synchronous throw is rare (a bad argument); a missing binary arrives
    // as an `error` event below.
    setImmediate(() => onExit && onExit(null, e));
    return { ready: Promise.resolve(false), open() {}, change() {}, close() {}, stop() {} };
  }

  const reader = new FrameReader();
  const pending = new Map();
  let nextId = 1;
  let alive = true;
  let exited = false;
  const versions = new Map();

  const finish = (code, error) => {
    if (exited) return;
    exited = true;
    alive = false;
    for (const { reject } of pending.values()) reject(new Error('rux lsp exited'));
    pending.clear();
    if (onExit) onExit(code, error);
  };

  child.on('error', (e) => finish(null, e));
  child.on('exit', (code) => finish(code));
  if (child.stderr) child.stderr.on('data', (d) => say(String(d)));
  child.stdout.on('data', (chunk) => {
    for (const message of reader.push(chunk)) {
      if (message.id !== undefined && pending.has(message.id) && !message.method) {
        const { resolve, reject } = pending.get(message.id);
        pending.delete(message.id);
        if (message.error) reject(new Error(message.error.message));
        else resolve(message.result);
      } else if (message.method === 'textDocument/publishDiagnostics') {
        const { uri, diagnostics } = message.params || {};
        if (uri && onDiagnostics) onDiagnostics(uri, diagnostics || []);
      } else if (message.id !== undefined && message.method) {
        // A request from the server. It sends none today; answering with
        // "not handled" keeps the protocol honest if it ever does.
        send({ jsonrpc: '2.0', id: message.id, error: { code: -32601, message: 'not handled' } });
      }
    }
  });

  function send(message) {
    if (!alive) return;
    try {
      child.stdin.write(frame(message));
    } catch (e) {
      finish(null, e);
    }
  }

  function request(method, params) {
    const id = nextId++;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      send({ jsonrpc: '2.0', id, method, params });
    });
  }

  function notify(method, params) {
    send({ jsonrpc: '2.0', method, params });
  }

  // Nothing else may be sent until the server has answered `initialize`, so
  // every document call waits on this.
  const ready = request('initialize', {
    processId: process.pid,
    clientInfo: { name: 'Ruxlang for VS Code' },
    rootUri: null,
    capabilities: {
      textDocument: { publishDiagnostics: { relatedInformation: true, versionSupport: true } },
    },
  }).then(
    () => {
      notify('initialized', {});
      return true;
    },
    () => false
  );

  return {
    ready,
    open(uri, text) {
      versions.set(uri, 1);
      ready.then((ok) => ok && notify('textDocument/didOpen', {
        textDocument: { uri, languageId: 'rux', version: 1, text },
      }));
    },
    change(uri, text) {
      const version = (versions.get(uri) || 1) + 1;
      versions.set(uri, version);
      ready.then((ok) => ok && notify('textDocument/didChange', {
        textDocument: { uri, version },
        contentChanges: [{ text }],
      }));
    },
    save(uri) {
      ready.then((ok) => ok && notify('textDocument/didSave', { textDocument: { uri } }));
    },
    close(uri) {
      versions.delete(uri);
      ready.then((ok) => ok && notify('textDocument/didClose', { textDocument: { uri } }));
    },
    /**
     * Send a request about an open document and resolve with its result, or
     * with `null` if the server cannot answer. Used for folding, which VS Code
     * asks for itself and which the server works out from the structure.
     */
    ask(method, params) {
      return ready.then((ok) => (ok ? request(method, params) : null)).catch(() => null);
    },
    /** Ask the server to shut down, and kill it if it does not. */
    stop() {
      if (!alive) return Promise.resolve();
      const kill = setTimeout(() => {
        try { child.kill(); } catch (e) { /* already gone */ }
      }, 2000);
      return request('shutdown', null)
        .then(() => notify('exit', null), () => {})
        .finally(() => clearTimeout(kill));
    },
  };
}

module.exports = { FrameReader, frame, start };
