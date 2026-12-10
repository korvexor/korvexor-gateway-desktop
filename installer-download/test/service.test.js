import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { readFileSync } from 'node:fs';
import { mkdir, mkdtemp, readdir, rm, utimes, writeFile } from 'node:fs/promises';
import { createServer, request } from 'node:http';
import { createServer as createTlsServer } from 'node:https';
import { connect, createServer as createTcpServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { createDownloadService } from '../src/service.js';

const password = 'local-test-internal-credential-0123456';
const installer = Buffer.from('verified installer file contents');
const digest = createHash('sha256').update(installer).digest('hex');
const grantPath = '/internal/v1/download-authorizations';
const assetPath = `/v1/installers/codex/windows/x64/${digest}`;
const selection = { product: 'codex', platform: 'windows', arch: 'x64', subject: 'key:sample' };

test('licensed Codex bundles require approved storage and the official package family', async (t) => {
  const root = await mkdtemp(join(tmpdir(), 'licensed-installer-test-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  await writeFile(join(root, digest + '.installer'), installer);
  const licensed = (catalog) => {
    Object.assign(catalog.assets[0], { installerType: 'zip', filename: 'Codex-windows-x64.zip', bundleId: 'OpenAI.Codex_2p2nqsd0c76g0' });
    return catalog;
  };
  const { service } = await fixture(t, { approvedAssetRoot: root, catalog: licensed });
  const result = await grant(service);
  assert.equal(result.installerType, 'zip');
  assert.equal(result.bundleId, 'OpenAI.Codex_2p2nqsd0c76g0');
  assert.equal((await download(service, result.downloadToken)).status, 200);
  await assert.rejects(fixture(t, { catalog: licensed }), /approved/);
  await assert.rejects(fixture(t, { approvedAssetRoot: root, catalog: (catalog) => {
    licensed(catalog).assets[0].bundleId = 'wrong.family';
    return catalog;
  }}), /identity/);
});

test('refuses plaintext proxy credentials outside the loopback interface', async () => {
  await assert.rejects(createDownloadService({
    publicOrigin: 'https://downloads.example.test',
    proxy: { origin: 'http://proxy.example.test:8080', username: 'test', password: 'test-only' },
  }), /proxy transport must use HTTPS/);
});

async function start(t, server, protocol = 'http') {
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(async () => {
    server.closeAllConnections?.();
    server.close();
    await serviceCleanup(server);
  });
  return `${protocol}://127.0.0.1:${server.address().port}`;
}

const serviceCleanup = (server) => server.dispose?.();

async function fixture(t, options = {}) {
  let upstreamRequests = 0;
  const upstream = await start(t, createServer((req, res) => {
    upstreamRequests++;
    assert.equal(req.headers.authorization, undefined);
    assert.equal(req.headers.range, undefined);
    if (options.upstream) {
      options.upstream(req, res, upstreamRequests);
      return;
    }
    res.end(installer);
  }));
  const origins = { codex: [upstream], claude: [upstream] };
  const entry = {
    product: 'codex',
    platform: 'windows',
    arch: 'x64',
    sourceUrl: upstream + '/official/installer',
    redirectUrls: options.redirects?.(upstream) ?? [],
    version: '1.2.3.4',
    filename: 'Codex-x64.msix',
    sha256: digest,
    sizeBytes: installer.length,
    installerType: 'msix',
    signer: 'a'.repeat(64),
  };
  const server = await createDownloadService({
    publicOrigin: options.publicOrigin ?? 'http://127.0.0.1:8000',
    internalToken: password,
    catalog: options.catalog?.({ origins, assets: [entry] }) ?? { origins, assets: [entry] },
    allowLoopbackHttp: true,
    cacheRoot: options.cacheRoot,
    staleCacheMs: options.staleCacheMs,
    approvedAssetRoot: options.approvedAssetRoot,
    now: options.now,
    limits: options.limits,
  });
  const service = await start(t, server);
  return { service, upstreamRequests: () => upstreamRequests };
}

function authorize(service, body = selection, token = password) {
  return fetch(service + grantPath, {
    method: 'POST',
    headers: { 'content-type': 'application/json', authorization: `Bearer ${token}` },
    body: JSON.stringify(body),
  });
}

async function grant(service, body) {
  const response = await authorize(service, body);
  assert.equal(response.status, 200);
  return response.json();
}

function download(service, ticket, options = {}) {
  const { path = assetPath, range, ifRange } = options;
  const headers = {};
  if (ticket) headers.authorization = `Bearer ${ticket}`;
  if (range) headers.range = range;
  if (ifRange) headers['if-range'] = ifRange;
  return fetch(service + path, { headers, redirect: 'manual' });
}

test('issues metadata and serves only the authorized verified asset', async (t) => {
  const { service, upstreamRequests } = await fixture(t);
  const result = await grant(service);
  assert.deepEqual(result, {
    downloadUrl: 'http://127.0.0.1:8000' + assetPath,
    downloadToken: result.downloadToken,
    version: '1.2.3.4',
    filename: 'Codex-x64.msix',
    sha256: digest,
    sizeBytes: installer.length,
    installerType: 'msix',
    signer: 'a'.repeat(64),
  });
  assert.match(result.downloadToken, /^[A-Za-z0-9_-]{43}$/);
  assert.equal((await download(service)).status, 401);
  assert.equal((await download(service, password)).status, 401);
  const ambiguous = await authorize(service, { ...selection, url: 'https://example.test/file' });
  assert.equal(ambiguous.status, 400);
  assert.equal((await authorize(service, selection, result.downloadToken)).status, 401);
  assert.equal((await authorize(service, { ...selection, arch: 'arm64' })).status, 404);
  assert.equal(upstreamRequests(), 0);
  const response = await download(service, result.downloadToken);
  assert.equal(response.status, 200);
  assert.equal(response.headers.get('content-length'), String(installer.length));
  assert.equal(response.headers.get('content-disposition'), 'attachment; filename="Codex-x64.msix"');
  assert.equal(response.headers.get('cache-control'), 'no-store');
  assert.deepEqual(Buffer.from(await response.arrayBuffer()), installer);
  assert.equal(upstreamRequests(), 1);
});

test('streams approved staged bytes without fetching from the vendor on a customer request', async (t) => {
  const root = await mkdtemp(join(tmpdir(), 'korvexor-approved-installer-test-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  await writeFile(join(root, digest + '.installer'), installer);
  const { service, upstreamRequests } = await fixture(t, { approvedAssetRoot: root });
  const { downloadToken } = await grant(service);
  const response = await download(service, downloadToken, { range: 'bytes=1-3' });
  assert.equal(response.status, 206);
  assert.deepEqual(Buffer.from(await response.arrayBuffer()), installer.subarray(1, 4));
  assert.equal(upstreamRequests(), 0);
});

test('never falls back to a vendor fetch when a staged file is missing or has changed', async (t) => {
  const root = await mkdtemp(join(tmpdir(), 'korvexor-approved-installer-test-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const { service, upstreamRequests } = await fixture(t, { approvedAssetRoot: root });
  const { downloadToken } = await grant(service);
  assert.equal((await download(service, downloadToken)).status, 502);
  await writeFile(join(root, digest + '.installer'), Buffer.alloc(installer.length, 1));
  assert.equal((await download(service, downloadToken)).status, 502);
  assert.equal(upstreamRequests(), 0);
});

test('rejects wrong asset, query, unknown route, and absolute-form requests', async (t) => {
  const { service, upstreamRequests } = await fixture(t, {
    catalog: ({ origins, assets }) => ({ origins, assets: [...assets, { ...assets[0], product: 'claude' }] }),
  });
  const { downloadToken } = await grant(service);
  const wrongAsset = assetPath.replace('/codex/', '/claude/');
  assert.equal((await download(service, downloadToken, { path: wrongAsset })).status, 401);
  for (const path of [
    assetPath.replace(digest, 'f'.repeat(64)),
    assetPath + '?url=https://example.test/file',
    '/anything',
  ]) {
    assert.equal((await download(service, downloadToken, { path })).status, 404);
  }
  const absolute = await new Promise((resolve, reject) => {
    const req = request(service, { path: service + assetPath }, (res) => {
      res.resume();
      resolve(res.statusCode);
    });
    req.on('error', reject).end();
  });
  assert.equal(absolute, 404);
  const refusedTunnel = new Promise((resolve, reject) => {
    const conn = connect(new URL(service).port, '127.0.0.1', () => {
      conn.write('CONNECT example.test:443 HTTP/1.1\r\nHost: example.test:443\r\n\r\n');
    });
    conn.on('data', reject);
    conn.on('error', reject);
    conn.on('end', resolve);
  });
  await refusedTunnel;
  assert.equal(upstreamRequests(), 0);
});

test('uses the configured HTTPS origin regardless of ingress headers', async (t) => {
  const publicOrigin = 'https://installers.korvexor.test';
  const { service } = await fixture(t, { publicOrigin });
  const payload = JSON.stringify(selection);
  const received = await new Promise((resolve, reject) => {
    const req = request(service + grantPath, {
      method: 'POST',
      headers: {
        host: 'unrelated.example', authorization: `Bearer ${password}`,
        'content-type': 'application/json', 'content-length': Buffer.byteLength(payload),
        'x-forwarded-host': 'unrelated.example', 'x-forwarded-proto': 'http',
        forwarded: 'host=unrelated.example;proto=http',
      },
    }, async (response) => {
      try {
        assert.equal(response.statusCode, 200);
        const buffers = await Array.fromAsync(response);
        resolve(JSON.parse(Buffer.concat(buffers)));
      } catch (failure) {
        reject(failure);
      }
    });
    req.on('error', reject).end(payload);
  });
  assert.equal(received.downloadUrl, publicOrigin + assetPath);
});

test('requires a short-lived ticket and a configured asset', async (t) => {
  let timestamp = 2000;
  const { service, upstreamRequests } = await fixture(t, {
    now: () => timestamp,
    limits: { ticketTtlMs: 1000 },
  });
  const { downloadToken } = await grant(service);
  timestamp += 1000;
  assert.equal((await download(service, downloadToken)).status, 401);
  assert.equal(upstreamRequests(), 0);
  const empty = await fixture(t, { catalog: ({ origins }) => ({ origins, assets: [] }) });
  assert.equal((await authorize(empty.service)).status, 404);
});

test('serves single byte ranges with strong validators', async (t) => {
  const { service, upstreamRequests } = await fixture(t);
  const { downloadToken } = await grant(service);
  const [etag, size] = [`"sha256-${digest}"`, installer.length];
  for (const [range, start, end] of [
    ['bytes=1-3', 1, 3],
    ['bytes=4-', 4, size - 1],
    ['bytes=-2', size - 2, size - 1],
    [`bytes=${size - 1}-999`, size - 1, size - 1],
  ]) {
    const response = await download(service, downloadToken, { range, ifRange: etag });
    assert.equal(response.status, 206);
    assert.equal(response.headers.get('content-range'), `bytes ${start}-${end}/${size}`);
    assert.equal(response.headers.get('etag'), etag);
    assert.deepEqual(Buffer.from(await response.arrayBuffer()), installer.subarray(start, end + 1));
  }
  for (const range of ['bytes=0-1,4-5', 'bytes=-0', 'bytes=6-5', `bytes=${size}-`]) {
    const response = await download(service, downloadToken, { range });
    assert.equal(response.status, 416);
    assert.equal(response.headers.get('content-range'), `bytes */${size}`);
  }
  const refreshed = await grant(service);
  const stale = await download(service, refreshed.downloadToken, { range: 'bytes=0-1', ifRange: '"stale"' });
  assert.equal(stale.status, 200);
  assert.deepEqual(Buffer.from(await stale.arrayBuffer()), installer);
  assert.equal(upstreamRequests(), 1);
});

test('carries subjects across the quota boundary for still valid tickets', async (t) => {
  let timestamp = 2000;
  const { service } = await fixture(t, {
    now: () => timestamp,
    limits: { ticketTtlMs: 1000, subjectWindowMs: 1000, subjectBytes: installer.length },
  });
  const first = await grant(service);
  await (await download(service, first.downloadToken)).arrayBuffer();
  timestamp += 900;
  const last = await grant(service);
  timestamp += 100;
  await grant(service, { ...selection, subject: 'key:other' });
  const resume = await download(service, last.downloadToken);
  assert.equal(resume.status, 200);
  await resume.arrayBuffer();
  const next = await grant(service);
  assert.equal((await download(service, next.downloadToken)).status, 429);
});

test('limits bytes consumed by a single valid ticket', async (t) => {
  const { service } = await fixture(t);
  const { downloadToken } = await grant(service);
  for (let count = 0; count < 2; count++) {
    const res = await download(service, downloadToken);
    assert.equal(res.status, 200);
    await res.arrayBuffer();
  }
  assert.equal((await download(service, downloadToken, { range: 'bytes=0-0' })).status, 429);
});

test('applies subject issuance and byte quotas across tickets', async (t) => {
  let timestamp = 2000;
  const { service } = await fixture(t, {
    now: () => timestamp,
    limits: {
      ticketTtlMs: 1000,
      subjectWindowMs: 1000,
      subjectTickets: 2,
      subjectBytes: installer.length + 2,
    },
  });
  const first = await grant(service);
  const second = await grant(service);
  assert.equal((await authorize(service)).status, 429);
  await (await download(service, first.downloadToken)).arrayBuffer();
  assert.equal((await download(service, second.downloadToken)).status, 429);
  const response = await download(service, second.downloadToken, { range: 'bytes=0-1' });
  assert.equal(response.status, 206);
  await response.arrayBuffer();
  assert.equal((await download(service, second.downloadToken, { range: 'bytes=0-0' })).status, 429);
  const other = await grant(service, { ...selection, subject: 'key:other' });
  assert.equal((await download(service, other.downloadToken)).status, 200);
  timestamp += 1000;
  assert.equal((await authorize(service)).status, 200);
});

test('bounds concurrent transfers before connecting upstream', async (t) => {
  let begin;
  let finish;
  const started = new Promise((resolve) => { begin = resolve; });
  const held = new Promise((resolve) => { finish = resolve; });
  const { service, upstreamRequests } = await fixture(t, {
    limits: { activeGlobal: 1 },
    upstream: async (_req, res) => {
      begin();
      await held;
      res.end(installer);
    },
  });
  const first = await grant(service);
  const second = await grant(service, { ...selection, subject: 'key:other' });
  const pending = download(service, first.downloadToken);
  await started;
  try {
    assert.equal((await download(service, second.downloadToken)).status, 429);
    assert.equal(upstreamRequests(), 1);
  } finally {
    finish();
  }
  await (await pending).arrayBuffer();
});

test('bounds the number of download attempts per ticket', async (t) => {
  const { service, upstreamRequests } = await fixture(t, {
    limits: { ticketRequests: 1 },
    upstream: (_req, res) => res.writeHead(503).end(),
  });
  const { downloadToken } = await grant(service);
  assert.equal((await download(service, downloadToken)).status, 502);
  assert.equal((await download(service, downloadToken)).status, 429);
  assert.equal(upstreamRequests(), 1);
});

test('rejects unexpected redirect targets even on the same origin', async (t) => {
  const { service, upstreamRequests } = await fixture(t, {
    upstream: (_req, res) => res.writeHead(302, { location: '/other/path' }).end(),
  });
  const { downloadToken } = await grant(service);
  const response = await download(service, downloadToken);
  assert.equal(response.status, 502);
  assert.equal(response.headers.get('location'), null);
  assert.equal(upstreamRequests(), 1);
});

test('follows a reviewed redirect and stages its verified bytes once', async (t) => {
  const { service, upstreamRequests } = await fixture(t, {
    redirects: (origin) => [origin + '/immutable/installer'],
    upstream: (req, res) => {
      if (req.url === '/official/installer') {
        res.writeHead(302, { location: '/immutable/installer' }).end();
        return;
      }
      res.end(installer);
    },
  });
  const { downloadToken } = await grant(service);
  const first = await download(service, downloadToken, { range: 'bytes=0-2' });
  assert.deepEqual(Buffer.from(await first.arrayBuffer()), installer.subarray(0, 3));
  const next = await download(service, downloadToken);
  assert.deepEqual(Buffer.from(await next.arrayBuffer()), installer);
  assert.equal(upstreamRequests(), 2);
});

test('keeps corrupt bytes private and allows a verified retry', async (t) => {
  const { service, upstreamRequests } = await fixture(t, {
    upstream: (_req, res, attempt) => {
      const bytes = [Buffer.alloc(installer.length), Buffer.concat([installer, installer]), installer];
      const payload = bytes[attempt - 1];
      res.write(payload.subarray(0, 2));
      res.end(payload.subarray(2));
    },
  });
  const { downloadToken } = await grant(service);
  for (let attempt = 0; attempt < 2; attempt++) {
    const response = await download(service, downloadToken);
    assert.equal(response.status, 502);
    assert.deepEqual(await response.json(), { error: 'installer_unavailable' });
  }
  const retry = await download(service, downloadToken);
  assert.deepEqual(Buffer.from(await retry.arrayBuffer()), installer);
  assert.equal(upstreamRequests(), 3);
});

test('times out a stalled upstream and retries from an empty stage', async (t) => {
  const { service, upstreamRequests } = await fixture(t, {
    limits: { upstreamTimeoutMs: 2500 },
    upstream: (_req, res, attempt) => {
      if (attempt === 1) res.write(installer.subarray(0, 2));
      else res.end(installer);
    },
  });
  const { downloadToken } = await grant(service);
  assert.equal((await download(service, downloadToken)).status, 502);
  const retry = await download(service, downloadToken);
  assert.deepEqual(Buffer.from(await retry.arrayBuffer()), installer);
  assert.equal(upstreamRequests(), 2);
});

test('validates TLS through the configured proxy and confines proxy credentials to CONNECT', async (t) => {
  const cert = readFileSync(new URL('./fixtures/localhost-cert.pem', import.meta.url));
  const key = readFileSync(new URL('./fixtures/localhost-key.pem', import.meta.url));
  const credentials = { username: 'installer-fixture', password: 'fake-proxy-password' };
  const proxyAuth = 'Basic ' + Buffer.from('installer-fixture:fake-proxy-password').toString('base64');
  let verifiedRequests = 0;
  const upstream = await start(t, createTlsServer({ cert, key }, (req, res) => {
    verifiedRequests++;
    assert.equal(req.url, '/official/installer');
    assert.equal(req.headers.authorization, undefined);
    assert.equal(req.headers['proxy-authorization'], undefined);
    assert.equal(req.headers.range, undefined);
    assert.equal(req.headers.host, 'installer.vendor.test');
    res.end(installer);
  }), 'https');
  const authorities = [];
  const proxyServer = createServer((_req, res) => res.writeHead(405).end());
  proxyServer.on('connect', (req, socket, head) => {
    authorities.push(req.url);
    assert.equal(req.headers['proxy-authorization'], proxyAuth);
    assert.equal(head.length, 0);
    const target = connect(new URL(upstream).port, '127.0.0.1', () => {
      socket.write('HTTP/1.1 200 Connection Established\r\n\r\n');
      socket.pipe(target).pipe(socket);
    });
    socket.on('close', () => target.destroy());
    target.on('close', () => socket.destroy());
  });
  const proxy = { origin: await start(t, proxyServer), ...credentials };
  const origin = 'https://installer.vendor.test';
  const asset = {
    ...selection, version: '1.2.3.4', sizeBytes: installer.length, sha256: digest,
    installerType: 'msix', filename: 'Codex-x64.msix', signer: 'a'.repeat(64),
  };
  const create = (upstreamCa, host = origin) => createDownloadService({
    publicOrigin: 'https://installers.korvexor.test', internalToken: password, proxy, upstreamCa,
    catalog: {
      origins: { codex: [host] },
      assets: [{ ...asset, sourceUrl: host + '/official/installer' }],
    },
  });
  const trusting = await start(t, await create(cert));
  const accepted = await grant(trusting);
  assert.equal(accepted.downloadUrl, 'https://installers.korvexor.test' + assetPath);
  const acceptedFile = await download(trusting, accepted.downloadToken);
  assert.equal(acceptedFile.status, 200);
  assert.deepEqual(Buffer.from(await acceptedFile.arrayBuffer()), installer);
  const rejecting = await start(t, await create());
  const rejected = await grant(rejecting);
  assert.equal((await download(rejecting, rejected.downloadToken)).status, 502);
  const mismatched = await start(t, await create(cert, 'https://different.vendor.test'));
  const wrongHost = await grant(mismatched);
  assert.equal((await download(mismatched, wrongHost.downloadToken)).status, 502);
  assert.deepEqual(authorities, ['installer.vendor.test:443', 'installer.vendor.test:443', 'different.vendor.test:443']);
  assert.equal(verifiedRequests, 1);
});

test('using the same loopback SOCKS5 listener keeps vendor TLS and installer verification', async (t) => {
  const cert = readFileSync(new URL('./fixtures/localhost-cert.pem', import.meta.url));
  const key = readFileSync(new URL('./fixtures/localhost-key.pem', import.meta.url));
  const vendor = await start(t, createTlsServer({ cert, key }, (req, res) => {
    assert.equal(req.headers.host, 'installer.vendor.test');
    assert.equal(req.headers.authorization, undefined);
    res.end(installer);
  }), 'https');
  const proxy = createTcpServer(socket => {
    socket.once('data', greeting => {
      assert.deepEqual([...greeting], [5, 1, 0]);
      socket.write(Buffer.from([5]));
      setImmediate(() => socket.write(Buffer.from([0])));
      socket.once('data', connectRequest => {
        assert.deepEqual([...connectRequest.subarray(0, 4)], [5, 1, 0, 3]);
        const hostLength = connectRequest[4];
        assert.equal(connectRequest.subarray(5, 5 + hostLength).toString(), 'installer.vendor.test');
        assert.equal(connectRequest.readUInt16BE(5 + hostLength), 443);
        const upstream = connect(new URL(vendor).port, '127.0.0.1', () => {
          socket.write(Buffer.from([5, 0, 0, 1, 127, 0, 0, 1, 0, 0]));
          socket.pipe(upstream).pipe(socket);
        });
        socket.on('close', () => upstream.destroy());
        upstream.on('close', () => socket.destroy());
      });
    });
  });
  const listening = await start(t, proxy, 'socks5h');
  const service = await start(t, await createDownloadService({
    publicOrigin: 'https://installers.korvexor.test', internalToken: password, proxy: { origin: listening },
    upstreamCa: cert,
    catalog: {
      origins: { codex: ['https://installer.vendor.test'] },
      assets: [{ ...selection, sourceUrl: 'https://installer.vendor.test/official/installer',
        version:'1.2.3.4', filename:'Codex-x64.msix', sizeBytes:installer.length, sha256:digest,
        installerType:'msix', signer:'a'.repeat(64) }],
    },
  }));
  const authorization = await grant(service);
  assert.deepEqual(Buffer.from(await (await download(service, authorization.downloadToken)).arrayBuffer()), installer);
  await assert.rejects(createDownloadService({
    publicOrigin: 'https://downloads.example.test', proxy: { origin: 'socks5h://proxy.example.test:2080' },
  }), /must use HTTPS outside loopback/);
});

test('refuses production origins that use HTTP and assets from unapproved origins', async () => {
  await assert.rejects(createDownloadService({ publicOrigin: 'http://127.0.0.1:8080' }), /invalid HTTPS URL/);
  await assert.rejects(createDownloadService({
    publicOrigin: 'https://installers.korvexor.test',
    internalToken: password,
    catalog: {
      origins: { codex: ['https://upstream.vendor.test'] },
      assets: [{
        ...selection, sourceUrl: 'https://unexpected.vendor.test/installer', version: '1.2.3.4',
        sizeBytes: installer.length, sha256: digest, installerType: 'msix',
        filename: 'Codex-x64.msix', signer: 'a'.repeat(64),
      }],
    },
  }), /unapproved official origin/);
});

test('refunds unsent bytes after aborted transfers so flaky Range resumes do not exhaust quota', async (t) => {
  const payload = Buffer.alloc(1024 * 1024, 0x5a);
  const payloadDigest = createHash('sha256').update(payload).digest('hex');
  const payloadPath = `/v1/installers/codex/windows/x64/${payloadDigest}`;
  const { service } = await fixture(t, {
    upstream: (_req, res) => res.end(payload),
    catalog: ({ origins, assets }) => ({
      origins,
      assets: [{ ...assets[0], sha256: payloadDigest, sizeBytes: payload.length }],
    }),
    limits: { subjectBytes: 2 * payload.length, assetBytes: 2 * payload.length, catalogBytes: 2 * payload.length },
  });
  const { downloadToken } = await grant(service);
  const readPartialAndAbort = (offset) => new Promise((resolve, reject) => {
    const req = request(service + payloadPath, {
      headers: { authorization: `Bearer ${downloadToken}`, range: `bytes=${offset}-` },
    }, (res) => {
      if (res.statusCode !== 206) {
        reject(new Error(`expected 206, got ${res.statusCode}`));
        return;
      }
      res.once('data', (chunk) => {
        req.destroy();
        resolve(chunk.length);
      });
    });
    req.on('error', () => {});
    req.end();
  });

  let offset = 0;
  for (let drop = 0; drop < 4; drop++) {
    offset += await readPartialAndAbort(offset);
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  assert.ok(offset > 0 && offset < payload.length);
  const remainder = await download(service, downloadToken, { path: payloadPath, range: `bytes=${offset}-` });
  assert.equal(remainder.status, 206);
  const rest = Buffer.from(await remainder.arrayBuffer());
  assert.equal(offset + rest.length, payload.length);
});

test('re-stages the asset when a cached file is removed outside the service', async (t) => {
  const cacheRoot = await mkdtemp(join(tmpdir(), 'korvexor-cache-evict-test-'));
  t.after(() => rm(cacheRoot, { recursive: true, force: true }));
  const { service, upstreamRequests } = await fixture(t, { cacheRoot });
  const { downloadToken } = await grant(service);
  const first = await download(service, downloadToken);
  assert.equal(first.status, 200);
  assert.deepEqual(Buffer.from(await first.arrayBuffer()), installer);
  assert.equal(upstreamRequests(), 1);

  for (const dir of await readdir(cacheRoot)) {
    for (const file of await readdir(join(cacheRoot, dir))) {
      await rm(join(cacheRoot, dir, file), { force: true });
    }
  }
  const second = await download(service, downloadToken);
  assert.equal(second.status, 200);
  assert.deepEqual(Buffer.from(await second.arrayBuffer()), installer);
  assert.equal(upstreamRequests(), 2);
});

test('sweeps stale installer cache directories on startup without touching fresh or unrelated entries', async (t) => {
  const cacheRoot = await mkdtemp(join(tmpdir(), 'korvexor-cache-sweep-test-'));
  t.after(() => rm(cacheRoot, { recursive: true, force: true }));
  const staleDir = join(cacheRoot, 'korvexor-installers-stale');
  const freshDir = join(cacheRoot, 'korvexor-installers-fresh');
  const unrelated = join(cacheRoot, 'keep-me');
  await mkdir(staleDir);
  await writeFile(join(staleDir, 'orphan.installer'), 'old');
  const oldDate = new Date(Date.now() - 2 * 60 * 60_000);
  await utimes(staleDir, oldDate, oldDate);
  await mkdir(freshDir);
  await mkdir(unrelated);

  await fixture(t, { cacheRoot, staleCacheMs: 60 * 60_000 });
  const remaining = await readdir(cacheRoot);
  assert.equal(remaining.includes('korvexor-installers-stale'), false);
  assert.equal(remaining.includes('korvexor-installers-fresh'), true);
  assert.equal(remaining.includes('keep-me'), true);
});
