/**
 * Supervises the native `nexus-engine` process and speaks its JSON-lines
 * protocol. Requests are correlated by id; events are forwarded to a callback.
 * The engine is restarted automatically if it crashes (with back-off).
 */
import { ChildProcessWithoutNullStreams, spawn } from 'node:child_process';
import { createWriteStream, existsSync, mkdirSync, WriteStream } from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';

export interface EngineOptions {
  binary: string;
  dataDir: string;
  nullAudio: boolean;
  logDir: string;
  onEvent: (name: string, data: unknown) => void;
  onState: (state: 'starting' | 'ready' | 'crashed' | 'stopped', info?: string) => void;
}

interface Pending {
  resolve: (v: unknown) => void;
  reject: (e: Error) => void;
  timer: NodeJS.Timeout;
}

export class EngineError extends Error {
  constructor(public code: string, message: string) {
    super(message);
  }
}

export class EngineBridge {
  private proc: ChildProcessWithoutNullStreams | null = null;
  private pending = new Map<number, Pending>();
  private nextId = 1;
  private restarts = 0;
  private stopping = false;
  private log: WriteStream | null = null;
  private readyWaiters: Array<() => void> = [];
  private ready = false;
  lastReady: unknown = null;

  constructor(private opts: EngineOptions) {}

  start(): void {
    this.stopping = false;
    if (!existsSync(this.opts.binary)) {
      this.opts.onState('crashed', `Moteur audio introuvable : ${this.opts.binary}`);
      return;
    }
    mkdirSync(this.opts.logDir, { recursive: true });
    this.log ??= createWriteStream(path.join(this.opts.logDir, 'engine-stderr.log'), { flags: 'a' });
    const args = ['--data-dir', this.opts.dataDir];
    if (this.opts.nullAudio) args.push('--null-audio');
    this.opts.onState('starting');
    const p = spawn(this.opts.binary, args, { stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true });
    this.proc = p;
    this.ready = false;
    const rl = readline.createInterface({ input: p.stdout, crlfDelay: Infinity });
    rl.on('line', (line) => this.onLine(line));
    p.stderr.on('data', (d: Buffer) => this.log?.write(d));
    p.on('exit', (code, signal) => this.onExit(code, signal));
    p.on('error', (e) => {
      this.log?.write(`spawn error: ${e.message}\n`);
    });
  }

  private onLine(line: string): void {
    let msg: any;
    try {
      msg = JSON.parse(line);
    } catch {
      return;
    }
    if (msg.type === 'response') {
      const p = this.pending.get(msg.id);
      if (!p) return;
      this.pending.delete(msg.id);
      clearTimeout(p.timer);
      if (msg.ok) p.resolve(msg.result);
      else p.reject(new EngineError(msg.error?.code ?? 'error', msg.error?.message ?? 'engine error'));
    } else if (msg.type === 'event') {
      if (msg.event === 'ready') {
        this.ready = true;
        this.lastReady = msg.data;
        this.restarts = 0;
        this.opts.onState('ready');
        this.readyWaiters.splice(0).forEach((f) => f());
      }
      this.opts.onEvent(msg.event, msg.data);
    }
  }

  private onExit(code: number | null, signal: string | null): void {
    this.proc = null;
    this.ready = false;
    for (const [, p] of this.pending) {
      clearTimeout(p.timer);
      p.reject(new EngineError('engine_exit', 'Le moteur audio s’est arrêté'));
    }
    this.pending.clear();
    if (this.stopping) {
      this.opts.onState('stopped');
      return;
    }
    this.log?.write(`engine exited code=${code} signal=${signal}\n`);
    this.restarts += 1;
    const delay = Math.min(10_000, 500 * 2 ** Math.min(this.restarts, 5));
    this.opts.onState('crashed', `Le moteur audio s’est arrêté (code ${code ?? signal}). Redémarrage dans ${Math.round(delay / 1000)} s…`);
    if (this.restarts <= 8) setTimeout(() => !this.stopping && this.start(), delay);
  }

  whenReady(): Promise<void> {
    if (this.ready) return Promise.resolve();
    return new Promise((r) => this.readyWaiters.push(r));
  }

  request(cmd: string, args: Record<string, unknown>, timeoutMs = 60_000): Promise<unknown> {
    const p = this.proc;
    if (!p || !p.stdin.writable) return Promise.reject(new EngineError('engine_down', 'Moteur audio indisponible'));
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new EngineError('timeout', `Délai dépassé pour ${cmd}`));
      }, timeoutMs);
      this.pending.set(id, { resolve, reject, timer });
      p.stdin.write(JSON.stringify({ id, cmd, args }) + '\n');
    });
  }

  async stop(): Promise<void> {
    this.stopping = true;
    const p = this.proc;
    if (!p) return;
    try {
      p.stdin.write(JSON.stringify({ id: 0, cmd: 'engine.shutdown', args: {} }) + '\n');
      p.stdin.end();
    } catch {
      /* ignore */
    }
    await new Promise<void>((r) => {
      const t = setTimeout(() => {
        p.kill();
        r();
      }, 3000);
      p.once('exit', () => {
        clearTimeout(t);
        r();
      });
    });
  }
}
