// Rekordbox-style deck tools: performance pad modes (HOT CUE / BEAT JUMP /
// BEAT LOOP), SLIP, KEY SYNC, MASTER, TAP, vinyl BRAKE, and stem mutes.
import { memo, useEffect, useRef, useState } from 'react';
import { call, fire } from '../lib/engine';
import { parseCamelot, camelotToKeyName } from '../lib/harmonic';
import { useEngine } from '../store/engine';
import { useUi } from '../store/ui';

export type PadMode = 'hotcue' | 'jump' | 'loop';
const padModes: Record<number, PadMode> = { 0: 'hotcue', 1: 'hotcue' };
const listeners = new Set<() => void>();
export function usePadMode(deck: number): [PadMode, (m: PadMode) => void] {
  const [, force] = useState(0);
  useEffect(() => {
    const f = () => force((x) => x + 1);
    listeners.add(f);
    return () => {
      listeners.delete(f);
    };
  }, []);
  return [padModes[deck], (m) => { padModes[deck] = m; listeners.forEach((l) => l()); }];
}

const PC: Record<string, number> = { C: 0, 'C#': 1, Db: 1, D: 2, 'D#': 3, Eb: 3, E: 4, F: 5, 'F#': 6, Gb: 6, G: 7, 'G#': 8, Ab: 8, A: 9, 'A#': 10, Bb: 10, B: 11 };
/** Pitch class of the relative major of a Camelot key (so A/B keys compare). */
function majorPc(cam: string): number | null {
  const k = parseCamelot(cam);
  if (!k) return null;
  const name = camelotToKeyName(cam);
  const minor = name.endsWith('m');
  const pc = PC[minor ? name.slice(0, -1) : name];
  if (pc === undefined) return null;
  return minor ? (pc + 3) % 12 : pc;
}

/** KEY SYNC: transposes this deck so its key matches the other deck's key. */
export function keySync(deck: number) {
  const st = useEngine.getState();
  const me = st.decks[deck].track?.camelot ?? '';
  const other = st.decks[1 - deck].track?.camelot ?? '';
  const s = st.status?.decks;
  const a = majorPc(me);
  const b = majorPc(other);
  if (a == null || b == null || !s) {
    useUi.getState().toast('info', 'KEY SYNC : tonalité inconnue sur une des platines.');
    return;
  }
  const shiftOf = (d: number) => s[d].key_shift + (s[d].keylock ? 0 : 12 * Math.log2(1 + s[d].pitch));
  const tempoShiftMine = s[deck].keylock ? 0 : 12 * Math.log2(1 + s[deck].pitch);
  let diff = b + shiftOf(1 - deck) - a - tempoShiftMine;
  diff = ((((diff + 6) % 12) + 12) % 12) - 6;
  const semis = Math.round(diff * 100) / 100;
  fire('deck.key_shift', { deck, semitones: semis });
  useUi.getState().toast('success', `KEY SYNC platine ${deck ? 'B' : 'A'} : ${semis > 0 ? '+' : ''}${semis.toFixed(1)} demi-ton(s)`);
}

const taps: Record<number, number[]> = { 0: [], 1: [] };
function tap(deck: number) {
  const now = performance.now();
  const t = taps[deck].filter((x) => now - x < 2500);
  t.push(now);
  taps[deck] = t.slice(-8);
  if (taps[deck].length >= 4) {
    const iv = taps[deck].slice(1).map((x, i) => x - taps[deck][i]);
    const bpm = Math.round((60000 / (iv.reduce((s, x) => s + x, 0) / iv.length)) * 100) / 100;
    const id = useEngine.getState().decks[deck].track?.id;
    if (id && bpm > 40 && bpm < 300) {
      void call('library.set_bpm', { id, bpm }).then(() => useUi.getState().toast('success', `TAP : ${bpm.toFixed(2)} BPM (platine ${deck ? 'B' : 'A'})`));
    }
  }
}

export const DeckToolbar = memo(function DeckToolbar({ deck, dense }: { deck: number; dense?: boolean }) {
  const s = useEngine((st) => st.status?.decks[deck]);
  const otherLock = useEngine((st) => st.status?.decks[1 - deck]?.sync_lock ?? false);
  const [mode, setMode] = usePadMode(deck);
  const loaded = s?.loaded ?? false;
  const isMaster = loaded && otherLock;
  const tapFlash = useRef(0);
  return (
    <div className={`flex gap-0.5 [&_.btn]:!px-0 ${dense ? '[&_.btn]:!h-5 [&_.btn]:!text-[8.5px]' : '[&_.btn]:!h-6 [&_.btn]:!text-[9.5px]'}`} data-testid={`decktools-${deck}`}>
      {(['hotcue', 'jump', 'loop'] as PadMode[]).map((m) => (
        <button key={m} className={`btn flex-[1.3] ${mode === m ? 'on' : ''}`} style={{ ['--accent' as any]: '#64748b' }} onClick={() => setMode(m)} data-testid={`padmode-${deck}-${m}`}>
          {m === 'hotcue' ? 'HOT CUE' : m === 'jump' ? 'BEAT JUMP' : 'BEAT LOOP'}
        </button>
      ))}
      <div className="w-1" />
      <button className={`btn flex-1 ${s?.slip ? 'on' : ''}`} style={{ ['--accent' as any]: '#f43f5e' }} onClick={() => fire('deck.slip', { deck, on: !s?.slip })} title="SLIP : la lecture continue en arrière-plan pendant scratch, boucle ou hot cue maintenu" data-testid={`slip-${deck}`}>
        {s?.slip_active ? 'SLIP●' : 'SLIP'}
      </button>
      <button className="btn flex-[1.3]" disabled={!loaded} onClick={() => keySync(deck)} title="KEY SYNC : accorde la tonalité sur l’autre platine" data-testid={`keysync-${deck}`}>KEY SYNC</button>
      <button className={`btn flex-[1.2] ${isMaster ? 'on' : ''}`} style={{ ['--accent' as any]: '#f59e0b' }} disabled={!loaded} onClick={() => fire('deck.sync_lock', { deck: 1 - deck, on: !otherLock })} title="MASTER : l’autre platine suit le tempo de celle-ci (BEAT SYNC)" data-testid={`master-${deck}`}>
        MASTER
      </button>
      <button className="btn flex-1" disabled={!loaded} onClick={() => { tap(deck); tapFlash.current++; }} title="TAP : tapez au moins 4 fois en rythme pour corriger le BPM" data-testid={`tap-${deck}`}>TAP</button>
      <button className={`btn flex-1 ${s?.braking ? 'on' : ''}`} style={{ ['--accent' as any]: '#a855f7' }} disabled={!s?.playing} onClick={() => fire('deck.brake', { deck, seconds: 1.5 })} title="VINYL BRAKE : ralentit jusqu’à l’arrêt" data-testid={`brake-${deck}`}>BRAKE</button>
    </div>
  );
});

const STEMS = [
  ['vocal', 'VOCAL', '#22c55e'],
  ['inst', 'INST', '#ef4444'],
  ['bass', 'BASS', '#ec4899'],
  ['drums', 'DRUMS', '#3b82f6'],
] as const;
const stemState: Record<number, Record<string, boolean>> = { 0: {}, 1: {} };

/** Stem mutes (approximate DSP isolation, not AI separation). */
export const StemButtons = memo(function StemButtons({ deck }: { deck: number }) {
  const [, force] = useState(0);
  return (
    <div className="flex shrink-0 gap-0.5" title="Isolation approximative (filtres, pas d’IA) : coupe voix, instruments, basse ou batterie">
      {STEMS.map(([id, label, color]) => {
        const muted = !!stemState[deck][id];
        return (
          <button
            key={id}
            className="h-[18px] rounded border px-1 text-[8.5px] font-bold"
            style={{ borderColor: color, color: muted ? '#fff' : color, background: muted ? '#0008' : 'transparent', textDecoration: muted ? 'line-through' : 'none', opacity: muted ? 0.6 : 1 }}
            onClick={() => {
              stemState[deck][id] = !muted;
              fire('deck.stem', { deck, stem: id, muted: !muted });
              force((x) => x + 1);
            }}
            data-testid={`stem-${deck}-${id}`}
          >
            {label}
          </button>
        );
      })}
    </div>
  );
});

const JUMPS = [-1, 1, -4, 4, -8, 8, -16, 16];
const LOOPS = [0.25, 0.5, 1, 2, 4, 8, 16, 32];

/** BEAT JUMP / BEAT LOOP pads (HOT CUE pads are rendered by Deck.tsx). */
export function AltPads({ deck, mode, dense }: { deck: number; mode: PadMode; dense?: boolean }) {
  const s = useEngine((st) => st.status?.decks[deck]);
  const loaded = s?.loaded ?? false;
  const len = s && s.bpm > 0 && s.loop_end > s.loop_start ? ((s.loop_end - s.loop_start) * s.bpm) / 60 : 0;
  const h = dense ? '!h-7' : '!h-9';
  if (mode === 'jump')
    return (
      <div className="grid grid-cols-8 gap-1">
        {JUMPS.map((b) => (
          <button key={b} className={`btn ${h} !px-0 !text-[11px]`} style={{ color: '#fb923c' }} disabled={!loaded} onClick={() => fire('deck.beat_jump', { deck, beats: b })} data-testid={`padjump-${deck}-${b}`}>
            {b < 0 ? `◀ ${-b}` : `${b} ▶`}
          </button>
        ))}
      </div>
    );
  return (
    <div className="grid grid-cols-8 gap-1" style={{ ['--accent' as any]: 'var(--color-turq)' }}>
      {LOOPS.map((b) => (
        <button key={b} className={`btn ${h} !px-0 !text-[11px] ${s?.loop_active && Math.abs(len - b) < 0.01 ? 'on' : ''}`} disabled={!loaded} onClick={() => fire('deck.auto_loop', { deck, beats: b })} data-testid={`padloop-${deck}-${b}`}>
          {b < 1 ? `1/${1 / b}` : b}
        </button>
      ))}
    </div>
  );
}
