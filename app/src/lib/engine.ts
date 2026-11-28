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
  pathForFile?(f: File): string;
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

import { WebBridge } from '../web/webBridge';

/** Electron (window.nexus) → native engine; plain browser → web edition (WASM engine). */
export const isWeb = typeof window !== 'undefined' && !window.nexus && typeof AudioWorkletNode !== 'undefined';
export const bridge: NexusBridge = (typeof window !== 'undefined' && window.nexus) || (isWeb ? new WebBridge() : offline);
export const webBridge = isWeb ? (bridge as unknown as WebBridge) : null;
if (webBridge) (window as any).__nexusWeb = webBridge; // diagnostics (console)

export function artUrl(a: string | null | undefined): string | null {
  if (!a) return null;
  return a.startsWith('data:') || a.startsWith('blob:') ? a : `nexus-art://${a}`;
}

export async function call<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return (await bridge.request(cmd, args)) as T;
}

/** Fire-and-forget command (errors are reported to the console only). */
export function fire(cmd: string, args?: Record<string, unknown>): void {
  bridge.request(cmd, args).catch((e) => console.warn(cmd, e?.message ?? e));
}
