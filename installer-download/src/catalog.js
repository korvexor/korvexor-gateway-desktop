import { isIP } from 'node:net';

const products = ['codex', 'claude'];
const platforms = { windows: ['msix', 'msixbundle', 'msi', 'exe', 'zip'], macos: ['dmg', 'pkg'] };
const archs = ['x64', 'arm64'];
const sha256 = /^[a-fA-F0-9]{64}$/;
const reservedWindowsName = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/i;

export const internalPath = '/internal/v1/download-authorizations';
export const publicPath = /^\/v1\/installers\/(?:codex|claude)\/(?:windows|macos)\/(?:x64|arm64)\/[a-f0-9]{64}$/;

export function validSelection({ product, platform, arch }) {
  return products.includes(product) && typeof platform === 'string'
    && Object.hasOwn(platforms, platform) && archs.includes(arch);
}

export function selectionKey({ product, platform, arch }) {
  return `${product}/${platform}/${arch}`;
}

function networkUrl(value, allowLoopbackHttp) {
  if (typeof value !== 'string') throw new Error('invalid HTTPS URL');
  const url = new URL(value);
  const loopback = ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname);
  const publicHost = !isIP(url.hostname) && /^[a-z0-9-]+(?:\.[a-z0-9-]+)+$/.test(url.hostname)
    && !/\.(local|localhost|internal|lan|home\.arpa)$/.test(url.hostname);
  const testLoopback = allowLoopbackHttp && loopback && ['http:', 'https:'].includes(url.protocol);
  if (url.username || url.password || url.hash || (!testLoopback
    && (url.protocol !== 'https:' || url.port || !publicHost))) {
    throw new Error('invalid HTTPS URL');
  }
  return url;
}

export function parseOrigin(value, allowLoopbackHttp) {
  const url = networkUrl(value, allowLoopbackHttp);
  if (url.href !== url.origin + '/') throw new Error('expected an origin URL');
  return url.origin;
}

export function readCatalog(catalog, limits, allowLoopbackHttp) {
  const { origins = {}, assets } = catalog;
  if (!Array.isArray(assets) || !origins || typeof origins !== 'object') throw new Error('invalid catalog');
  const approved = Object.fromEntries(products.map((product) => {
    const values = origins[product] ?? [];
    if (!Array.isArray(values)) throw new Error('invalid official origins');
    return [product, new Set(values.map((value) => parseOrigin(value, allowLoopbackHttp)))];
  }));

  const selections = new Map();
  const paths = new Map();
  let catalogBytes = 0;
  for (const asset of assets) {
    const { product, platform, sizeBytes, filename, version, installerType, signer, bundleId } = asset;
    if (!validSelection(asset) || !platforms[platform].includes(installerType)
      || typeof version !== 'string' || !/^[a-zA-Z0-9][a-zA-Z0-9._+-]{0,79}$/.test(version)
      || typeof filename !== 'string' || !/^[a-zA-Z0-9][a-zA-Z0-9._+-]{0,179}$/.test(filename)
      || !filename.toLowerCase().endsWith('.' + installerType) || reservedWindowsName.test(filename)
      || typeof asset.sha256 !== 'string' || !sha256.test(asset.sha256)
      || !Number.isSafeInteger(sizeBytes) || sizeBytes < 1
      || sizeBytes > Math.min(limits.assetBytes, limits.subjectBytes)) {
      throw new Error('invalid installer metadata');
    }
    if (typeof signer !== 'string' || !(platform === 'windows' ? sha256 : /^[A-Z0-9]{10}$/).test(signer)
      || ((installerType === 'dmg' || (bundleId !== undefined && installerType !== 'zip'))
        && (typeof bundleId !== 'string' || !/^[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+$/.test(bundleId)
          || bundleId.length > 180))) {
      throw new Error('invalid installer signing metadata');
    }
    if (installerType === 'zip' && (product !== 'codex' || platform !== 'windows'
      || bundleId !== 'OpenAI.Codex_2p2nqsd0c76g0')) throw new Error('invalid licensed bundle identity');
    const redirects = asset.redirectUrls ?? [];
    if (!Array.isArray(redirects) || redirects.length > 4) throw new Error('invalid installer redirects');
    const sourceUrls = [asset.sourceUrl, ...redirects].map((value) => {
      const url = networkUrl(value, allowLoopbackHttp);
      if (!approved[product].has(url.origin)) throw new Error('unapproved official origin');
      return url.href;
    });
    if (new Set(sourceUrls).size !== sourceUrls.length) throw new Error('duplicate installer source URL');

    const key = selectionKey(asset);
    catalogBytes += sizeBytes;
    if (selections.has(key) || catalogBytes > limits.catalogBytes) throw new Error('invalid catalog capacity');
    const metadata = {
      version, filename, sha256: asset.sha256.toLowerCase(), sizeBytes, installerType,
      signer: platform === 'windows' ? signer.toLowerCase() : signer,
      ...(bundleId === undefined ? {} : { bundleId }),
    };
    const path = `/v1/installers/${key}/${metadata.sha256}`;
    const entry = { metadata, path, sourceUrls };
    selections.set(key, entry);
    paths.set(path, entry);
  }
  return { selections, paths };
}
