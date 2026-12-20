// Does `activate()` actually run, and does it register everything?
//
// This is the test that was missing, and its absence cost six rounds of "the
// fix does not work" against code that was correct in isolation. Providers were
// verified by calling them directly; nothing checked that the editor ever
// reaches them. Two separate faults hid behind that gap:
//
//   1. `activationEvents` was absent from `package.json`, so VS Code never
//      called `activate()` at all when a `.rux` file was opened.
//   2. An exception part-way through `activate()` leaves everything registered
//      after the throw silently missing, with no error the user ever sees. The
//      symptom is "some features work and others do not", which reads as a bug
//      in the missing feature.
//
// So: run `activate` against a stand-in for the VS Code API and assert on what
// it registered. A mock is exactly right here — what is under test is the
// wiring, not the editor.

const test = require('node:test');
const assert = require('node:assert');
const path = require('path');

/**
 * A stand-in for the VS Code API surface `activate` touches.
 *
 * Deliberately complete rather than minimal: a missing method throws, and a
 * throw is indistinguishable from the bug this file exists to catch. Anything
 * added to `extension.js` that needs a new API will fail here first, which is
 * the point.
 */
function makeVscode(record, config = {}) {
  const disposable = { dispose() {} };
  const event = () => disposable;
  return {
    workspace: {
      getConfiguration: () => ({
        get: (key, fallback) => (key in config ? config[key] : key === 'path' ? 'rux' : fallback),
      }),
      onDidOpenTextDocument: event,
      onDidSaveTextDocument: event,
      onDidCloseTextDocument: event,
      onDidChangeTextDocument: event,
      onDidChangeConfiguration: event,
      textDocuments: [],
      getWorkspaceFolder: () => undefined,
      openTextDocument: async () => ({}),
    },
    window: {
      showInformationMessage: () => {},
      showWarningMessage: () => {},
      showErrorMessage: () => {},
      createTerminal: () => ({ show() {}, sendText() {}, dispose() {}, exitStatus: undefined }),
      showTextDocument: async () => ({}),
      activeTextEditor: undefined,
      onDidChangeTextEditorSelection: event,
      onDidChangeActiveTextEditor: event,
    },
    languages: {
      createDiagnosticCollection: () => ({ dispose() {}, set() {}, delete() {}, clear() {} }),
      registerCompletionItemProvider: () => (record.providers.push('completion'), disposable),
      registerHoverProvider: () => (record.providers.push('hover'), disposable),
      registerDefinitionProvider: () => (record.providers.push('definition'), disposable),
      registerDocumentSymbolProvider: () => (record.providers.push('symbols'), disposable),
      registerDocumentFormattingEditProvider: () => (record.providers.push('formatter'), disposable),
      registerFoldingRangeProvider: () => (record.providers.push('folding'), disposable),
      registerDocumentSemanticTokensProvider: () => (record.providers.push('semantic'), disposable),
      registerCodeActionsProvider: () => (record.providers.push('codeActions'), disposable),
      // Re-declared as the cursor moves between sections, so that Ctrl+/ writes
      // the comment the section's language actually has. See `comments.js`.
      setLanguageConfiguration: () => (record.providers.push('languageConfiguration'), disposable),
    },
    commands: {
      registerCommand: (id) => (record.commands.push(id), disposable),
    },
    CompletionItem: class {
      constructor(label, kind) {
        this.label = label;
        this.kind = kind;
      }
    },
    CompletionItemKind: new Proxy({}, { get: (_t, k) => String(k) }),
    SnippetString: class {
      constructor(value) {
        this.value = value;
      }
    },
    MarkdownString: class {
      constructor(value) {
        this.value = value;
      }
      appendMarkdown(v) {
        this.value = (this.value || '') + v;
        return this;
      }
    },
    Hover: class {},
    Range: class {},
    Position: class {},
    Location: class {},
    Diagnostic: class {
      constructor(range, message, severity) {
        this.range = range;
        this.message = message;
        this.severity = severity;
      }
    },
    DiagnosticRelatedInformation: class {
      constructor(location, message) {
        this.location = location;
        this.message = message;
      }
    },
    DiagnosticSeverity: { Error: 0, Warning: 1, Information: 2, Hint: 3 },
    CodeActionKind: { QuickFix: 'quickfix' },
    DocumentSymbol: class {},
    SymbolKind: new Proxy({}, { get: (_t, k) => String(k) }),
    TextEdit: { replace: () => ({}) },
    SemanticTokensLegend: class {
      constructor(types, modifiers) {
        this.tokenTypes = types;
        this.tokenModifiers = modifiers;
      }
    },
    SemanticTokensBuilder: class {
      constructor() {
        this.pushed = [];
      }
      push(...args) {
        this.pushed.push(args);
      }
      build() {
        return { data: this.pushed };
      }
    },
    Uri: { file: (p) => ({ fsPath: p, scheme: 'file' }), parse: (u) => ({ toString: () => u }) },
  };
}

/** Run `activate` with the stand-in in place of the real `vscode` module. */
function activate(config) {
  const record = { commands: [], providers: [], threw: null };
  const vscode = makeVscode(record, config);

  const Module = require('module');
  const realResolve = Module._resolveFilename;
  Module._resolveFilename = function (request, ...rest) {
    if (request === 'vscode') return 'vscode';
    return realResolve.call(this, request, ...rest);
  };
  require.cache.vscode = { id: 'vscode', filename: 'vscode', loaded: true, exports: vscode };

  // A fresh copy, so one test's activation does not satisfy another's.
  for (const key of Object.keys(require.cache)) {
    if (key.includes(`${path.sep}editors${path.sep}vscode${path.sep}`)) delete require.cache[key];
  }

  const extension = require('../extension');
  const context = { subscriptions: [] };
  try {
    extension.activate(context);
  } catch (e) {
    record.threw = e;
  } finally {
    Module._resolveFilename = realResolve;
    delete require.cache.vscode;
  }
  record.subscriptions = context.subscriptions.length;
  return record;
}

test('activate() runs to completion', () => {
  const result = activate();
  assert.equal(
    result.threw && result.threw.stack,
    undefined,
    'activate() threw, so everything after the throw was never registered'
  );
});

test('every provider the extension advertises is registered', () => {
  const { providers } = activate();
  for (const name of ['completion', 'hover', 'definition', 'symbols', 'formatter', 'semantic', 'codeActions']) {
    assert.ok(providers.includes(name), `the ${name} provider was never registered`);
  }
});

test('every contributed command is actually registered', () => {
  // A command in `package.json` with no `registerCommand` behind it shows up in
  // menus and fails when clicked. The user hit exactly this: "Run Rux File"
  // appeared in the context menu and "Check Rux File" did not.
  const fs = require('fs');
  const pkg = JSON.parse(
    fs.readFileSync(path.join(__dirname, '..', 'package.json'), 'utf8')
  );
  const contributed = pkg.contributes.commands.map((c) => c.command);
  const { commands } = activate();

  for (const id of contributed) {
    assert.ok(commands.includes(id), `${id} is contributed in package.json but never registered`);
  }
  for (const id of commands) {
    assert.ok(contributed.includes(id), `${id} is registered but not contributed, so nothing can invoke it`);
  }
});

test('activate() still registers everything with the language server on', () => {
  // A path that cannot exist, so no real server is started by a test: the
  // start fails the way a missing binary does, and the extension falls back.
  const result = activate({ 'languageServer.enable': true, path: '/nonexistent/rux-for-test' });
  assert.equal(result.threw && result.threw.stack, undefined);
  for (const name of ['completion', 'hover', 'definition', 'symbols', 'formatter', 'semantic', 'codeActions']) {
    assert.ok(result.providers.includes(name), `the ${name} provider was never registered`);
  }
});

test('a published diagnostic keeps its range, severity and related place', () => {
  const vscode = makeVscode({ commands: [], providers: [] });
  vscode.Range = class {
    constructor(a, b, c, d) {
      this.args = [a, b, c, d];
    }
  };
  vscode.Location = class {
    constructor(uri, range) {
      this.uri = uri;
      this.range = range;
    }
  };
  require.cache.vscode = { id: 'vscode', filename: 'vscode', loaded: true, exports: vscode };
  const { fromProtocol } = require('../extension');
  const d = fromProtocol(vscode, {
    range: { start: { line: 4, character: 6 }, end: { line: 4, character: 21 } },
    severity: 4,
    source: 'rux',
    message: 'in components/stat.rux:3: something',
    relatedInformation: [
      {
        location: { uri: 'file:///p/components/stat.rux', range: { start: { line: 2, character: 0 }, end: { line: 2, character: 0 } } },
        message: 'here',
      },
    ],
  });
  delete require.cache.vscode;
  assert.deepEqual(d.range.args, [4, 6, 4, 21]);
  assert.equal(d.severity, vscode.DiagnosticSeverity.Hint);
  assert.equal(d.source, 'rux');
  assert.equal(d.relatedInformation.length, 1);
  assert.equal(d.relatedInformation[0].location.uri.toString(), 'file:///p/components/stat.rux');
});
