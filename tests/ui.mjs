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
  assert.equal((html.match(/type="password"/g) ?? []).length, 1);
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
