// A small client for the Language Server Protocol. It has only what
// `neolove lsp` uses, so that the extension needs no other packages.
'use strict';
const { spawn } = require('child_process');

class Client {
  /** @param {{ log(text: string): void, notified(method: string, params: any): void, stopped(reason: string): void }} events */
  constructor(program, args, events) {
    this.events = events;
    this.waiting = new Map();
    this.next = 1;
    this.received = Buffer.alloc(0);
    this.running = true;
    this.process = spawn(program, args, { stdio: 'pipe', windowsHide: true });
    this.process.on('error', error => this.stop(error.message));
    this.process.on('exit', code => this.stop(`it ended with ${code}`));
    // Writing to a server that has just ended is reported by `exit`.
    this.process.stdin.on('error', () => {});
    this.process.stdout.on('data', data => this.receive(data));
    this.process.stderr.on('data', data => events.log(String(data).trimEnd()));
  }

  stop(reason) {
    if (!this.running) return;
    this.running = false;
    for (const { reject } of this.waiting.values()) reject(new Error(reason));
    this.waiting.clear();
    this.events.stopped(reason);
  }

  send(message) {
    if (!this.running) return;
    const body = Buffer.from(JSON.stringify({ jsonrpc: '2.0', ...message }));
    this.process.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
    this.process.stdin.write(body);
  }

  notify(method, params) {
    this.send({ method, params });
  }

  request(method, params) {
    if (!this.running) return Promise.reject(new Error('the language server is not running'));
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.waiting.set(id, { resolve, reject });
      this.send({ id, method, params });
    });
  }

  receive(data) {
    this.received = Buffer.concat([this.received, data]);
    for (;;) {
      const end = this.received.indexOf('\r\n\r\n');
      if (end < 0) return;
      const length = Number(/content-length: *(\d+)/i.exec(this.received.toString('latin1', 0, end))?.[1]);
      const start = end + 4;
      if (this.received.length < start + length) return;
      const message = JSON.parse(this.received.toString('utf8', start, start + length));
      this.received = this.received.subarray(start + length);
      this.handle(message);
    }
  }

  handle(message) {
    if (message.method) {
      this.events.notified(message.method, message.params);
      return;
    }
    const waiting = this.waiting.get(message.id);
    this.waiting.delete(message.id);
    if (message.error) waiting?.reject(new Error(message.error.message));
    else waiting?.resolve(message.result);
  }

  async close() {
    if (!this.running) return;
    const ended = new Promise(resolve => this.process.once('exit', resolve));
    this.events.stopped = () => {};
    this.request('shutdown').then(() => this.notify('exit'), () => {});
    const timer = setTimeout(() => this.process.kill(), 1000);
    await ended;
    clearTimeout(timer);
  }
}

module.exports = { Client };
