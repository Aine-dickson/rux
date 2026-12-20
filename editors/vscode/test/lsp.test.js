// The language-server client in `lsp.js`.
//
// Three layers: the framing, which is pure; the client against a fake process,
// which checks the order of the conversation; and, when a `rux` binary has been
// built in this checkout, the client against the real server. The last is the
// one that would have caught a server and a client that each pass their own
// tests and disagree about the wire.

const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const path = require('path');
const { EventEmitter } = require('events');
const { spawn } = require('child_process');
const { FrameReader, frame, start } = require('../lsp');

test('frames split across chunks are reassembled', () => {
  const reader = new FrameReader();
  const wire = Buffer.concat([frame({ a: 1 }), frame({ b: '€uro' })]);
  const out = [];
  for (let i = 0; i < wire.length; i += 7) out.push(...reader.push(wire.slice(i, i + 7)));
  assert.deepEqual(out, [{ a: 1 }, { b: '€uro' }]);
});

test('content length counts bytes, so multi-byte text is not cut short', () => {
  const one = frame({ s: '𝄞€' });
  const header = one.toString('utf8').split('\r\n')[0];
  const body = JSON.stringify({ s: '𝄞€' });
  assert.equal(header, `Content-Length: ${Buffer.byteLength(body)}`);
  assert.notEqual(Buffer.byteLength(body), body.length);
});

/** A stand-in for a spawned `rux lsp`, recording what it was sent. */
function fakeServer() {
  const child = new EventEmitter();
  const reader = new FrameReader();
  child.sent = [];
  child.stdout = new EventEmitter();
  child.stderr = new EventEmitter();
  child.stdin = {
    write(chunk) {
      for (const m of reader.push(chunk)) {
        child.sent.push(m);
        if (m.method === 'initialize') {
          setImmediate(() => child.stdout.emit('data', frame({ jsonrpc: '2.0', id: m.id, result: { capabilities: {} } })));
        }
        if (m.method === 'shutdown') {
          setImmediate(() => child.stdout.emit('data', frame({ jsonrpc: '2.0', id: m.id, result: null })));
        }
      }
    },
  };
  child.kill = () => child.emit('exit', null);
  return child;
}

test('initialize goes first, documents follow, diagnostics come back', async () => {
  const child = fakeServer();
  const published = [];
  const client = start({
    spawn: () => child,
    command: 'rux',
    onDiagnostics: (uri, d) => published.push([uri, d]),
  });
  client.open('file:///a.rux', '<template></template>');
  client.change('file:///a.rux', '<template><view></template>');
  assert.equal(await client.ready, true);
  await new Promise((r) => setImmediate(r));

  const methods = child.sent.map((m) => m.method);
  assert.deepEqual(methods.slice(0, 4), ['initialize', 'initialized', 'textDocument/didOpen', 'textDocument/didChange']);
  assert.equal(child.sent[3].params.textDocument.version, 2);
  assert.equal(child.sent[3].params.contentChanges[0].text, '<template><view></template>');

  child.stdout.emit('data', frame({
    jsonrpc: '2.0',
    method: 'textDocument/publishDiagnostics',
    params: { uri: 'file:///a.rux', diagnostics: [{ message: 'x' }] },
  }));
  assert.deepEqual(published, [['file:///a.rux', [{ message: 'x' }]]]);

  await client.stop();
  assert.deepEqual(child.sent.slice(-2).map((m) => m.method), ['shutdown', 'exit']);
});

test('a server that cannot start is reported once, as an exit', async () => {
  const child = new EventEmitter();
  child.stdout = new EventEmitter();
  child.stdin = { write() {} };
  const exits = [];
  start({ spawn: () => child, command: 'rux', onExit: (code, error) => exits.push(error && error.code) });
  const missing = Object.assign(new Error('spawn rux ENOENT'), { code: 'ENOENT' });
  child.emit('error', missing);
  child.emit('exit', -2);
  assert.deepEqual(exits, ['ENOENT']);
});

// The real server, when this checkout has built one. `scripts/release.sh
// verify` runs these tests before it builds, so on a clean tree this is
// skipped rather than failed; `cargo test -p ruxlang --test lsp` covers the
// server's side either way.
const built = ['debug', 'release']
  .map((p) => path.join(__dirname, '..', '..', '..', 'target', p, process.platform === 'win32' ? 'rux.exe' : 'rux'))
  .find((p) => fs.existsSync(p));

test('against the real server: an unsaved edit is checked', { skip: !built && 'no rux binary built in this checkout' }, async () => {
  const example = path.join(__dirname, '..', '..', '..', 'examples', 'counter.rux');
  const uri = 'file://' + (process.platform === 'win32' ? '/' : '') + example.replace(/\\/g, '/');
  const text = fs.readFileSync(example, 'utf8');
  const published = [];
  let wake;
  const client = start({
    spawn,
    command: built,
    onDiagnostics: (u, d) => {
      published.push(d);
      if (wake) wake();
    },
    onExit: () => {},
  });
  const next = () => new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('no diagnostics within 20s')), 20000);
    wake = () => {
      clearTimeout(timer);
      wake = null;
      resolve(published[published.length - 1]);
    };
  });
  const supported = await client.ready;
  if (!supported) {
    // A binary from before `rux lsp` existed treats `lsp` as a file name.
    await client.stop();
    return;
  }
  let waiting = next();
  client.open(uri, text);
  assert.deepEqual(await waiting, []);

  const folds = await client.ask('textDocument/foldingRange', { textDocument: { uri } });
  assert.ok(Array.isArray(folds) && folds.length >= 1, JSON.stringify(folds));

  waiting = next();
  client.change(uri, text.replace('</template>', '<view>\n</template>'));
  const found = await waiting;
  assert.equal(found.length, 1);
  assert.equal(found[0].severity, 1);

  await client.stop();
});
