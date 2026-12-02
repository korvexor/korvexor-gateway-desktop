import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtemp } from 'node:fs/promises';
import { createServer } from 'node:net';
import { basename, dirname, join, resolve } from 'node:path';
import { once } from 'node:events';
import { setTimeout as delay } from 'node:timers/promises';

const program = resolve(process.argv[2] ?? 'target/release/korvexor-gateway-desktop.exe');
assert.match(basename(dirname(program)), /^(debug|release)$/);
assert.equal(basename(dirname(dirname(program))), 'target');

const reservation = createServer();
reservation.listen(0, '127.0.0.1');
await once(reservation, 'listening');
const port = reservation.address().port;
await new Promise((done) => reservation.close(done));
const webviewData = await mkdtemp(join(resolve('target'), 'webview-smoke-'));
const child = spawn(program, {
  env: {
    ...process.env,
    WEBVIEW2_USER_DATA_FOLDER: webviewData,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port} --remote-debugging-address=127.0.0.1`,
  },
  stdio: 'ignore',
  windowsHide: true,
});

let socket;
try {
  let page;
  for (let attempt = 0; attempt < 60 && !page; attempt += 1) {
    const pages = await fetch(`http://127.0.0.1:${port}/json/list`, {
      signal: AbortSignal.timeout(600),
    }).then((response) => response.json()).catch(() => []);
    page = pages.find((candidate) => candidate.type === 'page' &&
      candidate.url.startsWith('http://tauri.localhost'));
    if (!page) await delay(180);
  }
  assert.ok(page, 'Tauri WebView did not start');
  socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((done, fail) => {
    socket.addEventListener('open', done, { once: true });
    socket.addEventListener('error', fail, { once: true });
  });

  let sequence = 0;
  async function evaluate(expression) {
    const id = ++sequence;
    return new Promise((done, fail) => {
      function receive(event) {
        const message = JSON.parse(event.data);
        if (message.id !== id) return;
        socket.removeEventListener('message', receive);
        clearTimeout(timeout);
        if (message.error || message.result.exceptionDetails) {
          fail(new Error(JSON.stringify(message.error ?? message.result.exceptionDetails)));
        } else {
          done(message.result.result.value);
        }
      }
      const timeout = setTimeout(() => {
        socket.removeEventListener('message', receive);
        fail(new Error('WebView evaluation timed out'));
      }, 6_000);
      socket.addEventListener('message', receive);
      socket.send(JSON.stringify({
        id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true },
      }));
    });
  }

  const result = await evaluate(`(async () => {
    for (let i = 0; i < 30 && document.querySelector('#sandbox')?.hidden; i++) {
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    const sandbox = await window.__TAURI__.core.invoke('status');
    if (!sandbox.sandbox) throw Error('expected a development build outside the install directory');
    const codex = document.querySelector('[data-client="codex"]');
    const key = document.querySelector('#key');
    key.value = 'synthetic-fixture-key';
    key.dispatchEvent(new Event('input'));
    codex.querySelector('[data-action="apply"]').click();
    for (let i = 0; i < 30 && codex.querySelector('[data-status]').textContent !== '已配置'; i++) {
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    const applied = codex.querySelector('[data-status]').textContent;
    codex.querySelector('[data-action="restore"]').click();
    for (let i = 0; i < 30 && codex.querySelector('[data-status]').textContent !== '已安装'; i++) {
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    const restored = codex.querySelector('[data-status]').textContent;
    const claude = document.querySelector('[data-client="claude"]');
    key.value = 'synthetic-fixture-key';
    key.dispatchEvent(new Event('input'));
    claude.querySelector('[data-action="apply"]').click();
    for (let i = 0; i < 30 && claude.querySelector('[data-profile]').hidden; i++) {
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    return { applied, restored, claudeProfile: claude.querySelector('#profile-path').value };
  })()`);
  assert.equal(result.applied, '已配置');
  assert.equal(result.restored, '已安装');
  assert.match(result.claudeProfile, /Korvexor-Claude-3P\.json$/);
  process.stdout.write('Windows WebView smoke check passed in the isolated desktop mode.\n');
} finally {
  socket?.close();
  child.kill();
}
