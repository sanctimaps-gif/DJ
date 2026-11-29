// NEXUS DJ — web edition bridge.
//
// Implements the same request/event protocol as the native engine process,
// but in the browser:
//  * audio: the Rust engine compiled to WebAssembly, running in an
//    AudioWorklet (same decks, mixer, effects, limiter code as desktop);
//  * decoding / tags / analysis: the same Rust code in a Web Worker;
//  * library: IndexedDB (audio files are stored in the browser, nothing is
//    uploaded anywhere).
// Hardware-specific features (separate headphone output, USB volume
// management, MIDI) are reported as unavailable instead of being faked.

import { WebMidi, BUILTIN, ACTIONS, type MapEntry } from './webMidi';
import type { NexusBridge } from '../lib/engine';
import type { AnalysisRecord, HotCue, Playlist, SavedLoop, SortSpec, TrackQuery, TrackRow } from '../lib/types';
import { camelotToKeyName, parseCamelot } from '../lib/harmonic';
import { idb } from './idb';

interface WTrack extends TrackRow {
  ext: string;
  folder: string;
  size: number;
  analysisRec: AnalysisRecord | null;
  hot_cues: HotCue[];
  loops: SavedLoop[];
  cue_point: number;
  waveform: string | null;
}

interface WPlaylist {
  id: number;
  name: string;
  created_at: number;
  entries: { entry_id: number; track_id: number }[];
}

interface HistoryEntry {
  id: number;
  track_id: number;
  played_at: number;
  deck: string;
}

const COLORS = ['#ef4444', '#f97316', '#eab308', '#22c55e', '#14b8a6', '#3b82f6', '#8b5cf6', '#ec4899'];
const FX = ['none', 'echo', 'reverb', 'filter', 'flanger', 'phaser', 'delay', 'noise'];
const AUDIO_EXT = ['mp3', 'wav', 'wave', 'flac', 'aif', 'aiff', 'aifc', 'aac', 'm4a', 'mp4', 'alac', 'ogg', 'oga', 'opus', 'webm'];
const now = () => Math.floor(Date.now() / 1000);
const err = (code: string, message: string) => Object.assign(new Error(message), { code });

function deckOf(a: any): number {
  const d = a?.deck;
  if (d !== 0 && d !== 1) throw err('bad_request', 'deck out of range');
  return d;
}
function num(a: any, k: string, lo = -Infinity, hi = Infinity): number {
  const v = a?.[k];
  if (typeof v !== 'number' || !Number.isFinite(v)) throw err('bad_request', `${k} required`);
  if (v < lo || v > hi) throw err('bad_request', `${k} out of range [${lo}, ${hi}]`);
  return v;
}

const MAJOR_NAMES: Record<string, string> = {};
for (let n = 1; n <= 12; n++) {
  MAJOR_NAMES[camelotToKeyName(`${n}B`).toLowerCase()] = `${n}B`;
  MAJOR_NAMES[camelotToKeyName(`${n}A`).toLowerCase()] = `${n}A`;
}
const ENHARMONIC: Record<string, string> = { 'c#': 'db', 'd#': 'eb', 'g#': 'ab', 'a#': 'bb', gb: 'f#', 'db m': 'c#m', ebm: 'd#m', abm: 'g#m', 'a#m': 'bbm', gbm: 'f#m', dbm: 'c#m' };
function parseKey(s: string): string | null {
  const t = s.trim();
  if (parseCamelot(t)) return t.toUpperCase();
  let k = t.toLowerCase().replace(/\s*minor$|\s*min$/, 'm').replace(/\s*major$|\s*maj$/, '').replace('♯', '#').replace('♭', 'b');
  k = ENHARMONIC[k] ?? k;
  if (k.endsWith('m') && ENHARMONIC[k.slice(0, -1)]) k = ENHARMONIC[k.slice(0, -1)] + 'm';
  return MAJOR_NAMES[k] ?? null;
}

function filenameMeta(name: string) {
  const stem = name.replace(/\.[^.]+$/, '');
  const i = stem.indexOf(' - ');
  return i > 0 ? { artist: stem.slice(0, i).trim(), title: stem.slice(i + 3).trim() } : { artist: '', title: stem };
}

function pickFiles(opts: { directory?: boolean; accept?: string }): Promise<File[]> {
  return new Promise((resolve) => {
    const i = document.createElement('input');
    i.type = 'file';
    i.multiple = true;
    if (opts.accept) i.accept = opts.accept;
    if (opts.directory) (i as any).webkitdirectory = true;
    i.style.display = 'none';
    document.body.appendChild(i);
    const done = (files: File[]) => {
      i.remove();
      resolve(files);
    };
    i.addEventListener('change', () => done(Array.from(i.files ?? [])));
    i.addEventListener('cancel', () => done([]));
    i.click();
  });
}

export class WebBridge implements NexusBridge {
  platform = 'web';
  private handlers = new Set<(n: string, d: any) => void>();
  private stateHandlers = new Set<(s: string, i: string) => void>();
  private fsHandlers = new Set<(on: boolean) => void>();
  ctx: AudioContext | null = null;
  private node: AudioWorkletNode | null = null;
  private worker: Worker | null = null;
  private wreq = new Map<number, { resolve: (v: any) => void; reject: (e: any) => void }>();
  private wseq = 1;
  private tracks = new Map<number, WTrack>();
  private playlists: WPlaylist[] = [];
  private history: HistoryEntry[] = [];
  private settings: Record<string, unknown> = {};
  private seq = { track: 1, playlist: 1, entry: 1, history: 1 };
  private tokens = new Map<string, File[]>();
  private decks = [
    { loadId: 0, trackId: 0 },
    { loadId: 0, trackId: 0 },
  ];
  private nextLoad = 1;
  private lastStatus: any = null;
  private readyInfo: any = null;
  private fx = [0, 1].map(() => [0, 1, 2].map(() => ({ kind: 'none', on: false, wet: 0.5, p1: 0.5, p2: 0.5, beats: 0.5, bpm_sync: true })));
  private analysisQueue: number[] = [];
  private analyzing = false;
  audioState: AudioContextState | 'starting' = 'starting';
  private recDest: MediaStreamAudioDestinationNode | null = null;
  private recorder: MediaRecorder | null = null;
  private recChunks: Blob[] = [];
  private recStart = 0;
  private fsRoots: { id: number; name: string; handle: any }[] = [];
  midi: WebMidi | null = null;
  private sink = { id: '', label: 'Navigateur — sortie audio par défaut', channels: 2, cue: false };

  constructor() {
    void this.init().catch((e) => {
      console.error(e);
      this.stateHandlers.forEach((h) => h('crashed', `Impossible de démarrer le moteur audio web : ${e?.message ?? e}`));
    });
  }

  // ------------------------------------------------------------------ setup
  private url(p: string) {
    return new URL(p, document.baseURI).toString();
  }

  private async init() {
    const [tracks, kv] = await Promise.all([idb.all<WTrack>('tracks'), this.loadKv()]);
    for (const t of tracks) this.tracks.set(t.id, t);
    void kv;
    // Ask the browser to keep the stored music (not evicted under storage pressure).
    void navigator.storage?.persist?.().catch(() => false);
    const ctx = new AudioContext({ latencyHint: 'interactive' });
    this.ctx = ctx;
    const bytes = await (await fetch(this.url('nexus_web.wasm'))).arrayBuffer();
    await ctx.audioWorklet.addModule(this.url('nexus-worklet.js'));
    const node = new AudioWorkletNode(ctx, 'nexus-engine', { numberOfInputs: 0, numberOfOutputs: 1, outputChannelCount: [4], processorOptions: { bytes } });
    // Channels 1/2 = master, 3/4 = headphone cue (only sent to 4-channel sound cards).
    ctx.destination.channelInterpretation = 'discrete';
    node.connect(ctx.destination);
    try {
      this.recDest = ctx.createMediaStreamDestination();
      this.recDest.channelCount = 2;
      this.recDest.channelCountMode = 'explicit';
      this.recDest.channelInterpretation = 'discrete';
      node.connect(this.recDest);
    } catch {
      /* recording unavailable */
    }
    node.port.onmessage = (e) => this.onWorklet(e.data);
    this.node = node;
    this.worker = new Worker(this.url('nexus-worker.js'));
    this.worker.onmessage = (e) => {
      const p = this.wreq.get(e.data.id);
      if (!p) return;
      this.wreq.delete(e.data.id);
      e.data.ok ? p.resolve(e.data.result) : p.reject(new Error(e.data.error));
    };
    // Browsers only allow audio after a user interaction: the engine starts
    // automatically on the first click / key / touch anywhere (no splash screen).
    const resume = () => {
      if (ctx.state !== 'running') void ctx.resume();
    };
    void ctx.resume().catch(() => {});
    ['pointerdown', 'pointerup', 'click', 'keydown', 'touchstart', 'touchend'].forEach((ev) => window.addEventListener(ev, resume, { capture: true, passive: true }));
    ctx.onstatechange = () => {
      this.audioState = ctx.state;
      this.emit('web.audio_state', { state: ctx.state });
    };
    this.audioState = ctx.state;
    // DJ controllers (Web MIDI: Edge / Chrome / Opera).
    this.midi = new WebMidi((c, args) => this.request(c, args), (n, d) => this.onMidiEvent(n, d), this.settings['midi.mapping'] as MapEntry[] | undefined);
    void this.midi.start();
    const savedSink = this.settings['web.sink'] as { id: string; label: string } | undefined;
    if (savedSink?.id) void this.setSink(savedSink.id, savedSink.label, 'restore');
    // Default FX kinds (same as the UI defaults).
    this.readyInfo = { version: '1.0.0-web', protocol: 1, audio: this.audioInfo(), library: this.stats(), midi_ports: this.midi?.ports() ?? [] };
    this.emit('ready', this.readyInfo);
    this.stateHandlers.forEach((h) => h('ready', ''));
    this.emit('volumes.changed', { volumes: [], mounted: [], unmounted: [], initial: true });
    this.emit('web.audio_state', { state: ctx.state });
    const pending = [...this.tracks.values()].filter((t) => !t.analyzed).map((t) => t.id);
    if (pending.length) this.enqueueAnalysis(pending);
  }

  private async loadKv() {
    this.fsRoots = (await idb.get<{ id: number; name: string; handle: any }[]>('kv', 'fs_roots').catch(() => undefined)) ?? [];
    const [pl, hist, settings, seq] = await Promise.all([idb.get<WPlaylist[]>('kv', 'playlists'), idb.get<HistoryEntry[]>('kv', 'history'), idb.get<Record<string, unknown>>('kv', 'settings'), idb.get<typeof this.seq>('kv', 'seq')]);
    this.playlists = pl ?? [];
    this.history = hist ?? [];
    this.settings = settings ?? {};
    if (seq) this.seq = seq;
  }
  private saveKv(key: 'playlists' | 'history' | 'settings' | 'seq') {
    const v = key === 'playlists' ? this.playlists : key === 'history' ? this.history : key === 'settings' ? this.settings : this.seq;
    void idb.put('kv', v, key);
  }
  private saveTrack(t: WTrack) {
    void idb.put('tracks', t);
  }

  private audioInfo() {
    const sr = this.ctx?.sampleRate ?? 48000;
    const lat = ((this.ctx?.baseLatency ?? 0) + (this.ctx?.outputLatency ?? 0)) * 1000;
    return {
      backend: 'webaudio',
      host: 'Web Audio',
      device: this.sink.label,
      sample_rate: sr,
      buffer_size: 128,
      channels: this.sink.channels,
      latency_ms: lat || (128 / sr) * 1000,
      sample_format: 'F32',
      cue_available: this.sink.cue,
      cue_device: this.sink.cue ? `${this.sink.label} — sorties 3/4` : '',
      cue_message: this.sink.cue
        ? ''
        : 'Version web : sortie stéréo seulement. Choisissez la carte son de votre contrôleur (4 canaux, ex. DDJ-400) dans Paramètres → Audio pour un casque séparé, ou utilisez Split.',
    };
  }

  private worker_<T>(msg: any, transfer: Transferable[] = []): Promise<T> {
    const id = this.wseq++;
    return new Promise<T>((resolve, reject) => {
      this.wreq.set(id, { resolve, reject });
      this.worker!.postMessage({ ...msg, id }, transfer);
    });
  }

  private post(op: number, d = 0, a = 0, b = 0, c = 0) {
    this.node?.port.postMessage({ t: 'cmd', op, d, a, b, c });
  }

  private emit(name: string, data: any) {
    this.handlers.forEach((h) => h(name, data));
  }

  // ------------------------------------------------------------------ worklet events
  private onWorklet(m: any) {
    if (m.t !== 'status') return;
    const { status, events } = JSON.parse(m.json);
    this.lastStatus = status;
    this.emit('status', status);
    this.midi?.onStatus(status);
    for (const e of events as any[]) this.onRtEvent(e);
  }

  private trackFor(deck: number, loadId: number) {
    const d = this.decks[deck];
    return d.loadId === loadId ? this.tracks.get(d.trackId) : undefined;
  }

  private onRtEvent(e: any) {
    const t = this.trackFor(e.deck, e.load_id);
    switch (e.type) {
      case 'hotcue_set':
        if (t) {
          const old = t.hot_cues.find((c) => c.slot === e.slot);
          t.hot_cues = [...t.hot_cues.filter((c) => c.slot !== e.slot), { slot: e.slot, position: e.position, color: old?.color || COLORS[e.slot % 8], name: old?.name ?? '' }].sort((a, b) => a.slot - b.slot);
          this.saveTrack(t);
          this.emit('deck.hotcues', { deck: e.deck, track_id: t.id, hot_cues: t.hot_cues });
        }
        break;
      case 'hotcue_deleted':
        if (t) {
          t.hot_cues = t.hot_cues.filter((c) => c.slot !== e.slot);
          this.saveTrack(t);
          this.emit('deck.hotcues', { deck: e.deck, track_id: t.id, hot_cues: t.hot_cues });
        }
        break;
      case 'cue_set':
        if (t) {
          t.cue_point = e.position;
          this.saveTrack(t);
        }
        break;
      case 'started':
        if (t) {
          t.play_count += 1;
          t.last_played = now();
          this.saveTrack(t);
          this.history.unshift({ id: this.seq.history++, track_id: t.id, played_at: now(), deck: e.deck ? 'B' : 'A' });
          this.history = this.history.slice(0, 2000);
          this.saveKv('history');
          this.saveKv('seq');
          this.emit('library.history_changed', { track_id: t.id });
        }
        break;
      case 'ended':
        this.emit('deck.ended', { deck: e.deck, load_id: e.load_id });
        break;
      case 'loop_set':
        this.emit('deck.loop', e);
        break;
    }
  }

  // ------------------------------------------------------------------ library helpers
  private stats() {
    const ts = [...this.tracks.values()];
    return {
      tracks: ts.length,
      missing: ts.filter((t) => !t.available).length,
      analyzed: ts.filter((t) => t.analyzed).length,
      playlists: this.playlists.length,
      artists: new Set(ts.map((t) => t.artist).filter(Boolean)).size,
      albums: new Set(ts.map((t) => t.album).filter(Boolean)).size,
    };
  }

  private row(t: WTrack, extra: Partial<TrackRow> = {}): TrackRow {
    const { ext: _e, folder: _f, size: _s, analysisRec: _a, hot_cues: _h, loops: _l, cue_point: _c, waveform: _w, ...r } = t;
    return { ...r, entry_id: null, played_at: null, ...extra };
  }

  private async importFiles(files: File[], folder: string, rels?: string[]) {
    const rep = { scanned: 0, added: 0, updated: 0, unchanged: 0, relinked: 0, failed: 0, cancelled: false, added_ids: [] as number[] };
    const pairs = files.map((f, i) => ({ f, rel: rels?.[i] })).filter(({ f }) => AUDIO_EXT.includes((f.name.split('.').pop() ?? '').toLowerCase()));
    const audio = pairs.map((p) => p.f);
    for (const { f, rel } of pairs) {
      rep.scanned++;
      const path = rel ?? `${folder ? folder + '/' : ''}${(f as any).webkitRelativePath || f.name}`;
      const dup = [...this.tracks.values()].find((t) => t.path === path && t.size === f.size);
      if (dup) {
        rep.unchanged++;
        continue;
      }
      try {
        const id = this.seq.track++;
        const bytes = await f.arrayBuffer();
        await idb.put('files', new Blob([bytes], { type: f.type }), id);
        let tags: any = {};
        try {
          tags = await this.worker_<any>({ op: 'tags', bytes: bytes.slice(0) });
        } catch {
          /* untagged */
        }
        const fm = filenameMeta(f.name);
        const t: WTrack = {
          id,
          path,
          title: tags.title || fm.title,
          artist: tags.artist || fm.artist,
          album: tags.album || '',
          genre: tags.genre || '',
          year: tags.year ?? null,
          duration: tags.duration ?? 0,
          bpm: null,
          camelot: '',
          key_name: '',
          rating: 0,
          favorite: false,
          play_count: 0,
          last_played: null,
          available: true,
          analyzed: false,
          artwork: tags.artwork || '',
          comment: tags.comment || '',
          bitrate: tags.bitrate ?? null,
          added_at: now(),
          entry_id: null,
          played_at: null,
          ext: (f.name.split('.').pop() ?? '').toLowerCase(),
          folder,
          size: f.size,
          analysisRec: null,
          hot_cues: [],
          loops: [],
          cue_point: 0,
          waveform: null,
        };
        this.tracks.set(id, t);
        this.saveTrack(t);
        rep.added++;
        rep.added_ids.push(id);
      } catch (e) {
        console.warn('import', f.name, e);
        rep.failed++;
      }
      this.emit('library.scan_progress', { done: rep.scanned, total: audio.length, current: f.name });
    }
    this.saveKv('seq');
    if (folder && !(this.settings['web.folders'] as string[] | undefined)?.includes(folder)) {
      this.settings['web.folders'] = [...((this.settings['web.folders'] as string[]) ?? []), folder];
      this.saveKv('settings');
    }
    this.emit('library.changed', { reason: 'import' });
    return rep;
  }

  private enqueueAnalysis(ids: number[]) {
    for (const id of ids) if (!this.analysisQueue.includes(id)) this.analysisQueue.push(id);
    void this.runAnalysis();
    return this.analysisQueue.length;
  }

  private applyAnalysis(t: WTrack, r: any) {
    const prev = t.analysisRec;
    t.analysisRec = {
      version: 1,
      bpm_detected: r.bpm > 0 ? r.bpm : null,
      bpm_corrected: prev?.bpm_corrected ?? null,
      bpm_confidence: r.bpm_confidence,
      first_beat: r.first_beat,
      grid_corrected: prev?.grid_corrected ?? null,
      key_detected: r.camelot || '',
      key_corrected: prev?.key_corrected ?? null,
      key_confidence: r.key_confidence,
      loudness_db: r.loudness_db,
      peak: r.peak,
      transients: r.transients ?? [],
      analyzed_at: now(),
    };
    t.waveform = r.waveform;
    t.duration = r.duration || t.duration;
    t.analyzed = true;
    this.refreshEffective(t);
  }

  private refreshEffective(t: WTrack) {
    const a = t.analysisRec;
    t.bpm = a ? (a.bpm_corrected ?? a.bpm_detected) : t.bpm;
    const cam = a ? (a.key_corrected ?? a.key_detected) : t.camelot;
    t.camelot = cam || '';
    t.key_name = cam ? camelotToKeyName(cam) : '';
    this.saveTrack(t);
  }

  private async runAnalysis() {
    if (this.analyzing) return;
    this.analyzing = true;
    while (this.analysisQueue.length) {
      const id = this.analysisQueue[0];
      const t = this.tracks.get(id);
      let ok = true;
      let error: string | null = null;
      if (t) {
        try {
          const blob = await idb.get<Blob>('files', id);
          if (!blob) throw new Error('fichier absent du navigateur');
          const r = await this.worker_<any>({ op: 'analyzeFile', bytes: await blob.arrayBuffer(), ext: t.ext, sr: 0 });
          this.applyAnalysis(t, r);
        } catch (e: any) {
          ok = false;
          error = e?.message ?? String(e);
          t.analyzed = true;
          this.saveTrack(t);
        }
      }
      this.analysisQueue.shift();
      this.emit('analysis.done', { track_id: id, ok, error, remaining: this.analysisQueue.length });
    }
    this.analyzing = false;
  }

  private query(q: TrackQuery) {
    let list: { t: WTrack; extra: Partial<TrackRow> }[] = [];
    const src = q.source ?? { type: 'collection' };
    const all = [...this.tracks.values()];
    switch (src.type) {
      case 'playlist': {
        const p = this.playlists.find((x) => x.id === src.id);
        list = (p?.entries ?? []).flatMap((e, i) => {
          const t = this.tracks.get(e.track_id);
          return t ? [{ t, extra: { entry_id: e.entry_id, position: i } as any }] : [];
        });
        break;
      }
      case 'history':
        list = this.history.flatMap((h) => {
          const t = this.tracks.get(h.track_id);
          return t ? [{ t, extra: { entry_id: h.id, played_at: h.played_at } }] : [];
        });
        break;
      case 'favorites':
        list = all.filter((t) => t.favorite).map((t) => ({ t, extra: {} }));
        break;
      case 'recent':
        list = all.filter((t) => t.last_played).sort((a, b) => (b.last_played ?? 0) - (a.last_played ?? 0)).map((t) => ({ t, extra: {} }));
        break;
      case 'missing':
        list = all.filter((t) => !t.available).map((t) => ({ t, extra: {} }));
        break;
      case 'folder':
        list = all.filter((t) => t.folder === src.path || t.path.startsWith(src.path + '/')).map((t) => ({ t, extra: {} }));
        break;
      case 'volume':
        list = [];
        break;
      default:
        list = all.sort((a, b) => b.added_at - a.added_at || b.id - a.id).map((t) => ({ t, extra: {} }));
    }
    const words = (q.search ?? '').toLowerCase().split(/\s+/).filter(Boolean);
    const cams = (q.camelot ?? []).map((c) => c.toUpperCase());
    list = list.filter(({ t }) => {
      for (const w of words) {
        const hay = `${t.title} ${t.artist} ${t.album} ${t.genre} ${t.comment}`.toLowerCase();
        if (!hay.includes(w) && t.camelot.toLowerCase() !== w && t.key_name.toLowerCase() !== w) return false;
      }
      if (q.bpm_min != null && !(t.bpm != null && t.bpm >= q.bpm_min)) return false;
      if (q.bpm_max != null && !(t.bpm != null && t.bpm <= q.bpm_max)) return false;
      if (cams.length && !cams.includes(t.camelot.toUpperCase())) return false;
      if (q.artist && t.artist.toLowerCase() !== q.artist.toLowerCase()) return false;
      if (q.genre && t.genre.toLowerCase() !== q.genre.toLowerCase()) return false;
      if (q.available_only && !t.available) return false;
      return true;
    });
    const key = (t: WTrack, extra: any, col: string): any => {
      switch (col) {
        case 'camelot': {
          const c = parseCamelot(t.camelot);
          return c ? c.n * 2 + (c.l === 'B' ? 1 : 0) : null;
        }
        case 'key':
          return t.key_name || null;
        case 'added':
          return t.added_at;
        case 'plays':
          return t.play_count;
        case 'position':
          return extra.position ?? 0;
        case 'played_at':
          return extra.played_at ?? null;
        default: {
          const v = (t as any)[col];
          return v === '' ? null : v;
        }
      }
    };
    const sort: SortSpec[] = q.sort ?? [];
    if (sort.length) {
      list = list
        .map((x, i) => ({ ...x, i }))
        .sort((a, b) => {
          for (const s of sort) {
            const va = key(a.t, a.extra, s.column);
            const vb = key(b.t, b.extra, s.column);
            if (va == null && vb == null) continue;
            if (va == null) return 1;
            if (vb == null) return -1;
            const c = typeof va === 'string' ? va.localeCompare(vb, 'fr', { sensitivity: 'base' }) : va - vb;
            if (c) return s.desc ? -c : c;
          }
          return a.i - b.i;
        });
    }
    return { total: list.length, rows: list.slice(0, q.limit ?? 20000).map(({ t, extra }) => this.row(t, extra)) };
  }

  // ------------------------------------------------------------------ deck loading
  private async load(deck: number, trackId: number, startAt: number | null, play: boolean) {
    const loadId = this.nextLoad++;
    this.decks[deck] = { loadId, trackId };
    const t = this.tracks.get(trackId);
    this.emit('deck.loading', { deck, load_id: loadId, track_id: trackId });
    const fail = (code: string, message: string) => this.decks[deck].loadId === loadId && this.emit('deck.load_error', { deck, load_id: loadId, code, message });
    if (!t) return fail('not_found', 'Morceau introuvable');
    const blob = await idb.get<Blob>('files', trackId);
    if (!blob) return fail('missing', 'Fichier audio absent du stockage du navigateur');
    const ctx = this.ctx!;
    const bytes = await blob.arrayBuffer();
    let left: Float32Array;
    let right: Float32Array;
    try {
      const buf = await ctx.decodeAudioData(bytes.slice(0));
      left = buf.getChannelData(0).slice();
      right = (buf.numberOfChannels > 1 ? buf.getChannelData(1) : buf.getChannelData(0)).slice();
    } catch {
      try {
        const r = await this.worker_<any>({ op: 'decode', bytes, ext: t.ext, sr: ctx.sampleRate });
        left = r.left;
        right = r.right;
      } catch (e: any) {
        return fail('unsupported', e?.message ?? 'format non pris en charge');
      }
    }
    if (this.decks[deck].loadId !== loadId) return;
    const a = t.analysisRec;
    const bpm = a ? (a.bpm_corrected ?? a.bpm_detected ?? 0) : 0;
    const firstBeat = a ? (a.grid_corrected ?? a.first_beat ?? 0) : 0;
    const hc = Array.from({ length: 8 }, (_, i) => t.hot_cues.find((c) => c.slot === i)?.position ?? NaN);
    const lp = t.loops.find((l) => l.slot === 0);
    const duration = left.length / ctx.sampleRate;
    const msg = { t: 'load', deck, left, right, loadId, trackId, bpm, firstBeat, cue: t.cue_point, startAt: startAt ?? t.cue_point, play, hotCues: hc, loopStart: lp?.start ?? 0, loopEnd: lp?.end ?? 0 };
    // Keep copies for a possible analysis before transferring.
    const needAnalysis = !t.analysisRec || !t.waveform;
    const forAnalysis = needAnalysis ? { l: left.slice(), r: right.slice() } : null;
    this.node!.port.postMessage(msg, [left.buffer, right.buffer]);
    this.emit('deck.loaded', {
      deck,
      load_id: loadId,
      track: this.row(t),
      analysis: t.analysisRec,
      hot_cues: t.hot_cues,
      loops: t.loops,
      cue_point: t.cue_point,
      waveform: t.waveform,
      duration,
      codec: t.ext,
      source_sample_rate: ctx.sampleRate,
      sample_rate: ctx.sampleRate,
    });
    if (forAnalysis) {
      try {
        const r = await this.worker_<any>({ op: 'analyzePcm', left: forAnalysis.l, right: forAnalysis.r, sr: ctx.sampleRate }, [forAnalysis.l.buffer, forAnalysis.r.buffer]);
        this.applyAnalysis(t, r);
        if (this.decks[deck].loadId === loadId) {
          const ar = t.analysisRec!;
          this.post(28, deck, ar.bpm_corrected ?? ar.bpm_detected ?? 0, ar.grid_corrected ?? ar.first_beat ?? 0);
          this.emit('deck.analyzed', { deck, load_id: loadId, analysis: ar, track: this.row(t), waveform: t.waveform });
        }
      } catch (e) {
        console.warn('analysis', e);
      }
    }
  }

  // ------------------------------------------------------------------ computer folders (File System Access API)
  private async fsResolve(vpath: string, ask = true): Promise<{ handle: any; root: { id: number; name: string }; parts: string[] }> {
    const m = /^fs:(\d+)(\/.*)?$/.exec(vpath);
    if (!m) throw err('bad_request', 'chemin invalide');
    const root = this.fsRoots.find((r) => r.id === Number(m[1]));
    if (!root) throw err('not_found', 'Dossier de l’ordinateur introuvable (retiré ?)');
    let perm = await root.handle.queryPermission?.({ mode: 'read' });
    if (perm !== 'granted' && ask) perm = await root.handle.requestPermission?.({ mode: 'read' });
    if (perm !== 'granted') throw err('permission', `Autorisez l’accès au dossier « ${root.name} » (cliquez dessus dans la liste).`);
    const parts = (m[2] ?? '').split('/').filter(Boolean);
    let h = root.handle;
    for (let i = 0; i < parts.length; i++) {
      try {
        h = await h.getDirectoryHandle(parts[i]);
      } catch {
        if (i === parts.length - 1) h = await h.getFileHandle(parts[i]);
        else throw err('not_found', 'Dossier introuvable');
      }
    }
    return { handle: h, root, parts };
  }

  private async fsCollect(dir: any, prefix: string, out: { f: File; rel: string }[]) {
    for await (const [name, h] of dir.entries()) {
      if (name.startsWith('.')) continue;
      if (h.kind === 'directory') await this.fsCollect(h, `${prefix}/${name}`, out);
      else if (AUDIO_EXT.includes((name.split('.').pop() ?? '').toLowerCase())) out.push({ f: await h.getFile(), rel: `${prefix}/${name}` });
    }
  }

  private async fsImport(vpath: string, analyze: boolean) {
    const { handle, root, parts } = await this.fsResolve(vpath);
    const out: { f: File; rel: string }[] = [];
    const base = `${root.name}${parts.length ? '/' + parts.join('/') : ''}`;
    if (handle.kind === 'directory') await this.fsCollect(handle, base, out);
    else out.push({ f: await handle.getFile(), rel: base });
    const rep = await this.importFiles(out.map((o) => o.f), root.name, out.map((o) => o.rel));
    if (analyze) this.enqueueAnalysis(rep.added_ids);
    return { rep, rels: out.map((o) => o.rel) };
  }

  // ------------------------------------------------------------------ controllers & sound card
  private onMidiEvent(name: string, data: any) {
    this.emit(name, data);
    if (name === 'midi.devices') for (const port of data.added ?? []) void this.autoSink(String(port));
    if (name === 'midi.devices' && this.readyInfo) this.readyInfo.midi_ports = data.connected;
  }

  private async outputs(): Promise<MediaDeviceInfo[]> {
    try {
      return (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.kind === 'audiooutput');
    } catch {
      return [];
    }
  }

  /** Words of a MIDI port name that also name its sound card (e.g. "DDJ-400"). */
  private controllerKeys(port: string): string[] {
    const model = port.match(/[A-Z]{2,}[-\s]?[A-Z0-9]*\d+[A-Z0-9-]*/gi) ?? [];
    const words = port.split(/[\s:()]+/).filter((w) => w.length >= 3 && !/^(midi|port|usb|audio|out|in|\d+)$/i.test(w));
    return [...new Set([...model, ...words].map((k) => k.toLowerCase()))];
  }

  private async findControllerOutput(port: string) {
    const keys = this.controllerKeys(port);
    const outs = (await this.outputs()).filter((o) => o.deviceId !== 'default' && o.deviceId !== 'communications');
    return outs.find((o) => keys.some((k) => /\d/.test(k) && o.label.toLowerCase().includes(k))) ?? outs.find((o) => keys.some((k) => o.label.toLowerCase().includes(k)));
  }

  /** A controller was plugged in: send the audio to its sound card when the browser shows it. */
  private async autoSink(port: string) {
    if (this.sink.id || (this.settings['web.sink'] as any)?.manual) return;
    const o = await this.findControllerOutput(port);
    if (o) {
      await this.setSink(o.deviceId, o.label, 'auto').catch(() => {});
      this.emit('web.notice', { level: 'success', text: `Son envoyé vers le contrôleur : ${o.label}${this.sink.cue ? ' (casque séparé sur les sorties 3/4)' : ''}.` });
    } else {
      // The browser hides sound card names until a permission is granted: the UI shows a one-click button.
      this.emit('web.sink_needed', { port });
    }
  }

  /** One click: reveal sound card names if needed, then route the audio to the controller. */
  private async routeController(port: string) {
    let o = await this.findControllerOutput(port);
    if (!o && !(await this.outputs()).some((x) => x.label)) {
      try {
        const st = await navigator.mediaDevices.getUserMedia({ audio: true });
        st.getTracks().forEach((t) => t.stop());
      } catch {
        throw err('denied', 'Le navigateur a refusé : sans cette autorisation il ne montre pas le nom des cartes son. Autre solution : choisissez la DDJ-400 comme sortie son de Windows (icône haut-parleur → sortie).');
      }
      o = await this.findControllerOutput(port);
    }
    if (!o) {
      const names = (await this.outputs()).map((x) => x.label).filter(Boolean);
      throw err('not_found', `Carte son du contrôleur introuvable. Sorties vues : ${names.join(', ') || 'aucune'}. Vérifiez le câble USB, ou choisissez la sortie dans Paramètres → Audio.`);
    }
    await this.setSink(o.deviceId, o.label, 'manual');
    return { info: this.audioInfo() };
  }

  private async setSink(id: string, label: string, mode: 'manual' | 'auto' | 'restore' = 'manual') {
    const silent = mode === 'restore';
    const prev = this.settings['web.sink'] as { manual?: boolean } | undefined;
    const ctx = this.ctx as any;
    if (!ctx) return;
    if (typeof ctx.setSinkId !== 'function') {
      if (silent) return;
      throw err('unsupported', 'Ce navigateur ne permet pas de choisir la sortie audio (utilisez Edge ou Chrome à jour).');
    }
    await ctx.setSinkId(id);
    const max = ctx.destination.maxChannelCount || 2;
    const chans = max >= 4 ? 4 : 2;
    try {
      ctx.destination.channelCount = chans;
    } catch {
      /* keep 2 */
    }
    ctx.destination.channelInterpretation = 'discrete';
    this.sink = { id, label: id ? label : 'Navigateur — sortie audio par défaut', channels: chans, cue: chans >= 4 };
    this.node?.port.postMessage({ t: 'cue_out', on: this.sink.cue });
    this.settings['web.sink'] = id ? { id, label, manual: mode === 'manual' || (mode === 'restore' && !!prev?.manual) } : mode === 'manual' ? { id: '', label: '', manual: true } : undefined;
    this.saveKv('settings');
    if (this.readyInfo) this.readyInfo.audio = this.audioInfo();
    this.emit('audio.changed', { info: this.audioInfo() });
  }

  // ------------------------------------------------------------------ NexusBridge
  async request(cmd: string, a: Record<string, any> = {}): Promise<unknown> {
    if (!/^[a-z]+\.[a-z_]+$/.test(cmd)) throw err('bad_request', 'commande refusée');
    const ok = true;
    const d = () => deckOf(a);
    switch (cmd) {
      case 'engine.hello':
        return this.readyInfo;
      case 'engine.status':
        return this.lastStatus;
      case 'engine.shutdown':
        throw err('bad_request', 'commande refusée');
      case 'audio.status':
        return { info: this.audioInfo(), config: { host: null, device: this.sink.id ? this.sink.label : null, sample_rate: null, buffer_size: null, master_left: 0, master_right: 1, cue: { mode: 'none' }, null: false }, fallback: false };
      case 'audio.devices': {
        const sr = this.ctx?.sampleRate ?? 48000;
        const base = { host: 'Web Audio', sample_rates: [sr], default_sample_rate: sr, buffer_min: 128, buffer_max: 128 };
        const outs = await this.outputs();
        return {
          devices: [{ ...base, name: 'Navigateur — sortie audio par défaut', max_channels: 2, is_default: true }, ...outs.filter((o) => o.deviceId !== 'default').map((o) => ({ ...base, name: o.label, max_channels: this.sink.id === o.deviceId ? this.sink.channels : 2, is_default: false }))],
          hosts: ['Web Audio'],
          can_select: 'setSinkId' in AudioContext.prototype,
          labels: outs.some((o) => o.label),
        };
      }
      case 'audio.route_controller':
        return this.routeController(String(a.port ?? this.midi?.ports()[0] ?? ''));
      case 'audio.permit_labels':
        // Browsers only reveal sound card names after a media permission.
        try {
          const s = await navigator.mediaDevices.getUserMedia({ audio: true });
          s.getTracks().forEach((t) => t.stop());
        } catch {
          throw err('denied', 'Permission refusée : les noms des sorties audio restent masqués par le navigateur.');
        }
        return ok;
      case 'audio.configure': {
        const name = typeof a.device === 'string' ? a.device : '';
        if (!name || name.startsWith('Navigateur')) await this.setSink('', '');
        else {
          const o = (await this.outputs()).find((x) => x.label === name);
          if (!o) throw err('not_found', `Sortie audio introuvable : ${name}`);
          await this.setSink(o.deviceId, o.label);
        }
        return { info: this.audioInfo(), fallback: false };
      }
      case 'audio.test_tone':
        this.post(70, 0, num(a, 'freq', 0, 20000), num(a, 'level', 0, 0.5));
        return ok;

      case 'deck.load': {
        const deck = d();
        let id = a.track_id;
        if (typeof id !== 'number' && typeof a.path === 'string' && a.path.startsWith('fs:')) {
          const { rels } = await this.fsImport(a.path, true);
          id = [...this.tracks.values()].find((t) => t.path === rels[0])?.id;
        }
        if (typeof id !== 'number') throw err('bad_request', 'track_id required (la version web ne lit pas de chemin disque)');
        const lid = this.nextLoad;
        void this.load(deck, id, typeof a.start_at === 'number' ? a.start_at : null, !!a.play);
        return { load_id: lid };
      }
      case 'deck.unload':
        this.decks[d()] = { loadId: 0, trackId: 0 };
        this.post(29, d());
        return ok;
      case 'deck.play':
        a.on === undefined ? this.post(2, d()) : this.post(1, d(), a.on ? 1 : 0);
        return ok;
      case 'deck.cue':
        this.post(3, d(), a.pressed ? 1 : 0);
        return ok;
      case 'deck.set_cue':
        this.post(4, d(), typeof a.pos === 'number' ? a.pos : -1);
        return ok;
      case 'deck.seek':
        this.post(5, d(), num(a, 'pos', 0, 1e6));
        return ok;
      case 'deck.seek_relative':
        this.post(6, d(), num(a, 'delta', -1e5, 1e5));
        return ok;
      case 'deck.pitch':
        this.post(7, d(), num(a, 'pitch', -0.5, 1));
        return ok;
      case 'deck.pitch_range':
        this.post(8, d(), num(a, 'range', 0.02, 1));
        return ok;
      case 'deck.bend':
        this.post(9, d(), num(a, 'amount', -1, 1));
        return ok;
      case 'deck.keylock':
        this.post(10, d(), a.on ? 1 : 0);
        return ok;
      case 'deck.key_shift':
        this.post(11, d(), num(a, 'semitones', -12, 12));
        return ok;
      case 'deck.jog_touch':
        this.post(12, d(), a.touched ? 1 : 0);
        return ok;
      case 'deck.jog':
        this.post(13, d(), num(a, 'revolutions', -20, 20));
        return ok;
      case 'deck.jog_search':
        this.post(14, d(), num(a, 'revolutions', -50, 50));
        return ok;
      case 'deck.jog_mode':
        this.post(15, d(), a.mode === 'cdj' ? 1 : 0);
        return ok;
      case 'deck.sync':
        this.post(16, d());
        return ok;
      case 'deck.sync_lock':
        this.post(17, d(), a.on ? 1 : 0);
        return ok;
      case 'deck.quantize':
        this.post(18, d(), a.on ? 1 : 0);
        return ok;
      case 'deck.hotcue': {
        const slot = num(a, 'slot', 0, 7);
        const act = ({ press: 0, release: 1, delete: 2, set: 3 } as Record<string, number>)[a.action];
        if (act === undefined) throw err('bad_request', 'invalid action');
        this.post(19, d(), slot, act, typeof a.pos === 'number' ? a.pos : 0);
        return ok;
      }
      case 'deck.hotcue_meta': {
        const t = this.tracks.get(this.decks[d()].trackId);
        const c = t?.hot_cues.find((x) => x.slot === a.slot);
        if (!t || !c) throw err('not_found', 'hot cue not set');
        if (typeof a.color === 'string') c.color = a.color;
        if (typeof a.name === 'string') c.name = a.name.slice(0, 64);
        this.saveTrack(t);
        this.emit('deck.hotcues', { deck: a.deck, track_id: t.id, hot_cues: t.hot_cues });
        return ok;
      }
      case 'deck.loop_in':
        this.post(20, d());
        return ok;
      case 'deck.loop_out':
        this.post(21, d());
        return ok;
      case 'deck.loop_toggle':
        this.post(22, d());
        return ok;
      case 'deck.loop_off':
        this.post(26, d());
        return ok;
      case 'deck.auto_loop':
        this.post(23, d(), num(a, 'beats', 1 / 32, 128));
        return ok;
      case 'deck.loop_scale':
        this.post(24, d(), num(a, 'factor', 0.03, 32));
        return ok;
      case 'deck.loop_set':
        this.post(25, d(), num(a, 'start', 0, 1e6), num(a, 'end', 0, 1e6), a.active === false ? 0 : 1);
        return ok;
      case 'deck.loop_save': {
        const deck = d();
        const s = this.lastStatus?.decks?.[deck];
        const t = this.tracks.get(this.decks[deck].trackId);
        if (!s || !t || !(s.loop_end > s.loop_start)) throw err('no_loop', 'no loop defined');
        t.loops = [...t.loops.filter((l) => l.slot !== (a.slot ?? 0)), { slot: a.slot ?? 0, start: s.loop_start, end: s.loop_end, name: a.name ?? '', color: '' }].sort((x, y) => x.slot - y.slot);
        this.saveTrack(t);
        return { loops: t.loops };
      }
      case 'deck.loop_delete': {
        const t = this.tracks.get(this.decks[d()].trackId);
        if (t) {
          t.loops = t.loops.filter((l) => l.slot !== a.slot);
          this.saveTrack(t);
        }
        return { loops: t?.loops ?? [] };
      }
      case 'deck.slip':
        this.post(80, d(), a.on ? 1 : 0);
        return ok;
      case 'deck.brake':
        this.post(81, d(), typeof a.seconds === 'number' ? a.seconds : 1);
        return ok;
      case 'deck.stem': {
        const idx = ['vocal', 'inst', 'bass', 'drums'].indexOf(a.stem);
        if (idx < 0) throw err('bad_request', 'stem must be vocal, inst, bass or drums');
        this.post(82, d(), idx, a.muted ? 1 : 0);
        return ok;
      }
      case 'engine.record': {
        if (a.on) {
          if (this.recorder) return { recording: true };
          if (!this.recDest || typeof MediaRecorder === 'undefined') throw err('unsupported', 'Enregistrement non pris en charge par ce navigateur');
          const mime = ['audio/webm;codecs=opus', 'audio/webm', 'audio/mp4'].find((m) => MediaRecorder.isTypeSupported?.(m)) ?? '';
          const rec = new MediaRecorder(this.recDest.stream, { mimeType: mime || undefined, audioBitsPerSecond: 256000 });
          this.recChunks = [];
          rec.ondataavailable = (e) => e.data.size && this.recChunks.push(e.data);
          rec.start(1000);
          this.recorder = rec;
          this.recStart = Date.now();
          this.emit('record.state', { recording: true });
          return { recording: true };
        }
        const rec = this.recorder;
        if (!rec) return { recording: false };
        this.recorder = null;
        await new Promise<void>((res) => {
          rec.onstop = () => res();
          rec.stop();
        });
        const type = rec.mimeType || 'audio/webm';
        const blob = new Blob(this.recChunks, { type });
        const name = `NEXUS-DJ-mix-${new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19)}.${type.includes('mp4') ? 'm4a' : 'webm'}`;
        const u = URL.createObjectURL(blob);
        const link = document.createElement('a');
        link.href = u;
        link.download = name;
        link.click();
        setTimeout(() => URL.revokeObjectURL(u), 10000);
        const seconds = (Date.now() - this.recStart) / 1000;
        this.emit('record.state', { recording: false, path: name, seconds });
        return { recording: false, path: name, seconds };
      }
      case 'library.fs_roots':
        return { supported: typeof (window as any).showDirectoryPicker === 'function', roots: this.fsRoots.map((r) => ({ id: r.id, name: r.name, path: `fs:${r.id}` })) };
      case 'library.fs_add_root': {
        const pick = (window as any).showDirectoryPicker;
        if (typeof pick !== 'function') throw err('unsupported', 'Votre navigateur ne permet pas de parcourir les dossiers : utilisez Microsoft Edge ou Google Chrome (ou le bouton « Importer un dossier »).');
        const handle = await pick({ id: 'nexus-music', mode: 'read', startIn: 'music' });
        const id = Math.max(0, ...this.fsRoots.map((r) => r.id)) + 1;
        this.fsRoots.push({ id, name: handle.name, handle });
        await idb.put('kv', this.fsRoots, 'fs_roots');
        return { id, name: handle.name, path: `fs:${id}` };
      }
      case 'library.fs_remove_root':
        this.fsRoots = this.fsRoots.filter((r) => r.id !== a.id);
        await idb.put('kv', this.fsRoots, 'fs_roots');
        return ok;
      case 'deck.beat_jump':
        this.post(27, d(), num(a, 'beats', -512, 512));
        return ok;
      case 'deck.grid': {
        const deck = d();
        const s = this.lastStatus?.decks?.[deck];
        const bpm = typeof a.bpm === 'number' ? a.bpm : (s?.bpm ?? 0);
        const fb = typeof a.first_beat === 'number' ? a.first_beat : (s?.first_beat ?? 0);
        this.post(28, deck, bpm, fb);
        const t = this.tracks.get(this.decks[deck].trackId);
        if (t?.analysisRec) {
          if (typeof a.bpm === 'number') t.analysisRec.bpm_corrected = a.bpm;
          if (typeof a.first_beat === 'number') t.analysisRec.grid_corrected = a.first_beat;
          this.refreshEffective(t);
        }
        return ok;
      }

      case 'mixer.set': {
        const p = a.param as string;
        const ch = a.ch ?? 0;
        if (!['crossfader', 'xf_curve', 'master', 'cue_mix', 'headphone', 'split_cue', 'limiter'].includes(p) && ch !== 0 && ch !== 1) throw err('bad_request', 'ch required (0 or 1)');
        const v = a.value;
        const n = (lo: number, hi: number) => num(a, 'value', lo, hi);
        switch (p) {
          case 'gain':
            this.post(40, ch, n(0, 4));
            break;
          case 'eq_low':
            this.post(41, ch, n(0, 2), 0);
            break;
          case 'eq_mid':
            this.post(41, ch, n(0, 2), 1);
            break;
          case 'eq_high':
            this.post(41, ch, n(0, 2), 2);
            break;
          case 'filter':
            this.post(42, ch, n(-1, 1));
            break;
          case 'filter_res':
            this.post(43, ch, n(0, 1));
            break;
          case 'volume':
            this.post(44, ch, n(0, 1));
            break;
          case 'pfl':
            this.post(45, ch, v ? 1 : 0);
            break;
          case 'xf_assign':
            this.post(46, ch, v === 'a' || v === 'A' ? 0 : v === 'b' || v === 'B' ? 2 : 1);
            break;
          case 'crossfader':
            this.post(47, 0, n(0, 1));
            break;
          case 'xf_curve':
            this.post(48, 0, v === 'smooth' ? 0 : v === 'sharp' ? 1 : 2, a.custom ?? 0.5, a.reverse ? 1 : 0);
            break;
          case 'master':
            this.post(49, 0, n(0, 1));
            break;
          case 'cue_mix':
            this.post(50, 0, n(0, 1));
            break;
          case 'headphone':
            this.post(51, 0, n(0, 1));
            break;
          case 'split_cue':
            this.post(52, 0, v ? 1 : 0);
            break;
          case 'limiter':
            this.post(53, 0, v ? 1 : 0);
            break;
          default:
            throw err('bad_request', `unknown mixer param ${p}`);
        }
        return ok;
      }
      case 'fx.set': {
        const unit = a.unit;
        const slot = a.slot;
        if (![0, 1].includes(unit) || ![0, 1, 2].includes(slot)) throw err('bad_request', 'unit/slot out of range');
        const st = this.fx[unit][slot];
        if (typeof a.kind === 'string' && FX.includes(a.kind)) st.kind = a.kind;
        if (typeof a.on === 'boolean') st.on = a.on;
        for (const k of ['wet', 'p1', 'p2'] as const) if (typeof a[k] === 'number') st[k] = Math.min(1, Math.max(0, a[k]));
        if (typeof a.beats === 'number') st.beats = a.beats;
        if (typeof a.bpm_sync === 'boolean') st.bpm_sync = a.bpm_sync;
        this.post(60, unit, slot, FX.indexOf(st.kind));
        this.node?.port.postMessage({ t: 'fx', unit, slot, wet: st.wet, p1: st.p1, p2: st.p2, beats: st.beats, sync: st.bpm_sync });
        this.post(61, unit, slot, st.on ? 1 : 0);
        return { unit, slot, ...st };
      }
      case 'fx.list':
        return FX.slice(1);

      // ---------------------------------------------------------------- library
      case 'library.query':
        return this.query(a as TrackQuery);
      case 'library.track': {
        const t = this.tracks.get(a.id);
        if (!t) throw err('not_found', 'track not found');
        return { track: this.row(t), analysis: t.analysisRec, hot_cues: t.hot_cues, loops: t.loops };
      }
      case 'library.stats':
        return this.stats();
      case 'library.distinct': {
        const f = a.field === 'artist' ? 'artist' : a.field === 'genre' ? 'genre' : 'album';
        return [...new Set([...this.tracks.values()].map((t) => (t as any)[f] as string).filter(Boolean))].sort((x, y) => x.localeCompare(y, 'fr'));
      }
      case 'library.import':
      case 'library.add_folder': {
        const toks: string[] = cmd === 'library.import' ? (a.paths ?? []) : [a.path];
        if (toks.length && toks.every((t) => typeof t === 'string' && t.startsWith('fs:'))) {
          const total = { scanned: 0, added: 0, updated: 0, unchanged: 0, relinked: 0, failed: 0, cancelled: false, added_ids: [] as number[], copied: 0 };
          for (const t of toks) {
            const { rep } = await this.fsImport(t, a.analyze !== false);
            for (const k of ['scanned', 'added', 'unchanged', 'failed'] as const) total[k] += rep[k];
            total.added_ids.push(...rep.added_ids);
          }
          total.copied = total.added;
          return total;
        }
        const files: File[] = [];
        let folder = '';
        for (const tk of toks) {
          const f = this.tokens.get(tk);
          if (!f) throw err('bad_request', 'La version web importe des fichiers choisis avec le sélecteur du navigateur.');
          files.push(...f);
          if (tk.startsWith('dir:')) folder = tk.slice(4).replace(/#\d+$/, '');
        }
        const rep = await this.importFiles(files, folder);
        if (a.analyze !== false) this.enqueueAnalysis(rep.added_ids);
        return rep;
      }
      case 'library.load_demo': {
        const names = ['Nexus Demo - Electric Drive.mp3', 'Nexus Demo - Violet Horizon.mp3'];
        const files: File[] = [];
        for (const n of names) {
          const r = await fetch(this.url(`demo/${encodeURIComponent(n)}`));
          if (r.ok) files.push(new File([await r.blob()], n, { type: 'audio/mpeg' }));
        }
        const rep = await this.importFiles(files, 'Démo');
        this.enqueueAnalysis(rep.added_ids);
        return rep;
      }
      case 'library.refresh':
        return { scanned: 0, added: 0, updated: 0, unchanged: this.tracks.size, relinked: 0, failed: 0, cancelled: false, added_ids: [] };
      case 'library.folders':
        return (this.settings['web.folders'] as string[]) ?? [];
      case 'library.remove_folder':
        this.settings['web.folders'] = ((this.settings['web.folders'] as string[]) ?? []).filter((f) => f !== a.path);
        this.saveKv('settings');
        return ok;
      case 'library.analyze': {
        const ids: number[] = Array.isArray(a.ids) ? a.ids : [...this.tracks.values()].filter((t) => !t.analyzed).map((t) => t.id);
        const list = a.force ? ids : ids.filter((i) => !this.tracks.get(i)?.analyzed);
        const queued = list.length;
        const pending = this.enqueueAnalysis(list);
        return { queued, pending };
      }
      case 'library.analysis_status':
        return { pending: this.analysisQueue.length };
      case 'library.favorite':
        for (const id of a.ids ?? []) {
          const t = this.tracks.get(id);
          if (t) {
            t.favorite = !!a.on;
            this.saveTrack(t);
          }
        }
        return ok;
      case 'library.rating': {
        const t = this.tracks.get(a.id);
        if (t) {
          t.rating = Math.max(0, Math.min(5, a.rating | 0));
          this.saveTrack(t);
        }
        return ok;
      }
      case 'library.set_bpm': {
        const t = this.tracks.get(a.id);
        if (!t) throw err('not_found', 'track not found');
        if (a.bpm != null && !(a.bpm >= 20 && a.bpm <= 400)) throw err('error', 'BPM out of range');
        t.analysisRec ??= { version: 0, bpm_detected: null, bpm_corrected: null, bpm_confidence: null, first_beat: 0, grid_corrected: null, key_detected: '', key_corrected: null, key_confidence: null, loudness_db: null, peak: null, transients: [], analyzed_at: now() };
        t.analysisRec.bpm_corrected = a.bpm ?? null;
        this.refreshEffective(t);
        this.decks.forEach((dk, i) => dk.trackId === t.id && t.bpm && this.post(28, i, t.bpm, t.analysisRec?.grid_corrected ?? t.analysisRec?.first_beat ?? 0));
        return { track: this.row(t), analysis: t.analysisRec };
      }
      case 'library.set_key': {
        const t = this.tracks.get(a.id);
        if (!t) throw err('not_found', 'track not found');
        let cam: string | null = null;
        if (a.key) {
          cam = parseKey(a.key);
          if (!cam) throw err('error', `unknown key: ${a.key}`);
        }
        t.analysisRec ??= { version: 0, bpm_detected: null, bpm_corrected: null, bpm_confidence: null, first_beat: 0, grid_corrected: null, key_detected: '', key_corrected: null, key_confidence: null, loudness_db: null, peak: null, transients: [], analyzed_at: now() };
        t.analysisRec.key_corrected = cam;
        this.refreshEffective(t);
        return { track: this.row(t), analysis: t.analysisRec };
      }
      case 'library.update': {
        const t = this.tracks.get(a.id);
        if (!t) throw err('not_found', 'track not found');
        for (const k of ['title', 'artist', 'album', 'genre', 'comment'] as const) if (typeof a[k] === 'string') (t as any)[k] = a[k];
        this.saveTrack(t);
        return { track: this.row(t) };
      }
      case 'library.remove': {
        let removed = 0;
        for (const id of a.ids ?? []) {
          if (this.tracks.delete(id)) {
            removed++;
            void idb.del('tracks', id);
            void idb.del('files', id);
          }
        }
        for (const p of this.playlists) p.entries = p.entries.filter((e) => this.tracks.has(e.track_id));
        this.history = this.history.filter((h) => this.tracks.has(h.track_id));
        this.saveKv('playlists');
        this.saveKv('history');
        return { removed };
      }
      case 'library.copy_to_app':
        // Web edition: imported audio is always stored inside the browser.
        return { copied: (a.ids ?? []).length, errors: [] };
      case 'library.music_dir':
        return 'stockage du navigateur';
      case 'library.check_missing':
        return { missing: 0, restored: 0 };
      case 'library.relocate':
        return { relocated: 0 };
      case 'library.clear_cache':
        return { freed_bytes: 0 };
      case 'library.history_clear':
        this.history = [];
        this.saveKv('history');
        return ok;
      case 'library.browse': {
        if (typeof a.path === 'string' && a.path.startsWith('fs:')) {
          const { handle, root, parts } = await this.fsResolve(a.path);
          const dirs: { name: string; path: string }[] = [];
          const files: { name: string; path: string; size: number }[] = [];
          for await (const [name, h] of handle.entries()) {
            if (name.startsWith('.')) continue;
            const p = `${a.path.replace(/\/$/, '')}/${name}`;
            if (h.kind === 'directory') dirs.push({ name, path: p });
            else if (AUDIO_EXT.includes((name.split('.').pop() ?? '').toLowerCase())) files.push({ name, path: p, size: (await h.getFile()).size });
          }
          const by = (x: { name: string }, y: { name: string }) => x.name.localeCompare(y.name, 'fr', { numeric: true });
          dirs.sort(by);
          files.sort(by);
          const parent = parts.length ? `fs:${root.id}${parts.length > 1 ? '/' + parts.slice(0, -1).join('/') : ''}` : null;
          return { path: a.path, display: `${root.name}${parts.length ? '/' + parts.join('/') : ''}`, parent, dirs, files };
        }
        throw err('unsupported', 'Ajoutez d’abord un dossier de l’ordinateur (bouton « + » de la section Ordinateur).');
      }
      case 'library.backup': {
        const data = {
          format: 'nexus-dj-web-backup',
          version: 1,
          created: new Date().toISOString(),
          tracks: [...this.tracks.values()],
          playlists: this.playlists,
          history: this.history,
          settings: this.settings,
          seq: this.seq,
        };
        const blob = new Blob([JSON.stringify(data)], { type: 'application/json' });
        const u = URL.createObjectURL(blob);
        const link = document.createElement('a');
        link.href = u;
        link.download = `nexus-dj-web-${new Date().toISOString().slice(0, 10)}.json`;
        link.click();
        setTimeout(() => URL.revokeObjectURL(u), 5000);
        return { path: link.download };
      }
      case 'library.restore': {
        const f = this.tokens.get(a.path)?.[0];
        if (!f) throw err('bad_request', 'fichier de sauvegarde requis');
        const data = JSON.parse(await f.text());
        if (data?.format !== 'nexus-dj-web-backup') throw err('error', 'Ce fichier n’est pas une sauvegarde NEXUS DJ (version web).');
        for (const t of data.tracks as WTrack[]) {
          if (this.tracks.has(t.id)) {
            this.tracks.set(t.id, t);
            this.saveTrack(t);
          }
        }
        this.playlists = data.playlists ?? [];
        this.history = data.history ?? [];
        this.settings = { ...this.settings, ...(data.settings ?? {}) };
        this.seq = { ...this.seq, ...(data.seq ?? {}) };
        (['playlists', 'history', 'settings', 'seq'] as const).forEach((k) => this.saveKv(k));
        this.emit('library.changed', { reason: 'restore' });
        return this.stats();
      }

      // ---------------------------------------------------------------- playlists
      case 'playlist.list': {
        const out: Playlist[] = this.playlists.map((p, i) => ({
          id: p.id,
          name: p.name,
          parent_id: null,
          position: i,
          track_count: p.entries.length,
          duration: p.entries.reduce((s, e) => s + (this.tracks.get(e.track_id)?.duration ?? 0), 0),
        }));
        return out;
      }
      case 'playlist.create': {
        const name = String(a.name ?? '').trim();
        if (!name || name.length > 120) throw err('error', 'invalid playlist name');
        const id = this.seq.playlist++;
        this.playlists.push({ id, name, created_at: now(), entries: [] });
        this.saveKv('playlists');
        this.saveKv('seq');
        return { id };
      }
      case 'playlist.rename': {
        const p = this.playlists.find((x) => x.id === a.id);
        const name = String(a.name ?? '').trim();
        if (!p) throw err('error', 'playlist not found');
        if (!name) throw err('error', 'invalid playlist name');
        p.name = name;
        this.saveKv('playlists');
        return ok;
      }
      case 'playlist.delete':
        this.playlists = this.playlists.filter((x) => x.id !== a.id);
        this.saveKv('playlists');
        return ok;
      case 'playlist.add': {
        const p = this.playlists.find((x) => x.id === a.id);
        if (!p) throw err('error', 'playlist not found');
        let added = 0;
        for (const tid of a.track_ids ?? []) {
          if (this.tracks.has(tid)) {
            p.entries.push({ entry_id: this.seq.entry++, track_id: tid });
            added++;
          }
        }
        this.saveKv('playlists');
        this.saveKv('seq');
        return { added };
      }
      case 'playlist.remove': {
        const p = this.playlists.find((x) => x.id === a.id);
        if (p) p.entries = p.entries.filter((e) => !(a.entry_ids ?? []).includes(e.entry_id));
        this.saveKv('playlists');
        return ok;
      }
      case 'playlist.reorder': {
        const p = this.playlists.find((x) => x.id === a.id);
        if (p) {
          const order: number[] = a.entry_ids ?? [];
          p.entries.sort((x, y) => order.indexOf(x.entry_id) - order.indexOf(y.entry_id));
        }
        this.saveKv('playlists');
        return ok;
      }

      // ---------------------------------------------------------------- misc
      case 'volumes.list':
        return [];
      case 'volumes.eject':
      case 'volumes.tag':
        throw err('unsupported', 'Gestion des clés USB disponible uniquement dans l’application desktop.');
      case 'settings.get_all':
        return { ...this.settings };
      case 'settings.set':
        if (typeof a.key !== 'string' || !a.key) throw err('bad_request', 'key required');
        this.settings[a.key] = a.value;
        this.saveKv('settings');
        return ok;
      case 'midi.devices': {
        const ports = this.midi?.ports() ?? [];
        return { available: ports, connected: ports, enabled: !!this.midi?.supported, profile: this.midi?.profileName ?? '' };
      }
      case 'midi.actions':
        return ACTIONS;
      case 'midi.get_mapping':
        return this.midi?.mapping ?? [];
      case 'midi.set_mapping': {
        const m = Array.isArray(a.mapping) ? (a.mapping as MapEntry[]) : [];
        this.midi?.setMapping(m);
        this.settings['midi.mapping'] = m;
        this.saveKv('settings');
        return { entries: m.length };
      }
      case 'midi.monitor':
        if (this.midi) this.midi.monitor = !!a.on;
        return ok;
      case 'midi.use_builtin': {
        const r = this.midi?.useBuiltin() ?? { name: '', entries: 0 };
        this.settings['midi.mapping'] = [];
        this.saveKv('settings');
        return r;
      }
      case 'midi.profile_name':
        return this.midi?.profileName ?? '';
      case 'midi.test_lights':
        return { outputs: this.midi?.testLights() ?? [] };
      case 'midi.options':
        return this.midi?.setOptions(a) ?? {};
      case 'midi.builtin':
        return BUILTIN;
      case 'midi.profiles':
        return (this.settings['midi.profiles'] as unknown[]) ?? [];
      case 'midi.learn':
        if (this.midi) this.midi.learn = !!a.on;
        return ok;
      case 'midi.save_profile': {
        const list = ((this.settings['midi.profiles'] as any[]) ?? []).filter((p) => p.name !== a.name);
        const id = Date.now();
        list.push({ id, name: String(a.name ?? 'Profil').slice(0, 120), device_match: String(a.device_match ?? ''), mapping: a.mapping ?? [] });
        this.settings['midi.profiles'] = list;
        this.saveKv('settings');
        return { id };
      }
      case 'midi.delete_profile':
        this.settings['midi.profiles'] = ((this.settings['midi.profiles'] as any[]) ?? []).filter((p) => p.id !== a.id);
        this.saveKv('settings');
        return ok;
      case 'midi.inject':
        if (!Array.isArray(a.bytes)) throw err('bad_request', 'bytes required');
        this.midi?.handle(a.bytes as number[]);
        return ok;
      default:
        throw err('unknown_command', `unknown command: ${cmd}`);
    }
  }

  async info() {
    return { ready: this.readyInfo, testMode: false, platform: 'web', version: '1.0.0-web' };
  }
  onEvent(h: (n: string, d: any) => void) {
    this.handlers.add(h);
    return () => this.handlers.delete(h);
  }
  onEngineState(h: (s: string, i: string) => void) {
    this.stateHandlers.add(h);
    return () => this.stateHandlers.delete(h);
  }
  onFullscreen(h: (on: boolean) => void) {
    this.fsHandlers.add(h);
    document.addEventListener('fullscreenchange', () => h(!!document.fullscreenElement));
    return () => this.fsHandlers.delete(h);
  }
  private token(prefix: string, files: File[]) {
    const t = `${prefix}#${this.tokens.size + 1}`;
    this.tokens.set(t, files);
    return t;
  }
  /** Files / whole folders dropped from the OS (recursive). Returns an import token. */
  async tokenForDrop(dt: DataTransfer): Promise<string | null> {
    const entries = Array.from(dt.items ?? [])
      .map((i) => (i as any).webkitGetAsEntry?.())
      .filter(Boolean);
    const files: File[] = [];
    const walk = async (entry: any): Promise<void> => {
      if (entry.isFile) {
        files.push(await new Promise<File>((res, rej) => entry.file(res, rej)));
      } else if (entry.isDirectory) {
        const reader = entry.createReader();
        for (;;) {
          const batch: any[] = await new Promise((res, rej) => reader.readEntries(res, rej));
          if (!batch.length) break;
          for (const e of batch) await walk(e);
        }
      }
    };
    if (entries.length) for (const e of entries) await walk(e);
    else files.push(...Array.from(dt.files ?? []));
    if (!files.length) return null;
    const dir = entries.find((e: any) => e.isDirectory)?.name;
    return this.token(dir ? `dir:${dir}` : 'files', files);
  }

  async openFolder() {
    const files = await pickFiles({ directory: 'webkitdirectory' in HTMLInputElement.prototype && !/iPhone|iPad|Android/i.test(navigator.userAgent) });
    if (!files.length) return null;
    const root = ((files[0] as any).webkitRelativePath || '').split('/')[0] || 'Import';
    return this.token(`dir:${root}`, files);
  }
  async openFiles() {
    const files = await pickFiles({ accept: 'audio/*,.mp3,.wav,.flac,.aif,.aiff,.m4a,.aac,.ogg' });
    return files.length ? [this.token('files', files)] : [];
  }
  async saveBackup() {
    return 'download';
  }
  async openBackup() {
    const files = await pickFiles({ accept: 'application/json,.json' });
    return files.length ? this.token('backup', files) : null;
  }
  async confirm(message: string, detail?: string) {
    return window.confirm(detail ? `${message}\n\n${detail}` : message);
  }
  async toggleFullscreen() {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await document.documentElement.requestFullscreen?.().catch(() => {});
    return !!document.fullscreenElement;
  }
  async showItem() {}
  async paths() {
    return { userData: '', data: '', music: '', home: '' };
  }
  async openLogs() {}
}
