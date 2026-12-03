import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

const source = fs.readFileSync(new URL('../ui/app.js', import.meta.url), 'utf8');
const element = extra => ({ textContent: '', dataset: {}, value: '', addEventListener() {}, focus() {}, setAttribute() {}, ...extra });

function clientCard(client) {
  const key = element();
  const status = element();
  const message = element();
  const credential = element();
  const submit = element();
  const editor = element({ hidden: true });
  const actions = ['apply', 'update_key', 'cancel_key_edit'];
  const buttons = actions.map(action => element({ dataset: { action }, disabled: false }));
  const card = {
    dataset: { client },
    querySelector: selector => ({
      '[data-status]': status, '[data-message]': message, '[data-credential]': credential,
      '[data-key]': key, '[data-key-editor]': editor, '[data-key-submit]': submit,
    })[selector] ?? buttons.find(button => selector === `[data-action="${button.dataset.action}"]`),
    querySelectorAll: () => buttons,
  };
  editor.closest = selector => selector === '[data-key-editor]' ? editor : card;
  return { card, key, status, credential, editor, message, buttons };
}

async function boot({ refreshFails = false, update = { state: 'current', message: '当前暂无可用更新' } } = {}) {
  const codex = clientCard('codex');
  const claude = clientCard('claude');
  const globals = {
    '#sandbox': element({ hidden: true }), '#global-status': element(), '#app-version': element(),
    '#update-status': element(), '[data-action="check_update"]': element(),
    '[data-action="install_update"]': element({ hidden: true }),
    '[data-client="codex"]': codex.card, '[data-client="claude"]': claude.card,
  };
  const listeners = {};
  const calls = [];
  let inspections = 0;
  const initial = { client: 'codex', installed: true, configured: false, automatic: true };
  const other = { ...initial, client: 'claude' };
  const context = vm.createContext({
    window: { confirm: () => true, __TAURI__: { core: { invoke: async (command, args) => {
      calls.push({ command, args });
      if (command === 'app_version') return '0.1.5';
      if (command === 'check_update') {
        if (update instanceof Error) throw update;
        return update;
      }
      if (command === 'operate') return { state: 'restart_pending', message: '配置已写入，客户端仍在运行。' };
      if (inspections++ === 0) return { sandbox: false, clients: [initial, other] };
      if (refreshFails) throw new Error('fixture-status-unavailable');
      return { sandbox: false, clients: [{ ...initial, configured: true, configuration_state: 'configured',
        restart_state: 'pending', key_mask: '••••A001' }, other] };
    } } } },
    document: {
      querySelector: selector => globals[selector], querySelectorAll: () => [codex.key, claude.key],
      addEventListener: (event, listener) => { listeners[event] = listener; },
    },
  });
  vm.runInContext(source, context);
  await new Promise(resolve => setImmediate(resolve));
  return {
    codex, claude, globals, calls,
    click: (view, action) => listeners.click({ target: { closest: () => ({ dataset: { action }, closest: () => view?.card }) } }),
    submit: view => listeners.submit({ target: view.editor, preventDefault() {} }),
  };
}

test('the card only shows its Key editor after an explicit action and cancellation clears the draft', async () => {
  const view = await boot();
  assert.equal(view.codex.editor.hidden, true);
  assert.equal(view.claude.editor.hidden, true);
  await view.click(view.codex, 'apply');
  assert.equal(view.codex.editor.hidden, false);
  assert.equal(view.claude.editor.hidden, true);
  assert.equal(view.calls.some(call => call.command === 'operate'), false);
  view.codex.key.value = 'unsaved';
  await view.click(view.codex, 'cancel_key_edit');
  assert.equal(view.codex.editor.hidden, true);
  assert.equal(view.codex.key.value, '');
});

async function apply(options) {
  const view = await boot(options);
  await view.click(view.codex, 'apply');
  await view.click(view.claude, 'apply');
  view.codex.key.value = 'codex-fixture';
  view.claude.key.value = 'claude-fixture';
  await view.submit(view.codex);
  return view;
}

test('applying one card submits and clears only its own Key editor', async () => {
  const view = await apply();
  const { args } = view.calls.find(call => call.command === 'operate');
  assert.equal(args.client, 'codex');
  assert.equal(args.key, 'codex-fixture');
  assert.equal(view.codex.editor.hidden, true);
  assert.equal(view.codex.key.value, '');
  assert.equal(view.claude.editor.hidden, false);
  assert.equal(view.claude.key.value, 'claude-fixture');
});

test('a committed configuration with a pending restart displays its true state and masked Key', async () => {
  const view = await apply();
  assert.match(view.codex.status.textContent, /待重启/);
  assert.match(view.codex.credential.textContent, /A001/);
  assert.match(view.codex.message.textContent, /仍在运行/);
});

test('a refresh failure leaves the completed action result visible', async () => {
  const view = await apply({ refreshFails: true });
  assert.match(view.codex.status.textContent, /待重启/);
  assert.match(view.codex.message.textContent, /仍在运行/);
  assert.match(view.globals['#global-status'].textContent, /fixture-status-unavailable/);
});

test('startup reports an available update without installing it', async () => {
  const view = await boot({ update: { state: 'available', version: '0.1.6', message: '可更新到 0.1.6' } });
  assert.equal(view.calls.filter(call => call.command === 'check_update').length, 1);
  assert.equal(view.calls.some(call => call.command === 'install_update'), false);
  assert.equal(view.globals['#app-version'].textContent, 'v0.1.5');
  assert.equal(view.globals['[data-action="install_update"]'].hidden, false);
  assert.equal(view.globals['[data-action="install_update"]'].title, '更新到 v0.1.6');
  assert.equal(view.globals['#update-status'].textContent, '');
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
