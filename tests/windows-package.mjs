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
