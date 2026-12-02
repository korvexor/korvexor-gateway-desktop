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
  assert.match(html, /type="password"/);
});
