import { create } from 'zustand';
import { DEFAULT_SHORTCUTS } from '../lib/shortcuts';
import { fire } from '../lib/engine';

export interface Prefs {
  language: 'fr' | 'en';
  theme: 'midnight' | 'neon' | 'contrast';
  brightness: number;
  waveformHeight: number;
  layout: 'standard' | 'compact';
  deckColorA: string;
  deckColorB: string;
  shortcuts: Record<string, string>;
  autoAnalyze: boolean;
  restoreSession: boolean;
  /** Controller sensitivity (jog edge, platter, browse encoder, tempo pickup). */
  controller: { bend: number; scratch: number; browse: number; pickup: boolean };
  energyKeys: boolean;
  xfStep: number;
  waveZoom: number;
  bpmMin: number;
  bpmMax: number;
}

export const DEFAULT_PREFS: Prefs = {
  language: 'fr',
  theme: 'midnight',
  brightness: 1,
  waveformHeight: 88,
  layout: 'standard',
  deckColorA: '#3b82f6',
  deckColorB: '#a855f7',
  shortcuts: DEFAULT_SHORTCUTS,
  autoAnalyze: true,
  restoreSession: true,
  controller: { bend: 2.5, scratch: 1, browse: 1, pickup: true },
  energyKeys: false,
  xfStep: 0.05,
  waveZoom: 1,
  bpmMin: 70,
  bpmMax: 180,
};

export interface Toast {
  id: number;
  kind: 'info' | 'success' | 'warning' | 'error';
  text: string;
}

interface UiState {
  prefs: Prefs;
  settingsOpen: boolean;
  settingsTab: string;
  toasts: Toast[];
  fullscreen: boolean;
  focusedDeck: number;
  shift: boolean;
  setPrefs(p: Partial<Prefs>, persist?: boolean): void;
  openSettings(tab?: string): void;
  closeSettings(): void;
  toast(kind: Toast['kind'], text: string, ms?: number): void;
  dismiss(id: number): void;
}

let toastId = 1;

export const useUi = create<UiState>((set, get) => ({
  prefs: DEFAULT_PREFS,
  settingsOpen: false,
  settingsTab: 'audio',
  toasts: [],
  fullscreen: false,
  focusedDeck: 0,
  shift: false,
  setPrefs(p, persist = true) {
    const prefs = { ...get().prefs, ...p };
    set({ prefs });
    if (persist) fire('settings.set', { key: 'ui.prefs', value: prefs });
  },
  openSettings(tab) {
    set({ settingsOpen: true, settingsTab: tab ?? get().settingsTab });
  },
  closeSettings() {
    set({ settingsOpen: false });
  },
  toast(kind, text, ms = 4500) {
    const id = toastId++;
    set({ toasts: [...get().toasts.slice(-4), { id, kind, text }] });
    if (ms > 0) setTimeout(() => get().dismiss(id), ms);
  },
  dismiss(id) {
    set({ toasts: get().toasts.filter((t) => t.id !== id) });
  },
}));
