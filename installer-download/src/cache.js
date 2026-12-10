import { createHash, randomBytes } from 'node:crypto';
import { constants, createWriteStream } from 'node:fs';
import { lstat, mkdtemp, open, readdir, rename, rm } from 'node:fs/promises';
import * as http from 'node:http';
import * as https from 'node:https';
import { isIP } from 'node:net';
import { tmpdir } from 'node:os';
import { isAbsolute, join } from 'node:path';
import { addAbortSignal, Transform } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import * as tls from 'node:tls';
import { openSocksTunnel } from './socks5.js';

const redirects = new Set([301, 302, 303, 307, 308]);
const requestHeaders = { 'accept-encoding': 'identity' };
const requestFailed = () => new Error('installer source unavailable');

function proxySettings(proxy) {
  if (!proxy) return null;
  const url = new URL(proxy.origin);
  if (!['http:', 'https:', 'socks5h:'].includes(url.protocol) || url.username || url.password
    || url.search || url.hash || !['', '/'].includes(url.pathname) || !url.hostname) throw new Error('invalid proxy origin');
  if (url.protocol !== 'https:' && !['127.0.0.1', '[::1]'].includes(url.hostname)) {
    throw new Error('proxy transport must use HTTPS outside loopback');
  }
  const { username, password } = proxy;
  if (url.protocol === 'socks5h:' && (!url.port || username !== undefined || password !== undefined)) {
    throw new Error('loopback SOCKS5 requires a port and no credentials');
  }
  if ((username !== undefined || password !== undefined)
    && (typeof username !== 'string' || !username || username.includes(':')
      || typeof password !== 'string' || !password || username.length + password.length > 2048
      || /[\x00-\x1f\x7f]/.test(username + password))) throw new Error('invalid proxy credentials');
  const authorization = username && 'Basic ' + Buffer.from(username + ':' + password).toString('base64');
  return { url, authorization };
}

function openTunnel(target, proxy, agents, signal) {
  const transport = proxy.url.protocol === 'https:' ? https : http;
  const authority = target.hostname + ':' + (target.port || '443');
  const headers = { host: authority };
  if (proxy.authorization) headers['proxy-authorization'] = proxy.authorization;
  return new Promise((resolve, reject) => {
    const req = transport.request(proxy.url, {
      method: 'CONNECT', path: authority, headers, signal,
      agent: agents[proxy.url.protocol], rejectUnauthorized: true,
    });
    req.once('connect', (res, socket, head) => {
      if (res.statusCode !== 200 || head.length > 0) {
        socket.destroy();
        reject(requestFailed());
        return;
      }
      resolve(socket);
    });
    req.once('error', reject).end();
  });
}

async function sourceRequest(target, proxy, agents, signal, upstreamCa) {
  const headers = { ...requestHeaders, host: target.host };
  let socket;
  if (proxy) {
    const tunnel = proxy.url.protocol === 'socks5h:'
      ? await openSocksTunnel(target, proxy.url, signal)
      : await openTunnel(target, proxy, agents, signal);
    const hostname = target.hostname.replace(/^\[|\]$/g, '');
    socket = tls.connect({
      socket: tunnel, ca: upstreamCa, rejectUnauthorized: true,
      servername: isIP(hostname) ? undefined : hostname,
      checkServerIdentity: (_host, cert) => tls.checkServerIdentity(hostname, cert),
    });
    addAbortSignal(signal, socket);
  }
  return new Promise((resolve, reject) => {
    let settled = false;
    const fail = (err) => {
      if (!settled) {
        settled = true;
        socket?.destroy();
        reject(err);
      }
    };
    if (socket) socket.once('error', fail);
    const transport = target.protocol === 'https:' ? https : http;
    const connection = socket
      ? { createConnection: () => socket }
      : { agent: agents[target.protocol] };
    const req = transport.request(target, {
      ...connection, headers, signal, ca: upstreamCa, rejectUnauthorized: true,
    }, (res) => {
      if (!settled) {
        settled = true;
        resolve(res);
      }
    });
    req.once('error', fail).end();
  });
}

async function openAsset(entry, proxy, agents, signal, upstreamCa) {
  const visited = new Set();
  let target = new URL(entry.sourceUrls[0]);
  if (proxy && target.protocol !== 'https:') throw requestFailed();
  for (;;) {
    visited.add(target.href);
    const res = await sourceRequest(target, proxy, agents, signal, upstreamCa);
    if (res.statusCode === 200) return res;
    res.destroy();
    if (!redirects.has(res.statusCode) || res.headersDistinct.location?.length !== 1) throw requestFailed();
    target = new URL(res.headers.location, target);
    if (!entry.sourceUrls.includes(target.href) || visited.has(target.href)
      || (proxy && target.protocol !== 'https:')) throw requestFailed();
  }
}

async function openApprovedAsset(root, { sha256, sizeBytes }) {
  const path = join(root, sha256 + '.installer');
  if (!(await lstat(path)).isFile()) throw requestFailed();
  const file = await open(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
  try {
    const info = await file.stat();
    if (!info.isFile() || info.size !== sizeBytes) throw requestFailed();
    return file.createReadStream();
  } catch (error) {
    await file.close();
    throw error;
  }
}

async function openSource(entry, { approvedAssetRoot, proxy, agents, signal, upstreamCa }) {
  if (approvedAssetRoot) return openApprovedAsset(approvedAssetRoot, entry.metadata);
  const res = await openAsset(entry, proxy, agents, signal, upstreamCa);
  if ((res.headers['content-length'] !== undefined && res.headers['content-length'] !== String(entry.metadata.sizeBytes))
    || (res.headers['content-encoding'] !== undefined && res.headers['content-encoding'] !== 'identity')
    || res.headers['content-range'] !== undefined) {
    res.destroy();
    throw requestFailed();
  }
  return res;
}

async function stageAsset(entry, path, source) {
  const { sizeBytes, sha256 } = entry.metadata;
  const partial = `${path}.${randomBytes(6).toString('hex')}.part`;
  try {
    const res = await openSource(entry, source);
    const digest = createHash('sha256');
    let size = 0;
    const verify = new Transform({
      transform(chunk, _encoding, callback) {
        size += chunk.length;
        if (size > sizeBytes) {
          callback(requestFailed());
          return;
        }
        digest.update(chunk);
        callback(null, chunk);
      },
    });
    await pipeline(res, verify, createWriteStream(partial, { flags: 'wx', mode: 0o600 }), { signal: source.signal });
    if (size !== sizeBytes || digest.digest('hex') !== sha256) throw requestFailed();
    await rename(partial, path);
    return path;
  } finally {
    await rm(partial, { force: true });
  }
}

async function sweepStaleCacheDirs(cacheRoot, staleCacheMs) {
  let entries;
  try {
    entries = await readdir(cacheRoot);
  } catch {
    return;
  }
  const cutoff = Date.now() - staleCacheMs;
  for (const name of entries) {
    if (!name.startsWith('korvexor-installers-')) continue;
    const candidate = join(cacheRoot, name);
    try {
      const info = await lstat(candidate);
      if (info.isDirectory() && !info.isSymbolicLink() && info.mtimeMs <= cutoff) {
        await rm(candidate, { recursive: true, force: true });
      }
    } catch {
      // Ignore concurrently removed or locked cache entries.
    }
  }
}

export async function createVerifiedCache({
  cacheRoot, approvedAssetRoot, proxy, upstreamCa, timeoutMs, staleCacheMs = 60 * 60_000,
}) {
  if (approvedAssetRoot && (!isAbsolute(approvedAssetRoot) || !(await lstat(approvedAssetRoot)).isDirectory())) {
    throw new Error('invalid approved installer asset directory');
  }
  const proxyConfig = proxySettings(proxy);
  if (cacheRoot) await sweepStaleCacheDirs(cacheRoot, staleCacheMs);
  const directory = await mkdtemp(join(cacheRoot ?? tmpdir(), 'korvexor-installers-'));
  const stop = new AbortController();
  // Explicit agents avoid inheriting a process-wide environment proxy.
  const agents = { 'https:': new https.Agent(), 'http:': new http.Agent() };
  const files = new Map();

  return {
    async get(entry) {
      if (stop.signal.aborted) throw requestFailed();
      const existing = files.get(entry.path);
      if (existing) {
        try {
          const cached = await existing;
          const info = await lstat(cached);
          if (info.isFile() && info.size === entry.metadata.sizeBytes) return cached;
        } catch {
          // Re-stage when an evicted or corrupted cache file is encountered.
        }
        if (files.get(entry.path) === existing) files.delete(entry.path);
      }
      if (stop.signal.aborted) throw requestFailed();
      if (!files.has(entry.path)) {
        const signal = AbortSignal.any([stop.signal, AbortSignal.timeout(timeoutMs)]);
        const path = join(directory, entry.path.slice('/v1/installers/'.length).replaceAll('/', '-') + '.installer');
        const staging = stageAsset(entry, path, { approvedAssetRoot, proxy: proxyConfig, agents, signal, upstreamCa });
        files.set(entry.path, staging);
        staging.catch(() => {
          if (files.get(entry.path) === staging) files.delete(entry.path);
        });
      }
      return files.get(entry.path);
    },
    async dispose() {
      stop.abort();
      for (const agent of Object.values(agents)) agent.destroy();
      await Promise.allSettled(files.values());
      await rm(directory, { recursive: true, force: true });
    },
  };
}
