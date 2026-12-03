import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

const source = fs.readFileSync(new URL('../ui/app.js', import.meta.url), 'utf8');
const element = extra => ({ textContent: '', dataset: {}, value: '', ...extra });

async function apply({ refreshFails = false } = {}) {
  const key = element({ value: 'fixture-key', addEventListener() {} });
  const sandbox = element({ hidden: true });
  const status = element();
  const message = element();
  const credential = element();
  const globalStatus = element();
  const button = element({ dataset: { action: 'apply' } });
  const card = { dataset: { client: 'codex' },
    querySelector: s => ({
      '[data-status]': status, '[data-message]': message, '[data-credential]': credential,
    })[s],
    querySelectorAll: () => [button],
  };
  let inspections = 0;
  const client = { client:'codex', installed:true, configured:false, automatic:true };
  const result = { state:'restart_pending', message:'配置已写入，客户端仍在运行。' };
  const context = vm.createContext({
    window: { confirm: () => true, __TAURI__: { core: { invoke: async command => {
      if (command === 'operate') return result;
      if (inspections++ === 0) return { sandbox:false, clients:[client] };
      if (refreshFails) throw new Error('fixture-status-unavailable');
      return { sandbox:false, clients:[{...client, configured:true, configuration_state:'configured',
        restart_state:'pending', key_mask:'••••A001'}] };
    } } } },
    document: { querySelector: s => ({
      '#key': key, '#sandbox': sandbox, '#global-status': globalStatus, '[data-client="codex"]': card,
    })[s], addEventListener() {} },
    button, card,
  });
  vm.runInContext(source, context);
  await new Promise(resolve => setImmediate(resolve));
  await vm.runInContext('handle({target:{closest: () => ({dataset:button.dataset,closest: () => card})}})', context);
  return {status, message, credential, globalStatus};
}

test('a committed configuration with a pending restart displays its true state and masked key', async () => {
  const view = await apply();
  assert.match(view.status.textContent, /待重启/);
  assert.match(view.credential.textContent, /A001/);
  assert.match(view.message.textContent, /仍在运行/);
});

test('a refresh failure leaves the completed action result visible', async () => {
  const view = await apply({ refreshFails:true });
  assert.match(view.status.textContent, /待重启/);
  assert.match(view.message.textContent, /仍在运行/);
  assert.match(view.globalStatus.textContent, /fixture-status-unavailable/);
});
