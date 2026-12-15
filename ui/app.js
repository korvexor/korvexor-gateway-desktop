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
const accountTrigger = document.querySelector('#account-trigger');
const onboardingBar = document.querySelector('#onboarding-bar');
const onboardingTitle = document.querySelector('#onboarding-title');
const onboardingSub = document.querySelector('#onboarding-sub');
const onboardingPrimary = document.querySelector('[data-action="onboarding_primary"]');
const onboardingSecondary = document.querySelector('[data-action="onboarding_secondary"]');
const onboardingTertiary = document.querySelector('[data-action="onboarding_tertiary"]');
const editorAccountText = document.querySelector('#editor-account-text');
const editorQuickRegister = document.querySelector('[data-action="editor_quick_register"]');
const editorAutoApply = document.querySelector('[data-action="editor_auto_apply"]');
const accountDialog = document.querySelector('#account-dialog');
const accountTabs = document.querySelector('#account-tabs');
const accountTabRegister = document.querySelector('[data-action="account_tab_register"]');
const accountTabLogin = document.querySelector('[data-action="account_tab_login"]');
const accountError = document.querySelector('#account-error');
const registerForm = document.querySelector('#account-register-form');
const registerEmail = document.querySelector('#account-register-email');
const registerPassword = document.querySelector('#account-register-password');
const emailExistsRow = document.querySelector('#account-email-exists-row');
const switchLoginBtn = document.querySelector('[data-action="account_switch_login"]');
const verifyForm = document.querySelector('#account-verify-form');
const verifyEmail = document.querySelector('#account-verify-email');
const verifyCode = document.querySelector('#account-verify-code');
const verifyHint = document.querySelector('#account-verify-hint');
const resendBtn = document.querySelector('#account-resend');
const loginForm = document.querySelector('#account-login-form');
const loginEmail = document.querySelector('#account-login-email');
const loginPassword = document.querySelector('#account-login-password');
const turnstileBox = document.querySelector('#account-turnstile');
const turnstileMessage = document.querySelector('#account-turnstile-message');
const profilePanel = document.querySelector('#account-profile-panel');
const profileEmail = document.querySelector('#account-profile-email');
const profileWorkspace = document.querySelector('#account-profile-workspace');
const profileTier = document.querySelector('#account-profile-tier');
const profileUsage = document.querySelector('#account-profile-usage');
const trialMeter = document.querySelector('#account-trial-meter');
const trialText = document.querySelector('#account-trial-text');
const trialFill = document.querySelector('#account-trial-fill');

const CONSOLE_URL = 'https://console.korvexor.cn';
const UPGRADE_URL = 'https://console.korvexor.cn/billing';
const BIND_PROVIDER_URL = 'https://console.korvexor.cn/providers';
const ACCOUNTS_URL = 'https://accounts.korvexor.cn';

const installs = new Map();
const notes = new Map();
let busy = false;
let accountLoading = false;
let checkingUpdate = false;
let updating = false;
let updatePhase = '';
let clients = [];
let updateVersion;
let confirmedAction;
let accountSummary = defaultAccountSummary();
let accountPanel = 'register';
let pendingVerifyEmail = '';
let pendingWebLoginUrl = ACCOUNTS_URL;
let resendSeconds = 0;
let resendTimer;
let onboardingHandlers = {};

function defaultAccountSummary() {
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
    console_url: CONSOLE_URL,
    upgrade_url: UPGRADE_URL,
    bind_provider_url: BIND_PROVIDER_URL,
    degraded: false,
  };
}

function normalizeAccountSummary(data) {
  if (!data || typeof data.signed_in !== 'boolean') return defaultAccountSummary();
  return { ...defaultAccountSummary(), ...data };
}

function formatNumber(value) {
  const num = Number(value);
  if (!Number.isFinite(num) || num <= 0) return '0';
  return Math.round(num).toLocaleString('en-US');
}

function formatPercent(value) {
  const num = Number(value);
  if (!Number.isFinite(num) || num <= 0) return '0';
  return Number.isInteger(num) ? String(num) : String(Math.round(num * 10) / 10);
}

function formatTier(tier) {
  const raw = String(tier ?? '').trim();
  if (!raw) return 'Korvexor';
  const labels = {
    free: 'Free',
    trial: 'Free 体验包',
    starter: 'Starter',
    pro: 'Pro',
    team: 'Team',
    enterprise: 'Enterprise',
    byok: 'BYOK',
  };
  return labels[raw.toLowerCase()] ?? raw.charAt(0).toUpperCase() + raw.slice(1);
}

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

function resolveOnboardingState() {
  const s = accountSummary;
  const anyConfigured = clients.some(c => c.configured || Boolean(c.key_mask) || Boolean(c.profile_path));
  const hasUnconfiguredInstalled = clients.some(c => c.installed && !c.configured);

  if (!s.signed_in) {
    if (!anyConfigured) {
      return {
        tone: 'promo',
        title: '邮箱注册即领 10 万免费体验 Token',
        sub: '1 分钟接通 Codex / Claude · 零配置即刻体验',
        primary: { label: '免费邮箱注册', run: () => openAccountDialog('register') },
        secondary: { label: '登录', run: () => openAccountDialog('login') },
        tertiary: null,
      };
    }
    return {
      tone: 'muted',
      title: '已使用本地 API Key 运行',
      sub: '登录 Korvexor 账号可查看用量与省钱统计',
      primary: { label: '登录 / 注册', run: () => openAccountDialog('login') },
      secondary: null,
      tertiary: null,
    };
  }

  if (!s.degraded && s.workspace_mode === 'trial' && !s.trial_exhausted) {
    const title = `Free 体验包 · 剩余 ${formatNumber(s.trial_remaining_tokens)} / ${formatNumber(s.trial_total_tokens)} Token`;
    const sub = s.requests_30d > 0 && s.saved_tokens_30d > 0
      ? `近 30 天 ${formatNumber(s.requests_30d)} 次调用 · AST 已省 ${formatPercent(s.saved_pct_30d)}%`
      : '无需绑自有 Key，直接一键配置即可开始使用';
    if (hasUnconfiguredInstalled) {
      return {
        tone: 'active',
        title,
        sub,
        primary: { label: '一键配置', run: () => runAutoApply(null) },
        secondary: { label: '控制台 ↗', run: () => openAccountExternal(s.console_url || CONSOLE_URL) },
        tertiary: { label: '升级', run: () => openAccountExternal(s.upgrade_url || UPGRADE_URL) },
      };
    }
    return {
      tone: 'active',
      title,
      sub,
      primary: { label: '控制台 ↗', run: () => openAccountExternal(s.console_url || CONSOLE_URL) },
      secondary: { label: '升级', run: () => openAccountExternal(s.upgrade_url || UPGRADE_URL) },
      tertiary: { label: '刷新', run: () => refreshAllAccountState(false) },
    };
  }

  const needsSetup = !s.degraded && (
    s.workspace_mode === 'setup_required' ||
    (s.trial_exhausted && s.workspace_mode !== 'byok')
  );
  if (needsSetup) {
    return {
      tone: 'warn',
      title: s.trial_exhausted ? '体验额度已用完' : '工作区尚未启用模型',
      sub: '绑定自有模型商 Key 免费续用，或前往控制台升级套餐',
      primary: { label: '升级 / 绑自有 Key ↗', run: () => openAccountExternal(s.bind_provider_url || s.upgrade_url || BIND_PROVIDER_URL) },
      secondary: { label: '刷新', run: () => refreshAllAccountState(false) },
      tertiary: null,
    };
  }

  const title = s.degraded
    ? `已登录 · ${s.email || s.tenant_name || '基础模式'}`
    : `${formatTier(s.tier)} · ${s.tenant_name || s.email || '默认工作区'}`;
  const sub = s.degraded
    ? '基础模式（支持自动生成 Key 与一键配置）'
    : (s.requests_30d > 0
      ? `近 30 天 ${formatNumber(s.requests_30d)} 次调用 · AST 已省 ${formatNumber(s.saved_tokens_30d)} Token`
      : '工作区已就绪，可随时前往控制台管理模型与用量');
  if (hasUnconfiguredInstalled) {
    return {
      tone: 'active',
      title,
      sub,
      primary: { label: '一键配置', run: () => runAutoApply(null) },
      secondary: { label: '控制台 ↗', run: () => openAccountExternal(s.console_url || CONSOLE_URL) },
      tertiary: { label: '刷新', run: () => refreshAllAccountState(false) },
    };
  }
  return {
    tone: 'active',
    title,
    sub,
    primary: { label: '控制台 ↗', run: () => openAccountExternal(s.console_url || CONSOLE_URL) },
    secondary: { label: '刷新', run: () => refreshAllAccountState(false) },
    tertiary: null,
  };
}

function renderAccountHeader() {
  if (!accountTrigger) return;
  accountTrigger.disabled = busy;
  const label = accountTrigger.querySelector('span') ?? accountTrigger;
  if (accountSummary.signed_in) {
    accountTrigger.dataset.signedIn = 'true';
    label.textContent = accountSummary.email || accountSummary.tenant_name || '已登录';
    accountTrigger.title = accountSummary.email ? `${accountSummary.email} · 账号管理` : '账号管理';
  } else {
    accountTrigger.dataset.signedIn = 'false';
    label.textContent = '登录 / 注册';
    accountTrigger.title = '登录或注册 Korvexor 账号';
  }
}

function renderOnboardingBar() {
  if (!onboardingBar) return;
  const state = resolveOnboardingState();
  onboardingBar.dataset.tone = state.tone;
  if (onboardingTitle) onboardingTitle.textContent = state.title;
  if (onboardingSub) onboardingSub.textContent = state.sub;
  onboardingHandlers = {
    primary: state.primary?.run,
    secondary: state.secondary?.run,
    tertiary: state.tertiary?.run,
  };
  const applySlot = (button, spec) => {
    if (!button) return;
    if (!spec) {
      button.hidden = true;
      button.disabled = true;
      button.textContent = '';
    } else {
      button.hidden = false;
      button.disabled = busy || accountLoading;
      button.textContent = spec.label;
    }
  };
  applySlot(onboardingPrimary, state.primary);
  applySlot(onboardingSecondary, state.secondary);
  applySlot(onboardingTertiary, state.tertiary);
}

function renderEditorAccountBar() {
  const signedIn = accountSummary.signed_in;
  if (editorAccountText) {
    editorAccountText.textContent = signedIn ? '当前已登录账号，可直接' : '没有 API Key？';
  }
  if (editorQuickRegister) {
    editorQuickRegister.hidden = signedIn;
    editorQuickRegister.disabled = busy || accountLoading;
  }
  if (editorAutoApply) {
    editorAutoApply.hidden = !signedIn;
    editorAutoApply.disabled = busy || accountLoading;
  }
}

function renderAccountDialog() {
  if (!accountDialog) return;
  if (!accountSummary.signed_in && accountPanel === 'profile') accountPanel = 'login';
  else if (accountSummary.signed_in && accountPanel !== 'profile') accountPanel = 'profile';
  const isProfile = accountPanel === 'profile';
  const isVerify = accountPanel === 'verify';
  const isRegister = accountPanel === 'register';
  const isLogin = accountPanel === 'login';
  const locked = accountLoading || busy;

  if (accountTabs) accountTabs.hidden = isProfile || isVerify;
  accountTabRegister?.setAttribute('aria-selected', isRegister ? 'true' : 'false');
  accountTabLogin?.setAttribute('aria-selected', isLogin ? 'true' : 'false');
  if (registerForm) registerForm.hidden = !isRegister;
  if (verifyForm) verifyForm.hidden = !isVerify;
  if (loginForm) loginForm.hidden = !isLogin;
  if (profilePanel) profilePanel.hidden = !isProfile;

  if (verifyEmail) verifyEmail.textContent = pendingVerifyEmail;
  if (accountDialog.open) {
    accountDialog.querySelectorAll('button').forEach(button => {
      button.disabled = locked;
    });
  }
  if (registerEmail) registerEmail.disabled = locked;
  if (registerPassword) registerPassword.disabled = locked;
  if (verifyCode) verifyCode.disabled = locked;
  if (loginEmail) loginEmail.disabled = locked;
  if (loginPassword) loginPassword.disabled = locked;
  if (resendBtn) {
    resendBtn.textContent = resendSeconds > 0 ? `${resendSeconds}s 后重发` : '重新发送验证码';
    resendBtn.disabled = locked || resendSeconds > 0;
  }

  const s = accountSummary;
  if (profileEmail) profileEmail.textContent = s.email || '—';
  if (profileWorkspace) profileWorkspace.textContent = s.tenant_name || (s.degraded ? '基础模式' : '默认工作区');
  if (profileTier) profileTier.textContent = s.degraded ? '基础模式' : formatTier(s.tier);
  if (profileUsage) {
    if (s.degraded) {
      profileUsage.textContent = '基础模式暂不展示';
    } else if (s.requests_30d > 0) {
      profileUsage.textContent = `${formatNumber(s.requests_30d)} 次 · 省 ${formatNumber(s.saved_tokens_30d)} Token`;
    } else {
      profileUsage.textContent = '近 30 天暂无调用';
    }
  }
  if (trialMeter) {
    const showTrial = !s.degraded && (s.trial_provisioned || s.workspace_mode === 'trial') && s.trial_total_tokens > 0;
    trialMeter.hidden = !showTrial;
    if (showTrial) {
      trialMeter.dataset.tone = s.trial_exhausted ? 'warn' : '';
      if (trialText) {
        trialText.textContent = `${formatNumber(s.trial_remaining_tokens)} / ${formatNumber(s.trial_total_tokens)} Token`;
      }
      if (trialFill?.style) {
        const pct = Math.max(0, Math.min(100, Math.round((s.trial_remaining_tokens / s.trial_total_tokens) * 100)));
        trialFill.style.width = `${pct}%`;
      }
    }
  }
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
  renderAccountHeader();
  renderOnboardingBar();
  renderEditorAccountBar();
  renderAccountDialog();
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

function stopResendCooldown() {
  clearInterval(resendTimer);
  resendTimer = undefined;
  resendSeconds = 0;
}

function startResendCooldown(seconds) {
  stopResendCooldown();
  resendSeconds = Math.max(1, Math.floor(Number(seconds) || 60));
  renderAccountDialog();
  resendTimer = setInterval(() => {
    resendSeconds = Math.max(0, resendSeconds - 1);
    if (resendSeconds <= 0) stopResendCooldown();
    renderAccountDialog();
  }, 1000);
}

function clearAccountSecrets() {
  if (registerPassword) registerPassword.value = '';
  if (loginPassword) loginPassword.value = '';
  if (verifyCode) verifyCode.value = '';
}

function hideAccountNotices() {
  if (accountError) accountError.textContent = '';
  if (emailExistsRow) emailExistsRow.hidden = true;
  if (switchLoginBtn) switchLoginBtn.hidden = true;
  if (turnstileBox) turnstileBox.hidden = true;
}

function openAccountDialog(preferredPanel = 'register') {
  if (!accountDialog) return;
  hideAccountNotices();
  accountPanel = accountSummary.signed_in ? 'profile' : preferredPanel;
  if (!accountDialog.open) accountDialog.showModal();
  render();
  if (accountPanel === 'register') registerEmail?.focus();
  else if (accountPanel === 'login') loginEmail?.focus();
  else if (accountPanel === 'verify') verifyCode?.focus();
}

function switchAccountPanel(panel) {
  if (accountLoading || busy) return;
  hideAccountNotices();
  accountPanel = panel;
  render();
  if (panel === 'register') registerEmail?.focus();
  else if (panel === 'login') loginEmail?.focus();
}

function switchRegisterToLogin() {
  if (accountLoading || busy) return;
  const typedEmail = registerEmail?.value.trim() ?? '';
  if (loginEmail && typedEmail) loginEmail.value = typedEmail;
  clearAccountSecrets();
  hideAccountNotices();
  accountPanel = 'login';
  render();
  (typedEmail ? loginPassword : loginEmail)?.focus();
}

function backToRegister() {
  if (accountLoading || busy) return;
  stopResendCooldown();
  if (verifyCode) verifyCode.value = '';
  if (registerEmail && !registerEmail.value.trim() && pendingVerifyEmail) {
    registerEmail.value = pendingVerifyEmail;
  }
  hideAccountNotices();
  accountPanel = 'register';
  render();
  registerEmail?.focus();
}

async function openAccountExternal(url) {
  try {
    await invoke('open_account_link', { url });
  } catch (error) {
    if (accountDialog?.open && accountError) accountError.textContent = String(error);
    else globalStatus.textContent = String(error);
  }
}

async function loadAccountSummary(reportErrors = false) {
  try {
    const result = await invoke('account_summary');
    if (result && typeof result.signed_in === 'boolean') {
      accountSummary = normalizeAccountSummary(result);
    }
  } catch (error) {
    if (reportErrors) {
      if (accountDialog?.open && accountError) accountError.textContent = String(error);
      else globalStatus.textContent = String(error);
    }
  }
  render();
}

async function refreshAllAccountState(reportErrors = true) {
  if (accountLoading || busy) return;
  accountLoading = true;
  if (accountError) accountError.textContent = '';
  render();
  try {
    await loadAccountSummary(reportErrors);
    await refresh();
  } finally {
    accountLoading = false;
    render();
  }
}

async function handleResendCode() {
  if (accountLoading || busy || resendSeconds > 0 || !pendingVerifyEmail) return;
  accountLoading = true;
  if (accountError) accountError.textContent = '';
  render();
  try {
    const res = await invoke('account_resend_code', { email: pendingVerifyEmail });
    if (verifyHint && res?.message) verifyHint.textContent = res.message;
    startResendCooldown(res?.retry_after_seconds || 60);
  } catch (error) {
    if (accountError) accountError.textContent = String(error);
  } finally {
    accountLoading = false;
    render();
  }
}

async function handleLogout() {
  if (accountLoading || busy) return;
  accountLoading = true;
  if (accountError) accountError.textContent = '';
  render();
  try {
    const summary = await invoke('account_logout');
    accountSummary = normalizeAccountSummary(summary);
    accountDialog?.close();
  } catch (error) {
    if (accountError) accountError.textContent = String(error);
  } finally {
    accountLoading = false;
    render();
  }
}

async function runAutoApply(client = null, fromEditor = false) {
  if (busy || accountLoading) return;
  busy = true;
  if (fromEditor && keyError) keyError.textContent = '';
  const pendingClients = client
    ? [client]
    : clients.filter(entry => entry.installed && !entry.configured).map(entry => entry.client);
  for (const target of pendingClients) {
    notes.set(target, { label: '正在处理' });
  }
  render();
  try {
    const result = await invoke('account_auto_apply', { client });
    if (result?.summary) {
      accountSummary = normalizeAccountSummary(result.summary);
    }
    let importClient = null;
    let errorItem = null;
    for (const item of result?.applied ?? []) {
      const info = clients.find(entry => entry.client === item.client);
      if (item.state === 'error') {
        notes.set(item.client, { label: '操作未完成', detail: item.message || '自动配置失败', error: true });
        if (!errorItem) errorItem = item;
      } else if (item.state === 'restart_pending') {
        notes.set(item.client, { label: '待重启', detail: item.message || '' });
        if (info) info.restart_state = 'pending';
      } else if (item.state === 'import') {
        notes.set(item.client, { label: '导入配置', detail: item.message || '' });
        if (!importClient) importClient = item.client;
      } else {
        notes.set(item.client, { label: '配置已保存', detail: '' });
        if (info && item.state === 'restarted') info.restart_state = 'completed';
      }
    }
    if (fromEditor && keyDialog?.open) keyDialog.close();
    render();
    await refresh();
    if (importClient) {
      const current = clients.find(entry => entry.client === importClient);
      if (current?.configuration_state === 'import_pending') showStatus(current);
      else if (current) showStatus(current, notes.get(importClient));
    } else if (errorItem) {
      const current = clients.find(entry => entry.client === errorItem.client);
      showStatus(current ?? null, {
        label: '部分客户端未完成',
        detail: result?.message || errorItem.message || '部分客户端自动配置未完成',
        error: true,
      });
    }
  } catch (error) {
    for (const target of pendingClients) {
      if (notes.get(target)?.label === '正在处理') notes.delete(target);
    }
    if (fromEditor && keyError) {
      keyError.textContent = String(error);
    } else if (client) {
      notes.set(client, { label: '操作未完成', detail: String(error), error: true });
    } else if (statusDialog) {
      showStatus(null, { label: '自动配置未完成', detail: String(error), error: true });
    } else {
      globalStatus.textContent = String(error);
    }
  } finally {
    busy = false;
    render();
  }
}

async function submitAccountForm(event) {
  const form = event.target.closest('[data-account-form]');
  if (!form) return;
  event.preventDefault();
  if (accountLoading || busy || !accountDialog?.open) return;
  const kind = form.dataset.accountForm;
  hideAccountNotices();
  accountLoading = true;
  render();
  try {
    if (kind === 'register') {
      const email = registerEmail?.value.trim() ?? '';
      const password = registerPassword?.value ?? '';
      const res = await invoke('account_register', { email, password });
      if (res?.status === 'verify_required') {
        clearAccountSecrets();
        pendingVerifyEmail = res.email || email;
        if (verifyHint) verifyHint.textContent = res.message || '未收到验证码？';
        accountPanel = 'verify';
        startResendCooldown(res.retry_after_seconds || 60);
        render();
        verifyCode?.focus();
      } else if (res?.status === 'email_exists') {
        if (accountError) accountError.textContent = res.message || '该邮箱已注册，请直接登录';
        if (emailExistsRow) emailExistsRow.hidden = false;
        if (switchLoginBtn) switchLoginBtn.hidden = false;
      } else if (res?.status === 'signed_in') {
        clearAccountSecrets();
        accountSummary = normalizeAccountSummary(res.summary);
        accountDialog.close();
        await refresh();
      }
    } else if (kind === 'verify') {
      const code = verifyCode?.value.trim() ?? '';
      const summary = await invoke('account_verify_email', { email: pendingVerifyEmail, code });
      accountSummary = normalizeAccountSummary(summary);
      stopResendCooldown();
      clearAccountSecrets();
      accountDialog.close();
      await refresh();
    } else if (kind === 'login') {
      const email = loginEmail?.value.trim() ?? '';
      const password = loginPassword?.value ?? '';
      const res = await invoke('account_login', { email, password });
      if (res?.status === 'signed_in') {
        clearAccountSecrets();
        accountSummary = normalizeAccountSummary(res.summary);
        accountDialog.close();
        await refresh();
      } else if (res?.status === 'verify_required') {
        clearAccountSecrets();
        pendingVerifyEmail = res.email || email;
        if (verifyHint) verifyHint.textContent = res.message || '请先完成邮箱验证';
        accountPanel = 'verify';
        startResendCooldown(res.retry_after_seconds || 60);
        render();
        verifyCode?.focus();
      } else if (res?.status === 'turnstile_required') {
        clearAccountSecrets();
        pendingWebLoginUrl = res.web_login_url || ACCOUNTS_URL;
        if (turnstileMessage) {
          turnstileMessage.textContent = res.message || '当前需要安全人机验证，请在浏览器完成登录。';
        }
        if (turnstileBox) turnstileBox.hidden = false;
      }
    }
  } catch (error) {
    if (accountError) accountError.textContent = String(error);
  } finally {
    accountLoading = false;
    render();
  }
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
  if (action === 'open_console') return openAccountExternal(accountSummary.console_url || CONSOLE_URL);
  if (action === 'open_upgrade') {
    const url = accountSummary.trial_exhausted || accountSummary.workspace_mode === 'setup_required'
      ? (accountSummary.bind_provider_url || accountSummary.upgrade_url || BIND_PROVIDER_URL)
      : (accountSummary.upgrade_url || accountSummary.bind_provider_url || UPGRADE_URL);
    return openAccountExternal(url);
  }
  if (action === 'open_web_login') return openAccountExternal(pendingWebLoginUrl || ACCOUNTS_URL);
  if (action === 'close_account') {
    if (!accountLoading && !busy) accountDialog?.close();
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
  if (action === 'open_account') return openAccountDialog(accountSummary.signed_in ? 'profile' : 'register');
  if (action === 'account_tab_register') return switchAccountPanel('register');
  if (action === 'account_tab_login') return switchAccountPanel('login');
  if (action === 'account_switch_login') return switchRegisterToLogin();
  if (action === 'account_back_register') return backToRegister();
  if (action === 'account_resend') return handleResendCode();
  if (action === 'account_refresh') return refreshAllAccountState(true);
  if (action === 'account_logout') return handleLogout();
  if (action === 'onboarding_primary') return onboardingHandlers.primary?.();
  if (action === 'onboarding_secondary') return onboardingHandlers.secondary?.();
  if (action === 'onboarding_tertiary') return onboardingHandlers.tertiary?.();
  if (action === 'editor_quick_register') {
    keyDialog?.close();
    return openAccountDialog('register');
  }
  if (action === 'editor_auto_apply') {
    return runAutoApply(keyDialog?.dataset?.client || null, true);
  }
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
    if (!info.key_mask && !accountSummary.signed_in) return editKey(card, info, action);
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

function handleSubmit(event) {
  if (event.target.closest('[data-key-editor]')) return submitKey(event);
  if (event.target.closest('[data-account-form]')) return submitAccountForm(event);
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
accountDialog?.addEventListener('close', () => {
  clearAccountSecrets();
  hideAccountNotices();
  stopResendCooldown();
});
accountDialog?.addEventListener('cancel', event => {
  if (accountLoading || busy) event.preventDefault();
});
statusDialog?.addEventListener('close', () => { confirmedAction = undefined; });
document.addEventListener('click', handle);
document.addEventListener('submit', handleSubmit);
if (invoke) {
  void refresh();
  void checkForUpdates();
  void loadAccountSummary(false);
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
