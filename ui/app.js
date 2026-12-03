const invoke = window.__TAURI__?.core.invoke;
const nativeWindow = window.__TAURI__?.window?.getCurrentWindow();
const windowBar = document.querySelector('.window-bar');
const closeWindow = document.querySelector('[data-action="close_window"]');
const sandbox = document.querySelector('#sandbox');
const globalStatus = document.querySelector('#global-status');
const version = document.querySelector('#app-version');
const updateStatus = document.querySelector('#update-status');
const installUpdate = document.querySelector('[data-action="install_update"]');
const installs = new Map();
let busy = false;
let checkingUpdate = false;
let clients = [];
let updateVersion;

function setText(card, selector, text) {
  const element = card.querySelector(selector);
  if (element) element.textContent = text;
}

function badge(info) {
  const states = {
    configuration_pending: '配置待完成', import_pending: '等待导入',
    restore_confirmation: '等待确认恢复', restore_pending: '恢复待完成',
    conflict: '配置冲突',
  };
  if (states[info.configuration_state]) return states[info.configuration_state];
  if (info.restart_state === 'pending') return '待重启';
  if (info.error) return '配置需检查';
  if (info.configured) return '已配置';
  if (info.profile_path) return '等待导入';
  return info.installed ? '已安装' : '未检测到支持版本';
}

function verification(info) {
  if (!info.key_mask) return '';
  const labels = {
    verified: '鉴权通过 · 有可用模型', model_unavailable: '鉴权通过 · 模型不可用',
    rejected: '鉴权失败', error: '验证未完成',
  };
  const label = labels[info.key_validation] ?? '未验证';
  return [label, info.model, info.validation_message].filter(Boolean).join(' · ');
}

function render() {
  if (closeWindow) closeWindow.disabled = busy;
  version.disabled = busy || checkingUpdate || !version.textContent;
  if (installUpdate) {
    installUpdate.disabled = busy || checkingUpdate;
    installUpdate.hidden = !updateVersion;
    if (updateVersion) {
      installUpdate.title = `更新到 v${updateVersion}`;
      installUpdate.setAttribute('aria-label', installUpdate.title);
    }
  }
  for (const info of clients) {
    const card = document.querySelector(`[data-client="${info.client}"]`);
    const editor = card.querySelector('[data-key-editor]');
    const mode = editor.dataset.mode;
    const key = card.querySelector('[data-key]');
    const install = installs.get(info.client);
    const state = card.querySelector('[data-status]');
    state.textContent = badge(info);
    state.dataset.tone = state.textContent === '已配置' ? 'connected' :
      (info.error || info.restart_state === 'pending' ? 'attention' : '');
    setText(card, '[data-credential]', info.key_mask ? `Korvexor Key ${info.key_mask} 已保存` : '未保存 Korvexor Key');
    setText(card, '[data-verification]', verification(info));
    const verificationStatus = card.querySelector('[data-verification]');
    if (verificationStatus) {
      verificationStatus.title = info.key_verified_at ? `最近验证 · ${new Date(info.key_verified_at * 1000).toLocaleString()}` : '';
    }
    setText(card, '[data-restart]', info.restart_state === 'completed' ? '客户端已重新打开' : '');
    setText(card, '[data-version]', info.version ?? '');
    setText(card, '[data-diagnostic]', info.error ?? '');
    setText(card, '[data-install]', install ? installMessage(install) : '');
    for (const button of card.querySelectorAll('button')) {
      const action = button.dataset.action;
      if (!action) continue;
      button.disabled = busy;
      if (['apply', 'update_key', 'prepare_installer'].includes(action)) {
        button.setAttribute('aria-expanded', String(mode === action));
      }
      switch (action) {
        case 'apply':
          button.textContent = info.configured ? '重新配置' : '配置 Gateway';
          button.disabled ||= !info.installed;
          break;
        case 'restore':
          button.textContent = info.automatic ? '恢复原配置' : '准备恢复原配置';
          button.disabled ||= !(info.configured || info.profile_path || info.error || info.key_mask);
          break;
        case 'restart':
          button.disabled ||= !info.installed;
          break;
        case 'test_key':
          button.disabled ||= !info.key_mask;
          break;
        case 'test_inference':
          button.disabled ||= !info.key_mask || info.key_validation !== 'verified';
          break;
        case 'update_key':
          button.disabled ||= !info.key_mask;
          break;
        case 'confirm_import':
          button.hidden = info.configuration_state !== 'import_pending';
          break;
        case 'confirm_restore':
          button.hidden = info.configuration_state !== 'restore_confirmation';
          break;
        case 'prepare_installer':
          button.disabled ||= !sandbox.hidden || install?.phase === 'waiting';
          break;
        case 'launch_installer':
          button.hidden = install?.phase !== 'ready';
          break;
        case 'check_installer':
        case 'cancel_installer':
          button.hidden = install?.phase !== 'waiting';
          break;
      }
    }
    editor.hidden = !mode;
    key.disabled = busy;
    const submit = card.querySelector('[data-key-submit]');
    const trigger = mode && card.querySelector(`[data-action="${mode}"]`);
    submit.disabled = busy || !trigger || trigger.disabled || !key.value.trim();
    if (mode) {
      setText(card, '[data-key-label]', mode === 'update_key' ? '新的 Gateway API Key' : 'Gateway API Key');
      submit.textContent = {
        apply: info.automatic ? '配置并重启' : '准备导入',
        update_key: '保存 Key',
        prepare_installer: '开始下载',
      }[mode];
    }
    const profile = card.querySelector('[data-profile]');
    if (profile) {
      profile.hidden = !info.profile_path;
      profile.querySelector('input').value = info.profile_path ?? '';
    }
  }
}

function editKey(card, action) {
  const editor = card.querySelector('[data-key-editor]');
  const key = card.querySelector('[data-key]');
  if (editor.dataset.mode !== action) key.value = '';
  editor.dataset.mode = action;
  render();
  key.focus();
}

function clearKeyEdit(card) {
  const editor = card.querySelector('[data-key-editor]');
  const mode = editor.dataset.mode;
  card.querySelector('[data-key]').value = '';
  delete editor.dataset.mode;
  return card.querySelector(`[data-action="${mode}"]`);
}

function installMessage(install) {
  if (install.phase !== 'downloading' || !install.total) return install.message;
  const percent = Math.min(100, Math.floor(install.received * 100 / install.total));
  return `${install.message} · ${percent}%`;
}

async function refresh() {
  try {
    const status = await invoke('status');
    sandbox.hidden = !status.sandbox;
    clients = status.clients;
    globalStatus.textContent = '';
  } catch (error) {
    globalStatus.textContent = `状态回读失败 · ${error}`;
  }
  render();
}

async function installerAction(client, action, key) {
  let progressTimer;
  try {
    let result;
    if (action === 'prepare_installer') {
      installs.set(client, { phase: 'authorizing', message: '正在申请下载授权' });
      render();
      progressTimer = setInterval(async () => {
        if (!progressTimer) return;
        try {
          const progress = await invoke('installer_progress', { client });
          if (progress && progressTimer) {
            installs.set(client, progress);
            render();
          }
        } catch {
          // The command result remains the source of truth for the operation.
        }
      }, 350);
      result = await invoke(action, { client, key });
    } else if (action === 'launch_installer') {
      result = await invoke(action, { client });
    } else {
      result = await invoke('check_installer', { client, cancel: action === 'cancel_installer' });
    }
    installs.set(client, result);
    return result;
  } finally {
    clearInterval(progressTimer);
    progressTimer = undefined;
  }
}

async function checkForUpdates(manual = false) {
  if (checkingUpdate || busy) return;
  checkingUpdate = true;
  if (manual) {
    delete updateStatus.dataset.error;
    updateStatus.textContent = '正在检查更新…';
  }
  render();
  try {
    const result = await invoke('check_update');
    updateVersion = result.state === 'available' ? result.version : undefined;
    if (manual) updateStatus.textContent = updateVersion ? '' : result.message;
  } catch (error) {
    if (manual) {
      updateStatus.textContent = String(error);
      updateStatus.dataset.error = '';
    }
  } finally {
    checkingUpdate = false;
    render();
  }
}

async function installAvailableUpdate() {
  if (!updateVersion || checkingUpdate) return;
  const nextStep = navigator.userAgent.includes('Windows')
    ? '工具将退出，安装完成后请从快捷方式重新打开。'
    : '安装完成后工具会自动重新打开。';
  if (!window.confirm(`安装 v${updateVersion}？${nextStep}`)) return;
  busy = true;
  delete updateStatus.dataset.error;
  render();
  try {
    const progress = new window.__TAURI__.core.Channel(event => {
      if (event.phase === 'installing') {
        updateStatus.textContent = '正在安装更新…';
      } else {
        const percent = event.total ? ` ${Math.min(100, Math.floor(event.downloaded * 100 / event.total))}%` : '';
        updateStatus.textContent = `正在下载更新…${percent}`;
      }
    });
    updateStatus.textContent = '正在下载更新…';
    await invoke('install_update', { version: updateVersion, progress });
    updateVersion = undefined;
  } catch (error) {
    updateStatus.textContent = String(error);
    updateStatus.dataset.error = '';
  } finally {
    busy = false;
    render();
  }
}

async function runWindowAction(action) {
  try {
    await nativeWindow?.[action]();
  } catch (error) {
    globalStatus.textContent = String(error);
  }
}

async function performClientAction(card, action, key = null) {
  const client = card.dataset.client;
  const message = card.querySelector('[data-message]');
  const info = clients.find(entry => entry.client === client);
  const reboot = action === 'restart' || (info?.automatic && ['apply', 'restore'].includes(action));
  if (reboot && sandbox.hidden && !window.confirm('请先保存工作。继续重新打开客户端？')) return;
  if (action === 'confirm_import' && !window.confirm('确认你已在 Claude Desktop 导入配置并重新打开应用？')) return;
  if (action === 'test_inference' && sandbox.hidden && !window.confirm('向 Gateway 发送一条最小推理请求？该操作可能产生少量用量。')) return;
  if (action === 'confirm_restore' && !window.confirm('确认你已在 Claude Desktop 切回原有配置或官方登录方式，并重新打开了应用？')) return;
  if (action === 'launch_installer' && !window.confirm('打开已校验的厂商安装包？')) return;
  if (action === 'cancel_installer' && !window.confirm('确认你已关闭系统安装界面？')) return;
  busy = true;
  delete message.dataset.error;
  render();
  let restoreFocus;
  try {
    let completed = true;
    if (action === 'download') {
      await invoke('open_download', { client });
    } else if (action.endsWith('_installer')) {
      const result = await installerAction(client, action, key);
      completed = result.phase !== 'failed';
    } else {
      message.textContent = '正在处理…';
      const result = await invoke('operate', { action, client, key });
      message.textContent = result.message;
      if (info && result.state === 'restart_pending') info.restart_state = 'pending';
      if (info && result.state === 'restarted') info.restart_state = 'completed';
    }
    if (completed && key !== null) restoreFocus = clearKeyEdit(card);
    render();
    if (action !== 'download') await refresh();
  } catch (error) {
    if (action === 'prepare_installer') installs.set(client, { phase: 'failed', message: String(error) });
    message.textContent = String(error);
    message.dataset.error = '';
    if (!action.endsWith('_installer') && action !== 'download') await refresh();
  } finally {
    busy = false;
    render();
    restoreFocus?.focus();
  }
}

async function handle(event) {
  const button = event.target.closest('button[data-action]');
  if (!button || button.disabled || !invoke) return;
  const action = button.dataset.action;
  if (action === 'minimize_window') return runWindowAction('minimize');
  if (action === 'close_window') return runWindowAction('close');
  if (action === 'open_website') {
    try {
      await invoke(action);
    } catch (error) {
      globalStatus.textContent = String(error);
    }
    return;
  }
  if (busy) return;
  if (action === 'check_update') return checkForUpdates(true);
  if (action === 'install_update') return installAvailableUpdate();
  const card = button.closest('[data-client]');
  const info = clients.find(entry => entry.client === card?.dataset.client);
  if (!info) return;
  if (action === 'cancel_key_edit') {
    const trigger = clearKeyEdit(card);
    render();
    trigger?.focus();
    return;
  }
  if (action === 'apply' || action === 'update_key' || (action === 'prepare_installer' && !info.key_mask)) {
    editKey(card, action);
    return;
  }
  return performClientAction(card, action);
}

function submitKey(event) {
  const editor = event.target.closest('[data-key-editor]');
  if (!editor) return;
  event.preventDefault();
  if (busy || editor.hidden) return;
  const card = editor.closest('[data-client]');
  const action = editor.dataset.mode;
  const key = card.querySelector('[data-key]').value.trim();
  const trigger = card.querySelector(`[data-action="${action}"]`);
  if (!key || !trigger || trigger.disabled) return;
  return performClientAction(card, action, key);
}

windowBar?.addEventListener('mousedown', event => {
  if (event.button === 0 && event.detail === 1 && !event.target.closest('button')) {
    event.preventDefault();
    void runWindowAction('startDragging');
  }
});
for (const field of document.querySelectorAll('[data-key]')) field.addEventListener('input', render);
document.addEventListener('click', handle);
document.addEventListener('submit', submitKey);
if (invoke) {
  void refresh();
  void checkForUpdates();
  invoke('app_version').then(value => {
    version.textContent = `v${value}`;
    version.setAttribute('aria-label', `当前版本 v${value}，检查更新`);
    render();
  }).catch(error => {
    globalStatus.textContent = String(error);
  });
} else {
  globalStatus.textContent = '请从 Korvexor Gateway 桌面应用打开。';
}
