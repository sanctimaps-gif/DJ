// Deck UI: header (track info, BPM, key, times, overview) and performance
// controls (jog, transport, pitch, hot cues, loops, beat jump, FX).
import { memo, useEffect, useRef, useState } from 'react';
import { artUrl, call, fire } from '../lib/engine';
import { fmtBpm, fmtPitch, fmtTime } from '../lib/format';
import { camelotColor, camelotToKeyName, compatibility, COMPAT_LABEL } from '../lib/harmonic';
import { cue, loadTrack, sync, togglePlay } from '../store/actions';
import { livePosition, useEngine } from '../store/engine';
import { useUi } from '../store/ui';
import { JogWheel } from './JogWheel';
import { Overview } from './Waveforms';
import { VerticalFader } from './controls';
import { FxUnit } from './Fx';
import { useDense } from '../lib/useViewport';
import { AltPads, DeckToolbar, StemButtons, usePadMode } from './DeckTools';

const deckName = (d: number) => (d === 0 ? 'A' : 'B');
const useDeckColor = (d: number) => useUi((s) => (d === 0 ? s.prefs.deckColorA : s.prefs.deckColorB));

function TimeDisplay({ deck }: { deck: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const remRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let raf = 0;
    let lastE = '';
    const tick = () => {
      raf = requestAnimationFrame(tick);
      const s = useEngine.getState().status?.decks[deck];
      const pos = livePosition(deck);
      const e = fmtTime(pos);
      const r = '-' + fmtTime(Math.max(0, (s?.duration ?? 0) - pos));
      if (e !== lastE && ref.current && remRef.current) {
        lastE = e;
        ref.current.textContent = e;
        remRef.current.textContent = r;
        const warn = s && s.duration - pos < 30 && s.loaded;
        remRef.current.style.color = warn ? 'var(--color-danger)' : '';
      }
    };
    tick();
    return () => cancelAnimationFrame(raf);
  }, [deck]);
  return (
    <div className="flex items-baseline gap-3">
      <div className="flex flex-col items-end">
        <span className="label">Écoulé</span>
        <div ref={ref} className="lcd text-[17px] font-semibold text-ink-100" data-testid={`elapsed-${deck}`}>00:00.0</div>
      </div>
      <div className="flex flex-col items-end">
        <span className="label">Restant</span>
        <div ref={remRef} className="lcd text-[17px] font-semibold text-ink-200" data-testid={`remaining-${deck}`}>-00:00.0</div>
      </div>
    </div>
  );
}

export const DeckHeader = memo(function DeckHeader({ deck }: { deck: number }) {
  const meta = useEngine((s) => s.decks[deck]);
  const bpm = useEngine((s) => s.status?.decks[deck]?.bpm ?? 0);
  const cur = useEngine((s) => s.status?.decks[deck]?.current_bpm ?? 0);
  const pitch = useEngine((s) => s.status?.decks[deck]?.pitch ?? 0);
  const keyShift = useEngine((s) => s.status?.decks[deck]?.key_shift ?? 0);
  const other = useEngine((s) => s.decks[1 - deck].track?.camelot ?? '');
  const color = useDeckColor(deck);
  const [drag, setDrag] = useState(false);
  const dense = useDense();
  const t = meta.track;
  const cam = t?.camelot ?? '';
  const compat = cam && other ? compatibility(other, cam) : 'none';
  const original = meta.analysis?.bpm_detected;

  return (
    <div
      className={`panel flex min-w-0 flex-1 flex-col ${dense ? 'gap-1 p-1.5' : 'gap-1.5 p-2'} ${drag ? 'ring-2' : ''}`}
      style={{ ['--tw-ring-color' as any]: color }}
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes('application/x-nexus-track')) {
          e.preventDefault();
          setDrag(true);
        }
      }}
      onDragLeave={() => setDrag(false)}
      onDrop={(e) => {
        setDrag(false);
        const id = Number(e.dataTransfer.getData('application/x-nexus-track'));
        if (id) loadTrack(deck, id);
      }}
      data-testid={`deck-header-${deck}`}
    >
      <div className="flex flex-wrap items-center gap-2 max-[899px]:gap-x-3">
        <div className="flex h-11 w-11 shrink-0 items-center justify-center overflow-hidden rounded-md border border-ink-600 bg-ink-900 text-lg font-black" style={{ color }}>
          {t?.artwork ? <img src={artUrl(t.artwork)!} className="h-full w-full object-cover" alt="" /> : deckName(deck)}
        </div>
        <div className="min-w-0 flex-1 max-[899px]:basis-[calc(100%-3.5rem)]">
          <div className="truncate text-[14px] font-semibold text-white" data-testid={`deck-title-${deck}`}>
            {meta.loading ? 'Chargement…' : t ? t.title || '(sans titre)' : 'Aucun morceau chargé — glissez un titre ici'}
          </div>
          <div className="truncate text-[12px] text-ink-300">{t ? `${t.artist || 'Artiste inconnu'}${t.album ? ' — ' + t.album : ''}` : meta.error ?? ''}</div>
        </div>
        <div className="flex flex-col items-center" title={original && bpm && Math.abs(original - bpm) > 0.01 ? `BPM détecté : ${original}` : ''}>
          <span className="label">BPM</span>
          <span className="lcd text-[22px] font-bold leading-none" style={{ color }} data-testid={`bpm-${deck}`}>{fmtBpm(cur || bpm)}</span>
          <span className="lcd text-[10px] text-ink-300">{fmtPitch(pitch)}</span>
        </div>
        <div className="flex flex-col items-center" title={cam ? `${camelotToKeyName(cam)} — ${COMPAT_LABEL[compat]} avec l'autre platine` : ''}>
          <span className="label">Tonalité</span>
          <span className="lcd rounded px-1.5 text-[15px] font-bold leading-6 text-black" style={{ background: cam ? camelotColor(cam) : 'var(--color-ink-600)' }} data-testid={`key-${deck}`}>
            {cam || '--'}
          </span>
          <span className="text-[10px] text-ink-300">
            {cam ? camelotToKeyName(cam) : ''}
            {keyShift ? ` ${keyShift > 0 ? '+' : ''}${keyShift}` : ''}
          </span>
        </div>
        <TimeDisplay deck={deck} />
      </div>
      <div className="flex items-center gap-1.5">
        <div className="min-w-0 flex-1">
          <Overview deck={deck} height={dense ? 18 : 34} />
        </div>
        <StemButtons deck={deck} />
      </div>
    </div>
  );
});

const NO_CUES: (number | null)[] = [];
const LOOP_SIZES = [0.25, 0.5, 1, 2, 4, 8, 16, 32];
const beatLabel = (b: number) => (b < 1 ? `1/${1 / b}` : String(b));

function Transport({ deck, color, dense }: { deck: number; color: string; dense?: boolean }) {
  const playing = useEngine((s) => s.status?.decks[deck]?.playing ?? false);
  const loaded = useEngine((s) => s.status?.decks[deck]?.loaded ?? false);
  const syncLock = useEngine((s) => s.status?.decks[deck]?.sync_lock ?? false);
  const cueLit = useEngine((s) => {
    const d = s.status?.decks[deck];
    return !!d && !d.playing && Math.abs(d.position - d.cue_point) < 0.01;
  });
  return (
    <div className={`flex flex-col ${dense ? 'gap-1' : 'gap-1.5'}`} style={{ ['--accent' as any]: color }}>
      <button
        className={`btn ${dense ? '!h-9 !w-[62px]' : '!h-12 !w-[70px]'} !text-[13px] ${cueLit ? 'on' : ''}`}
        style={{ ['--accent' as any]: '#f59e0b' }}
        onPointerDown={(e) => {
          (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
          cue(deck, true);
        }}
        onPointerUp={() => cue(deck, false)}
        disabled={!loaded}
        data-testid={`cue-${deck}`}
      >
        CUE
      </button>
      <button className={`btn ${dense ? '!h-9 !w-[62px]' : '!h-12 !w-[70px]'} !text-[13px] ${playing ? 'on pulse' : ''}`} style={{ ['--accent' as any]: '#22c55e' }} onClick={() => togglePlay(deck)} disabled={!loaded} data-testid={`play-${deck}`}>
        {playing ? '❚❚' : '▶'}
      </button>
      <div className="flex gap-1">
        <button className={`btn ${dense ? '!h-7' : '!h-8'} flex-1 !px-1`} onClick={() => sync(deck)} disabled={!loaded} title="Synchroniser tempo et phase sur l'autre platine" data-testid={`sync-${deck}`}>
          SYNC
        </button>
        <button className={`btn ${dense ? '!h-7' : '!h-8'} !w-7 !px-0 ${syncLock ? 'on' : ''}`} onClick={() => fire('deck.sync_lock', { deck, on: !syncLock })} title="Sync permanent (suivi du tempo)">
          ∞
        </button>
      </div>
      <button className={`btn ${dense ? '!h-6 !text-[9px]' : '!h-7'}`} onClick={() => fire('deck.seek', { deck, pos: 0 })} disabled={!loaded} title="Revenir au début du morceau">
        ⏮ Début
      </button>
    </div>
  );
}

function PitchSection({ deck, color, dense }: { deck: number; color: string; dense?: boolean }) {
  const pitch = useEngine((s) => s.status?.decks[deck]?.pitch ?? 0);
  const range = useEngine((s) => s.status?.decks[deck]?.pitch_range ?? 0.08);
  const keylock = useEngine((s) => s.status?.decks[deck]?.keylock ?? false);
  const keyShift = useEngine((s) => s.status?.decks[deck]?.key_shift ?? 0);
  const quantize = useEngine((s) => s.status?.decks[deck]?.quantize ?? true);
  const vinyl = useEngine((s) => s.status?.decks[deck]?.vinyl_mode ?? true);
  // Fader up = slower (Technics convention).
  const v = Math.min(1, Math.max(0, 0.5 - pitch / range / 2));
  const bend = (amount: number) => fire('deck.bend', { deck, amount });
  return (
    <div className="flex gap-1.5" style={{ ['--accent' as any]: color }}>
      <div className="flex flex-col items-center gap-1">
        <span className="lcd text-[10px] text-ink-200" data-testid={`pitch-${deck}`}>{fmtPitch(pitch)}</span>
        <VerticalFader value={v} center={0.5} height={dense ? 96 : 170} width={30} color={color} onChange={(x) => fire('deck.pitch', { deck, pitch: (0.5 - x) * 2 * range })} testId={`pitch-fader-${deck}`} label="Pitch" />
        <select className={`input !h-6 !w-[58px] !px-1 !text-[10px] ${dense ? '!h-5' : ''}`} value={range} onChange={(e) => fire('deck.pitch_range', { deck, range: Number(e.target.value) })} title="Plage du pitch">
          {[0.08, 0.16, 0.5].map((r) => (
            <option key={r} value={r}>±{r * 100}%</option>
          ))}
        </select>
      </div>
      <div className={`flex w-[58px] flex-col ${dense ? 'gap-0.5 [&_.btn]:!h-[21px]' : 'gap-1'}`}>
        <button className={`btn !h-7 !px-1 ${keylock ? 'on' : ''}`} onClick={() => fire('deck.keylock', { deck, on: !keylock })} title="Key lock (master tempo) : tempo modifié sans changer la tonalité">
          KEY
        </button>
        <div className="flex gap-0.5">
          <button className="btn !h-6 flex-1 !px-0" onClick={() => fire('deck.key_shift', { deck, semitones: Math.max(-12, keyShift - 1) })} title="Tonalité −1 demi-ton">♭</button>
          <button className="btn !h-6 flex-1 !px-0" onClick={() => fire('deck.key_shift', { deck, semitones: Math.min(12, keyShift + 1) })} title="Tonalité +1 demi-ton">♯</button>
        </div>
        <button className={`btn !h-6 !px-0 !text-[9px] ${dense ? 'hidden' : ''}`} onClick={() => fire('deck.key_shift', { deck, semitones: 0 })} disabled={!keyShift}>
          {keyShift ? `${keyShift > 0 ? '+' : ''}${keyShift} st` : 'KEY 0'}
        </button>
        <div className="flex gap-0.5">
          <button className="btn !h-7 flex-1 !px-0" onPointerDown={() => bend(-1)} onPointerUp={() => bend(0)} onPointerLeave={() => bend(0)} title="Pitch bend − (maintenir)">
            ◀
          </button>
          <button className="btn !h-7 flex-1 !px-0" onPointerDown={() => bend(1)} onPointerUp={() => bend(0)} onPointerLeave={() => bend(0)} title="Pitch bend + (maintenir)">
            ▶
          </button>
        </div>
        <button className={`btn !h-6 !px-0 ${quantize ? 'on' : ''}`} onClick={() => fire('deck.quantize', { deck, on: !quantize })} title="Quantize : cues et loops calés sur la grille">
          Q
        </button>
        <button className="btn !h-6 !px-0 !text-[9px]" onClick={() => fire('deck.jog_mode', { deck, mode: vinyl ? 'cdj' : 'vinyl' })} title="Mode jog : Vinyl (scratch) / CDJ (pitch bend)" data-testid={`jogmode-${deck}`}>
          {vinyl ? 'VINYL' : 'CDJ'}
        </button>
        <button className={`btn !h-6 !px-0 !text-[9px] ${dense ? 'hidden' : ''}`} onClick={() => fire('deck.pitch', { deck, pitch: 0 })} title="Pitch à 0">
          ±0
        </button>
      </div>
    </div>
  );
}

function HotCues({ deck, dense }: { deck: number; dense?: boolean }) {
  const [mode] = usePadMode(deck);
  if (mode !== 'hotcue') return <AltPads deck={deck} mode={mode} dense={dense} />;
  return <HotCuePads deck={deck} dense={dense} />;
}

function HotCuePads({ deck, dense }: { deck: number; dense?: boolean }) {
  const cues = useEngine((s) => s.status?.decks[deck]?.hot_cues ?? NO_CUES);
  const meta = useEngine((s) => s.decks[deck].hotCues);
  const shift = useUi((s) => s.shift);
  const [edit, setEdit] = useState<number | null>(null);
  return (
    <div className="relative grid grid-cols-8 gap-1" data-testid={`hotcues-${deck}`}>
      {Array.from({ length: 8 }, (_, i) => {
        const set = cues[i] != null;
        const m = meta.find((c) => c.slot === i);
        const color = m?.color || '#3b82f6';
        return (
          <button
            key={i}
            className={`btn ${dense ? '!h-7' : '!h-9'} !px-0 !text-[11px]`}
            style={set ? { background: `linear-gradient(180deg, ${color}, color-mix(in srgb, ${color} 55%, black))`, color: '#fff', boxShadow: `0 0 10px -3px ${color}` } : {}}
            title={set ? `${m?.name || 'Hot cue ' + (i + 1)} — ${fmtTime(cues[i] ?? 0)} (Maj+clic : supprimer, clic droit : renommer)` : `Hot cue ${i + 1} (vide : clic pour poser)`}
            onPointerDown={(e) => {
              if (e.button !== 0) return;
              if (e.shiftKey || shift) fire('deck.hotcue', { deck, slot: i, action: 'delete' });
              else fire('deck.hotcue', { deck, slot: i, action: 'press' });
            }}
            onPointerUp={(e) => !e.shiftKey && fire('deck.hotcue', { deck, slot: i, action: 'release' })}
            onContextMenu={(e) => {
              e.preventDefault();
              if (set) setEdit(i);
            }}
            data-testid={`hotcue-${deck}-${i}`}
          >
            <span className="truncate px-0.5">{set && m?.name ? m.name : 'ABCDEFGH'[i]}</span>
          </button>
        );
      })}
      {edit !== null && <HotCueEditor deck={deck} slot={edit} onClose={() => setEdit(null)} />}
    </div>
  );
}

const PALETTE = ['#ef4444', '#f97316', '#eab308', '#22c55e', '#14b8a6', '#3b82f6', '#8b5cf6', '#ec4899', '#f5f5f5'];

function HotCueEditor({ deck, slot, onClose }: { deck: number; slot: number; onClose(): void }) {
  const m = useEngine.getState().decks[deck].hotCues.find((c) => c.slot === slot);
  const [name, setName] = useState(m?.name ?? '');
  const [color, setColor] = useState(m?.color ?? '#3b82f6');
  const save = async () => {
    try {
      await call('deck.hotcue_meta', { deck, slot, name, color });
    } catch (e: any) {
      useUi.getState().toast('error', e?.message ?? String(e));
    }
    onClose();
  };
  return (
    <div className="panel absolute bottom-11 left-0 z-30 flex w-64 flex-col gap-2 p-2" onKeyDown={(e) => e.key === 'Enter' && save()}>
      <span className="label">Hot cue {slot + 1}</span>
      <input className="input" autoFocus value={name} maxLength={32} placeholder="Nom (facultatif)" onChange={(e) => setName(e.target.value)} />
      <div className="flex flex-wrap gap-1">
        {PALETTE.map((c) => (
          <button key={c} className="h-5 w-5 rounded" style={{ background: c, outline: c === color ? '2px solid white' : 'none' }} onClick={() => setColor(c)} />
        ))}
      </div>
      <div className="flex justify-end gap-1">
        <button className="btn" onClick={onClose}>Annuler</button>
        <button className="btn on" onClick={save}>OK</button>
      </div>
    </div>
  );
}

function Loops({ deck, color, dense }: { deck: number; color: string; dense?: boolean }) {
  const s = useEngine((st) => st.status?.decks[deck]);
  const saved = useEngine((st) => st.decks[deck].loops);
  const [jump, setJump] = useState(4);
  const active = s?.loop_active ?? false;
  const len = s && s.bpm > 0 && s.loop_end > s.loop_start ? ((s.loop_end - s.loop_start) * s.bpm) / 60 : 0;
  const saveLoop = async () => {
    try {
      const r = await call<any>('deck.loop_save', { deck, slot: saved.length ? Math.max(...saved.map((l) => l.slot)) + 1 : 0, name: `Loop ${beatLabel(Math.round(len * 100) / 100)}` });
      useEngine.getState().setDeck(deck, { loops: r.loops });
    } catch (e: any) {
      useUi.getState().toast('warning', e?.message ?? String(e));
    }
  };
  if (dense)
    return (
      <div className="flex gap-0.5 [&_.btn]:!h-6 [&_.btn]:!px-0 [&_.btn]:!text-[9.5px]" style={{ ['--accent' as any]: 'var(--color-turq)' }}>
        {[0.5, 1, 2, 4, 8, 16].map((b) => (
          <button key={b} className={`btn flex-1 ${active && Math.abs(len - b) < 0.01 ? 'on' : ''}`} onClick={() => fire('deck.auto_loop', { deck, beats: b })} data-testid={`autoloop-${deck}-${b}`} title={`Boucle ${beatLabel(b)} temps`}>
            {beatLabel(b)}
          </button>
        ))}
        <button className={`btn flex-1 ${s && s.loop_in_pending >= 0 ? 'on' : ''}`} onClick={() => fire('deck.loop_in', { deck })}>IN</button>
        <button className="btn flex-1" onClick={() => fire('deck.loop_out', { deck })}>OUT</button>
        <button className={`btn flex-[1.6] ${active ? 'on' : ''}`} onClick={() => fire('deck.loop_toggle', { deck })} data-testid={`reloop-${deck}`}>{active ? 'EXIT' : 'RELOOP'}</button>
        <button className="btn flex-1" onClick={() => fire('deck.loop_scale', { deck, factor: 0.5 })}>½</button>
        <button className="btn flex-1" onClick={() => fire('deck.loop_scale', { deck, factor: 2 })}>×2</button>
        <button className="btn flex-1" onClick={() => fire('deck.beat_jump', { deck, beats: -jump })} title="Beat jump arrière (4 temps)" data-testid={`jumpback-${deck}`} style={{ ['--accent' as any]: color }}>◀◀</button>
        <button className="btn flex-1" onClick={() => fire('deck.beat_jump', { deck, beats: jump })} title="Beat jump avant (4 temps)" data-testid={`jumpfwd-${deck}`}>▶▶</button>
      </div>
    );
  return (
    <div className="flex flex-col gap-1" style={{ ['--accent' as any]: 'var(--color-turq)' }}>
      <div className="grid grid-cols-8 gap-1">
        {LOOP_SIZES.map((b) => (
          <button key={b} className={`btn !h-7 !px-0 !text-[10px] ${active && Math.abs(len - b) < 0.01 ? 'on' : ''}`} onClick={() => fire('deck.auto_loop', { deck, beats: b })} data-testid={`autoloop-${deck}-${b}`}>
            {beatLabel(b)}
          </button>
        ))}
      </div>
      <div className="flex gap-1">
        <button className={`btn !h-7 flex-1 !px-0 ${s && s.loop_in_pending >= 0 ? 'on' : ''}`} onClick={() => fire('deck.loop_in', { deck })}>IN</button>
        <button className="btn !h-7 flex-1 !px-0" onClick={() => fire('deck.loop_out', { deck })}>OUT</button>
        <button className={`btn !h-7 flex-[1.4] !px-0 ${active ? 'on' : ''}`} onClick={() => fire('deck.loop_toggle', { deck })} data-testid={`reloop-${deck}`}>
          {active ? 'EXIT' : 'RELOOP'}
        </button>
        <button className="btn !h-7 flex-1 !px-0" onClick={() => fire('deck.loop_scale', { deck, factor: 0.5 })}>½</button>
        <button className="btn !h-7 flex-1 !px-0" onClick={() => fire('deck.loop_scale', { deck, factor: 2 })}>×2</button>
        <button className="btn !h-7 flex-1 !px-0" onClick={saveLoop} title="Mémoriser la boucle" disabled={!s || s.loop_end <= s.loop_start}>
          ★
        </button>
        <div className="w-1" />
        <button className="btn !h-7 flex-1 !px-0" onClick={() => fire('deck.beat_jump', { deck, beats: -jump })} title="Beat jump arrière" style={{ ['--accent' as any]: color }} data-testid={`jumpback-${deck}`}>
          ◀◀
        </button>
        <select className="input !h-7 !w-[52px] !px-0.5 !text-[10px]" value={jump} onChange={(e) => setJump(Number(e.target.value))} title="Taille du beat jump (temps)">
          {[1, 2, 4, 8, 16, 32].map((b) => (
            <option key={b} value={b}>{b}</option>
          ))}
        </select>
        <button className="btn !h-7 flex-1 !px-0" onClick={() => fire('deck.beat_jump', { deck, beats: jump })} title="Beat jump avant" data-testid={`jumpfwd-${deck}`}>
          ▶▶
        </button>
      </div>
      {saved.length > 0 && (
        <div className="flex flex-wrap gap-1">
          {saved.map((l) => (
            <button
              key={l.slot}
              className="btn !h-5 !px-1.5 !text-[9px] !normal-case"
              onClick={() => fire('deck.loop_set', { deck, start: l.start, end: l.end, active: true })}
              onContextMenu={async (e) => {
                e.preventDefault();
                const r = await call<any>('deck.loop_delete', { deck, slot: l.slot });
                useEngine.getState().setDeck(deck, { loops: r.loops });
              }}
              title={`${fmtTime(l.start)} → ${fmtTime(l.end)} (clic droit : supprimer)`}
            >
              {l.name || `Loop ${l.slot + 1}`}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

function FxPopover({ deck }: { deck: number }) {
  const [open, setOpen] = useState(false);
  const fx = useEngine((st) => st.fx[deck]);
  const anyOn = fx.some((f) => f.on);
  return (
    <div className="relative">
      <button className={`btn !h-6 w-full !text-[10px] ${anyOn ? 'on' : ''}`} style={{ ['--accent' as any]: 'var(--color-violet)' }} onClick={() => setOpen(!open)} data-testid={`fx-toggle-${deck}`}>
        FX {open ? '▴' : '▾'}
      </button>
      {open && (
        <div className={`panel absolute top-7 z-30 w-[330px] p-2 ${deck === 1 ? 'right-0' : 'left-0'}`}>
          <FxUnit unit={deck} />
        </div>
      )}
    </div>
  );
}

export const DeckControls = memo(function DeckControls({ deck }: { deck: number }) {
  const color = useDeckColor(deck);
  const mirror = deck === 1;
  const dense = useDense();
  if (dense) {
    return (
      <div className="panel flex min-w-0 flex-1 flex-col gap-1 p-1.5" onPointerDown={() => useUi.setState({ focusedDeck: deck })} data-testid={`deck-${deck}`}>
        <div className={`flex items-start justify-between gap-2 ${mirror ? 'flex-row-reverse' : ''}`}>
          <div className="flex gap-1.5">
            <Transport deck={deck} color={color} dense />
            <PitchSection deck={deck} color={color} dense />
          </div>
          <div className="flex flex-col items-center gap-1">
            <JogWheel deck={deck} size={116} />
            <div className="w-[116px]">
              <FxPopover deck={deck} />
            </div>
          </div>
        </div>
        <DeckToolbar deck={deck} dense />
        <HotCues deck={deck} dense />
        <Loops deck={deck} color={color} dense />
      </div>
    );
  }
  const jog = (
    <div className="flex flex-col items-center justify-center">
      <JogWheel deck={deck} size={176} />
    </div>
  );
  const side = (
    <div className="flex gap-2">
      <Transport deck={deck} color={color} />
      <PitchSection deck={deck} color={color} />
    </div>
  );
  return (
    <div className="panel flex min-w-0 flex-1 flex-col gap-2 p-2" onPointerDown={() => useUi.setState({ focusedDeck: deck })} data-testid={`deck-${deck}`}>
      <div className={`flex flex-wrap items-start justify-between gap-2 ${mirror ? 'flex-row-reverse' : ''}`}>
        {side}
        {jog}
        <div className="min-w-[290px] flex-1">
          <FxUnit unit={deck} />
        </div>
      </div>
      <DeckToolbar deck={deck} />
      <HotCues deck={deck} />
      <Loops deck={deck} color={color} />
    </div>
  );
});
