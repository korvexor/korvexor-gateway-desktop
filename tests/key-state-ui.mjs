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
  const buttons = ['apply', 'prepare_installer', 'cancel_installer', 'open_installer', 'show_status']
    .map(action => element({
      dataset: { action },
      hidden: action === 'cancel_installer' || action === 'open_installer',
    }));
  const buttonMap = Object.fromEntries(buttons.map(button => [button.dataset.action, button]));
  const labels = Object.fromEntries(buttons.map(button => [button.dataset.action, element()]));
  const card = { dataset: { client, name }, querySelectorAll: () => buttons,
    querySelector: selector => labels[selector.match(/^\[data-action="([^"]+)"\] span$/)?.[1]] ??
      ({ '[data-status]': status, '[data-note]': note, '[data-credential]': credential, '[data-model]': model })[selector],
  };
  return { card, status, note, credential, model, labels, buttons: buttonMap };
}

async function boot({ refreshFails = false, saved = false, downloadFails = false, installed = true,
  installerPhase = 'ready', prepareHook, savedProgress, installUpdateHook,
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
    '[data-action="cancel_update"]': element({ hidden: true }),
    '#key-editor': editor, '#client-key': key, '#key-submit': keySubmit, '#key-error': keyError,
    '#client-status': statusDialog, '#client-status-title': element(), '#client-status-detail': element(),
    '#client-profile': element(), '#profile-path': element(),
    '[data-client="codex"]': codex.card, '[data-client="claude"]': claude.card,
  };
  const listeners = {};
  const calls = [];
  let inspections = 0;
  const initial = { client: 'codex', installed, configured: saved, automatic: true,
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
      if (command === 'prepare_installer') {
        if (prepareHook) return prepareHook(args);
        return downloadFails
          ? { phase: 'failed', message: '当前暂无安装包，可使用官方下载。' } : { phase: installerPhase, message: '安装计划已检查。' };
      }
      if (command === 'cancel_installer') return true;
      if (command === 'cancel_update') return;
      if (command === 'installer_progress') return savedProgress?.[args.client] ?? null;
      if (command === 'open_installer') return { phase: 'ready', message: '已打开下载目录。' };
      if (command === 'install_update') {
        if (installUpdateHook) return installUpdateHook(args);
        return;
      }
      if (command === 'open_download') return;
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

test('installed and missing clients can both download full packages for manual installation', async () => {
  const missing = await boot({ installed: false });
  assert.equal(missing.codex.labels.prepare_installer.textContent, '下载 Codex');
  const existing = await boot({ saved: true });
  assert.equal(existing.codex.labels.prepare_installer.textContent, '下载 Codex');
  await existing.click(existing.codex, 'prepare_installer');
  assert.equal(existing.codex.note.textContent, '下载完成');
  assert.equal(existing.calls.filter(call => call.command === 'launch_installer').length, 0);
});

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

test('download uses the saved Key and only opens the folder when explicitly requested', async () => {
  const view = await boot({ saved: true });
  await view.click(view.codex, 'prepare_installer');
  const { args } = view.calls.find(call => call.command === 'prepare_installer');
  assert.equal(args.client, 'codex');
  assert.equal(args.key, null);
  assert.equal(view.editor.open, false);
  assert.equal(view.statusDialog.open, false);
  assert.equal(view.calls.some(call => call.command === 'launch_installer'), false);
  await view.click(view.codex, 'open_installer');
  assert.equal(view.calls.find(call => call.command === 'open_installer').args.client, 'codex');
  assert.equal(view.calls.filter(call => call.command === 'prepare_installer').length, 1);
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

test('in-flight download can be cancelled while busy and finishes as cancelled without error dialog', async () => {
  let resolveDownload;
  const view = await boot({
    saved: true,
    prepareHook: () => new Promise(resolve => { resolveDownload = resolve; }),
  });
  const pending = view.click(view.codex, 'prepare_installer');
  await new Promise(resolve => setImmediate(resolve));
  await view.click(view.codex, 'cancel_installer');
  assert.equal(view.calls.filter(call => call.command === 'cancel_installer').length, 1);
  resolveDownload({ phase: 'cancelled', message: '已取消本次下载。' });
  await pending;
  assert.equal(view.codex.note.textContent, '已取消');
  assert.equal(view.statusDialog.open, false);
});

test('startup hydrates previously saved installer folder so open button appears after restart', async () => {
  const view = await boot({
    savedProgress: {
      codex: { phase: 'ready', message: '版本 26.1201.5006.0 已保存到 D:/Downloads/Korvexor/codex。' },
    },
  });
  assert.equal(view.codex.note.textContent, '下载完成');
  assert.equal(view.codex.buttons.open_installer.hidden, false);
  assert.equal(view.claude.buttons.open_installer.hidden, true);
});

test('in-flight self-update can be cancelled while busy and stale update version triggers automatic recheck', async () => {
  let rejectUpdate;
  const view = await boot({
    update: { state: 'available', version: '0.1.12', message: '可更新到 0.1.12' },
    installUpdateHook: () => new Promise((_, reject) => { rejectUpdate = reject; }),
  });
  await view.click(null, 'install_update');
  const installing = view.click(null, 'confirm_action', view.statusDialog);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(view.globals['[data-action="cancel_update"]'].hidden, false);
  await view.click(null, 'cancel_update');
  assert.equal(view.calls.filter(call => call.command === 'cancel_update').length, 1);
  rejectUpdate('下载已取消');
  await installing;
  assert.equal(view.globals['#update-status'].textContent, '已取消更新。');
  assert.equal('error' in view.globals['#update-status'].dataset, false);

  const stale = await boot({
    update: { state: 'available', version: '0.1.12', message: '可更新到 0.1.12' },
    installUpdateHook: () => Promise.reject('可用版本已变化，请重新检查更新'),
  });
  await stale.click(null, 'install_update');
  await stale.click(null, 'confirm_action', stale.statusDialog);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(stale.calls.filter(call => call.command === 'check_update').length, 2);
});

function makeSummary(overrides = {}) {
  return {
    signed_in: false,
    email: null,
    tenant_id: null,
    tenant_name: null,
    tier: null,
    workspace_mode: 'signed_out',
    call_ready: false,
    has_byok_credential: false,
    has_gateway_api_key: false,
    trial_enabled: false,
    trial_provisioned: false,
    trial_total_tokens: 0,
    trial_used_tokens: 0,
    trial_remaining_tokens: 0,
    trial_expire_at: null,
    trial_exhausted: false,
    requests_30d: 0,
    saved_tokens_30d: 0,
    saved_pct_30d: 0,
    console_url: 'https://console.korvexor.cn',
    upgrade_url: 'https://console.korvexor.cn/billing',
    bind_provider_url: 'https://console.korvexor.cn/providers',
    degraded: false,
    ...overrides,
  };
}

async function bootAccount({
  summary = makeSummary(),
  clients: initialClients,
  onStatus,
  onRegister,
  onVerify,
  onResend,
  onLogin,
  onLogout,
  onAutoApply,
  onOpenLink,
  onPrepareInstaller,
} = {}) {
  const codex = clientCard('codex', 'Codex');
  const claude = clientCard('claude', 'Claude');
  const key = element();
  const keyError = element();
  const keySubmit = element();
  const cancel = element();
  const editorDownload = element();
  const keyHint = element();
  const editorAccountText = element();
  const editorQuickRegister = element({ dataset: { action: 'editor_quick_register' }, hidden: false });
  const editorAutoApply = element({ dataset: { action: 'editor_auto_apply' }, hidden: true });
  const statusButtons = new Map(['copy_profile', 'confirm_import', 'confirm_restore', 'download', 'close_status', 'confirm_action']
    .map(action => [`[data-action="${action}"]`, element()]));
  const statusDialog = element({
    open: false,
    showModal() { this.open = true; },
    close() { this.open = false; },
    querySelectorAll: () => Array.from(statusButtons.values()),
    querySelector: selector => statusButtons.get(selector) ?? globals[selector],
  });
  const keyEditorForm = { closest: selector => selector === '[data-key-editor]' ? keyEditorForm : null };
  const editor = element({
    open: false,
    callbacks: {},
    showModal() { this.open = true; },
    close() { this.open = false; this.callbacks.close?.(); },
    addEventListener(event, listener) { this.callbacks[event] = listener; },
    querySelector: selector => ({
      '[data-action="cancel_key_edit"]': cancel,
      '[data-action="download"]': editorDownload,
      '[data-action="editor_quick_register"]': editorQuickRegister,
      '[data-action="editor_auto_apply"]': editorAutoApply,
      '#editor-account-text': editorAccountText,
      '#key-hint': keyHint,
    })[selector] ?? globals[selector],
  });

  const attrElement = (extra = {}) => {
    const attrs = {};
    return element({
      attrs,
      style: {},
      setAttribute(name, value) { attrs[name] = String(value); },
      getAttribute(name) { return attrs[name]; },
      ...extra,
    });
  };

  const accountTriggerLabel = element();
  const accountTrigger = attrElement({
    querySelector: selector => selector === 'span' ? accountTriggerLabel : null,
  });
  const onboardingBar = attrElement({ dataset: { tone: 'promo' } });
  const onboardingTitle = element();
  const onboardingSub = element();
  const onboardingPrimary = attrElement({ dataset: { action: 'onboarding_primary' } });
  const onboardingSecondary = attrElement({ dataset: { action: 'onboarding_secondary' } });
  const onboardingTertiary = attrElement({ dataset: { action: 'onboarding_tertiary' }, hidden: true });

  const tabRegister = attrElement({ dataset: { action: 'account_tab_register' } });
  const tabLogin = attrElement({ dataset: { action: 'account_tab_login' } });
  const accountTabs = element();
  const accountError = element();
  const registerEmail = element();
  const registerPassword = element();
  const registerSubmit = element();
  const emailExistsRow = element({ hidden: true });
  const switchLoginBtn = element({ dataset: { action: 'account_switch_login' }, hidden: true });
  const registerForm = attrElement({
    dataset: { accountForm: 'register' },
    hidden: false,
    closest: selector => selector === '[data-account-form]' ? registerForm : null,
  });

  const verifyEmail = element();
  const verifyCode = element();
  const verifyHint = element();
  const verifySubmit = element();
  const resendBtn = element({ dataset: { action: 'account_resend' } });
  const verifyForm = attrElement({
    dataset: { accountForm: 'verify' },
    hidden: true,
    closest: selector => selector === '[data-account-form]' ? verifyForm : null,
  });

  const loginEmail = element();
  const loginPassword = element();
  const loginSubmit = element();
  const turnstileBox = element({ hidden: true });
  const turnstileMessage = element();
  const webLoginBtn = element({ dataset: { action: 'open_web_login' } });
  const loginForm = attrElement({
    dataset: { accountForm: 'login' },
    hidden: true,
    closest: selector => selector === '[data-account-form]' ? loginForm : null,
  });

  const profilePanel = element({ hidden: true });
  const profileEmail = element();
  const profileWorkspace = element();
  const profileTier = element();
  const profileUsage = element();
  const trialMeter = attrElement({ hidden: true });
  const trialText = element();
  const trialFill = attrElement();
  const closeAccountBtn = element({ dataset: { action: 'close_account' } });
  const backRegisterBtn = element({ dataset: { action: 'account_back_register' } });
  const accountRefreshBtn = element({ dataset: { action: 'account_refresh' } });
  const accountLogoutBtn = element({ dataset: { action: 'account_logout' } });

  const accountDialogButtons = [
    closeAccountBtn, tabRegister, tabLogin, switchLoginBtn, registerSubmit,
    resendBtn, backRegisterBtn, verifySubmit, webLoginBtn, loginSubmit,
    accountRefreshBtn, accountLogoutBtn,
  ];
  const accountDialog = attrElement({
    open: false,
    callbacks: {},
    showModal() { this.open = true; },
    close() { this.open = false; this.callbacks.close?.(); },
    addEventListener(event, listener) { this.callbacks[event] = listener; },
    querySelectorAll: selector => selector === 'button' ? accountDialogButtons : [],
    querySelector: selector => globals[selector],
  });

  const globals = {
    '#sandbox': element({ hidden: true }),
    '#global-status': element(),
    '#app-version': element(),
    '#update-status': element(),
    '[data-action="install_update"]': element({ hidden: true }),
    '[data-action="cancel_update"]': element({ hidden: true }),
    '#key-editor': editor,
    '#client-key': key,
    '#key-submit': keySubmit,
    '#key-error': keyError,
    '#editor-account-bar': element(),
    '#editor-account-text': editorAccountText,
    '[data-action="editor_quick_register"]': editorQuickRegister,
    '[data-action="editor_auto_apply"]': editorAutoApply,
    '#client-status': statusDialog,
    '#client-status-title': element(),
    '#client-status-detail': element(),
    '#client-profile': element(),
    '#profile-path': element(),
    '[data-client="codex"]': codex.card,
    '[data-client="claude"]': claude.card,
    '#account-trigger': accountTrigger,
    '#onboarding-bar': onboardingBar,
    '#onboarding-title': onboardingTitle,
    '#onboarding-sub': onboardingSub,
    '[data-action="onboarding_primary"]': onboardingPrimary,
    '[data-action="onboarding_secondary"]': onboardingSecondary,
    '[data-action="onboarding_tertiary"]': onboardingTertiary,
    '#account-dialog': accountDialog,
    '#account-dialog-title': element(),
    '#account-tabs': accountTabs,
    '[data-action="account_tab_register"]': tabRegister,
    '[data-action="account_tab_login"]': tabLogin,
    '#account-error': accountError,
    '#account-register-form': registerForm,
    '#account-register-email': registerEmail,
    '#account-register-password': registerPassword,
    '#account-register-submit': registerSubmit,
    '#account-email-exists-row': emailExistsRow,
    '[data-action="account_switch_login"]': switchLoginBtn,
    '#account-verify-form': verifyForm,
    '#account-verify-email': verifyEmail,
    '#account-verify-code': verifyCode,
    '#account-verify-hint': verifyHint,
    '#account-verify-submit': verifySubmit,
    '#account-resend': resendBtn,
    '#account-login-form': loginForm,
    '#account-login-email': loginEmail,
    '#account-login-password': loginPassword,
    '#account-login-submit': loginSubmit,
    '#account-turnstile': turnstileBox,
    '#account-turnstile-message': turnstileMessage,
    '[data-action="open_web_login"]': webLoginBtn,
    '#account-profile-panel': profilePanel,
    '#account-profile-email': profileEmail,
    '#account-profile-workspace': profileWorkspace,
    '#account-profile-tier': profileTier,
    '#account-profile-usage': profileUsage,
    '#account-trial-meter': trialMeter,
    '#account-trial-text': trialText,
    '#account-trial-fill': trialFill,
  };

  let currentSummary = summary;
  let currentClients = initialClients ?? [
    { client: 'codex', installed: true, configured: false, automatic: true, key_mask: null },
    { client: 'claude', installed: true, configured: false, automatic: false, key_mask: null },
  ];
  const calls = [];
  const listeners = {};
  const intervals = new Map();
  let nextIntervalId = 1;

  const context = vm.createContext({
    setInterval: (fn, ms) => {
      const id = nextIntervalId++;
      intervals.set(id, { fn, ms });
      return id;
    },
    clearInterval: id => {
      intervals.delete(id);
    },
    navigator: { userAgent: 'Windows' },
    window: {
      confirm: () => assert.fail('Unexpected native confirmation'),
      __TAURI__: {
        core: {
          Channel: class {},
          invoke: async (command, args) => {
            calls.push({ command, args: args && typeof args === 'object' ? { ...args } : args });
            if (command === 'app_version') return '0.1.5';
            if (command === 'check_update') return { state: 'current', message: '当前暂无可用更新' };
            if (command === 'installer_progress') return null;
            if (command === 'status') {
              return onStatus ? onStatus() : { sandbox: false, clients: currentClients };
            }
            if (command === 'account_summary') return currentSummary;
            if (command === 'account_register') return onRegister(args);
            if (command === 'account_verify_email') {
              const next = await onVerify(args);
              currentSummary = next;
              return next;
            }
            if (command === 'account_resend_code') return onResend(args);
            if (command === 'account_login') {
              const res = await onLogin(args);
              if (res.summary) currentSummary = res.summary;
              return res;
            }
            if (command === 'account_logout') {
              const next = onLogout ? await onLogout() : makeSummary();
              currentSummary = next;
              return next;
            }
            if (command === 'account_auto_apply') {
              const res = await onAutoApply(args);
              if (res.summary) currentSummary = res.summary;
              return res;
            }
            if (command === 'open_account_link') {
              if (onOpenLink) return onOpenLink(args);
              return;
            }
            if (command === 'prepare_installer') {
              return onPrepareInstaller ? onPrepareInstaller(args) : { phase: 'ready', message: '下载完成' };
            }
            if (command === 'operate') {
              return { state: 'restart_pending', message: '配置已写入，客户端仍在运行。' };
            }
            return;
          },
        },
      },
    },
    document: {
      querySelector: selector => globals[selector],
      addEventListener: (event, listener) => { listeners[event] = listener; },
    },
  });

  vm.runInContext(source, context);
  await new Promise(resolve => setImmediate(resolve));

  return {
    codex, claude, globals, calls, editor, key, keyError, statusDialog, accountDialog,
    accountTrigger, accountTriggerLabel, onboardingBar, onboardingTitle, onboardingSub,
    onboardingPrimary, onboardingSecondary, onboardingTertiary,
    tabRegister, tabLogin, accountTabs, accountError,
    registerForm, registerEmail, registerPassword, emailExistsRow, switchLoginBtn,
    verifyForm, verifyEmail, verifyCode, verifyHint, resendBtn,
    loginForm, loginEmail, loginPassword, turnstileBox, turnstileMessage,
    profilePanel, profileEmail, profileWorkspace, profileTier, profileUsage, trialMeter, trialText, trialFill,
    editorAccountText, editorQuickRegister, editorAutoApply,
    setClients(next) { currentClients = next; },
    setSummary(next) { currentSummary = next; },
    tickIntervals(times = 1) {
      for (let i = 0; i < times; i++) {
        for (const entry of Array.from(intervals.values())) entry.fn();
      }
    },
    activeIntervalCount: () => intervals.size,
    click: (view, action, dialog) => {
      const btn = globals[`[data-action="${action}"]`] ?? { dataset: { action }, disabled: false };
      return listeners.click({
        target: {
          closest: () => ({
            dataset: { action },
            disabled: Boolean(btn.disabled),
            closest: selector => selector === '[data-client]' ? view?.card :
              selector === '#client-status' && dialog === statusDialog ? statusDialog :
                selector === '#key-editor' && dialog === editor ? editor :
                  selector === '#account-dialog' && dialog === accountDialog ? accountDialog : null,
          }),
        },
      });
    },
    submitKey: () => listeners.submit({ target: keyEditorForm, preventDefault() {} }),
    submitForm: formEl => listeners.submit({ target: formEl, preventDefault() {} }),
  };
}

test('onboarding bar renders all 5 commercial states with exact tones, metrics, and actions', async () => {
  // State 1: Signed out & no client configured (promo)
  const promo = await bootAccount();
  assert.equal(promo.onboardingBar.dataset.tone, 'promo');
  assert.equal(promo.onboardingTitle.textContent, '邮箱注册即领 10 万免费体验 Token');
  assert.match(promo.onboardingSub.textContent, /1 分钟接通 Codex \/ Claude/);
  assert.equal(promo.onboardingPrimary.textContent, '免费邮箱注册');
  assert.equal(promo.onboardingSecondary.textContent, '登录');
  assert.equal(promo.onboardingSecondary.hidden, false);
  assert.equal(promo.onboardingTertiary.hidden, true);
  assert.equal(promo.accountTriggerLabel.textContent, '登录 / 注册');

  await promo.click(null, 'onboarding_secondary');
  assert.equal(promo.accountDialog.open, true);
  assert.equal(promo.loginForm.hidden, false);
  assert.equal(promo.registerForm.hidden, true);
  promo.accountDialog.close();

  // State 2: Signed in & trial active with 30d AST savings + unconfigured client -> one-click configure
  const trial = await bootAccount({
    summary: makeSummary({
      signed_in: true,
      email: 'alice@korvexor.cn',
      tenant_name: 'Alice Space',
      tier: 'free',
      workspace_mode: 'trial',
      trial_enabled: true,
      trial_provisioned: true,
      trial_total_tokens: 100000,
      trial_used_tokens: 15000,
      trial_remaining_tokens: 85000,
      trial_exhausted: false,
      requests_30d: 18,
      saved_tokens_30d: 34000,
      saved_pct_30d: 40,
    }),
  });
  assert.equal(trial.onboardingBar.dataset.tone, 'active');
  assert.equal(trial.onboardingTitle.textContent, 'Free 体验包 · 剩余 85,000 / 100,000 Token');
  assert.equal(trial.onboardingSub.textContent, '近 30 天 18 次调用 · AST 已省 40%');
  assert.equal(trial.onboardingPrimary.textContent, '一键配置');
  assert.equal(trial.onboardingSecondary.textContent, '控制台 ↗');
  assert.equal(trial.onboardingTertiary.textContent, '升级');
  assert.equal(trial.onboardingTertiary.hidden, false);
  assert.equal(trial.accountTrigger.dataset.signedIn, 'true');
  assert.equal(trial.accountTriggerLabel.textContent, 'alice@korvexor.cn');

  // State 3a: Trial exhausted (amber warn)
  const exhausted = await bootAccount({
    summary: makeSummary({
      signed_in: true,
      email: 'alice@korvexor.cn',
      tier: 'free',
      workspace_mode: 'trial',
      trial_total_tokens: 100000,
      trial_used_tokens: 100000,
      trial_remaining_tokens: 0,
      trial_exhausted: true,
    }),
  });
  assert.equal(exhausted.onboardingBar.dataset.tone, 'warn');
  assert.equal(exhausted.onboardingTitle.textContent, '体验额度已用完');
  assert.equal(exhausted.onboardingPrimary.textContent, '升级 / 绑自有 Key ↗');
  assert.equal(exhausted.onboardingSecondary.textContent, '刷新');
  assert.equal(exhausted.onboardingTertiary.hidden, true);
  await exhausted.click(null, 'onboarding_primary');
  assert.equal(exhausted.calls.find(c => c.command === 'open_account_link').args.url, 'https://console.korvexor.cn/providers');

  // State 3b: setup_required (amber warn)
  const setupRequired = await bootAccount({
    summary: makeSummary({
      signed_in: true,
      email: 'bob@korvexor.cn',
      tier: 'free',
      workspace_mode: 'setup_required',
      trial_exhausted: false,
    }),
  });
  assert.equal(setupRequired.onboardingBar.dataset.tone, 'warn');
  assert.equal(setupRequired.onboardingTitle.textContent, '工作区尚未启用模型');

  // State 4a: BYOK / paid with 30d metrics (all clients configured)
  const byok = await bootAccount({
    summary: makeSummary({
      signed_in: true,
      email: 'pro@korvexor.cn',
      tenant_name: 'Acme Studio',
      tier: 'pro',
      workspace_mode: 'byok',
      requests_30d: 42,
      saved_tokens_30d: 120000,
      saved_pct_30d: 35,
    }),
    clients: [
      { client: 'codex', installed: true, configured: true, automatic: true, key_mask: '••••A001' },
      { client: 'claude', installed: true, configured: true, automatic: false, key_mask: '••••B002' },
    ],
  });
  assert.equal(byok.onboardingBar.dataset.tone, 'active');
  assert.equal(byok.onboardingTitle.textContent, 'Pro · Acme Studio');
  assert.equal(byok.onboardingSub.textContent, '近 30 天 42 次调用 · AST 已省 120,000 Token');
  assert.equal(byok.onboardingPrimary.textContent, '控制台 ↗');
  assert.equal(byok.onboardingSecondary.textContent, '刷新');
  assert.equal(byok.onboardingTertiary.hidden, true);

  // State 4b: Basic degraded mode
  const degraded = await bootAccount({
    summary: makeSummary({
      signed_in: true,
      email: 'legacy@korvexor.cn',
      workspace_mode: 'basic',
      degraded: true,
    }),
  });
  assert.equal(degraded.onboardingBar.dataset.tone, 'active');
  assert.equal(degraded.onboardingTitle.textContent, '已登录 · legacy@korvexor.cn');
  assert.match(degraded.onboardingSub.textContent, /基础模式/);

  // State 5: Signed out & already configured locally (muted)
  const localOnly = await bootAccount({
    clients: [
      { client: 'codex', installed: true, configured: true, automatic: true, key_mask: '••••A001' },
      { client: 'claude', installed: true, configured: false, automatic: false, key_mask: null },
    ],
  });
  assert.equal(localOnly.onboardingBar.dataset.tone, 'muted');
  assert.equal(localOnly.onboardingTitle.textContent, '已使用本地 API Key 运行');
  assert.equal(localOnly.onboardingPrimary.textContent, '登录 / 注册');
  assert.equal(localOnly.onboardingSecondary.hidden, true);
  assert.equal(localOnly.onboardingTertiary.hidden, true);
});

test('quick email registration verifies with resend countdown, signs in, and runs one-click auto apply', async () => {
  const signedInSummary = makeSummary({
    signed_in: true,
    email: 'new@korvexor.cn',
    tenant_name: 'Korvexor 体验空间',
    tier: 'free',
    workspace_mode: 'trial',
    trial_enabled: true,
    trial_provisioned: true,
    trial_total_tokens: 100000,
    trial_remaining_tokens: 100000,
  });

  const view = await bootAccount({
    onRegister: async ({ email }) => ({
      status: 'verify_required',
      email,
      retry_after_seconds: 60,
      message: '验证码已发送至邮箱',
      summary: null,
    }),
    onResend: async ({ email }) => ({
      email,
      retry_after_seconds: 45,
      message: '验证码已重新发送',
    }),
    onVerify: async () => signedInSummary,
    onAutoApply: async () => {
      view.setClients([
        { client: 'codex', installed: true, configured: true, automatic: true, restart_state: 'pending', key_mask: '••••9001' },
        { client: 'claude', installed: true, configured: false, automatic: false, configuration_state: 'import_pending',
          profile_path: 'C:/Users/demo/claude-profile.json', key_mask: '••••9002' },
      ]);
      return {
        applied: [
          { client: 'codex', state: 'restart_pending', message: 'Codex 正在运行，请重启生效' },
          { client: 'claude', state: 'import', message: '请导入配置文件', profile_path: 'C:/Users/demo/claude-profile.json' },
        ],
        summary: { ...signedInSummary, has_gateway_api_key: true },
        message: '已完成 2 个客户端的自动配置',
      };
    },
  });

  await view.click(null, 'onboarding_primary');
  assert.equal(view.accountDialog.open, true);
  assert.equal(view.registerForm.hidden, false);

  view.registerEmail.value = 'new@korvexor.cn';
  view.registerPassword.value = 'SecretPass123';
  await view.submitForm(view.registerForm);

  assert.equal(view.calls.find(c => c.command === 'account_register').args.email, 'new@korvexor.cn');
  assert.equal(view.registerPassword.value, '');
  assert.equal(view.verifyForm.hidden, false);
  assert.equal(view.verifyEmail.textContent, 'new@korvexor.cn');
  assert.equal(view.resendBtn.disabled, true);
  assert.equal(view.resendBtn.textContent, '60s 后重发');

  view.tickIntervals(60);
  assert.equal(view.resendBtn.disabled, false);
  assert.equal(view.resendBtn.textContent, '重新发送验证码');

  await view.click(null, 'account_resend', view.accountDialog);
  assert.equal(view.calls.filter(c => c.command === 'account_resend_code').length, 1);
  assert.equal(view.resendBtn.disabled, true);
  assert.equal(view.resendBtn.textContent, '45s 后重发');

  view.verifyCode.value = '123456';
  await view.submitForm(view.verifyForm);

  assert.deepEqual(view.calls.find(c => c.command === 'account_verify_email').args, {
    email: 'new@korvexor.cn',
    code: '123456',
  });
  assert.equal(view.accountDialog.open, false);
  assert.equal(view.activeIntervalCount(), 0);
  assert.equal(view.accountTriggerLabel.textContent, 'new@korvexor.cn');
  assert.equal(view.onboardingPrimary.textContent, '一键配置');

  await view.click(null, 'onboarding_primary');
  assert.deepEqual(view.calls.find(c => c.command === 'account_auto_apply').args, { client: null });
  assert.equal(view.codex.note.textContent, '待重启');
  assert.equal(view.claude.note.textContent, '导入配置');
  assert.equal(view.statusDialog.open, true);
});

test('register email_exists switches to login keeping email and login turnstile_required opens accounts web link', async () => {
  const view = await bootAccount({
    onRegister: async ({ email }) => ({
      status: 'email_exists',
      email,
      retry_after_seconds: 0,
      message: '该邮箱已注册，请直接登录',
      summary: null,
    }),
    onLogin: async ({ email }) => ({
      status: 'turnstile_required',
      email,
      web_login_url: 'https://accounts.korvexor.cn',
      message: '当前需要完成人机验证，请前往网页登录',
      summary: null,
    }),
  });

  await view.click(null, 'open_account');
  view.registerEmail.value = 'existing@korvexor.cn';
  view.registerPassword.value = 'SecretPass123';
  await view.submitForm(view.registerForm);

  assert.match(view.accountError.textContent, /已注册/);
  assert.equal(view.switchLoginBtn.hidden, false);

  await view.click(null, 'account_switch_login', view.accountDialog);
  assert.equal(view.loginForm.hidden, false);
  assert.equal(view.registerForm.hidden, true);
  assert.equal(view.loginEmail.value, 'existing@korvexor.cn');
  assert.equal(view.registerPassword.value, '');

  view.loginPassword.value = 'wrong-pass-1';
  await view.submitForm(view.loginForm);

  assert.equal(view.loginPassword.value, '');
  assert.equal(view.turnstileBox.hidden, false);
  assert.match(view.turnstileMessage.textContent, /人机验证/);

  await view.click(null, 'open_web_login', view.accountDialog);
  assert.deepEqual(view.calls.find(c => c.command === 'open_account_link').args, {
    url: 'https://accounts.korvexor.cn',
  });
});

test('key-editor toggles account shortcuts by auth state and signed-in prepare_installer skips key-editor', async () => {
  // Signed out: editor shows quick register, manual key submission still works
  const signedOut = await bootAccount();
  await signedOut.click(signedOut.codex, 'apply');
  assert.equal(signedOut.editor.open, true);
  assert.equal(signedOut.editorQuickRegister.hidden, false);
  assert.equal(signedOut.editorAutoApply.hidden, true);
  assert.match(signedOut.editorAccountText.textContent, /没有 API Key/);

  await signedOut.click(null, 'editor_quick_register', signedOut.editor);
  assert.equal(signedOut.editor.open, false);
  assert.equal(signedOut.accountDialog.open, true);
  assert.equal(signedOut.registerForm.hidden, false);
  signedOut.accountDialog.close();

  await signedOut.click(signedOut.codex, 'apply');
  signedOut.key.value = 'kvx_manual_key_123456';
  await signedOut.submitKey();
  assert.equal(signedOut.calls.find(c => c.command === 'operate').args.key, 'kvx_manual_key_123456');

  // Signed in: editor shows auto-apply shortcut; prepare_installer skips editor when no key_mask
  const signedInSummary = makeSummary({
    signed_in: true,
    email: 'member@korvexor.cn',
    tier: 'free',
    workspace_mode: 'trial',
    trial_total_tokens: 100000,
    trial_remaining_tokens: 90000,
  });
  const signedIn = await bootAccount({
    summary: signedInSummary,
    onAutoApply: async ({ client }) => ({
      applied: [{ client, state: 'applied', message: '配置已保存' }],
      summary: { ...signedInSummary, has_gateway_api_key: true },
      message: '配置已保存',
    }),
  });

  await signedIn.click(signedIn.codex, 'prepare_installer');
  assert.equal(signedIn.editor.open, false);
  assert.deepEqual(signedIn.calls.find(c => c.command === 'prepare_installer').args, {
    client: 'codex',
    key: null,
  });

  await signedIn.click(signedIn.codex, 'apply');
  assert.equal(signedIn.editor.open, true);
  assert.equal(signedIn.editorQuickRegister.hidden, true);
  assert.equal(signedIn.editorAutoApply.hidden, false);

  await signedIn.click(null, 'editor_auto_apply', signedIn.editor);
  assert.deepEqual(signedIn.calls.find(c => c.command === 'account_auto_apply').args, { client: 'codex' });
  assert.equal(signedIn.editor.open, false);
  assert.equal(signedIn.codex.note.textContent, '配置已保存');
});

test('account profile panel displays trial meter and logout resets banner to muted while preserving configured client cards', async () => {
  const view = await bootAccount({
    summary: makeSummary({
      signed_in: true,
      email: 'coder@korvexor.cn',
      tenant_name: 'Dev Team',
      tier: 'free',
      workspace_mode: 'trial',
      trial_enabled: true,
      trial_provisioned: true,
      trial_total_tokens: 100000,
      trial_used_tokens: 25000,
      trial_remaining_tokens: 75000,
      requests_30d: 10,
      saved_tokens_30d: 12000,
      saved_pct_30d: 32,
    }),
    clients: [
      { client: 'codex', installed: true, configured: true, automatic: true, key_mask: '••••A001' },
      { client: 'claude', installed: true, configured: false, automatic: false, key_mask: null },
    ],
  });

  await view.click(null, 'open_account');
  assert.equal(view.accountDialog.open, true);
  assert.equal(view.profilePanel.hidden, false);
  assert.equal(view.accountTabs.hidden, true);
  assert.equal(view.profileEmail.textContent, 'coder@korvexor.cn');
  assert.equal(view.profileWorkspace.textContent, 'Dev Team');
  assert.equal(view.trialMeter.hidden, false);
  assert.equal(view.trialText.textContent, '75,000 / 100,000 Token');
  assert.equal(view.trialFill.style.width, '75%');

  await view.click(null, 'account_logout', view.accountDialog);
  assert.equal(view.calls.filter(c => c.command === 'account_logout').length, 1);
  assert.equal(view.accountDialog.open, false);
  assert.equal(view.accountTriggerLabel.textContent, '登录 / 注册');
  assert.equal(view.onboardingBar.dataset.tone, 'muted');
  assert.equal(view.onboardingTitle.textContent, '已使用本地 API Key 运行');
  assert.equal(view.codex.status.textContent, '已配置');
  assert.equal(view.codex.credential.textContent, '••••A001');
});
