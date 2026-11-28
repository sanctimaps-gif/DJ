// Thin typed wrapper over the preload bridge (window.nexus).

export interface NexusBridge {
  request(cmd: string, args?: Record<string, unknown>): Promise<unknown>;
  info(): Promise<{ ready: unknown; testMode: boolean; platform: string; version: string }>;
  onEvent(h: (name: string, data: any) => void): () => void;
  onEngineState(h: (state: string, info: string) => void): () => void;
  onFullscreen(h: (on: boolean) => void): () => void;
  openFolder(title?: string): Promise<string | null>;
  openFiles(): Promise<string[]>;
  saveBackup(): Promise<string | null>;
  openBackup(): Promise<string | null>;
  confirm(message: string, detail?: string): Promise<boolean>;
  toggleFullscreen(): Promise<boolean>;
  showItem(p: string): Promise<void>;
  paths(): Promise<{ userData: string; data: string; music: string; home: string }>;
  openLogs(): Promise<void>;
  platform: string;
}

declare global {
  interface Window {
    nexus?: NexusBridge;
  }
}

/** In-browser fallback (unit tests / `vite` preview without Electron). */
const offline: NexusBridge = {
  request: async (cmd) => {
    throw new Error(`moteur non connecté (${cmd})`);
  },
  info: async () => ({ ready: null, testMode: false, platform: 'web', version: 'dev' }),
  onEvent: () => () => {},
  onEngineState: () => () => {},
  onFullscreen: () => () => {},
  openFolder: async () => null,
  openFiles: async () => [],
  saveBackup: async () => null,
  openBackup: async () => null,
  confirm: async (m) => window.confirm(m),
  toggleFullscreen: async () => false,
  showItem: async () => {},
  paths: async () => ({ userData: '', data: '', music: '', home: '' }),
  openLogs: async () => {},
  platform: 'web',
};

export const bridge: NexusBridge = (typeof window !== 'undefined' && window.nexus) || offline;

export async function call<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await bridge.request(cmd, args)) as T;
}

/** Fire-and-forget command (errors are reported to the console only). */
export function fire(cmd: string, args?: Record<string, unknown>): void {
  bridge.request(cmd, args).catch((e) => console.warn(cmd, e?.message ?? e));
}
