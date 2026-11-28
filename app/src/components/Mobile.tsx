// Phone / small-screen layout: Mix tab (both decks, waveforms, mixer) and
// Library tab. Same stores and engine commands as the desktop layout.
import { memo, useEffect, useState } from 'react';
import { fire, isWeb } from '../lib/engine';
import { fmtBpm, fmtPitch } from '../lib/format';
import { camelotColor, compatibleKeys } from '../lib/harmonic';
import type { Source } from '../lib/types';
import { cue, importFiles, loadDemo, loadTrack, sync, togglePlay } from '../store/actions';
import { useEngine } from '../store/engine';
import { useLibrary } from '../store/library';
import { useUi } from '../store/ui';
import { DeckHeader } from './Deck';
import { JogWheel } from './JogWheel';
import { Mixer } from './Mixer';
import { WaveformStack } from './Waveforms';
import { FxUnit } from './Fx';
import { InstallButton } from './TopBar';

export function useIsMobile() {
  const [m, setM] = useState(() => typeof window !== 'undefined' && window.innerWidth < 1100);
  useEffect(() => {
    const h = () => setM(window.innerWidth < 1100);
    window.addEventListener('resize', h);
    return () => window.removeEventListener('resize', h);
  }, []);
  return m;
}

const MobileDeck = memo(function MobileDeck({ deck }: { deck: number }) {
  const s = useEngine((st) => st.status?.decks[deck]);
  const color = useUi((st) => (deck === 0 ? st.prefs.deckColorA : st.prefs.deckColorB));
  const loaded = s?.loaded ?? false;
  const range = s?.pitch_range ?? 0.08;
  const cueLit = !!s && !s.playing && Math.abs(s.position - s.cue_point) < 0.01;
  return (
    <div className="panel flex flex-col gap-2 p-2" style={{ ['--accent' as any]: color }} data-testid={`mdeck-${deck}`}>
      <div className="flex items-center gap-2">
        <JogWheel deck={deck} size={128} />
        <div className="flex flex-1 flex-col gap-1.5">
          <div className="flex gap-1.5">
            <button
              className={`btn !h-12 flex-1 !text-[13px] ${cueLit ? 'on' : ''}`}
              style={{ ['--accent' as any]: '#f59e0b' }}
              disabled={!loaded}
              onPointerDown={(e) => {
                (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
                cue(deck, true);
              }}
              onPointerUp={() => cue(deck, false)}
              data-testid={`mcue-${deck}`}
            >
              CUE
            </button>
            <button className={`btn !h-12 flex-1 !text-[15px] ${s?.playing ? 'on' : ''}`} style={{ ['--accent' as any]: '#22c55e' }} disabled={!loaded} onClick={() => togglePlay(deck)} data-testid={`mplay-${deck}`}>
              {s?.playing ? '❚❚' : '▶'}
            </button>
          </div>
          <div className="flex gap-1.5">
            <button className="btn !h-8 flex-1" disabled={!loaded} onClick={() => sync(deck)} data-testid={`msync-${deck}`}>SYNC</button>
            <button className={`btn !h-8 !px-2 ${s?.keylock ? 'on' : ''}`} onClick={() => fire('deck.keylock', { deck, on: !s?.keylock })}>KEY</button>
            <button className={`btn !h-8 !px-2 ${s?.vinyl_mode === false ? '' : 'on'}`} onClick={() => fire('deck.jog_mode', { deck, mode: s?.vinyl_mode === false ? 'vinyl' : 'cdj' })}>{s?.vinyl_mode === false ? 'CDJ' : 'VINYL'}</button>
          </div>
          <div className="flex items-center gap-1.5">
            <span className="lcd w-[62px] text-[10px] text-ink-200">{fmtPitch(s?.pitch ?? 0)}</span>
            <input
              type="range"
              className="hslider flex-1"
              min={-range}
              max={range}
              step={range / 400}
              value={s?.pitch ?? 0}
              onChange={(e) => fire('deck.pitch', { deck, pitch: Number(e.target.value) })}
              onDoubleClick={() => fire('deck.pitch', { deck, pitch: 0 })}
              aria-label="Pitch"
            />
          </div>
        </div>
      </div>
      <div className="grid grid-cols-8 gap-1">
        {Array.from({ length: 8 }, (_, i) => {
          const set = s?.hot_cues[i] != null;
          return (
            <button
              key={i}
              className="btn !h-9 !px-0"
              style={set ? { background: color, color: '#fff' } : {}}
              disabled={!loaded}
              onPointerDown={() => fire('deck.hotcue', { deck, slot: i, action: 'press' })}
              onPointerUp={() => fire('deck.hotcue', { deck, slot: i, action: 'release' })}
              onContextMenu={(e) => {
                e.preventDefault();
                fire('deck.hotcue', { deck, slot: i, action: 'delete' });
              }}
            >
              {i + 1}
            </button>
          );
        })}
      </div>
      <div className="flex gap-1" style={{ ['--accent' as any]: 'var(--color-turq)' }}>
        {[1, 2, 4, 8, 16].map((b) => (
          <button key={b} className="btn !h-8 flex-1 !px-0" disabled={!loaded} onClick={() => fire('deck.auto_loop', { deck, beats: b })}>{b}</button>
        ))}
        <button className={`btn !h-8 flex-[1.4] !px-0 ${s?.loop_active ? 'on' : ''}`} disabled={!loaded} onClick={() => fire('deck.loop_toggle', { deck })}>{s?.loop_active ? 'EXIT' : 'LOOP'}</button>
        <button className="btn !h-8 flex-1 !px-0" disabled={!loaded} onClick={() => fire('deck.beat_jump', { deck, beats: -4 })}>◀◀</button>
        <button className="btn !h-8 flex-1 !px-0" disabled={!loaded} onClick={() => fire('deck.beat_jump', { deck, beats: 4 })}>▶▶</button>
      </div>
      <details className="text-[11px] text-ink-300">
        <summary className="cursor-pointer">Effets</summary>
        <div className="mt-1 overflow-x-auto">
          <FxUnit unit={deck} />
        </div>
      </details>
    </div>
  );
});

function MobileLibrary() {
  const { rows, total, source, setSource, playlists, search, setSearch, setFilters, harmonicLabel, filters } = useLibrary();
  const decks = useEngine((s) => s.decks);
  const pending = useEngine((s) => s.analysisPending);
  const [q, setQ] = useState(search);
  useEffect(() => {
    const id = setTimeout(() => q !== search && setSearch(q), 200);
    return () => clearTimeout(id);
  }, [q, search, setSearch]);
  const sources: [string, Source][] = [
    ['Collection', { type: 'collection' }],
    ['Favoris', { type: 'favorites' }],
    ['Historique', { type: 'history' }],
    ['Récemment lus', { type: 'recent' }],
    ...playlists.map((p) => [`♫ ${p.name}`, { type: 'playlist', id: p.id }] as [string, Source]),
  ];
  const harmonic = (d: number) => {
    const cam = decks[d].track?.camelot;
    if (!cam) return useUi.getState().toast('info', `Aucune tonalité connue sur la platine ${d ? 'B' : 'A'}.`);
    setFilters({ camelot: compatibleKeys(cam) }, `Compatibles avec ${d ? 'B' : 'A'} (${cam})`);
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2" data-testid="mlibrary">
      <div className="flex flex-wrap gap-1.5">
        <select className="input flex-1" value={JSON.stringify(source)} onChange={(e) => setSource(JSON.parse(e.target.value))}>
          {sources.map(([l, s]) => <option key={l} value={JSON.stringify(s)}>{l}</option>)}
        </select>
        <button className="btn" onClick={importFiles}>♫ Importer</button>
        {isWeb && <button className="btn" onClick={loadDemo} data-testid="mload-demo">Démo</button>}
      </div>
      <div className="flex gap-1.5">
        <input className="input flex-1" placeholder="Rechercher…" value={q} onChange={(e) => setQ(e.target.value)} />
        <button className="btn" onClick={() => harmonic(0)}>♪A</button>
        <button className="btn" onClick={() => harmonic(1)}>♪B</button>
      </div>
      {filters.camelot.length > 0 && (
        <div className="flex items-center gap-2 text-[11px] text-turq">
          {harmonicLabel} <button className="btn btn-ghost !h-5 !px-1" onClick={() => setFilters({ camelot: [] }, '')}>✕</button>
        </div>
      )}
      <div className="text-[11px] text-ink-400">{total} titres{pending > 0 ? ` · analyse : ${pending} en attente` : ''}</div>
      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto rounded-lg border border-ink-600">
        {rows.length === 0 && (
          <div className="flex flex-col items-center gap-2 p-6 text-center text-[13px] text-ink-400">
            Aucun morceau. Importez des fichiers audio de votre appareil, ou essayez la démo.
            <div className="flex gap-2">
              <button className="btn on" onClick={importFiles}>♫ Importer</button>
              {isWeb && <button className="btn" onClick={loadDemo}>▶ Démo</button>}
            </div>
          </div>
        )}
        {rows.map((r, i) => (
          <div key={`${r.id}-${r.entry_id ?? ''}-${i}`} className={`flex items-center gap-2 border-b border-ink-700 px-2 py-1.5 ${i % 2 ? 'bg-ink-900/40' : ''}`} data-testid={`mrow-${i}`}>
            <div className="min-w-0 flex-1">
              <div className="truncate text-[13px] text-white">{r.title || '(sans titre)'}</div>
              <div className="truncate text-[11px] text-ink-400">{r.artist || 'Artiste inconnu'}</div>
            </div>
            <span className="lcd w-10 text-right text-[11px] text-ink-200">{r.bpm ? fmtBpm(r.bpm) : r.analyzed ? '—' : '…'}</span>
            {r.camelot ? <span className="lcd rounded px-1 text-[10px] font-bold text-black" style={{ background: camelotColor(r.camelot) }}>{r.camelot}</span> : <span className="w-7" />}
            <button className="btn !h-8 !w-9 !px-0" style={{ color: 'var(--deck-a)' }} onClick={() => loadTrack(0, r.id)} data-testid={`mload-a-${i}`}>A</button>
            <button className="btn !h-8 !w-9 !px-0" style={{ color: 'var(--deck-b)' }} onClick={() => loadTrack(1, r.id)} data-testid={`mload-b-${i}`}>B</button>
          </div>
        ))}
      </div>
    </div>
  );
}

export function MobileLayout() {
  const [tab, setTab] = useState<'mix' | 'library'>('mix');
  const total = useLibrary((s) => s.total);
  return (
    <div className="flex h-full flex-col" data-testid="app-mobile">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b border-ink-600 bg-ink-900/80 px-3">
        <div className="h-5 w-5 rounded-md" style={{ background: 'conic-gradient(from 200deg, #2f7bff, #a855f7, #14e0c8, #2f7bff)' }} />
        <span className="text-[13px] font-black tracking-[0.16em] text-white">NEXUS<span className="text-electric">DJ</span></span>
        <div className="flex-1" />
        <InstallButton className="!h-7 !px-2 !text-[10px]" />
        <button className="btn btn-ghost !h-7" onClick={() => useUi.getState().openSettings()}>⚙</button>
      </div>
      <div className={`min-h-0 flex-1 overflow-y-auto p-2 ${tab === 'mix' ? '' : 'hidden'}`}>
        <div className="flex flex-col gap-2">
          <DeckHeader deck={0} />
          <DeckHeader deck={1} />
          <WaveformStack height={120} />
          <MobileDeck deck={0} />
          <div className="flex justify-center">
            <Mixer />
          </div>
          <MobileDeck deck={1} />
        </div>
      </div>
      {tab === 'library' && (
        <div className="flex min-h-0 flex-1 flex-col p-2">
          <MobileLibrary />
        </div>
      )}
      <div className="grid shrink-0 grid-cols-2 border-t border-ink-600 bg-ink-900 pb-[env(safe-area-inset-bottom)]">
        <button className={`h-12 text-[13px] font-semibold ${tab === 'mix' ? 'text-white' : 'text-ink-400'}`} onClick={() => setTab('mix')} data-testid="tab-mix">🎛 Mix</button>
        <button className={`h-12 text-[13px] font-semibold ${tab === 'library' ? 'text-white' : 'text-ink-400'}`} onClick={() => setTab('library')} data-testid="tab-library">♫ Bibliothèque ({total})</button>
      </div>
    </div>
  );
}
