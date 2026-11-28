// Music library: sources sidebar (collection, favorites, history, recent,
// missing, playlists, folders/explorer, USB volumes), search, filters,
// harmonic suggestions, virtualized multi-sort track table, context menu.
import { memo, useEffect, useMemo, useRef, useState } from 'react';
import { artUrl, bridge, call, fire, isWeb } from '../lib/engine';
import { fmtBpm, fmtBytes, fmtTime } from '../lib/format';
import { camelotColor, compatibility, compatibleKeys } from '../lib/harmonic';
import { useT } from '../lib/i18n';
import type { Source, TrackRow } from '../lib/types';
import { importFiles, importFolder, importPath, loadDemo, loadPath, loadTrack } from '../store/actions';
import { useEngine } from '../store/engine';
import { useLibrary } from '../store/library';
import { useUi } from '../store/ui';
import { useShallow } from 'zustand/react/shallow';

const ROW_H = 26;

interface Col {
  id: string;
  label: string;
  width: number;
  sort?: string;
  render(t: TrackRow, i: number): React.ReactNode;
}

function sameSource(a: Source, b: Source) {
  return JSON.stringify(a) === JSON.stringify(b);
}

function SideItem({ active, onClick, children, right, onContext, testId, onDrop }: { active?: boolean; onClick(): void; children: React.ReactNode; right?: React.ReactNode; onContext?(e: React.MouseEvent): void; testId?: string; onDrop?(ids: number[]): void }) {
  const [over, setOver] = useState(false);
  return (
    <div
      className={`group flex h-7 cursor-pointer items-center gap-2 rounded-md px-2 text-[12px] ${active ? 'bg-electric/20 text-white' : over ? 'bg-ink-600' : 'text-ink-200 hover:bg-ink-700'}`}
      onClick={onClick}
      onContextMenu={onContext}
      data-testid={testId}
      onDragOver={(e) => {
        if (onDrop && e.dataTransfer.types.includes('application/x-nexus-track')) {
          e.preventDefault();
          setOver(true);
        }
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        setOver(false);
        const raw = e.dataTransfer.getData('application/x-nexus-tracks');
        if (onDrop && raw) onDrop(JSON.parse(raw));
      }}
    >
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {right}
    </div>
  );
}

/** Web edition: folders of the computer (File System Access API — Edge / Chrome). */
function ComputerFolders() {
  const [roots, setRoots] = useState<{ id: number; name: string; path: string }[]>([]);
  const [supported, setSupported] = useState(true);
  const { browse, view, explorer } = useLibrary();
  const toast = useUi((s) => s.toast);
  const load = () => call<any>('library.fs_roots').then((r) => { setRoots(r.roots); setSupported(r.supported); }).catch(() => {});
  useEffect(() => {
    void load();
  }, []);
  const add = async () => {
    try {
      const r = await call<any>('library.fs_add_root');
      await load();
      void browse(r.path);
    } catch (e: any) {
      if (e?.name !== 'AbortError' && !String(e?.message).includes('abort')) toast('warning', e?.message ?? String(e), 8000);
    }
  };
  return (
    <>
      <div className="mt-2 flex items-center justify-between px-2">
        <span className="label">Ordinateur</span>
        <button className="btn btn-ghost !h-5 !px-1" onClick={add} title="Ajouter un dossier de l’ordinateur (Musique, Bureau, clé USB…)" data-testid="fs-add">＋</button>
      </div>
      {roots.map((r) => (
        <SideItem
          key={r.id}
          active={view === 'explorer' && (explorer.path === r.path || explorer.path.startsWith(r.path + '/'))}
          onClick={() => browse(r.path)}
          testId={`fs-root-${r.name}`}
          right={<button className="hidden text-ink-300 hover:text-danger group-hover:block" title="Retirer de la liste (les fichiers ne sont pas touchés)" onClick={async (e) => { e.stopPropagation(); await call('library.fs_remove_root', { id: r.id }); void load(); }}>✕</button>}
        >
          🖥 {r.name}
        </SideItem>
      ))}
      {roots.length === 0 && (
        <button className="mx-2 rounded-md border border-dashed border-ink-500 px-2 py-1 text-left text-[11px] text-ink-300 hover:border-turq hover:text-white" onClick={add} data-testid="fs-add-big">
          {supported ? '＋ Parcourir les dossiers de l’ordinateur (Musique, clé USB…)' : 'Parcourir les dossiers : disponible dans Edge / Chrome. Sinon : « Importer un dossier ».'}
        </button>
      )}
    </>
  );
}

const Sidebar = memo(function Sidebar() {
  const t = useT();
  const { source, setSource, playlists, volumes, folders, loadPlaylists, browse, view, explorer } = useLibrary();
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState('');
  const [renaming, setRenaming] = useState<number | null>(null);
  const toast = useUi((s) => s.toast);

  const create = async () => {
    if (!name.trim()) return setCreating(false);
    try {
      const r = await call<{ id: number }>('playlist.create', { name: name.trim() });
      await loadPlaylists();
      setSource({ type: 'playlist', id: r.id });
    } catch (e: any) {
      toast('error', e?.message ?? String(e));
    }
    setName('');
    setCreating(false);
  };
  const rename = async (id: number) => {
    try {
      await call('playlist.rename', { id, name: name.trim() });
      await loadPlaylists();
    } catch (e: any) {
      toast('error', e?.message ?? String(e));
    }
    setRenaming(null);
    setName('');
  };
  const del = async (id: number, n: string) => {
    if (!(await bridge.confirm(`Supprimer la playlist « ${n} » ?`, 'Les morceaux restent dans la bibliothèque.'))) return;
    await call('playlist.delete', { id });
    await loadPlaylists();
    if (source.type === 'playlist' && source.id === id) setSource({ type: 'collection' });
  };
  const eject = async (mount: string, label: string) => {
    try {
      await call('volumes.eject', { mount });
      toast('success', `« ${label} » peut être retiré en toute sécurité.`);
    } catch (e: any) {
      toast('error', `Éjection impossible : ${e?.message ?? e}`);
    }
  };
  const addToPlaylist = async (id: number, ids: number[]) => {
    await call('playlist.add', { id, track_ids: ids });
    toast('success', `${ids.length} morceau(x) ajouté(s).`);
    void loadPlaylists();
    if (source.type === 'playlist' && source.id === id) void useLibrary.getState().refresh();
  };

  const tv = view === 'tracks';
  return (
    <div className="scroll-thin flex w-[220px] shrink-0 flex-col gap-0.5 overflow-y-auto border-r border-ink-600 p-1.5" data-testid="library-sidebar">
      <span className="label px-2 pt-1">{t('library')}</span>
      <SideItem active={tv && source.type === 'collection'} onClick={() => setSource({ type: 'collection' })} testId="src-collection">◉ {t('collection')}</SideItem>
      <SideItem active={tv && source.type === 'favorites'} onClick={() => setSource({ type: 'favorites' })} testId="src-favorites">★ {t('favorites')}</SideItem>
      <SideItem active={tv && source.type === 'history'} onClick={() => setSource({ type: 'history' })} testId="src-history">⟲ {t('history')}</SideItem>
      <SideItem active={tv && source.type === 'recent'} onClick={() => setSource({ type: 'recent' })}>◷ {t('recent')}</SideItem>
      <SideItem active={tv && source.type === 'missing'} onClick={() => setSource({ type: 'missing' })}>⚠ {t('missing')}</SideItem>

      <div className="mt-2 flex items-center justify-between px-2">
        <span className="label">{t('playlists')}</span>
        <button className="btn btn-ghost !h-5 !px-1" onClick={() => setCreating(true)} title={t('newPlaylist')} data-testid="playlist-new">＋</button>
      </div>
      {creating && (
        <input className="input mx-1" autoFocus placeholder={t('newPlaylist')} value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && create()} onBlur={create} data-testid="playlist-name" />
      )}
      {playlists.map((p) =>
        renaming === p.id ? (
          <input key={p.id} className="input mx-1" autoFocus value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && rename(p.id)} onBlur={() => rename(p.id)} />
        ) : (
          <SideItem
            key={p.id}
            active={tv && source.type === 'playlist' && source.id === p.id}
            onClick={() => setSource({ type: 'playlist', id: p.id })}
            onDrop={(ids) => addToPlaylist(p.id, ids)}
            testId={`playlist-${p.name}`}
            right={
              <span className="hidden gap-0.5 group-hover:flex">
                <button className="text-ink-300 hover:text-white" title="Renommer" onClick={(e) => { e.stopPropagation(); setRenaming(p.id); setName(p.name); }}>✎</button>
                <button className="text-ink-300 hover:text-danger" title="Supprimer" onClick={(e) => { e.stopPropagation(); void del(p.id, p.name); }}>✕</button>
              </span>
            }
          >
            ♫ {p.name} <span className="text-ink-400">({p.track_count})</span>
          </SideItem>
        ),
      )}

      <div className="mt-2 flex items-center justify-between px-2">
        <span className="label">{t('folders')}</span>
        <button className="btn btn-ghost !h-5 !px-1" onClick={importFolder} title={t('importFolder')}>＋</button>
      </div>
      {folders.map((f) => (
        <SideItem key={f} active={tv && sameSource(source, { type: 'folder', path: f })} onClick={() => setSource({ type: 'folder', path: f })} right={<button className="hidden text-ink-300 group-hover:block" title="Explorer" onClick={(e) => { e.stopPropagation(); void browse(f); }}>⌕</button>}>
          🗀 {f.split(/[\\/]/).filter(Boolean).pop() ?? f}
        </SideItem>
      ))}
      {isWeb && <ComputerFolders />}
      {!isWeb && <SideItem active={view === 'explorer'} onClick={async () => browse(explorer.path || (await bridge.paths())?.music || '/')} testId="src-explorer">⌕ {t('explorer')}</SideItem>}

      {isWeb && <span className="label mt-2 px-2 normal-case !tracking-normal text-ink-400">Les morceaux importés sont copiés dans l’application (stockage du navigateur, rien n’est envoyé en ligne) : ils restent disponibles quand vous retirez la clé USB.</span>}
      {!isWeb && <>
      <span className="label mt-2 px-2">{t('usb')}</span>
      {volumes.filter((v) => v.removable).length === 0 && <span className="px-2 text-[11px] text-ink-400">Aucun support amovible détecté</span>}
      {volumes
        .filter((v) => v.removable)
        .map((v) => {
          const used = v.total_bytes > 0 ? 1 - v.available_bytes / v.total_bytes : 0;
          return (
            <div key={v.key} className={`rounded-md px-2 py-1 ${tv && sameSource(source, { type: 'volume', key: v.key }) ? 'bg-electric/20' : 'hover:bg-ink-700'}`} data-testid={`volume-${v.label}`}>
              <div className="flex cursor-pointer items-center gap-1 text-[12px]" onClick={() => setSource({ type: 'volume', key: v.key })}>
                <span className="min-w-0 flex-1 truncate">⏏ {v.label}</span>
                <button className="text-ink-300 hover:text-white" title="Parcourir" onClick={(e) => { e.stopPropagation(); void browse(v.mount_point); }}>⌕</button>
                <button className="text-ink-300 hover:text-white" title="Importer toute la clé" onClick={(e) => { e.stopPropagation(); void importPath(v.mount_point); }}>⇩</button>
                <button className="text-ink-300 hover:text-warn" title={t('eject')} onClick={(e) => { e.stopPropagation(); void eject(v.mount_point, v.label); }}>⏏</button>
              </div>
              <div className="mt-1 h-1 rounded bg-ink-600"><div className="h-1 rounded bg-turq" style={{ width: `${used * 100}%` }} /></div>
              <div className="mt-0.5 text-[10px] text-ink-400">{fmtBytes(v.available_bytes)} libres / {fmtBytes(v.total_bytes)}</div>
            </div>
          );
        })}
      {volumes.filter((v) => !v.removable).length > 0 && (
        <details className="px-2 text-[11px] text-ink-300">
          <summary className="cursor-pointer">Disques internes</summary>
          {volumes.filter((v) => !v.removable).map((v) => (
            <div key={v.key} className="flex cursor-pointer justify-between py-0.5 hover:text-white" onClick={() => browse(v.mount_point)}>
              <span className="truncate">{v.label}</span>
              <span className="text-ink-400">{fmtBytes(v.available_bytes)}</span>
            </div>
          ))}
        </details>
      )}
      </>}
    </div>
  );
});

function FilterBar() {
  const t = useT();
  const { search, setSearch, filters, setFilters, harmonicLabel, artists, genres, total, loading, scanProgress } = useLibrary();
  const decks = useEngine((s) => s.decks);
  const pending = useEngine((s) => s.analysisPending);
  const energy = useUi((s) => s.prefs.energyKeys);
  const [open, setOpen] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const h = () => searchRef.current?.focus();
    window.addEventListener('nexus:focus-search', h);
    return () => window.removeEventListener('nexus:focus-search', h);
  }, []);
  const harmonic = (d: number) => {
    const cam = decks[d].track?.camelot;
    if (!cam) {
      useUi.getState().toast('info', `Aucune tonalité connue sur la platine ${d ? 'B' : 'A'}.`);
      return;
    }
    const bpm = decks[d].track?.bpm;
    setFilters({ camelot: compatibleKeys(cam, energy), bpmMin: bpm ? Math.round(bpm * 0.94) : null, bpmMax: bpm ? Math.round(bpm * 1.06) : null }, `${t('harmonicFor')} ${d ? 'B' : 'A'} (${cam})`);
  };
  const [q, setQ] = useState(search);
  useEffect(() => {
    const id = setTimeout(() => q !== search && setSearch(q), 180);
    return () => clearTimeout(id);
  }, [q, search, setSearch]);
  const anyFilter = filters.bpmMin != null || filters.bpmMax != null || filters.camelot.length > 0 || filters.artist || filters.genre || filters.availableOnly;
  return (
    <div className="flex flex-col gap-1.5 border-b border-ink-600 p-1.5">
      <div className="flex items-center gap-1.5">
        <input ref={searchRef} className="input min-w-[200px] flex-1" placeholder={t('search')} value={q} onChange={(e) => setQ(e.target.value)} data-testid="search" />
        <button className={`btn ${open || anyFilter ? 'on' : ''}`} onClick={() => setOpen(!open)} data-testid="filters-toggle">⚲ {t('filters')}</button>
        <button className="btn" onClick={() => harmonic(0)} title="Tonalités compatibles avec la platine A (règles Camelot, à titre indicatif)" data-testid="harmonic-a">♪ A</button>
        <button className="btn" onClick={() => harmonic(1)} title="Tonalités compatibles avec la platine B (règles Camelot, à titre indicatif)" data-testid="harmonic-b">♪ B</button>
        <div className="mx-1 h-5 w-px bg-ink-600" />
        <button className="btn" onClick={importFolder} data-testid="import-folder">🗀 {t('importFolder')}</button>
        <button className="btn" onClick={importFiles}>♫ {t('importFiles')}</button>
        <button className="btn" onClick={() => fire('library.refresh', { analyze: useUi.getState().prefs.autoAnalyze })} title="Re-scanner les dossiers musicaux">⟳</button>
        <button className="btn" onClick={async () => { const r = await call<any>('library.analyze', {}); useUi.getState().toast('info', `${r.queued} morceau(x) en file d'analyse.`); useEngine.setState({ analysisPending: r.pending }); }}>
          {t('analyze')}{pending > 0 ? ` (${pending})` : ''}
        </button>
        <span className="lcd w-[90px] text-right text-[11px] text-ink-300" data-testid="track-count">{loading ? '…' : `${total} titres`}</span>
      </div>
      {scanProgress && (
        <div className="h-1 w-full rounded bg-ink-700"><div className="h-1 rounded bg-electric transition-all" style={{ width: `${(scanProgress.done / Math.max(1, scanProgress.total)) * 100}%` }} /></div>
      )}
      {harmonicLabel && filters.camelot.length > 0 && (
        <div className="flex items-center gap-2 text-[11px] text-ink-200">
          <span className="text-turq">{harmonicLabel}</span>
          {filters.camelot.map((c) => (
            <span key={c} className="lcd rounded px-1 text-[10px] font-bold text-black" style={{ background: camelotColor(c) }}>{c}</span>
          ))}
          <span className="text-ink-400">— suggestions indicatives, l’oreille reste juge.</span>
          <button className="btn btn-ghost !h-5 !px-1" onClick={() => setFilters({ camelot: [], bpmMin: null, bpmMax: null }, '')}>✕</button>
        </div>
      )}
      {open && (
        <div className="flex flex-wrap items-center gap-2 text-[11px]">
          <span className="label">BPM</span>
          <input className="input !w-16" type="number" placeholder="min" value={filters.bpmMin ?? ''} onChange={(e) => setFilters({ bpmMin: e.target.value ? Number(e.target.value) : null })} data-testid="bpm-min" />
          <input className="input !w-16" type="number" placeholder="max" value={filters.bpmMax ?? ''} onChange={(e) => setFilters({ bpmMax: e.target.value ? Number(e.target.value) : null })} data-testid="bpm-max" />
          <span className="label">Camelot</span>
          <div className="flex flex-wrap gap-0.5">
            {['A', 'B'].flatMap((l) => Array.from({ length: 12 }, (_, i) => `${i + 1}${l}`)).map((c) => {
              const on = filters.camelot.includes(c);
              return (
                <button key={c} className="lcd h-5 w-7 rounded text-[9px] font-bold" style={{ background: on ? camelotColor(c) : 'var(--color-ink-700)', color: on ? '#000' : 'var(--color-ink-300)' }} onClick={() => setFilters({ camelot: on ? filters.camelot.filter((x) => x !== c) : [...filters.camelot, c] }, '')}>
                  {c}
                </button>
              );
            })}
          </div>
          <span className="label">{t('artist')}</span>
          <select className="input !w-40" value={filters.artist} onChange={(e) => setFilters({ artist: e.target.value })}>
            <option value="">Tous</option>
            {artists.map((a) => <option key={a} value={a}>{a}</option>)}
          </select>
          <span className="label">{t('genre')}</span>
          <select className="input !w-32" value={filters.genre} onChange={(e) => setFilters({ genre: e.target.value })}>
            <option value="">Tous</option>
            {genres.map((g) => <option key={g} value={g}>{g}</option>)}
          </select>
          <label className="flex items-center gap-1"><input type="checkbox" checked={filters.availableOnly} onChange={(e) => setFilters({ availableOnly: e.target.checked })} /> disponibles uniquement</label>
          <button className="btn !h-6" onClick={() => setFilters({ bpmMin: null, bpmMax: null, camelot: [], artist: '', genre: '', availableOnly: false }, '')}>Réinitialiser</button>
        </div>
      )}
    </div>
  );
}

interface Menu {
  x: number;
  y: number;
  ids: number[];
  row: TrackRow;
}

function ContextMenu({ menu, onClose, onEdit }: { menu: Menu; onClose(): void; onEdit(t: TrackRow): void }) {
  const t = useT();
  const playlists = useLibrary((s) => s.playlists);
  const source = useLibrary((s) => s.source);
  const toast = useUi((s) => s.toast);
  const refresh = () => {
    void useLibrary.getState().refresh();
    void useLibrary.getState().loadPlaylists();
  };
  const item = (label: string, fn: () => unknown, testId?: string, danger = false) => (
    <div className={`cursor-pointer rounded px-2 py-1 text-[12px] hover:bg-electric/30 ${danger ? 'text-danger' : ''}`} onClick={() => { void fn(); onClose(); }} data-testid={testId}>
      {label}
    </div>
  );
  useEffect(() => {
    const h = () => onClose();
    window.addEventListener('pointerdown', h);
    return () => window.removeEventListener('pointerdown', h);
  }, [onClose]);
  return (
    <div className="panel fixed z-50 w-60 p-1" style={{ left: Math.min(menu.x, window.innerWidth - 250), top: Math.min(menu.y, window.innerHeight - 360) }} onPointerDown={(e) => e.stopPropagation()} data-testid="context-menu">
      {item(t('loadA'), () => loadTrack(0, menu.row.id), 'ctx-load-a')}
      {item(t('loadB'), () => loadTrack(1, menu.row.id), 'ctx-load-b')}
      <div className="my-1 h-px bg-ink-600" />
      {item(menu.row.favorite ? 'Retirer des favoris' : 'Ajouter aux favoris', async () => { await call('library.favorite', { ids: menu.ids, on: !menu.row.favorite }); refresh(); }, 'ctx-fav')}
      {item('Éditer BPM / tonalité / infos…', () => onEdit(menu.row), 'ctx-edit')}
      {item('Analyser à nouveau', async () => { await call('library.analyze', { ids: menu.ids, force: true }); toast('info', 'Analyse programmée.'); })}
      {!isWeb && item('Afficher dans le dossier', () => bridge.showItem(menu.row.path))}
      {!isWeb && item('Copier dans l’application (reste dispo sans la clé)', async () => {
        try {
          const r = await call<any>('library.copy_to_app', { ids: menu.ids });
          toast(r.errors?.length ? 'warning' : 'success', `${r.copied} morceau(x) copié(s) dans NEXUS DJ${r.errors?.length ? ` — ${r.errors.length} erreur(s) : ${r.errors[0]}` : ''}.`, 7000);
          refresh();
        } catch (e: any) {
          toast('error', e?.message ?? String(e));
        }
      }, 'ctx-copy')}
      {playlists.length > 0 && <div className="label mt-1 px-2">Ajouter à</div>}
      {playlists.map((p) => item(`♫ ${p.name}`, async () => { await call('playlist.add', { id: p.id, track_ids: menu.ids }); toast('success', `Ajouté à ${p.name}`); refresh(); }, `ctx-pl-${p.name}`))}
      <div className="my-1 h-px bg-ink-600" />
      {source.type === 'playlist' && item('Retirer de la playlist', async () => {
        const rows = useLibrary.getState().rows.filter((r) => menu.ids.includes(r.id) && r.entry_id != null);
        await call('playlist.remove', { id: source.id, entry_ids: rows.map((r) => r.entry_id) });
        refresh();
      })}
      {item('Retirer de la bibliothèque (fichier conservé)', async () => {
        if (await bridge.confirm(`Retirer ${menu.ids.length} morceau(x) de la bibliothèque ?`, 'Les fichiers audio ne sont PAS supprimés du disque.')) {
          await call('library.remove', { ids: menu.ids });
          refresh();
        }
      }, undefined, true)}
    </div>
  );
}

function TrackEditor({ track, onClose }: { track: TrackRow; onClose(): void }) {
  const [info, setInfo] = useState<any>(null);
  const [bpm, setBpm] = useState(track.bpm ? String(track.bpm) : '');
  const [key, setKey] = useState(track.camelot);
  const [f, setF] = useState({ title: track.title, artist: track.artist, album: track.album, genre: track.genre, comment: track.comment });
  const toast = useUi((s) => s.toast);
  useEffect(() => {
    void call<any>('library.track', { id: track.id }).then(setInfo);
  }, [track.id]);
  const a = info?.analysis;
  const save = async () => {
    try {
      await call('library.update', { id: track.id, ...f });
      const b = bpm.trim() ? Number(bpm.replace(',', '.')) : null;
      if ((b ?? null) !== (track.bpm ?? null)) await call('library.set_bpm', { id: track.id, bpm: b });
      if (key.trim() !== track.camelot) await call('library.set_key', { id: track.id, key: key.trim() || null });
      toast('success', 'Morceau mis à jour.');
      void useLibrary.getState().refresh();
      onClose();
    } catch (e: any) {
      toast('error', e?.message ?? String(e));
    }
  };
  const field = (k: keyof typeof f, label: string) => (
    <label className="flex flex-col gap-0.5"><span className="label">{label}</span><input className="input" value={f[k]} onChange={(e) => setF({ ...f, [k]: e.target.value })} /></label>
  );
  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/60" onPointerDown={onClose}>
      <div className="panel flex w-[520px] flex-col gap-2 p-4" onPointerDown={(e) => e.stopPropagation()} data-testid="track-editor">
        <h3 className="text-[15px] font-semibold">Informations du morceau</h3>
        <div className="truncate text-[11px] text-ink-400">{track.path}</div>
        <div className="grid grid-cols-2 gap-2">
          {field('title', 'Titre')}
          {field('artist', 'Artiste')}
          {field('album', 'Album')}
          {field('genre', 'Genre')}
        </div>
        {field('comment', 'Commentaire')}
        <div className="grid grid-cols-2 gap-2 rounded-md border border-ink-600 p-2">
          <label className="flex flex-col gap-0.5">
            <span className="label">BPM (correction manuelle)</span>
            <input className="input" value={bpm} onChange={(e) => setBpm(e.target.value)} placeholder="ex. 128" data-testid="edit-bpm" />
            <span className="text-[10px] text-ink-400">Détecté : {a?.bpm_detected ?? '—'} {a?.bpm_corrected ? `· corrigé : ${a.bpm_corrected}` : ''}</span>
            <div className="flex gap-1">
              <button className="btn !h-5 !px-1.5" onClick={() => bpm && setBpm(String(Math.round(Number(bpm) / 2 * 100) / 100))}>÷2</button>
              <button className="btn !h-5 !px-1.5" onClick={() => bpm && setBpm(String(Math.round(Number(bpm) * 2 * 100) / 100))}>×2</button>
              <button className="btn !h-5 !px-1.5" onClick={() => setBpm(a?.bpm_detected ? String(a.bpm_detected) : '')}>Original</button>
            </div>
          </label>
          <label className="flex flex-col gap-0.5">
            <span className="label">Tonalité (Camelot ou nom)</span>
            <input className="input" value={key} onChange={(e) => setKey(e.target.value)} placeholder="ex. 8A, Am, F#m" data-testid="edit-key" />
            <span className="text-[10px] text-ink-400">Détectée : {a?.key_detected || '—'} {a?.key_corrected ? `· corrigée : ${a.key_corrected}` : ''}</span>
            <button className="btn !h-5 !w-fit !px-1.5" onClick={() => setKey(a?.key_detected ?? '')}>Original</button>
          </label>
        </div>
        {a && <div className="text-[10px] text-ink-400">Confiance BPM {(a.bpm_confidence * 100).toFixed(0)} % · tonalité {(a.key_confidence * 100).toFixed(0)} % · loudness {a.loudness_db?.toFixed(1)} dBFS · {a.transients?.length ?? 0} transitoires</div>}
        <div className="flex justify-end gap-2">
          <button className="btn" onClick={onClose}>Annuler</button>
          <button className="btn on" onClick={save} data-testid="edit-save">Enregistrer</button>
        </div>
      </div>
    </div>
  );
}

/** Small popup shown when a track is clicked: load it on deck A or B. */
function LoadPicker({ pick, onClose }: { pick: { x: number; y: number; row: TrackRow }; onClose(): void }) {
  const decks = useEngine((s) => s.decks);
  const status = useEngine((s) => s.status?.decks);
  const colors = useUi(useShallow((s) => [s.prefs.deckColorA, s.prefs.deckColorB]));
  useEffect(() => {
    const down = () => onClose();
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
      if (e.key.toLowerCase() === 'a' || e.key === 'ArrowLeft') { e.preventDefault(); e.stopPropagation(); go(0); }
      if (e.key.toLowerCase() === 'b' || e.key === 'ArrowRight') { e.preventDefault(); e.stopPropagation(); go(1); }
    };
    const t = setTimeout(() => window.addEventListener('pointerdown', down), 0);
    window.addEventListener('keydown', key, true);
    return () => {
      clearTimeout(t);
      window.removeEventListener('pointerdown', down);
      window.removeEventListener('keydown', key, true);
    };
  });
  const go = (d: number) => {
    loadTrack(d, pick.row.id);
    onClose();
  };
  const W = 300;
  const left = Math.max(8, Math.min(pick.x + 12, window.innerWidth - W - 8));
  const top = Math.max(8, Math.min(pick.y - 40, window.innerHeight - 110));
  return (
    <div className="panel fixed z-50 flex flex-col gap-1.5 p-2" style={{ left, top, width: W }} onPointerDown={(e) => e.stopPropagation()} data-testid="load-picker">
      <div className="truncate text-[11px] text-ink-300">
        Charger <b className="text-white">{pick.row.title || '(sans titre)'}</b>
        {pick.row.artist ? ` — ${pick.row.artist}` : ''}
      </div>
      <div className="flex gap-1.5">
        {[0, 1].map((d) => {
          const playing = status?.[d]?.playing && status?.[d]?.loaded;
          return (
            <button
              key={d}
              className="btn on !h-12 flex-1 flex-col !gap-0 !normal-case"
              style={{ ['--accent' as any]: colors[d] }}
              onClick={() => go(d)}
              title={playing ? 'Cette platine est en lecture : mettez-la en pause pour la remplacer' : ''}
              data-testid={`pick-${d === 0 ? 'a' : 'b'}`}
            >
              <span className="text-[14px] font-black uppercase">▶ Platine {d === 0 ? 'A' : 'B'}</span>
              <span className="max-w-[130px] truncate text-[9px] font-normal opacity-80">{playing ? '⚠ en lecture' : decks[d].track ? `remplace : ${decks[d].track!.title}` : 'vide'}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

const TrackTable = memo(function TrackTable() {
  const t = useT();
  const { rows, sort, toggleSort, selected, select, lastClicked, source } = useLibrary();
  const deckKeys = useEngine(useShallow((s) => [s.decks[0].track?.camelot ?? '', s.decks[1].track?.camelot ?? '']));
  const loadedIds = useEngine(useShallow((s) => [s.decks[0].track?.id, s.decks[1].track?.id]));
  const focused = useUi((s) => s.focusedDeck);
  const scroller = useRef<HTMLDivElement>(null);
  const [scroll, setScroll] = useState(0);
  const [height, setHeight] = useState(300);
  const [menu, setMenu] = useState<Menu | null>(null);
  const [edit, setEdit] = useState<TrackRow | null>(null);
  const [pick, setPick] = useState<{ x: number; y: number; row: TrackRow } | null>(null);

  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setHeight(el.clientHeight));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const cols: Col[] = useMemo(
    () => [
      { id: 'num', label: '#', width: 40, sort: source.type === 'playlist' ? 'position' : undefined, render: (_r, i) => <span className="text-ink-400">{i + 1}</span> },
      { id: 'fav', label: '★', width: 26, render: (r) => <span className={r.favorite ? 'text-warn' : 'text-ink-600'}>★</span> },
      { id: 'art', label: '', width: 30, render: (r) => (artUrl(r.artwork) ? <img src={artUrl(r.artwork)!} alt="" className="h-[20px] w-[20px] rounded-sm object-cover" loading="lazy" /> : <span className="inline-block h-[20px] w-[20px] rounded-sm bg-ink-700" />) },
      { id: 'title', label: t('title'), width: 260, sort: 'title', render: (r) => <span className={`font-medium ${r.available ? 'text-ink-100' : 'text-ink-400 line-through'}`}>{r.title || '(sans titre)'}</span> },
      { id: 'artist', label: t('artist'), width: 180, sort: 'artist', render: (r) => r.artist },
      { id: 'album', label: t('album'), width: 150, sort: 'album', render: (r) => r.album },
      { id: 'duration', label: t('duration'), width: 62, sort: 'duration', render: (r) => <span className="lcd">{fmtTime(r.duration, false)}</span> },
      { id: 'bpm', label: 'BPM', width: 58, sort: 'bpm', render: (r) => <span className="lcd">{r.bpm ? fmtBpm(r.bpm) : r.analyzed ? '—' : '…'}</span> },
      { id: 'key', label: t('key'), width: 76, sort: 'key', render: (r) => r.key_name },
      {
        id: 'camelot',
        label: 'Camelot',
        width: 66,
        sort: 'camelot',
        render: (r) => {
          if (!r.camelot) return null;
          const ref = deckKeys[focused] || deckKeys[1 - focused];
          const c = ref ? compatibility(ref, r.camelot) : 'none';
          return (
            <span className="lcd rounded px-1 text-[10px] font-bold text-black" style={{ background: camelotColor(r.camelot), outline: c !== 'none' && ref ? `2px solid ${c === 'energy' ? '#f59e0b' : '#14e0c8'}` : 'none' }} title={c !== 'none' ? `Compatible (${c})` : ''}>
              {r.camelot}
            </span>
          );
        },
      },
      { id: 'genre', label: t('genre'), width: 100, sort: 'genre', render: (r) => r.genre },
      {
        id: 'rating',
        label: 'Note',
        width: 78,
        sort: 'rating',
        render: (r) => (
          <span className="flex">
            {[1, 2, 3, 4, 5].map((n) => (
              <button
                key={n}
                className={`text-[12px] leading-none ${n <= r.rating ? 'text-warn' : 'text-ink-600 hover:text-ink-300'}`}
                onClick={async (e) => {
                  e.stopPropagation();
                  await call('library.rating', { id: r.id, rating: r.rating === n ? 0 : n });
                  void useLibrary.getState().refresh();
                }}
                data-testid={`rate-${r.id}-${n}`}
              >
                ★
              </button>
            ))}
          </span>
        ),
      },
      { id: 'year', label: t('year'), width: 52, sort: 'year', render: (r) => r.year ?? '' },
      ...(source.type === 'history' ? [{ id: 'played', label: 'Lu le', width: 120, sort: 'played_at', render: (r: TrackRow) => (r.played_at ? new Date(r.played_at * 1000).toLocaleString('fr-FR') : '') }] : []),
      { id: 'path', label: t('path'), width: 360, sort: 'path', render: (r) => <span className="text-ink-400">{r.path}</span> },
    ],
    [t, source.type, deckKeys, focused],
  );

  const total = cols.reduce((a, c) => a + c.width, 0);
  const first = Math.max(0, Math.floor(scroll / ROW_H) - 5);
  const last = Math.min(rows.length, Math.ceil((scroll + height) / ROW_H) + 5);

  const onRowClick = (e: React.MouseEvent, r: TrackRow, i: number) => {
    if (e.shiftKey && lastClicked != null) {
      const a = rows.findIndex((x) => x.id === lastClicked);
      const [s, en] = a < i ? [a, i] : [i, a];
      select(rows.slice(s, en + 1).map((x) => x.id), lastClicked);
    } else if (e.ctrlKey || e.metaKey) {
      select(selected.includes(r.id) ? selected.filter((x) => x !== r.id) : [...selected, r.id], r.id);
    } else select([r.id], r.id);
  };

  return (
    <div className="relative flex min-h-0 flex-1 flex-col" data-testid="track-table">
      <div ref={scroller} className="scroll-thin min-h-0 flex-1 overflow-auto" onScroll={(e) => setScroll((e.target as HTMLElement).scrollTop)}>
        <div style={{ width: total, minWidth: '100%' }}>
          <div className="sticky top-0 z-10 flex h-7 border-b border-ink-600 bg-ink-800">
            {cols.map((c) => {
              const si = sort.findIndex((s) => s.column === c.sort);
              return (
                <div
                  key={c.id}
                  className={`flex shrink-0 items-center gap-1 px-2 text-[10px] font-bold uppercase tracking-wider ${c.sort ? 'cursor-pointer hover:text-white' : ''} ${si >= 0 ? 'text-electric' : 'text-ink-300'}`}
                  style={{ width: c.width }}
                  onClick={(e) => c.sort && toggleSort(c.sort, e.shiftKey)}
                  title={c.sort ? 'Clic : trier — Maj+clic : tri secondaire' : ''}
                  data-testid={`col-${c.id}`}
                >
                  {c.label}
                  {si >= 0 && <span>{sort[si].desc ? '▼' : '▲'}{sort.length > 1 ? si + 1 : ''}</span>}
                </div>
              );
            })}
          </div>
          <div style={{ height: rows.length * ROW_H, position: 'relative' }}>
            {rows.slice(first, last).map((r, k) => {
              const i = first + k;
              const sel = selected.includes(r.id);
              const loaded = loadedIds.includes(r.id);
              return (
                <div
                  key={`${r.id}-${r.entry_id ?? ''}-${i}`}
                  className={`absolute left-0 right-0 flex cursor-default items-center text-[12px] ${sel ? 'bg-electric/25' : i % 2 ? 'bg-ink-900/40' : ''} hover:bg-ink-600/60`}
                  style={{ top: i * ROW_H, height: ROW_H }}
                  onClick={(e) => {
                    onRowClick(e, r, i);
                    // Plain click: propose loading on deck A or B.
                    if (!e.shiftKey && !e.ctrlKey && !e.metaKey && !(e.target as HTMLElement).closest('button')) setPick({ x: e.clientX, y: e.clientY, row: r });
                  }}
                  onDoubleClick={() => {
                    setPick(null);
                    loadTrack(useUi.getState().focusedDeck, r.id);
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    const ids = sel ? selected : [r.id];
                    if (!sel) select([r.id], r.id);
                    setMenu({ x: e.clientX, y: e.clientY, ids, row: r });
                  }}
                  draggable
                  onDragStart={(e) => {
                    const ids = sel ? selected : [r.id];
                    e.dataTransfer.setData('application/x-nexus-track', String(r.id));
                    e.dataTransfer.setData('application/x-nexus-tracks', JSON.stringify(ids));
                    e.dataTransfer.effectAllowed = 'copy';
                  }}
                  data-testid={`row-${i}`}
                >
                  {loaded && <span className="absolute left-0 top-0 h-full w-[3px] bg-turq" />}
                  {cols.map((c) => (
                    <div key={c.id} className="shrink-0 truncate px-2" style={{ width: c.width }}>
                      {c.render(r, i)}
                    </div>
                  ))}
                </div>
              );
            })}
          </div>
        </div>
        {rows.length === 0 && (
          <div className="flex h-40 flex-col items-center justify-center gap-2 text-[13px] text-ink-400">
            <span>Aucun morceau ici.</span>
            <span>{isWeb ? 'Importez vos morceaux (ils restent dans ce navigateur), ou essayez avec la démo.' : 'Importez un dossier musical (disque dur, SSD externe, clé USB) pour commencer.'}</span>
            <div className="flex gap-2">
              <button className="btn on" onClick={isWeb ? importFiles : importFolder}>{isWeb ? '♫ Importer des morceaux' : '🗀 Importer un dossier'}</button>
              {isWeb && <button className="btn" onClick={loadDemo} data-testid="load-demo">▶ Charger la démo</button>}
            </div>
          </div>
        )}
      </div>
      {menu && <ContextMenu menu={menu} onClose={() => setMenu(null)} onEdit={(r) => setEdit(r)} />}
      {edit && <TrackEditor track={edit} onClose={() => setEdit(null)} />}
      {pick && <LoadPicker pick={pick} onClose={() => setPick(null)} />}
    </div>
  );
});

/** Desktop: one-click places (Music, Desktop, Downloads, drives / USB keys). */
function QuickPlaces() {
  const [home, setHome] = useState<{ music: string; home: string } | null>(null);
  const volumes = useLibrary((s) => s.volumes);
  const browse = useLibrary((s) => s.browse);
  useEffect(() => {
    void bridge.paths().then(setHome);
  }, []);
  const sep = home?.home.includes('\\') ? '\\' : '/';
  const places: [string, string][] = home
    ? [
        ['🎵 Musique', home.music],
        ['🖥 Bureau', `${home.home}${sep}Desktop`],
        ['⬇ Téléchargements', `${home.home}${sep}Downloads`],
        ['🏠 Dossier personnel', home.home],
      ]
    : [];
  for (const v of volumes) places.push([`${v.removable ? '⏏' : '💽'} ${v.label}`, v.mount_point]);
  return (
    <div className="flex flex-wrap gap-1 border-b border-ink-600 px-1.5 pb-1.5">
      {places.map(([l, p]) => (
        <button key={p} className="btn !h-6 !px-2 !text-[10px] !normal-case" onClick={() => browse(p)}>{l}</button>
      ))}
    </div>
  );
}

function Explorer() {
  const { explorer, browse } = useLibrary();
  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="explorer">
      <div className="flex items-center gap-1.5 border-b border-ink-600 p-1.5">
        <button className="btn" disabled={!explorer.parent} onClick={() => explorer.parent && browse(explorer.parent)}>↑</button>
        {isWeb ? (
          <div className="input flex flex-1 items-center truncate" data-testid="explorer-path">🖥 {explorer.display ?? explorer.path}</div>
        ) : (
          <input className="input flex-1" value={explorer.path} onChange={(e) => useLibrary.setState({ explorer: { ...explorer, path: e.target.value } })} onKeyDown={(e) => e.key === 'Enter' && browse(explorer.path)} />
        )}
        <button className="btn on" onClick={() => importPath(explorer.path)} data-testid="explorer-import">⇩ Importer ce dossier</button>
        {!isWeb && <button className="btn" onClick={async () => { await call('library.add_folder', { path: explorer.path, analyze: true }); void useLibrary.getState().loadFolders(); }}>＋ Dossier musical</button>}
      </div>
      {!isWeb && <QuickPlaces />}
      {explorer.error && <div className="p-2 text-[12px] text-danger">{explorer.error}</div>}
      <div className="scroll-thin min-h-0 flex-1 overflow-auto p-1 text-[12px]">
        {explorer.dirs.map((d) => (
          <div key={d.path} className="flex h-6 cursor-pointer items-center gap-2 rounded px-2 hover:bg-ink-700" onDoubleClick={() => browse(d.path)} onClick={() => browse(d.path)}>
            🗀 {d.name}
          </div>
        ))}
        {explorer.files.map((f) => (
          <div key={f.path} className="group flex h-6 items-center gap-2 rounded px-2 hover:bg-ink-700" onDoubleClick={() => loadPath(useUi.getState().focusedDeck, f.path)} data-testid={`explorer-file-${f.name}`}>
            <span className="flex-1 truncate">♫ {f.name}</span>
            <span className="text-ink-400">{fmtBytes(f.size)}</span>
            <button className="btn !h-5 !px-2" style={{ color: 'var(--deck-a)' }} onClick={() => loadPath(0, f.path)} title="Charger sur la platine A">▶ A</button>
            <button className="btn !h-5 !px-2" style={{ color: 'var(--deck-b)' }} onClick={() => loadPath(1, f.path)} title="Charger sur la platine B">▶ B</button>
          </div>
        ))}
        {!explorer.error && explorer.dirs.length + explorer.files.length === 0 && <div className="p-4 text-ink-400">Dossier vide ou sans fichier audio pris en charge.</div>}
      </div>
    </div>
  );
}

export const Library = memo(function Library() {
  const view = useLibrary((s) => s.view);
  return (
    <div className="panel flex min-h-[150px] flex-1 overflow-hidden" data-testid="library">
      <Sidebar />
      <div className="flex min-w-0 flex-1 flex-col">
        {view === 'tracks' ? (
          <>
            <FilterBar />
            <TrackTable />
          </>
        ) : (
          <Explorer />
        )}
      </div>
    </div>
  );
});
