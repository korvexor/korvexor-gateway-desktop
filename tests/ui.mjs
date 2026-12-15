import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

test('desktop exposes download and recovery actions for both clients', async () => {
  const html = await readFile(new URL('../ui/index.html', import.meta.url), 'utf8').catch(() => '');
  for (const client of ['codex', 'claude']) {
    assert.ok(html.includes(`data-client="${client}"`), `missing ${client} controls`);
  }
  for (const action of ['download', 'apply', 'restore', 'restart']) {
    assert.ok(html.includes(`data-action="${action}"`), `missing ${action} button`);
  }
  const clientsSection = html.match(/<section class="clients"[\s\S]*?<\/section>/)?.[0] ?? '';
  const keyEditor = html.match(/<dialog id="key-editor"[\s\S]*?<\/dialog>/)?.[0] ?? '';
  assert.equal((clientsSection.match(/type="password"/g) ?? []).length, 0);
  assert.equal((keyEditor.match(/type="password"/g) ?? []).length, 1);
  assert.match(html, /<dialog id="key-editor"/);
  assert.doesNotMatch(html, /data-action="(?:test_key|update_key)"/);
  assert.match(html, /下载 Codex/);
  assert.match(html, /下载 Claude/);
  assert.doesNotMatch(html, /<details\b/);
});

test('the window bar keeps version, upgrade and two window controls together', async () => {
  const html = await readFile(new URL('../ui/index.html', import.meta.url), 'utf8');
  const config = JSON.parse(await readFile(new URL('../tauri.conf.json', import.meta.url), 'utf8'));
  const header = html.match(/<header\b[^>]*>[\s\S]*?<\/header>/)?.[0] ?? '';
  for (const item of ['open_website', 'check_update', 'install_update', 'minimize_window', 'close_window']) {
    assert.ok(header.includes(`data-action="${item}"`), `missing ${item} from the window bar`);
  }
  assert.match(header, /id="app-version"/);
  assert.match(header, /data-action="install_update" hidden>更新<\/button>/);
  assert.doesNotMatch(header, /data-action="maximize/);
  assert.equal(config.app.windows[0].decorations, false);
  assert.equal(config.app.windows[0].maximizable, false);
  assert.equal(config.app.windows[0].resizable, false);
});

test('desktop window geometry and theme align with the official Korvexor Portal light slate and cyan tokens', async () => {
  const config = JSON.parse(await readFile(new URL('../tauri.conf.json', import.meta.url), 'utf8'));
  const css = await readFile(new URL('../ui/styles.css', import.meta.url), 'utf8');
  const win = config.app.windows[0];

  assert.equal(win.width, 760);
  assert.equal(win.height, 560);
  assert.equal(win.minWidth, 560);
  assert.equal(win.minHeight, 560);
  assert.equal(win.shadow, false);
  assert.match(config.app.security.csp, /default-src 'self'/);
  assert.match(config.app.security.csp, /style-src 'self'/);

  assert.match(css, /color-scheme:\s*light\b/);
  for (const token of ['#f8fafc', '#0f172a', '#0e7490', '#ecfeff', '#e2e8f0']) {
    assert.ok(css.toLowerCase().includes(token), `missing official Portal brand token ${token}`);
  }
  assert.doesNotMatch(css, /@import\b|https?:\/\//i, 'styles.css must use pure system fonts with zero external URLs');
  for (const selector of [
    '.account-pill',
    '.onboarding-bar',
    '#account-dialog',
    '.account-tabs',
    '.code-input',
    '.turnstile-notice',
    '.trial-meter',
    '.editor-account-bar',
  ]) {
    assert.ok(css.includes(selector), `missing expected commercial UI selector ${selector}`);
  }
});

test('desktop exposes account trigger, onboarding bar, key-editor shortcuts, 4-panel account dialog, and CSS polish', async () => {
  const html = await readFile(new URL('../ui/index.html', import.meta.url), 'utf8');
  const css = await readFile(new URL('../ui/styles.css', import.meta.url), 'utf8');

  const header = html.match(/<header\b[^>]*>[\s\S]*?<\/header>/)?.[0] ?? '';
  assert.match(header, /<button[^>]*id="account-trigger"[^>]*class="account-pill"[^>]*data-action="open_account"/);
  assert.doesNotMatch(header, /id="account-trigger"[^>]*class="[^"]*\bquiet\b/);
  assert.match(header, /data-action="open_console"[^>]*>控制台 ↗<\/button>/);

  const main = html.match(/<main>[\s\S]*?<\/main>/)?.[0] ?? '';
  const onboardingIdx = main.indexOf('id="onboarding-bar"');
  const clientsIdx = main.indexOf('class="clients"');
  assert.ok(onboardingIdx >= 0 && clientsIdx > onboardingIdx, 'onboarding-bar must appear inside <main> above .clients');
  for (const marker of [
    'id="onboarding-title"',
    'id="onboarding-sub"',
    'data-action="onboarding_primary"',
    'data-action="onboarding_secondary"',
    'data-action="onboarding_tertiary"',
  ]) {
    assert.ok(main.includes(marker), `missing onboarding element ${marker}`);
  }

  const keyEditor = html.match(/<dialog id="key-editor"[\s\S]*?<\/dialog>/)?.[0] ?? '';
  assert.match(keyEditor, /class="editor-account-bar"/);
  assert.match(keyEditor, /data-action="editor_quick_register"/);
  assert.match(keyEditor, /data-action="editor_auto_apply"/);

  const accountDialog = html.match(/<dialog id="account-dialog"[\s\S]*?<\/dialog>/)?.[0] ?? '';
  assert.ok(accountDialog.length > 0, 'missing <dialog id="account-dialog">');
  assert.equal((accountDialog.match(/type="password"/g) ?? []).length, 2, 'account dialog should have register and login password inputs');
  for (const marker of [
    'data-action="close_account"',
    'data-action="account_tab_register"',
    'data-action="account_tab_login"',
    'id="account-register-form"',
    'data-account-form="register"',
    'id="account-register-email"',
    'id="account-register-password"',
    'minlength="8"',
    'data-action="account_switch_login"',
    'id="account-verify-form"',
    'data-account-form="verify"',
    'id="account-verify-email"',
    'id="account-verify-code"',
    'class="code-input"',
    'maxlength="6"',
    'id="account-resend"',
    'data-action="account_resend"',
    'data-action="account_back_register"',
    'id="account-login-form"',
    'data-account-form="login"',
    'id="account-login-email"',
    'id="account-login-password"',
    'id="account-turnstile"',
    'data-action="open_web_login"',
    'id="account-profile-panel"',
    'class="trial-meter"',
    'class="trial-meter-fill"',
    'data-action="open_console"',
    'data-action="open_upgrade"',
    'data-action="account_refresh"',
    'data-action="account_logout"',
    'id="account-error"',
  ]) {
    assert.ok(accountDialog.includes(marker), `missing account dialog marker ${marker}`);
  }

  assert.match(css, /\.account-tab:not\(\[aria-selected="true"\]\):hover:enabled\s*\{/);
  assert.doesNotMatch(css, /\.account-tab:hover:enabled\s*\{/);
  assert.match(css, /\.client-note\[data-error\]:hover:enabled\s*\{[^}]*var\(--error-ink\)/);
  assert.match(css, /\.onboarding-bar\[data-tone="muted"\]\s+\.onboarding-sub\s*\{[^}]*#475569/);
  assert.match(css, /\.badge\s*\{[^}]*color:\s*#475569/);
  assert.match(css, /\.account-tab\s*\{[^}]*color:\s*#475569/);
});
