import { once } from 'node:events';
import { connect } from 'node:net';

const tunnelError = () => new Error('installer SOCKS5 connection unavailable');

function readFrame(socket, bytes, signal) {
  return new Promise((resolve, reject) => {
    function cleanup() {
      socket.off('readable', read);
      socket.off('error', failed);
      socket.off('end', failed);
      socket.off('close', failed);
      signal.removeEventListener('abort', failed);
    }
    function failed() {
      cleanup();
      reject(tunnelError());
    }
    function read() {
      if (socket.destroyed || signal.aborted) return failed();
      const data = socket.read(bytes);
      if (data === null) {
        if (socket.readableEnded) failed();
        return;
      }
      if (data.length !== bytes) return failed();
      cleanup();
      resolve(data);
    }
    socket.on('readable', read);
    socket.once('error', failed);
    socket.once('end', failed);
    socket.once('close', failed);
    signal.addEventListener('abort', failed, { once: true });
    read();
  });
}

export async function openSocksTunnel(target, proxy, signal) {
  const hostname = Buffer.from(target.hostname, 'ascii');
  if (!hostname.length || hostname.length > 255) throw tunnelError();
  const socket = connect({
    host: proxy.hostname.replace(/^\[|\]$/g, ''),
    port: Number(proxy.port), signal,
  });
  try {
    await once(socket, 'connect', { signal });
    socket.write(Buffer.from([5, 1, 0]));
    const greeting = await readFrame(socket, 2, signal);
    if (greeting[0] !== 5 || greeting[1] !== 0) throw tunnelError();
    const port = Buffer.alloc(2);
    port.writeUInt16BE(Number(target.port || 443));
    socket.write(Buffer.concat([Buffer.from([5, 1, 0, 3, hostname.length]), hostname, port]));
    const answer = await readFrame(socket, 4, signal);
    if (answer[0] !== 5 || answer[1] !== 0 || answer[2] !== 0) throw tunnelError();
    let addressSize;
    if (answer[3] === 1) addressSize = 4;
    else if (answer[3] === 4) addressSize = 16;
    else if (answer[3] === 3) addressSize = (await readFrame(socket, 1, signal))[0];
    if (!addressSize) throw tunnelError();
    await readFrame(socket, addressSize + 2, signal);
    return socket;
  } catch {
    socket.destroy();
    throw tunnelError();
  }
}
