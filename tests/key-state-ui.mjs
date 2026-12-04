import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

const source = fs.readFileSync(new URL('../ui/app.js', import.meta.url), 'utf8');
const element = extra => ({ textContent: '', dataset: {}, value: '', addEventListener() {}, focus() {},
  setAttribute() {}, toggleAttribute() {}, ...extra });

function clientCard(client, name) {
  const status = element();
  const note = element();
  const credential = element();
  const model = element();
  const buttons = ['apply', 'prepare_installer', 'show_status'].map(action => element({ dataset: { action } }));
  const card = { dataset: { client, name }, querySelectorAll: () => buttons,
    querySelector: selector => ({ '[data-status]': status, '[data-note]': note, '[data-credential]': credential, '[data-model]': model })[selector],
  };
  return { card, status, note, credential, model };
}

async function boot({ refreshFails = false, saved = false, downloadFails = false,
  update = { state: 'current', message: '当前暂无可用更新' } } = {}) {
  const codex = clientCard('codex', 'Codex');
  const claude = clientCard('claude', 'Claude');
  const key = element();
  const keyError = element();
  const keySubmit = element();
  const cancel = element();
  const editorDownload = element();
  const keyHint = element();
  const statusButtons = new Map(['copy_profile', 'confirm_import', 'confirm_restore', 'download', 'close_status', 'confirm_action']
    .map(action => [`[data-action="${action}"]`, element()]));
  const statusDialog = element({ open: false,
    showModal() { this.open = true; },
    close() { this.open = false; },
    querySelectorAll: () => Array.from(statusButtons.values()),
    querySelector: selector => statusButtons.get(selector) ?? globals[selector],
  });
  const form = { closest: () => form };
  const editor = element({ open: false, callbacks: {},
    showModal() { this.open = true; },
    close() { this.open = false; this.callbacks.close?.(); },
    addEventListener(event, listener) { this.callbacks[event] = listener; },
    querySelector: selector => ({ '[data-action="cancel_key_edit"]': cancel, '[data-action="download"]': editorDownload,
      '#key-hint': keyHint })[selector],
  });
  const globals = {
    '#sandbox': element({ hidden: true }), '#global-status': element(), '#app-version': element(),
    '#update-status': element(), '[data-action="install_update"]': element({ hidden: true }),
    '#key-editor': editor, '#client-key': key, '#key-submit': keySubmit, '#key-error': keyError,
    '#client-status': statusDialog, '#client-status-title': element(), '#client-status-detail': element(),
    '#client-profile': element(), '#profile-path': element(),
    '[data-client="codex"]': codex.card, '[data-client="claude"]': claude.card,
  };
  const listeners = {};
  const calls = [];
  let inspections = 0;
  const initial = { client: 'codex', installed: true, configured: saved, automatic: true,
    key_mask: saved ? '••••A001' : null };
  const other = { ...initial, client: 'claude', configured: false, key_mask: null };
  const context = vm.createContext({
    setInterval, clearInterval,
    navigator: { userAgent: 'Windows' },
    window: { confirm: () => assert.fail('Unexpected native confirmation'), __TAURI__: { core: {
      Channel: class {}, invoke: async (command, args) => {
      calls.push({ command, args });
      if (command === 'app_version') return '0.1.5';
      if (command === 'check_update') {
        if (update instanceof Error) throw update;
        return update;
      }
      if (command === 'operate') return args.action === 'test_inference'
        ? { state: 'verified' } : { state: 'restart_pending', message: '配置已写入，客户端仍在运行。' };
      if (command === 'prepare_installer') return downloadFails
        ? { phase: 'failed', message: '当前暂无安装包，可使用官方下载。' } : { phase: 'ready', message: '下载成功。' };
      if (command === 'launch_installer') return { phase: 'waiting', message: '请完成安装。' };
      if (command === 'open_download' || command === 'install_update') return;
      if (inspections++ === 0) return { sandbox: false, clients: [initial, other] };
      if (refreshFails) throw new Error('fixture-status-unavailable');
      return { sandbox: false, clients: [{ ...initial, configured: true, configuration_state: 'configured',
        restart_state: 'pending', model: 'korvexor/auto', key_mask: '••••A001' }, other] };
    } } } },
    document: {
      querySelector: selector => globals[selector],
      addEventListener: (event, listener) => { listeners[event] = listener; },
    },
  });
  vm.runInContext(source, context);
  await new Promise(resolve => setImmediate(resolve));
  return {
    codex, claude, globals, calls, editor, key, keyHint, statusDialog, statusButtons, editorDownload,
    click: (view, action, dialog) => listeners.click({ target: { closest: () => ({ dataset: { action },
      closest: selector => selector === '[data-client]' ? view?.card :
        selector === '#client-status' && dialog === statusDialog ? statusDialog :
          selector === '#key-editor' && dialog === editor ? editor : null }) } }),
    submit: () => listeners.submit({ target: form, preventDefault() {} }),
  };
}

test('a single configuration editor opens on demand and cancels without retaining the draft', async () => {
  const view = await boot();
  assert.equal(view.editor.open, false);
  assert.equal(view.statusDialog.open, false);
  await view.click(view.codex, 'apply');
  assert.match(view.keyHint.textContent, /重启/);
  assert.equal(view.editor.open, true);
  assert.equal(view.editor.dataset.client, 'codex');
  assert.equal(view.calls.some(call => call.command === 'operate'), false);
  view.key.value = 'unsaved';
  await view.click(null, 'cancel_key_edit');
  assert.equal(view.editor.open, false);
  assert.equal(view.key.value, '');
  assert.equal(view.statusDialog.open, false);
  await view.click(view.claude, 'apply');
  assert.equal(view.editor.dataset.client, 'claude');
  assert.equal(view.key.value, '');
});

async function apply(options) {
  const view = await boot(options);
  await view.click(view.codex, 'apply');
  if (!options?.saved) view.key.value = 'codex-fixture';
  await view.submit();
  return view;
}

test('a committed configuration closes the editor and shows its pending restart and masked Key', async () => {
  const view = await apply();
  const { args } = view.calls.find(call => call.command === 'operate');
  assert.equal(args.client, 'codex');
  assert.equal(args.key, 'codex-fixture');
  assert.equal(view.editor.open, false);
  assert.equal(view.key.value, '');
  assert.match(view.codex.status.textContent, /待重启/);
  assert.match(view.codex.credential.textContent, /A001/);
  assert.equal(view.claude.credential.textContent, '');
  assert.equal(view.codex.model.textContent, 'Auto');
  assert.equal(view.claude.model.textContent, '');
});

test('editing an existing configuration can keep the stored Key', async () => {
  const view = await apply({ saved: true });
  assert.equal(view.calls.find(call => call.command === 'operate').args.key, null);
});

test('a refresh failure leaves the completed action result visible', async () => {
  const view = await apply({ refreshFails: true });
  assert.equal(view.codex.status.textContent, '待重启');
  assert.equal(view.codex.note.textContent, '待重启');
  assert.match(view.globals['#global-status'].textContent, /fixture-status-unavailable/);
});

test('download authority uses the stored Key and the same button opens the prepared installer', async () => {
  const view = await boot({ saved: true });
  await view.click(view.codex, 'prepare_installer');
  const { args } = view.calls.find(call => call.command === 'prepare_installer');
  assert.equal(args.client, 'codex');
  assert.equal(args.key, null);
  assert.equal(view.editor.open, false);
  await view.click(view.codex, 'prepare_installer');
  assert.equal(view.calls.find(call => call.command === 'launch_installer').args.client, 'codex');
});

test('a failed download remains a card status and does not reopen the Key editor', async () => {
  const view = await boot({ saved: true, downloadFails: true });
  await view.click(view.codex, 'prepare_installer');
  assert.equal(view.codex.note.textContent, '下载未完成');
  assert.equal(view.editor.open, false);
  assert.equal(view.statusDialog.open, true);
  assert.match(view.globals['#client-status-detail'].textContent, /暂无安装包/);
  assert.equal(view.statusButtons.get('[data-action="download"]').hidden, false);
  await view.click(null, 'download', view.statusDialog);
  assert.equal(view.statusDialog.open, false);
  assert.equal(view.calls.find(call => call.command === 'open_download').args.client, 'codex');
  assert.equal('key' in view.calls.find(call => call.command === 'open_download').args, false);
});

test('the official install route needs no Key even when the Key editor opens first', async () => {
  const view = await boot();
  await view.click(view.codex, 'prepare_installer');
  assert.equal(view.editorDownload.hidden, false);
  await view.click(null, 'download', view.editor);
  assert.equal(view.editor.open, false);
  assert.deepEqual(view.calls.filter(call => call.command.includes('download')).map(call => call.command),
    ['open_download']);
});

test('manual restart confirms once in the application and leaves details on the card', async () => {
  const view = await boot({ saved: true });
  await view.click(view.codex, 'restart');
  assert.equal(view.calls.some(call => call.command === 'operate'), false);
  assert.equal(view.statusDialog.open, true);
  await view.click(null, 'confirm_action', view.statusDialog);
  assert.equal(view.codex.note.textContent, '待重启');
  assert.equal(view.statusDialog.open, false);
  await view.click(view.codex, 'show_status');
  assert.equal(view.statusDialog.open, true);
  assert.match(view.globals['#client-status-detail'].textContent, /客户端仍在运行/);
  assert.equal(view.statusButtons.get('[data-action="download"]').hidden, true);
});

test('startup reports an available update without installing it', async () => {
  const view = await boot({ update: { state: 'available', version: '0.1.6', message: '可更新到 0.1.6' } });
  assert.equal(view.calls.filter(call => call.command === 'check_update').length, 1);
  assert.equal(view.calls.some(call => call.command === 'install_update'), false);
  assert.match(view.globals['#app-version'].textContent, /^v\d+\.\d+\.\d+$/);
  assert.equal(view.globals['[data-action="install_update"]'].hidden, false);
  assert.equal(view.globals['[data-action="install_update"]'].title, '更新到 v0.1.6');
  assert.equal(view.globals['#update-status'].textContent, '');
  await view.click(null, 'install_update');
  assert.equal(view.calls.some(call => call.command === 'install_update'), false);
  assert.equal(view.statusDialog.open, true);
  await view.click(null, 'confirm_action', view.statusDialog);
  assert.equal(view.calls.find(call => call.command === 'install_update').args.version, '0.1.6');
  assert.equal(view.statusDialog.open, false);
});

test('connection test sends one request from the explicit card action', async () => {
  const view = await boot({ saved: true });
  await view.click(view.codex, 'test_inference');
  assert.equal(view.calls.filter(call => call.args?.action === 'test_inference').length, 1);
  assert.equal(view.statusDialog.open, false);
  assert.equal(view.codex.note.textContent, '连接正常');
});

test('startup stays quiet when the update service is unavailable and the version button can retry', async () => {
  const view = await boot({ update: new Error('offline fixture') });
  assert.equal(view.calls.filter(call => call.command === 'check_update').length, 1);
  assert.equal(view.globals['[data-action="install_update"]'].hidden, true);
  assert.equal(view.globals['#update-status'].textContent, '');
  await view.click(null, 'check_update');
  assert.equal(view.calls.filter(call => call.command === 'check_update').length, 2);
  assert.match(view.globals['#update-status'].textContent, /offline fixture/);
});
