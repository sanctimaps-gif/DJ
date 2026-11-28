/**
 * Preload: exposes a minimal, explicit API to the sandboxed renderer.
 * No Node.js primitives are exposed.
 */
import { contextBridge, ipcRenderer, IpcRendererEvent, webUtils } from 'electron';

type Handler = (name: string, data: unknown) => void;
const handlers = new Set<Handler>();
const stateHandlers = new Set<(state: string, info: string) => void>();
const fsHandlers = new Set<(on: boolean) => void>();

ipcRenderer.on('engine:event', (_e: IpcRendererEvent, name: string, data: unknown) => handlers.forEach((h) => h(name, data)));
ipcRenderer.on('engine:state', (_e: IpcRendererEvent, state: string, info: string) => stateHandlers.forEach((h) => h(state, info)));
ipcRenderer.on('window:fullscreen', (_e: IpcRendererEvent, on: boolean) => fsHandlers.forEach((h) => h(on)));

const api = {
  request: (cmd: string, args?: Record<string, unknown>) => ipcRenderer.invoke('engine:request', cmd, args ?? {}),
  info: () => ipcRenderer.invoke('engine:info'),
  onEvent: (h: Handler) => {
    handlers.add(h);
    return () => handlers.delete(h);
  },
  onEngineState: (h: (state: string, info: string) => void) => {
    stateHandlers.add(h);
    return () => stateHandlers.delete(h);
  },
  onFullscreen: (h: (on: boolean) => void) => {
    fsHandlers.add(h);
    return () => fsHandlers.delete(h);
  },
  openFolder: (title?: string) => ipcRenderer.invoke('dialog:openFolder', title),
  openFiles: () => ipcRenderer.invoke('dialog:openFiles'),
  saveBackup: () => ipcRenderer.invoke('dialog:saveBackup'),
  openBackup: () => ipcRenderer.invoke('dialog:openBackup'),
  confirm: (message: string, detail?: string) => ipcRenderer.invoke('dialog:confirm', message, detail),
  toggleFullscreen: () => ipcRenderer.invoke('window:toggleFullscreen'),
  showItem: (p: string) => ipcRenderer.invoke('shell:showItem', p),
  paths: () => ipcRenderer.invoke('app:paths'),
  openLogs: () => ipcRenderer.invoke('app:openLogs'),
  /** Absolute path of a file dropped from the OS (Explorer / Finder). */
  pathForFile: (f: File) => webUtils.getPathForFile(f),
  platform: process.platform,
};

contextBridge.exposeInMainWorld('nexus', api);
export type NexusApi = typeof api;
