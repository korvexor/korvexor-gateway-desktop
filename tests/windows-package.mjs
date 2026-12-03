import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

test('Windows MSI uses a per-user application directory and owns its shortcut', async () => {
  const project = await readFile(new URL('../packaging/windows/gateway-desktop.wxs', import.meta.url), 'utf8')
    .catch(() => '');
  assert.match(project, /InstallScope="perUser"/);
  assert.match(project, /Id="LocalAppDataFolder"/);
  assert.match(project, /Name="Programs"/);
  assert.match(project, /<File Id="GatewayDesktopExe"/);
  assert.match(project, /<Shortcut[^>]+Target="\[#GatewayDesktopExe\]"/);
  assert.match(project, /<Feature[\s\S]*<ComponentRef Id="ApplicationFiles"/);
});

test('Windows MSI guides setup through a fixed-path wizard and offers removal from Start', async () => {
  const project = await readFile(new URL('../packaging/windows/gateway-desktop.wxs', import.meta.url), 'utf8');
  const wizard = await readFile(new URL('../packaging/windows/gateway-desktop-ui.wxs', import.meta.url), 'utf8')
    .catch(() => '');
  assert.match(project, /<UIRef Id="GatewayDesktopUI"/);
  assert.match(project, /Target="\[System64Folder\]msiexec\.exe"[^>]*Arguments="\/x \[ProductCode\] \/qf"/);
  assert.match(wizard, /Dialog="WelcomeDlg" Control="Next"[^>]*Value="GatewayInstallDlg"/);
  assert.match(wizard, /\[INSTALLDIR\]/);
  assert.doesNotMatch(wizard, /BrowseDlg|PathEdit/);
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
});
