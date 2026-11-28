// FX unit: 3 slots per deck, each with effect type, ON, Dry/Wet, two
// effect-specific parameters and BPM-synced time (beats).
import { memo } from 'react';
import { useEngine } from '../store/engine';
import { Knob } from './controls';

export const EFFECTS: Record<string, { label: string; p1: string; p2: string; timed: boolean }> = {
  echo: { label: 'Echo', p1: 'Feedback', p2: 'Tone', timed: true },
  delay: { label: 'Delay', p1: 'Feedback', p2: 'Width', timed: true },
  reverb: { label: 'Reverb', p1: 'Size', p2: 'Damp', timed: false },
  filter: { label: 'Filter', p1: 'Cutoff', p2: 'Reso', timed: true },
  flanger: { label: 'Flanger', p1: 'Depth', p2: 'Feedb.', timed: true },
  phaser: { label: 'Phaser', p1: 'Depth', p2: 'Feedb.', timed: true },
  noise: { label: 'Noise', p1: 'Level', p2: 'Color', timed: false },
};

const BEATS = [0.125, 0.25, 0.5, 0.75, 1, 2, 4, 8];
const bl = (b: number) => (b === 0.75 ? '3/4' : b < 1 ? `1/${1 / b}` : String(b));

export const FxUnit = memo(function FxUnit({ unit }: { unit: number }) {
  const slots = useEngine((s) => s.fx[unit]);
  const setFx = useEngine((s) => s.setFx);
  return (
    <div className="flex flex-col gap-1" data-testid={`fx-${unit}`}>
      <span className="label">Effets {unit === 0 ? 'A' : 'B'}</span>
      {slots.map((s, i) => {
        const def = EFFECTS[s.kind] ?? EFFECTS.echo;
        return (
          <div key={i} className="flex items-center gap-1.5 rounded-md border border-ink-600 bg-ink-900/60 px-1.5 py-1" style={{ ['--accent' as any]: 'var(--color-violet)' }}>
            <button className={`btn !h-7 !w-9 !px-0 ${s.on ? 'on' : ''}`} onClick={() => setFx(unit, i, { kind: s.kind, on: !s.on })} data-testid={`fx-on-${unit}-${i}`}>
              {i + 1}
            </button>
            <div className="flex min-w-0 flex-col gap-0.5">
              <select className="input !h-6 !w-[72px] !px-1 !text-[10px]" value={s.kind} onChange={(e) => setFx(unit, i, { kind: e.target.value })} data-testid={`fx-kind-${unit}-${i}`}>
                {Object.entries(EFFECTS).map(([k, v]) => (
                  <option key={k} value={k}>{v.label}</option>
                ))}
              </select>
              <select className="input !h-6 !w-[72px] !px-1 !text-[10px]" value={s.beats} disabled={!def.timed} onChange={(e) => setFx(unit, i, { beats: Number(e.target.value) })} title="Durée synchronisée au BPM (temps)">
                {BEATS.map((b) => (
                  <option key={b} value={b}>{bl(b)} temps</option>
                ))}
              </select>
            </div>
            <Knob size={30} value={s.wet} bipolar={false} onChange={(v) => setFx(unit, i, { wet: v })} label="Wet" color="var(--color-violet)" />
            <Knob size={30} value={s.p1} bipolar={false} onChange={(v) => setFx(unit, i, { p1: v })} label={def.p1} color="var(--color-violet)" />
            <Knob size={30} value={s.p2} bipolar={false} onChange={(v) => setFx(unit, i, { p2: v })} label={def.p2} color="var(--color-violet)" />
          </div>
        );
      })}
    </div>
  );
});
