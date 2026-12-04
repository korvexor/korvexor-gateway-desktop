import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { createDownloadService } from './service.js';

async function start(env) {
  const catalog = env.INSTALLER_CATALOG_FILE
    ? JSON.parse(await readFile(env.INSTALLER_CATALOG_FILE, 'utf8'))
    : { assets: [] };
  const proxyOrigin = env.INSTALLER_UPSTREAM_PROXY_ORIGIN || undefined;
  const approvedAssetRoot = env.INSTALLER_APPROVED_ASSET_ROOT || undefined;
  const username = env.INSTALLER_UPSTREAM_PROXY_USERNAME || undefined;
  const password = env.INSTALLER_UPSTREAM_PROXY_PASSWORD || undefined;
  if (!proxyOrigin && ((catalog.assets?.length && !approvedAssetRoot) || username || password)) {
    throw new Error('missing approved installers or installer proxy');
  }
  const port = Number(env.INSTALLER_LISTEN_PORT ?? 8080);
  if (!Number.isInteger(port) || port < 1 || port > 65_535) throw new Error('invalid listen port');
  const server = await createDownloadService({
    catalog,
    publicOrigin: env.INSTALLER_PUBLIC_ORIGIN,
    internalToken: env.INSTALLER_INTERNAL_BEARER_TOKEN || undefined,
    proxy: proxyOrigin && { origin: proxyOrigin, username, password },
    cacheRoot: env.INSTALLER_CACHE_ROOT,
    approvedAssetRoot,
    limits: env.INSTALLER_LIMITS ? JSON.parse(env.INSTALLER_LIMITS) : undefined,
  });
  try {
    server.listen(port, env.INSTALLER_LISTEN_HOST || '127.0.0.1');
    await once(server, 'listening');
  } catch (error) {
    await server.dispose();
    throw error;
  }
  async function stop() {
    server.close();
    server.closeAllConnections();
    try {
      await server.dispose();
    } catch {
      console.error('Installer download service cleanup failed.');
      process.exitCode = 1;
    }
  }
  process.once('SIGINT', stop);
  process.once('SIGTERM', stop);
}

start(process.env).catch(() => {
  console.error('Installer download service startup failed. Check the service configuration.');
  process.exitCode = 1;
});
