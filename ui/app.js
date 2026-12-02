const invoke = window.__TAURI__?.core.invoke;
const key = document.querySelector('#key');
const sandbox = document.querySelector('#sandbox');
const globalStatus = document.querySelector('#global-status');
let busy = false;
let clients = [];

function render() {
  for (const info of clients) {
    const card = document.querySelector(`[data-client="${info.client}"]`);
    card.querySelector('[data-status]').textContent =
      info.error ? '配置需检查' : info.configured ? '已配置' :
      info.profile_path ? '待在客户端导入' : info.installed ? '已安装' : '未检测到支持版本';
    for (const button of card.querySelectorAll('button')) {
      switch (button.dataset.action) {
        case 'apply':
          button.textContent = info.automatic ? '配置并重启' : '准备导入';
          button.disabled = busy || !info.installed || !key.value.trim();
          break;
        case 'restore':
          button.textContent = info.automatic ? '恢复原配置' : '清理接入凭据';
          button.disabled = busy || !(info.configured || info.profile_path || info.error);
          break;
        case 'restart':
          button.disabled = busy || !info.installed;
          break;
        default:
          button.disabled = busy;
      }
    }
    const profile = card.querySelector('[data-profile]');
    if (profile) {
      profile.hidden = !info.profile_path;
      profile.querySelector('input').value = info.profile_path ?? '';
    }
  }
}

async function refresh() {
  const status = await invoke('status');
  sandbox.hidden = !status.sandbox;
  clients = status.clients;
  render();
  for (const info of clients) {
    if (!info.error) continue;
    const message = document.querySelector(`[data-client="${info.client}"] [data-message]`);
    message.textContent = info.error;
    message.dataset.error = '';
  }
}

async function handle(event) {
  const button = event.target.closest('button[data-action]');
  if (!button || busy || !invoke) return;
  const card = button.closest('[data-client]');
  const client = card.dataset.client;
  const action = button.dataset.action;
  const message = card.querySelector('[data-message]');
  const clientInfo = clients.find((entry) => entry.client === client);
  if (client === 'claude' && !clientInfo?.automatic && action === 'restore' &&
      !window.confirm('请先在 Claude Desktop 选择原有配置或官方登录方式。确认已切回后，清理本工具创建的凭据。')) return;
  const willRestart = action === 'restart' || (clientInfo?.automatic && action !== 'download');
  if (willRestart && sandbox.hidden && !window.confirm('请先保存工作并结束目标客户端正在运行的任务。继续执行并重新打开客户端？')) return;

  busy = true;
  delete message.dataset.error;
  render();
  try {
    if (action === 'download') {
      await invoke('open_download', { client });
    } else {
      message.textContent = '正在处理…';
      const result = await invoke('operate', { action, client, key: action === 'apply' ? key.value : null });
      message.textContent = result.message;
      if (action === 'apply') key.value = '';
      await refresh();
    }
  } catch (error) {
    message.textContent = String(error);
    message.dataset.error = '';
  } finally {
    busy = false;
    render();
  }
}

key.addEventListener('input', render);
document.addEventListener('click', handle);
if (invoke) {
  refresh().catch((error) => { globalStatus.textContent = String(error); });
} else {
  globalStatus.textContent = '请从 Korvexor Gateway 桌面应用打开。';
}
