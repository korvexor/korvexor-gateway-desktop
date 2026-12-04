import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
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
      }, 25_000);
      socket.addEventListener('message', receive);
      socket.send(JSON.stringify({
        id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true },
      }));
    });
  }

  function windowState(handle = 0) {
    const state = execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', `
      Add-Type -TypeDefinition @'
      using System;
      using System.Runtime.InteropServices;
      public static class WindowSmoke {
        public struct Point { public int X, Y; }
        public struct Rect { public int Left, Top, Right, Bottom; }
        [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
        [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr window, int index);
        [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
        [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Point point);
      }
'@
      $handle = if (${handle} -eq 0) { (Get-Process -Id ${child.pid}).MainWindowHandle } else { [IntPtr]::new([long]${handle}) }
      if ($handle -eq [IntPtr]::Zero) { throw 'No native window for the desktop app' }
      $style = [WindowSmoke]::GetWindowLong($handle, -16)
      $bounds = [WindowSmoke+Rect]::new()
      $client = [WindowSmoke+Point]::new()
      if (![WindowSmoke]::GetWindowRect($handle, [ref]$bounds) -or ![WindowSmoke]::ClientToScreen($handle, [ref]$client)) {
        throw 'Could not inspect native window bounds'
      }
      @{ handle = $handle.ToInt64(); minimized = [WindowSmoke]::IsIconic($handle); caption = ($client.Y - $bounds.Top) -gt 1;
         maximizable = ($style -band 0x00010000) -ne 0 } | ConvertTo-Json -Compress
    `], { encoding: 'utf8', windowsHide: true });
    return JSON.parse(state);
  }

  const { handle, ...initialState } = windowState();
  assert.deepEqual(initialState, { minimized: false, caption: false, maximizable: false });
  await evaluate(`document.querySelector('[data-action="minimize_window"]').click(); true`);
  let minimized = false;
  for (let attempt = 0; attempt < 5 && !minimized; attempt += 1) {
    minimized = windowState(handle).minimized;
    if (!minimized) await delay(120);
  }
  if (!minimized) {
    const details = await evaluate(`({ status: document.querySelector('#global-status').textContent,
      version: document.querySelector('#app-version').textContent, native: typeof window.__TAURI__?.window?.getCurrentWindow })`);
    assert.fail('the window bar button must minimize the real window: ' + JSON.stringify(details));
  }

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
    assert.equal(windowState(handle).minimized, false, 'second launch must bring the first window back');
  } finally {
    if (duplicate.exitCode === null) duplicate.kill();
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
    const key = document.querySelector('#client-key');
    const editor = document.querySelector('#key-editor');
    const keyError = document.querySelector('#key-error');
    const dimensions = () => [codex.offsetHeight, claude.offsetHeight, document.documentElement.scrollHeight];
    const original = dimensions();
    if (original[0] !== original[1] || original[2] > window.innerHeight) throw Error('Card heights or viewport scroll are inconsistent');
    async function click(card, action, isDone) {
      const button = card.querySelector('[data-action="' + action + '"]');
      const message = card.querySelector('[data-note]');
      await waitFor(() => !button.disabled, () => action + ' is disabled: ' + message?.textContent);
      button.click();
      await waitFor(isDone, () => action + ' did not complete: ' + message?.textContent);
    }
    async function submit(value, finished) {
      key.value = value;
      key.dispatchEvent(new Event('input'));
      await waitFor(() => !document.querySelector('#key-submit').disabled, () => 'Key submit is disabled');
      editor.querySelector('form').requestSubmit();
      await waitFor(() => finished() || keyError.textContent, () => 'Key action did not complete');
      if (keyError.textContent) throw Error(keyError.textContent);
    }
    if (editor.open) throw Error('The configuration dialog should start closed');
    await click(codex, 'apply', () => editor.open);
    if (editor.dataset.client !== 'codex' || document.activeElement !== key) throw Error('The dialog did not focus the selected card');
    if (JSON.stringify(dimensions()) !== JSON.stringify(original)) throw Error('Opening the dialog changed the layout');
    await submit('synthetic-fixture-key', () => !editor.open && codex.querySelector('[data-status]').textContent === '已配置');
    const applied = codex.querySelector('[data-status]').textContent;
    if (codex.querySelector('[data-model]').textContent !== 'Auto') throw Error('The Gateway model was not labeled Auto');
    if (key.value || claude.querySelector('[data-credential]').textContent) throw Error('The configuration affected another card');
    const credential = () => codex.querySelector('[data-credential]').textContent;
    if (!credential().includes('••••-key') || credential().includes('synthetic-fixture-key')) {
      throw Error('The credential readback was not masked');
    }
    await click(codex, 'test_inference', () => codex.querySelector('[data-note]').textContent === '连接正常');
    await click(codex, 'apply', () => editor.open);
    if (key.required) throw Error('The dialog should allow keeping a stored Key');
    await submit('synthetic-rotated-key-2026', () => !editor.open && credential().includes('••••2026'));
    await click(codex, 'restart', () => codex.querySelector('[data-status]').textContent === '已配置');
    await click(codex, 'restore', () => codex.querySelector('[data-status]').textContent === '未配置');
    const restored = codex.querySelector('[data-status]').textContent;
    if (credential()) throw Error('The restored credential is still shown as saved');
    await click(claude, 'apply', () => editor.open);
    await submit('synthetic-claude-key', () => !editor.open && document.querySelector('#client-status').open);
    await click(document.querySelector('#client-status'), 'close_status', () => !document.querySelector('#client-status').open);
    if (JSON.stringify(dimensions()) !== JSON.stringify(original)) throw Error('Card heights changed after the operations');
    const version = await window.__TAURI__.core.invoke('app_version');
    if (document.querySelector('#app-version').textContent !== 'v' + version) throw Error('Version readback failed');
    const updates = document.querySelector('#update-status');
    const updateButton = document.querySelector('[data-action="check_update"]');
    await waitFor(() => !updateButton.disabled, () => 'Update check is disabled');
    if (updates.textContent || !document.querySelector('[data-action="install_update"]').hidden) {
      throw Error('Startup without an upgrade should stay quiet');
    }
    updateButton.click();
    await waitFor(() => updates.textContent.includes('暂未启用'), () => 'Expected disabled update channel: ' + updates.textContent);
    return { applied, restored, claudeProfile: document.querySelector('#profile-path').value };
  })()`);
  assert.equal(result.applied, '已配置');
  assert.equal(result.restored, '未配置');
  assert.match(result.claudeProfile, /Korvexor-Claude-3P\.json$/);
  const closed = once(child, 'exit');
  await evaluate(`setTimeout(() => document.querySelector('[data-action="close_window"]').click(), 50); true`);
  const [code] = await Promise.race([closed, delay(8_000, [null], { ref: false })]);
  assert.equal(code, 0, 'the window bar close button must exit the app');
  process.stdout.write('Frameless Windows controls, client actions and update checks passed in isolated WebView mode.\n');
} finally {
  if (socket?.readyState === WebSocket.OPEN) socket.close();
  if (child.exitCode === null) child.kill();
}
