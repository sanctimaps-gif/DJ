import { create } from 'zustand';
import { call } from '../lib/engine';
import type { Playlist, SortSpec, Source, TrackQuery, TrackRow, VolumeInfo } from '../lib/types';

export type View = 'tracks' | 'explorer';

interface Filters {
  bpmMin: number | null;
  bpmMax: number | null;
  camelot: string[];
  artist: string;
  genre: string;
  availableOnly: boolean;
}

interface ExplorerState {
  path: string;
  display?: string;
  parent: string | null;
  dirs: { name: string; path: string }[];
  files: { name: string; path: string; size: number }[];
  error: string | null;
}

interface LibraryState {
  source: Source;
  view: View;
  search: string;
  sort: SortSpec[];
  filters: Filters;
  harmonicLabel: string;
  rows: TrackRow[];
  total: number;
  loading: boolean;
  selected: number[];
  lastClicked: number | null;
  playlists: Playlist[];
  volumes: VolumeInfo[];
  folders: string[];
  artists: string[];
  genres: string[];
  explorer: ExplorerState;
  scanProgress: { done: number; total: number } | null;
  setSource(s: Source): void;
  setSearch(q: string): void;
  toggleSort(column: string, additive: boolean): void;
  setFilters(f: Partial<Filters>, harmonicLabel?: string): void;
  refresh(): Promise<void>;
  loadPlaylists(): Promise<void>;
  loadFolders(): Promise<void>;
  loadDistinct(): Promise<void>;
  select(ids: number[], last?: number | null): void;
  browse(path: string): Promise<void>;
  setVolumes(v: VolumeInfo[]): void;
}

let reqSeq = 0;

export const useLibrary = create<LibraryState>((set, get) => ({
  source: { type: 'collection' },
  view: 'tracks',
  search: '',
  sort: [],
  filters: { bpmMin: null, bpmMax: null, camelot: [], artist: '', genre: '', availableOnly: false },
  harmonicLabel: '',
  rows: [],
  total: 0,
  loading: false,
  selected: [],
  lastClicked: null,
  playlists: [],
  volumes: [],
  folders: [],
  artists: [],
  genres: [],
  explorer: { path: '', parent: null, dirs: [], files: [], error: null },
  scanProgress: null,
  setSource(s) {
    set({ source: s, view: 'tracks', selected: [] });
    void get().refresh();
  },
  setSearch(q) {
    set({ search: q });
    void get().refresh();
  },
  toggleSort(column, additive) {
    const cur = get().sort;
    const idx = cur.findIndex((s) => s.column === column);
    let next: SortSpec[];
    if (additive) {
      next = cur.slice();
      if (idx >= 0) next[idx] = { column, desc: !cur[idx].desc };
      else next.push({ column, desc: false });
    } else if (idx === 0 && cur.length === 1) {
      next = cur[0].desc ? [] : [{ column, desc: true }];
    } else {
      next = [{ column, desc: false }];
    }
    set({ sort: next });
    void get().refresh();
  },
  setFilters(f, harmonicLabel) {
    set({ filters: { ...get().filters, ...f }, ...(harmonicLabel !== undefined ? { harmonicLabel } : {}) });
    void get().refresh();
  },
  async refresh() {
    const s = get();
    const q: TrackQuery = {
      source: s.source,
      search: s.search,
      bpm_min: s.filters.bpmMin,
      bpm_max: s.filters.bpmMax,
      camelot: s.filters.camelot,
      artist: s.filters.artist || null,
      genre: s.filters.genre || null,
      available_only: s.filters.availableOnly,
      sort: s.sort,
      limit: 20000,
    };
    const seq = ++reqSeq;
    set({ loading: true });
    try {
      const page = await call<{ total: number; rows: TrackRow[] }>('library.query', q as unknown as Record<string, unknown>);
      if (seq === reqSeq) set({ rows: page.rows, total: page.total, loading: false });
    } catch {
      if (seq === reqSeq) set({ loading: false });
    }
  },
  async loadPlaylists() {
    try {
      set({ playlists: await call<Playlist[]>('playlist.list') });
    } catch {
      /* engine down */
    }
  },
  async loadFolders() {
    try {
      set({ folders: await call<string[]>('library.folders') });
    } catch {
      /* ignore */
    }
  },
  async loadDistinct() {
    try {
      const [artists, genres] = await Promise.all([call<string[]>('library.distinct', { field: 'artist' }), call<string[]>('library.distinct', { field: 'genre' })]);
      set({ artists, genres });
    } catch {
      /* ignore */
    }
  },
  select(ids, last = null) {
    set({ selected: ids, lastClicked: last });
  },
  async browse(path) {
    set({ view: 'explorer' });
    try {
      const r = await call<any>('library.browse', { path });
      set({ explorer: { path: r.path, display: r.display ?? r.path, parent: r.parent ?? null, dirs: r.dirs, files: r.files, error: null } });
    } catch (e: any) {
      set({ explorer: { ...get().explorer, path, error: e?.message ?? String(e) } });
    }
  },
  setVolumes(v) {
    set({ volumes: v });
  },
}));
