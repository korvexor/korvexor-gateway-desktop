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

  const duplicate = spawn(program, {
    env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(webviewData, 'duplicate') },
    stdio: 'ignore',
    windowsHide: true,
  });
  try {
    const [code] = await Promise.race([
      once(duplicate, 'exit'),
      delay(8_000, [null], { ref: false }),
    ]);
    assert.equal(code, 0, 'a second launch must exit after notifying the running app');
    assert.equal(child.exitCode, null, 'the first process must stay open');
  } finally {
    if (duplicate.exitCode === null) duplicate.kill();
  }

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
      }, 25_000);
      socket.addEventListener('message', receive);
      socket.send(JSON.stringify({
        id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true },
      }));
    });
  }

  const result = await evaluate(`(async () => {
    async function waitFor(predicate, describe) {
      const deadline = Date.now() + 7_000;
      while (!predicate() && Date.now() < deadline) {
        await new Promise(resolve => setTimeout(resolve, 100));
      }
      if (!predicate()) throw Error(describe());
    }
    await waitFor(() => document.querySelector('#sandbox')?.hidden === false,
      () => 'The isolated UI did not finish loading');
    const sandbox = await window.__TAURI__.core.invoke('status');
    if (!sandbox.sandbox) throw Error('expected a development build outside the install directory');
    const codex = document.querySelector('[data-client="codex"]');
    const claude = document.querySelector('[data-client="claude"]');
    const key = codex.querySelector('[data-key]');
    const claudeKey = claude.querySelector('[data-key]');
    async function click(card, action, isDone) {
      const button = card.querySelector('[data-action="' + action + '"]');
      const message = card.querySelector('[data-message]');
      await waitFor(() => !button.disabled, () => action + ' is disabled: ' + message.textContent);
      button.click();
      await waitFor(() => isDone() || message.hasAttribute('data-error'),
        () => action + ' did not complete: ' + message.textContent);
      if (message.hasAttribute('data-error')) throw Error(action + ' failed: ' + message.textContent);
    }
    key.value = 'synthetic-fixture-key';
    claudeKey.value = 'synthetic-claude-key';
    key.dispatchEvent(new Event('input'));
    await click(codex, 'apply', () => codex.querySelector('[data-status]').textContent === '已配置');
    const applied = codex.querySelector('[data-status]').textContent;
    if (key.value || claudeKey.value !== 'synthetic-claude-key') throw Error('Key fields were not isolated');
    const credential = () => codex.querySelector('[data-credential]').textContent;
    if (!credential().includes('••••-key') || credential().includes('synthetic-fixture-key')) {
      throw Error('The credential readback was not masked');
    }
    await click(codex, 'test_key', () => codex.querySelector('[data-message]').textContent.includes('验证通过'));
    await click(codex, 'test_inference', () => codex.querySelector('[data-message]').textContent.includes('模拟推理验证'));
    key.value = 'synthetic-rotated-key-2026';
    key.dispatchEvent(new Event('input'));
    await click(codex, 'update_key', () =>
      credential().includes('••••2026') && codex.querySelector('[data-status]').textContent === '待重启');
    await click(codex, 'restart', () => codex.querySelector('[data-status]').textContent === '已配置');
    await click(codex, 'restore', () => codex.querySelector('[data-status]').textContent === '已安装');
    const restored = codex.querySelector('[data-status]').textContent;
    if (credential() !== '未保存 Korvexor Key') throw Error('The restored credential is still shown as saved');
    await click(claude, 'apply', () => !claude.querySelector('[data-profile]').hidden);
    const version = await window.__TAURI__.core.invoke('app_version');
    if (document.querySelector('#app-version').textContent !== 'v' + version) throw Error('Version readback failed');
    const updates = document.querySelector('#update-status');
    const updateButton = document.querySelector('[data-action="check_update"]');
    await waitFor(() => !updateButton.disabled, () => 'Update check is disabled');
    updateButton.click();
    await waitFor(() => updates.textContent.includes('暂未启用'), () => 'Expected disabled update channel: ' + updates.textContent);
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
