import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

test('Windows MSI uses the native Program Files directory and machine registration', async () => {
  const project = await readFile(new URL('../packaging/windows/gateway-desktop.wxs', import.meta.url), 'utf8')
    .catch(() => '');
  assert.match(project, /InstallScope="perMachine"/);
  assert.match(project, /<Directory Id="ProgramFiles64Folder">\s*<Directory Id="INSTALLDIR" Name="Korvexor Gateway"/);
  assert.match(project, /<RegistryValue Root="HKLM" Key="Software\\Korvexor\\GatewayDesktop\\Installer"\s*Name="InstallPath"/);
  assert.match(project, /<File Id="GatewayDesktopExe"/);
  assert.match(project, /<Shortcut Id="GatewayDesktopShortcut"[^>]+Target="\[#GatewayDesktopExe\]"/);
  assert.match(project, /<Shortcut Id="GatewayStartMenuShortcut"[^>]+Target="\[#GatewayDesktopExe\]"/);
  assert.doesNotMatch(project, /Id="ARPSYSTEMCOMPONENT"|Id="InstalledAppsEntry"/);
  assert.match(project, /<Feature[\s\S]*<ComponentRef Id="ApplicationFiles"/);
});

test('Windows MSI offers a directory picker on fresh installs and interactive removal from Windows', async () => {
  const project = await readFile(new URL('../packaging/windows/gateway-desktop.wxs', import.meta.url), 'utf8');
  const wizard = await readFile(new URL('../packaging/windows/gateway-desktop-ui.wxs', import.meta.url), 'utf8')
    .catch(() => '');
  assert.match(project, /<UIRef Id="GatewayDesktopUI"/);
  assert.match(project, /Target="\[System64Folder\]msiexec\.exe"[^>]*Arguments="\/x \[ProductCode\] \/qf"/);
  assert.match(project, /Id="InstallWebView2"[^>]*Execute="deferred"[^>]*Impersonate="no"/);
  assert.doesNotMatch(project, /Id="WEBVIEW2_USER"/);
  assert.match(wizard, /Dialog="WelcomeDlg" Control="Next"[^>]*Value="InstallDirDlg"[^>]*>NOT Installed AND NOT EXISTING_INSTALLDIR/);
  assert.match(wizard, /Dialog="InstallDirDlg" Control="ChangeFolder"[^>]*Value="BrowseDlg"/);
  assert.match(wizard, /\[INSTALLDIR\]/);
  assert.match(project, /<Property Id="WIXUI_INSTALLDIR" Value="INSTALLDIR"/);
  assert.match(project, /Id="ValidateGatewayInstallDirectory"[^>]*Execute="deferred"[^>]*Impersonate="no"/);
  assert.match(project, /SetProperty Id="ValidateGatewayInstallDirectory" Value="\[INSTALLDIR\]"[^>]*Sequence="execute"/);
  assert.match(project, /Action="ValidateGatewayInstallDirectory" After="InstallInitialize"/);
  assert.match(wizard, /Dialog="InstallDirDlg" Control="Next"[^>]*Value="CheckGatewayInstallDirectory"/);
});

test('Windows MSI only commits cleanup after an interactive removal with explicit consent', async () => {
  const project = await readFile(new URL('../packaging/windows/gateway-desktop.wxs', import.meta.url), 'utf8');
  const wizard = await readFile(new URL('../packaging/windows/gateway-desktop-ui.wxs', import.meta.url), 'utf8')
    .catch(() => '');
  assert.match(wizard, /Type="CheckBox"[^>]*Property="GatewayCleanupChoice"[^>]*CheckBoxValue="1"/);
  assert.doesNotMatch(wizard, /<Property Id="GatewayCleanupChoice"[^>]*Value=/);
  assert.match(wizard, /<Publish Property="GATEWAY_REMOVE_DATA" Value="1">GatewayCleanupChoice = "1" AND GatewayDataCanBeRemoved = "1"<\/Publish>/);
  assert.match(project, /Id="RemoveGatewayData"[^>]*Execute="commit"[^>]*Impersonate="yes"/);
  assert.match(project, /Action="RemoveGatewayData" Before="InstallFinalize">\s*Installed AND REMOVE = "ALL" AND NOT UPGRADINGPRODUCTCODE AND UILevel = 5 AND GATEWAY_REMOVE_DATA = "1"/);
  assert.match(project, /Value="UserSid=\[GATEWAY_CLEANUP_USER\]"/);
  const action = await readFile(new URL('../packaging/windows/gateway-data-actions.cs', import.meta.url), 'utf8');
  assert.match(action, /CredDeleteW/);
  assert.match(action, /client \+ "-transaction-backup"/);
});

test('Windows MSI uninstall cleanup removes both client keys and account keyring slots', async () => {
  const action = await readFile(new URL('../packaging/windows/gateway-data-actions.cs', import.meta.url), 'utf8');
  const appIdMatch = action.match(/private const string AppId = "([^"]+)";/);
  assert.ok(appIdMatch, 'AppId constant should be defined');
  const appId = appIdMatch[1];
  assert.equal(appId, 'com.korvexor.gateway-desktop');

  const bodyMatch = action.match(/internal static void RemoveGatewayCredentials\(Action<string> delete\)\s*\{([\s\S]*?)\r?\n    \}/);
  assert.ok(bodyMatch, 'RemoveGatewayCredentials method should be defined');
  const body = bodyMatch[1];

  const arrays = new Map();
  for (const match of action.matchAll(/private static readonly string\[\] (\w+)\s*=\s*\{([^}]*)\};/g)) {
    const values = [...match[2].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
    arrays.set(match[1], values);
  }
  assert.deepEqual(arrays.get('Clients'), ['codex', 'claude']);

  const deletedTargets = new Set();
  for (const match of body.matchAll(/foreach\s*\(string\s+(\w+)\s+in\s+(\w+)\)\s*\{([\s\S]*?)\}/g)) {
    const [, itemVar, arrName, loopBody] = match;
    const values = arrays.get(arrName) ?? [];
    for (const delMatch of loopBody.matchAll(/delete\(([^)]+)\);/g)) {
      const expr = delMatch[1].trim();
      for (const value of values) {
        if (expr === `${itemVar} + "." + AppId`) {
          deletedTargets.add(`${value}.${appId}`);
        } else {
          const suffixMatch = expr.match(new RegExp(`^${itemVar}\\s*\\+\\s*"([^"]+)"\\s*\\+\\s*"\\."\\s*\\+\\s*AppId$`));
          if (suffixMatch) {
            deletedTargets.add(`${value}${suffixMatch[1]}.${appId}`);
          }
        }
      }
    }
  }
  for (const delMatch of body.matchAll(/delete\("([^"]+)"\s*\+\s*(?:"\."\s*\+\s*)?AppId\);/g)) {
    const prefix = delMatch[1].endsWith('.') ? delMatch[1] : `${delMatch[1]}.`;
    deletedTargets.add(`${prefix}${appId}`);
  }

  for (const expected of [
    'codex.com.korvexor.gateway-desktop',
    'codex-transaction-backup.com.korvexor.gateway-desktop',
    'claude.com.korvexor.gateway-desktop',
    'claude-transaction-backup.com.korvexor.gateway-desktop',
    'account-access.com.korvexor.gateway-desktop',
    'account-refresh.com.korvexor.gateway-desktop',
    'account-email.com.korvexor.gateway-desktop',
  ]) {
    assert.ok(
      deletedTargets.has(expected),
      `RemoveGatewayCredentials must delete ${expected}, got: ${[...deletedTargets].join(', ')}`,
    );
  }
});

test('Windows MSI directs legacy per-user installs through explicit scope migration', async () => {
  const project = await readFile(new URL('../packaging/windows/gateway-desktop.wxs', import.meta.url), 'utf8');
  assert.match(project, /Id="LegacyInstallPath" Root="HKCU"/);
  assert.match(project, /Installed OR NOT LEGACY_INSTALLDIR/);
  assert.match(project, /Installed OR NOT EXISTING_INSTALLDIR OR WIX_UPGRADE_DETECTED OR WIX_DOWNGRADE_DETECTED/);
});
