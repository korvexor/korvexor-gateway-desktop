const invoke = window.__TAURI__?.core.invoke;
const nativeWindow = window.__TAURI__?.window?.getCurrentWindow();
const windowBar = document.querySelector('.window-bar');
const closeWindow = document.querySelector('[data-action="close_window"]');
const sandbox = document.querySelector('#sandbox');
const globalStatus = document.querySelector('#global-status');
const version = document.querySelector('#app-version');
const updateStatus = document.querySelector('#update-status');
const installUpdate = document.querySelector('[data-action="install_update"]');
const cancelUpdate = document.querySelector('[data-action="cancel_update"]');
const keyDialog = document.querySelector('#key-editor');
const keyField = document.querySelector('#client-key');
const keyError = document.querySelector('#key-error');
const statusDialog = document.querySelector('#client-status');
const installs = new Map();
const notes = new Map();
let busy = false;
let checkingUpdate = false;
let updating = false;
let updatePhase = '';
let clients = [];
let updateVersion;
let confirmedAction;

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
  return info.installed ? '未配置' : '未安装';
}

function cardNote(info) {
  if (info.configuration_state === 'import_pending') {
    return { label: '导入配置', detail: '在 Claude Desktop 的第三方推理设置中导入配置文件，然后重新打开应用。' };
  }
  if (info.configuration_state === 'restore_confirmation') {
    return { label: '确认恢复', detail: '在 Claude Desktop 切回原配置并重新打开，然后确认恢复。' };
  }
  const note = notes.get(info.client);
  if (note) return note;
  const install = installs.get(info.client);
  if (install) return installerNote(install);
  if (info.error) return { label: '需要检查', detail: info.error, error: true };
  return null;
}

function installerNote(install) {
  const labels = {
    authorizing: '准备下载', downloading: '正在下载', verifying: '检查文件',
    ready: '下载完成', cancelled: '已取消',
  };
  const percent = install.phase === 'downloading' && install.total
    ? ` ${Math.min(100, Math.floor(install.received * 100 / install.total))}%` : '';
  const failed = install.phase === 'failed';
  return { label: failed ? install.label : (labels[install.phase] ?? '安装信息') + percent,
    detail: install.message, error: failed, officialDownload: failed };
}

function saveInstallerResult(client, action, result) {
  if (result.phase === 'failed') result.label = '下载未完成';
  installs.set(client, result);
  return result;
}

function setButtonLabel(card, action, text) {
  const label = card.querySelector(`[data-action="${action}"] span`);
  if (label) label.textContent = text;
}

function render() {
  if (closeWindow) closeWindow.disabled = busy;
  version.disabled = busy || checkingUpdate || !version.textContent;
  if (installUpdate) {
    installUpdate.disabled = busy || checkingUpdate;
    installUpdate.hidden = !updateVersion || updating;
    if (updateVersion) {
      installUpdate.title = `更新到 v${updateVersion}`;
      installUpdate.setAttribute('aria-label', installUpdate.title);
    }
  }
  if (cancelUpdate) {
    const canCancel = updating && updatePhase === 'downloading';
    cancelUpdate.hidden = !canCancel;
    cancelUpdate.disabled = !canCancel;
  }
  if (keyDialog?.open) {
    keyField.disabled = busy;
    document.querySelector('#key-submit').disabled = busy || (keyField.required && !keyField.value.trim());
    keyDialog.querySelector('[data-action="cancel_key_edit"]').disabled = busy;
    keyDialog.querySelector('[data-action="download"]').disabled = busy;
  }
  if (statusDialog?.open) {
    statusDialog.querySelectorAll('button').forEach(button => { button.disabled = busy; });
  }
  for (const info of clients) {
    const card = document.querySelector(`[data-client="${info.client}"]`);
    const install = installs.get(info.client);
    const state = card.querySelector('[data-status]');
    state.textContent = badge(info);
    state.dataset.tone = state.textContent === '已配置' ? 'connected' :
      (info.error || info.restart_state === 'pending' ? 'attention' : '');
    const credential = card.querySelector('[data-credential]');
    credential.textContent = info.key_mask ?? '';
    credential.title = info.key_mask ? '已保存的 Key' : '';
    setText(card, '[data-version]', info.version ?? '');
    setText(card, '[data-model]', info.configured && info.model === 'korvexor/auto' ? 'Auto' : '');
    const note = cardNote(info);
    setText(card, '[data-note]', note?.label ?? '');
    setButtonLabel(card, 'apply', info.key_mask ? '修改配置' : '配置网关');
    setButtonLabel(card, 'prepare_installer', `下载 ${card.dataset.name}`);
    for (const button of card.querySelectorAll('button')) {
      const action = button.dataset.action;
      button.disabled = busy;
      switch (action) {
        case 'apply':
          button.disabled ||= !info.installed;
          break;
        case 'restore':
          button.disabled ||= !(info.configured || info.profile_path || info.error || info.key_mask);
          break;
        case 'restart':
          button.disabled ||= !info.installed;
          break;
        case 'test_inference':
          button.disabled ||= !info.key_mask;
          break;
        case 'prepare_installer':
          button.disabled ||= !sandbox.hidden;
          break;
        case 'cancel_installer': {
          const active = install && ['authorizing', 'downloading'].includes(install.phase);
          button.hidden = !active;
          button.disabled = !active;
          break;
        }
        case 'open_installer':
          button.hidden = install?.phase !== 'ready';
          break;
        case 'show_status':
          button.hidden = !note;
          button.disabled ||= !note?.detail;
          button.toggleAttribute('data-error', Boolean(note?.error));
          break;
      }
    }
  }
}

function editKey(card, info, action) {
  keyDialog.dataset.client = info.client;
  keyDialog.dataset.mode = action;
  keyField.value = '';
  keyField.required = !info.key_mask;
  keyField.placeholder = info.key_mask ? '留空使用已保存的 Key' : '';
  keyError.textContent = '';
  const isDownload = action === 'prepare_installer';
  keyDialog.querySelector('[data-action="download"]').hidden = !isDownload;
  setText(keyDialog, '#key-editor-title', isDownload ? `下载 ${card.dataset.name}` :
    `${card.dataset.name} · ${info.key_mask ? '修改配置' : '配置网关'}`);
  setText(keyDialog, '#key-submit', isDownload ? '开始下载' : info.automatic ? '保存并重启' : '生成配置');
  setText(keyDialog, '#key-hint', !isDownload && info.automatic && sandbox.hidden
    ? '保存后会重启客户端，请先保存工作。' : '');
  keyDialog.showModal();
  render();
  keyField.focus();
}

function showStatus(info, note = cardNote(info)) {
  if (!note?.detail) return;
  confirmedAction = undefined;
  statusDialog.dataset.client = info?.client ?? '';
  setText(statusDialog, '#client-status-title', note.label);
  setText(statusDialog, '#client-status-detail', note.detail);
  const importer = !note.officialDownload && info?.configuration_state === 'import_pending' && Boolean(info.profile_path);
  document.querySelector('#client-profile').hidden = !importer;
  document.querySelector('#profile-path').value = importer ? info.profile_path : '';
  const copy = statusDialog.querySelector('[data-action="copy_profile"]');
  copy.hidden = !importer;
  copy.textContent = '复制路径';
  statusDialog.querySelector('[data-action="confirm_import"]').hidden = !importer;
  statusDialog.querySelector('[data-action="confirm_restore"]').hidden = note.officialDownload || info?.configuration_state !== 'restore_confirmation';
  statusDialog.querySelector('[data-action="download"]').hidden = !note.officialDownload;
  statusDialog.querySelector('[data-action="confirm_action"]').hidden = true;
  statusDialog.querySelector('[data-action="close_status"]').textContent = '关闭';
  if (!statusDialog.open) statusDialog.showModal();
}

function confirmOperation(label, detail, run) {
  showStatus(null, { label, detail });
  confirmedAction = run;
  const button = statusDialog.querySelector('[data-action="confirm_action"]');
  button.textContent = label;
  button.hidden = false;
  statusDialog.querySelector('[data-action="close_status"]').textContent = '取消';
}

async function hydrateSavedInstallers() {
  if (!sandbox.hidden) return;
  for (const info of clients) {
    if (installs.has(info.client)) continue;
    try {
      const progress = await invoke('installer_progress', { client: info.client });
      if (progress?.phase === 'ready' && !installs.has(info.client)) {
        installs.set(info.client, progress);
      }
    } catch {
      // Optional discovery must never fail the main status view.
    }
  }
}

async function refresh() {
  try {
    const status = await invoke('status');
    sandbox.hidden = !status.sandbox;
    clients = status.clients;
    globalStatus.textContent = '';
    await hydrateSavedInstallers();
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
            saveInstallerResult(client, action, progress);
            render();
          }
        } catch {
          // The command result remains the source of truth for the operation.
        }
      }, 350);
      result = await invoke(action, { client, key });
    } else if (action === 'open_installer') {
      result = await invoke(action, { client });
    } else {
      throw new Error('不支持的下载操作');
    }
    return saveInstallerResult(client, action, result);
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
  if (!updateVersion || checkingUpdate || busy) return;
  busy = true;
  updating = true;
  updatePhase = 'downloading';
  let recheckAvailable = false;
  delete updateStatus.dataset.error;
  render();
  try {
    const progress = new window.__TAURI__.core.Channel(event => {
      if (event.phase === 'installing') {
        updatePhase = 'installing';
        updateStatus.textContent = '正在安装更新…';
        render();
      } else {
        updatePhase = 'downloading';
        const percent = event.total ? ` ${Math.min(100, Math.floor(event.downloaded * 100 / event.total))}%` : '';
        updateStatus.textContent = `正在下载更新…${percent}`;
      }
    });
    updateStatus.textContent = '正在下载更新…';
    await invoke('install_update', { version: updateVersion, progress });
    updateVersion = undefined;
  } catch (error) {
    const message = String(error);
    if (message.includes('下载已取消')) {
      delete updateStatus.dataset.error;
      updateStatus.textContent = '已取消更新。';
    } else {
      updateStatus.textContent = message;
      updateStatus.dataset.error = '';
      if (message.includes('可用版本已变化')) {
        updateVersion = undefined;
        recheckAvailable = true;
      }
    }
  } finally {
    busy = false;
    updating = false;
    updatePhase = '';
    render();
  }
  if (recheckAvailable) void checkForUpdates(false);
}

async function runWindowAction(action) {
  try {
    await nativeWindow?.[action]();
  } catch (error) {
    globalStatus.textContent = String(error);
  }
}

async function performClientAction(card, action, key = null, fromEditor = false) {
  const client = card.dataset.client;
  const info = clients.find(entry => entry.client === client);
  busy = true;
  notes.delete(client);
  if (fromEditor) keyError.textContent = '';
  render();
  try {
    let completed = true;
    let details;
    if (action === 'download') {
      await invoke('open_download', { client });
    } else if (action.endsWith('_installer')) {
      const result = await installerAction(client, action, key);
      completed = result.phase !== 'failed';
      if (!completed && fromEditor) keyError.textContent = result.message;
      if (!completed && !fromEditor) details = installerNote(result);
    } else {
      notes.set(client, { label: action === 'test_inference' ? '正在测试' : '正在处理' });
      render();
      const result = await invoke('operate', { action, client, key });
      const labels = { apply: '配置已保存', test_inference: '连接正常', restart: '应用已重启',
        restore: '配置已恢复', confirm_import: '已确认导入', confirm_restore: '已确认恢复' };
      const needsRestart = result.state === 'restart_pending';
      const label = { restored: '配置已恢复', import: '导入配置', restore_confirmation: '确认恢复',
        restart_pending: '待重启' }[result.state] ?? labels[action];
      const note = { label, detail: needsRestart ? result.message : '' };
      notes.set(client, note);
      if (needsRestart) {
        info.restart_state = 'pending';
      }
      if (result.state === 'restarted' || result.state === 'restored') info.restart_state = 'completed';
    }
    if (completed && fromEditor) keyDialog.close();
    render();
    if (action !== 'download') await refresh();
    const current = clients.find(entry => entry.client === client);
    if (details) {
      showStatus(current ?? info, details);
    } else if (['apply', 'restore', 'restart'].includes(action) &&
        ['import_pending', 'restore_confirmation'].includes(current?.configuration_state)) {
      showStatus(current);
    }
  } catch (error) {
    if (action === 'open_installer') {
      showStatus(info, { label: '无法打开文件夹', detail: String(error), error: true });
    } else if (action.endsWith('_installer')) {
      const result = saveInstallerResult(client, action, { phase: 'failed', message: String(error) });
      if (!fromEditor) showStatus(info, installerNote(result));
    } else {
      notes.set(client, { label: action === 'test_inference' ? '连接异常' : '操作未完成', detail: String(error), error: true });
      if (action !== 'download') await refresh();
    }
    if (fromEditor) keyError.textContent = String(error);
  } finally {
    busy = false;
    render();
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
  if (action === 'cancel_update') {
    if (!updating || updatePhase !== 'downloading') return;
    updateStatus.textContent = '正在取消更新…';
    try {
      await invoke('cancel_update');
    } catch (error) {
      globalStatus.textContent = String(error);
    }
    return;
  }
  if (action === 'cancel_installer') {
    const card = button.closest('[data-client]');
    const client = card?.dataset.client;
    if (!client) return;
    try {
      await invoke('cancel_installer', { client });
    } catch (error) {
      globalStatus.textContent = String(error);
    }
    return;
  }
  if (busy) return;
  if (action === 'check_update') return checkForUpdates(true);
  if (action === 'install_update' && updateVersion && !checkingUpdate) {
    const nextStep = navigator.userAgent.includes('Windows')
      ? '工具将退出，安装完成后请从快捷方式重新打开。'
      : '安装完成后工具会自动重新打开。';
    return confirmOperation(`安装 v${updateVersion}`, nextStep, installAvailableUpdate);
  }
  if (action === 'cancel_key_edit') return keyDialog.close();
  if (action === 'close_status') return statusDialog.close();
  if (action === 'confirm_action') {
    const run = confirmedAction;
    confirmedAction = undefined;
    if (!statusDialog.open || !run) return;
    statusDialog.close();
    return run();
  }
  if (action === 'copy_profile') {
    const path = document.querySelector('#profile-path');
    try {
      await navigator.clipboard.writeText(path.value);
      button.textContent = '已复制';
    } catch {
      path.select();
    }
    return;
  }
  const dialog = button.closest('#client-status') ?? button.closest('#key-editor');
  const dialogClient = dialog?.dataset.client;
  const card = dialogClient ? document.querySelector(`[data-client="${dialogClient}"]`) : button.closest('[data-client]');
  const info = clients.find(entry => entry.client === card?.dataset.client);
  if (!info) return;
  if (action === 'download' && dialog) {
    try {
      await invoke('open_download', { client: info.client });
      dialog.close();
    } catch (error) {
      const selector = dialog === keyDialog ? '#key-error' : '#client-status-detail';
      document.querySelector(selector).textContent = String(error);
    }
    return;
  }
  if (action === 'show_status') return showStatus(info);
  if (action === 'apply') return editKey(card, info, action);
  if (sandbox.hidden && (action === 'restart' || (action === 'restore' && info.automatic))) {
    return confirmOperation(action === 'restart' ? '重启应用' : '恢复并重启',
      `请先保存 ${card.dataset.name} 中的工作。`, () => performClientAction(card, action));
  }
  if (action === 'prepare_installer') {
    if (!info.key_mask) return editKey(card, info, action);
  }
  await performClientAction(card, action);
  if (dialogClient && !notes.get(dialogClient)?.error) statusDialog.close();
}

function submitKey(event) {
  const editor = event.target.closest('[data-key-editor]');
  if (!editor) return;
  event.preventDefault();
  if (busy || !keyDialog.open) return;
  const card = document.querySelector(`[data-client="${keyDialog.dataset.client}"]`);
  const action = keyDialog.dataset.mode;
  const key = keyField.value.trim() || null;
  if (keyField.required && !key) return;
  return performClientAction(card, action, key, true);
}

windowBar?.addEventListener('mousedown', event => {
  if (event.button === 0 && event.detail === 1 && !event.target.closest('button')) {
    event.preventDefault();
    void runWindowAction('startDragging');
  }
});
keyField.addEventListener('input', render);
keyDialog.addEventListener('close', () => {
  keyField.value = '';
  keyError.textContent = '';
});
keyDialog.addEventListener('cancel', event => { if (busy) event.preventDefault(); });
statusDialog?.addEventListener('close', () => { confirmedAction = undefined; });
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
