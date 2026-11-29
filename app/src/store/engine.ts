import { create } from 'zustand';
import type { ActiveAudio, AnalysisRecord, EngineStatus, FxSlotState, HotCue, SavedLoop, TrackRow } from '../lib/types';
import { decodeWaveform, WaveformData } from '../lib/waveform';
import { fire } from '../lib/engine';

export interface DeckMeta {
  loadId: number;
  loading: boolean;
  error: string | null;
  track: TrackRow | null;
  analysis: AnalysisRecord | null;
  waveform: WaveformData | null;
  hotCues: HotCue[];
  loops: SavedLoop[];
  codec: string;
  sourceSampleRate: number;
}

const emptyDeck = (): DeckMeta => ({ loadId: 0, loading: false, error: null, track: null, analysis: null, waveform: null, hotCues: [], loops: [], codec: '', sourceSampleRate: 0 });

export interface MixerUi {
  gain: number[];
  high: number[];
  mid: number[];
  low: number[];
  filter: number[];
  volume: number[];
  pfl: boolean[];
  crossfader: number;
  curve: 'smooth' | 'sharp' | 'custom';
  curveCustom: number;
  reverse: boolean;
  master: number;
  cueMix: number;
  headphone: number;
  splitCue: boolean;
  limiter: boolean;
}

export const DEFAULT_MIXER: MixerUi = {
  gain: [0.5, 0.5],
  high: [0.5, 0.5],
  mid: [0.5, 0.5],
  low: [0.5, 0.5],
  filter: [0.5, 0.5],
  volume: [1, 1],
  pfl: [false, false],
  crossfader: 0.5,
  curve: 'smooth',
  curveCustom: 0.5,
  reverse: false,
  master: 0.8,
  cueMix: 0,
  headphone: 0.8,
  splitCue: false,
  limiter: true,
};

const defaultFx = (): FxSlotState[] => [
  { kind: 'echo', on: false, wet: 0.5, p1: 0.5, p2: 0.4, beats: 0.5, bpm_sync: true },
  { kind: 'reverb', on: false, wet: 0.4, p1: 0.6, p2: 0.4, beats: 1, bpm_sync: true },
  { kind: 'filter', on: false, wet: 1, p1: 0.5, p2: 0.4, beats: 2, bpm_sync: true },
];

interface EngineState {
  engineState: string;
  engineInfo: string;
  status: EngineStatus | null;
  statusAt: number;
  audio: ActiveAudio | null;
  audioState: string;
  audioMessage: string;
  decks: DeckMeta[];
  mixer: MixerUi;
  fx: FxSlotState[][];
  analysisPending: number;
  midiPorts: string[];
  /** Web: controller whose sound card could not be selected automatically. */
  sinkNeeded: string | null;
  /** Built-in controller profile in use ('' = personal mapping). */
  midiProfile: string;
  webAudioState: string;
  setStatus(s: EngineStatus): void;
  setDeck(d: number, p: Partial<DeckMeta>): void;
  onLoaded(data: any): void;
  setMixer(k: keyof MixerUi, v: any, ch?: number): void;
  setFx(unit: number, slot: number, p: Partial<FxSlotState>): void;
}

export const useEngine = create<EngineState>((set, get) => ({
  engineState: 'starting',
  engineInfo: '',
  status: null,
  statusAt: 0,
  audio: null,
  audioState: '',
  audioMessage: '',
  decks: [emptyDeck(), emptyDeck()],
  mixer: DEFAULT_MIXER,
  fx: [defaultFx(), defaultFx()],
  analysisPending: 0,
  midiPorts: [],
  sinkNeeded: null,
  midiProfile: '',
  webAudioState: 'suspended',
  setStatus(s) {
    set({ status: s, statusAt: performance.now() });
  },
  setDeck(d, p) {
    const decks = get().decks.slice();
    decks[d] = { ...decks[d], ...p };
    set({ decks });
  },
  onLoaded(data) {
    get().setDeck(data.deck, {
      loadId: data.load_id,
      loading: false,
      error: null,
      track: data.track,
      analysis: data.analysis,
      waveform: decodeWaveform(data.waveform),
      hotCues: data.hot_cues ?? [],
      loops: data.loops ?? [],
      codec: data.codec ?? '',
      sourceSampleRate: data.source_sample_rate ?? 0,
    });
  },
  setMixer(k, v, ch) {
    const m = { ...get().mixer };
    if (ch !== undefined && Array.isArray(m[k])) {
      const arr = (m[k] as unknown as unknown[]).slice();
      arr[ch] = v;
      (m as any)[k] = arr;
    } else {
      (m as any)[k] = v;
    }
    set({ mixer: m });
  },
  setFx(unit, slot, p) {
    const fx = get().fx.map((u) => u.slice());
    fx[unit][slot] = { ...fx[unit][slot], ...p };
    set({ fx });
    fire('fx.set', { unit, slot, ...fx[unit][slot] });
  },
}));

/** Interpolated deck position for smooth animation between status updates. */
export function livePosition(d: number): number {
  const { status, statusAt } = useEngine.getState();
  const s = status?.decks[d];
  if (!s) return 0;
  const dt = (performance.now() - statusAt) / 1000;
  const moving = s.playing || s.scratching;
  const p = s.position + (moving ? s.speed * Math.min(dt, 0.12) : 0);
  return Math.max(0, Math.min(s.duration, p));
}
