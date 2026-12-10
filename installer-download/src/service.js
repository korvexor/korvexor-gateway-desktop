import { createHash, randomBytes, timingSafeEqual } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { createServer } from 'node:http';
import { performance } from 'node:perf_hooks';
import { Transform } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { createVerifiedCache } from './cache.js';
import { internalPath, parseOrigin, publicPath, readCatalog, selectionKey, validSelection } from './catalog.js';

const gib = 1024 ** 3;
const defaults = {
  ticketTtlMs: 5 * 60_000,
  ticketRequests: 16,
  subjectWindowMs: 60 * 60_000,
  subjectTickets: 8,
  subjectBytes: 3 * gib,
  subjectLimit: 2000,
  activeGlobal: 16,
  activeSubject: 2,
  assetBytes: gib,
  catalogBytes: 4 * gib,
  upstreamTimeoutMs: 180_000,
  transferTimeoutMs: 60 * 60_000,
};
const authorizationBodyMax = 1024;
const ticketFormat = /^[A-Za-z0-9_-]{43}$/;
const subjectFormat = /^[A-Za-z0-9._:@-]{1,128}$/;
const digest = (value) => createHash('sha256').update(value).digest();

function validateLimits(overrides) {
  const limits = { ...defaults, ...overrides };
  for (const [name, value] of Object.entries(limits)) {
    if (!Object.hasOwn(defaults, name) || !Number.isSafeInteger(value)
      || value < 1 || value > 100 * defaults[name]) throw new Error('invalid installer service limit');
  }
  if (limits.ticketTtlMs > Math.min(10 * 60_000, limits.subjectWindowMs)) {
    throw new Error('invalid download ticket lifetime');
  }
  return limits;
}

function bearer(request) {
  const values = request.headersDistinct.authorization;
  if (values?.length !== 1) return '';
  const match = /^Bearer ([A-Za-z0-9._~+/-]+=*)$/i.exec(values[0]);
  return match?.[1] ?? '';
}

function json(response, status, body) {
  response.writeHead(status, {
    'cache-control': 'no-store',
    'content-type': 'application/json; charset=utf-8',
    'x-content-type-options': 'nosniff',
  });
  response.end(JSON.stringify(body));
}

const error = (response, status, code) => json(response, status, { error: code });

async function readSelection(request) {
  const mediaType = request.headers['content-type']?.split(';', 1)[0].trim().toLowerCase();
  if (mediaType !== 'application/json' || Number(request.headers['content-length']) > authorizationBodyMax) {
    request.resume();
    return null;
  }
  let length = 0;
  const pieces = [];
  for await (const chunk of request.iterator({ destroyOnReturn: false })) {
    length += chunk.length;
    if (length > authorizationBodyMax) {
      request.resume();
      return null;
    }
    pieces.push(chunk);
  }
  try {
    const value = JSON.parse(Buffer.concat(pieces, length));
    if (value && Object.keys(value).length === 4 && validSelection(value)
      && typeof value.subject === 'string' && subjectFormat.test(value.subject)) return value;
  } catch {
    // The caller receives a fixed validation error.
  }
  return null;
}

function byteRange(range, size) {
  if (range === undefined) return { start: 0, end: size - 1, partial: false };
  const match = /^bytes=(\d{1,20})?-(\d{1,20})?$/i.exec(range);
  if (!match || (!match[1] && !match[2])) return null;
  const last = size - 1;
  const start = match[1] ? BigInt(match[1]) : BigInt(size) - BigInt(match[2]);
  const end = match[1] && match[2] ? BigInt(match[2]) : BigInt(last);
  if (start > last || end < start) return null;
  return {
    start: Number(start < 0 ? 0n : start),
    end: Number(end > last ? BigInt(last) : end),
    partial: true,
  };
}

export async function createDownloadService({
  publicOrigin, internalToken, catalog = { assets: [] }, proxy, cacheRoot, approvedAssetRoot,
  allowLoopbackHttp = false, upstreamCa, now = () => performance.now(), limits: overrides, staleCacheMs,
}) {
  const limits = validateLimits(overrides);
  const origin = parseOrigin(publicOrigin, allowLoopbackHttp);
  const { selections, paths } = readCatalog(catalog, limits, allowLoopbackHttp);
  if (!approvedAssetRoot && [...selections.values()].some(entry => entry.metadata.installerType === 'zip')) {
    throw new Error('licensed bundles require approved asset storage');
  }
  if ((internalToken !== undefined || selections.size > 0)
    && (typeof internalToken !== 'string' || !/^[A-Za-z0-9._~+/-]{32,512}=*$/.test(internalToken))) {
    throw new Error('invalid internal installer credential');
  }
  const internalDigest = internalToken ? digest(internalToken) : null;
  const cache = await createVerifiedCache({
    cacheRoot, approvedAssetRoot, proxy, upstreamCa, timeoutMs: limits.upstreamTimeoutMs, staleCacheMs,
  });
  const tickets = new Map();
  const subjects = new Map();
  let activeGlobal = 0;

  function resetExpiredQuota(quota, timestamp) {
    if (quota.expires <= timestamp) {
      Object.assign(quota, { expires: timestamp + limits.subjectWindowMs, issued: 0, bytes: 0 });
    }
  }

  async function authorize(request, response) {
    if (selections.size === 0) return error(response, 404, 'not_found');
    if (!internalDigest || !timingSafeEqual(digest(bearer(request)), internalDigest)) {
      return error(response, 401, 'unauthorized');
    }
    const selection = await readSelection(request);
    if (!selection) return error(response, 400, 'invalid_selection');
    const entry = selections.get(selectionKey(selection));
    if (!entry) return error(response, 404, 'not_found');

    const timestamp = now();
    for (const [token, ticket] of tickets) {
      if (ticket.expires > timestamp) break;
      tickets.delete(token);
    }
    for (const [subject, quota] of subjects) {
      if (Math.max(quota.expires, quota.lastTicketExpires) <= timestamp && quota.active === 0) {
        subjects.delete(subject);
      }
    }
    const subjectKey = digest(selection.subject).toString('hex');
    let quota = subjects.get(subjectKey);
    if (!quota) {
      if (subjects.size >= limits.subjectLimit) return error(response, 429, 'download_limit');
      quota = { expires: 0, lastTicketExpires: 0, active: 0 };
      subjects.set(subjectKey, quota);
    }
    resetExpiredQuota(quota, timestamp);
    if (quota.issued >= limits.subjectTickets) return error(response, 429, 'download_limit');
    quota.issued++;

    const downloadToken = randomBytes(32).toString('base64url');
    quota.lastTicketExpires = timestamp + limits.ticketTtlMs;
    tickets.set(digest(downloadToken).toString('hex'), {
      entry, quota, expires: quota.lastTicketExpires, requests: 0, bytes: 0,
    });
    return json(response, 200, { downloadUrl: origin + entry.path, downloadToken, ...entry.metadata });
  }

  async function download(request, response, entry) {
    const token = bearer(request);
    const ticket = ticketFormat.test(token) ? tickets.get(digest(token).toString('hex')) : undefined;
    if (!ticket || ticket.expires <= now() || ticket.entry !== entry) {
      return error(response, 401, 'unauthorized');
    }
    const { filename, sizeBytes, sha256 } = entry.metadata;
    const etag = `"sha256-${sha256}"`;
    const rangeHeader = request.headers.range;
    const ifRange = request.headers['if-range'];
    const range = byteRange(ifRange === undefined || ifRange === etag ? rangeHeader : undefined, sizeBytes);
    if (!range) {
      response.writeHead(416, {
        'cache-control': 'no-store',
        'content-range': `bytes */${sizeBytes}`,
        'accept-ranges': 'bytes',
      }).end();
      return;
    }

    const { quota } = ticket;
    resetExpiredQuota(quota, now());
    const length = range.end - range.start + 1;
    const affordable = () => ticket.bytes + length <= 2 * sizeBytes && quota.bytes + length <= limits.subjectBytes;
    if (activeGlobal >= limits.activeGlobal || quota.active >= limits.activeSubject
      || ticket.requests >= limits.ticketRequests || !affordable()) {
      return error(response, 429, 'download_limit');
    }
    ticket.requests++;
    activeGlobal++;
    quota.active++;
    let reserved = false;
    let quotaWindow = 0;
    let sent = 0;
    try {
      let path;
      try {
        path = await cache.get(entry);
      } catch {
        if (!response.destroyed) error(response, 502, 'installer_unavailable');
        return;
      }
      if (response.destroyed) return;
      resetExpiredQuota(quota, now());
      if (!affordable()) return error(response, 429, 'download_limit');
      ticket.bytes += length;
      quota.bytes += length;
      quotaWindow = quota.expires;
      reserved = true;

      const headers = {
        'cache-control': 'no-store',
        'content-type': 'application/octet-stream',
        'content-disposition': `attachment; filename="${filename}"`,
        'content-length': length,
        'accept-ranges': 'bytes',
        'x-content-type-options': 'nosniff',
        etag,
      };
      if (range.partial) headers['content-range'] = `bytes ${range.start}-${range.end}/${sizeBytes}`;
      response.writeHead(range.partial ? 206 : 200, headers);
      const meter = new Transform({
        highWaterMark: 64 * 1024,
        transform(chunk, _encoding, callback) {
          sent += chunk.length;
          callback(null, chunk);
        },
      });
      await pipeline(
        createReadStream(path, { start: range.start, end: range.end, highWaterMark: 64 * 1024 }),
        meter,
        response,
        { signal: AbortSignal.timeout(limits.transferTimeoutMs) },
      );
    } finally {
      if (reserved) {
        const unused = Math.max(0, length - sent);
        if (unused > 0) {
          ticket.bytes = Math.max(0, ticket.bytes - unused);
          if (quota.expires === quotaWindow) {
            quota.bytes = Math.max(0, quota.bytes - unused);
          }
        }
      }
      quota.active--;
      activeGlobal--;
    }
  }

  async function handle(request, response) {
    if (request.method === 'POST' && request.url === internalPath) return authorize(request, response);
    const entry = request.method === 'GET' && publicPath.test(request.url) ? paths.get(request.url) : undefined;
    if (entry) return download(request, response, entry);
    return error(response, 404, 'not_found');
  }

  const server = createServer({ maxHeaderSize: 8_192, headersTimeout: 10_000, requestTimeout: 10_000 },
    (request, response) => {
      handle(request, response).catch(() => {
        if (response.destroyed) return;
        if (response.headersSent) response.destroy();
        else error(response, 500, 'installer_unavailable');
      });
    });
  server.on('connect', (_request, socket) => socket.destroy());
  server.on('upgrade', (_request, socket) => socket.destroy());
  server.dispose = () => cache.dispose();
  return server;
}
