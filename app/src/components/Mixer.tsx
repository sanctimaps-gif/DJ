// Two-channel mixer: gain, 3-band EQ (kill), filter, PFL, fader, VU, clip;
// crossfader with curves; master, cue mix and headphone level.
import { memo } from 'react';
import { eqKnobLabel } from '../lib/format';
import { setCrossfader, setEqKnob, setFilterKnob, setGainKnob, setMixer, setVolume, togglePfl } from '../store/actions';
import { useEngine } from '../store/engine';
import { useUi } from '../store/ui';
import { HorizontalFader, Knob, VerticalFader, VuMeter } from './controls';
import { useDense } from '../lib/useViewport';

const masterSrc = (s: any) => s.mixer.master_meter;
const deckSrc = [(s: any) => s.decks[0].meter, (s: any) => s.decks[1].meter];

const Strip = memo(function Strip({ ch }: { ch: number }) {
  const m = useEngine((s) => s.mixer);
  const color = useUi((s) => (ch === 0 ? s.prefs.deckColorA : s.prefs.deckColorB));
  const filterLabel = m.filter[ch] < 0.48 ? 'LPF' : m.filter[ch] > 0.52 ? 'HPF' : 'Filter';
  const dense = useDense();
  const ks = dense ? 21 : 28;
  const fh = dense ? 122 : 190;
  const knobs = (
    <div className="flex flex-col items-center gap-0">
      <Knob size={ks} value={m.gain[ch]} onChange={(v) => setGainKnob(ch, v)} label="Gain" display={eqKnobLabel(m.gain[ch])} color={color} testId={`gain-${ch}`} />
      <Knob size={ks} value={m.high[ch]} onChange={(v) => setEqKnob('high', ch, v)} label="High" display={eqKnobLabel(m.high[ch])} color={color} kill testId={`eq-high-${ch}`} />
      <Knob size={ks} value={m.mid[ch]} onChange={(v) => setEqKnob('mid', ch, v)} label="Mid" display={eqKnobLabel(m.mid[ch])} color={color} kill testId={`eq-mid-${ch}`} />
      <Knob size={ks} value={m.low[ch]} onChange={(v) => setEqKnob('low', ch, v)} label="Low" display={eqKnobLabel(m.low[ch])} color={color} kill testId={`eq-low-${ch}`} />
      <Knob size={ks} value={m.filter[ch]} onChange={(v) => setFilterKnob(ch, v)} label={filterLabel} color="var(--color-turq)" testId={`filter-${ch}`} />
    </div>
  );
  const fader = (
    <div className="flex flex-col items-center gap-1">
      <span className="text-[11px] font-black" style={{ color }}>{ch === 0 ? 'A' : 'B'}</span>
      <div className={`flex items-end gap-1 ${ch === 1 ? 'flex-row-reverse' : ''}`}>
        <VuMeter source={deckSrc[ch]} height={fh} testId={`vu-${ch}`} />
        <VerticalFader value={m.volume[ch]} onChange={(v) => setVolume(ch, v)} height={fh} width={28} color={color} testId={`volume-${ch}`} label={`Volume ${ch ? 'B' : 'A'}`} />
      </div>
      <button className={`btn ${dense ? '!h-5 !text-[9px]' : '!h-6'} !w-full !px-0 ${m.pfl[ch] ? 'on' : ''}`} style={{ ['--accent' as any]: '#f59e0b' }} onClick={() => togglePfl(ch)} title="Préécoute casque (PFL)" data-testid={`pfl-${ch}`}>
        🎧 CUE
      </button>
    </div>
  );
  return (
    <div className={`flex items-start gap-1.5 ${ch === 1 ? 'flex-row-reverse' : ''}`} data-testid={`strip-${ch}`}>
      {knobs}
      {fader}
    </div>
  );
});

export const Mixer = memo(function Mixer() {
  const m = useEngine((s) => s.mixer);
  const setM = useEngine((s) => s.setMixer);
  const audio = useEngine((s) => s.audio);
  const limiterGain = useEngine((s) => s.status?.mixer.limiter_gain ?? 1);
  const dense = useDense();
  return (
    <div className={`panel flex w-[330px] shrink-0 flex-col ${dense ? 'gap-0.5 p-1.5' : 'gap-1 p-2'}`} data-testid="mixer">
      <div className="flex items-start justify-between">
        <Strip ch={0} />
        <div className="flex flex-col items-center gap-1">
          <Knob size={dense ? 24 : 30} value={m.master} bipolar={false} center={0.8} onChange={(v) => { setM('master', v); setMixer('master', v); }} label="Master" color="var(--color-turq)" testId="master" />
          <VuMeter source={masterSrc} height={dense ? 34 : 64} testId="vu-master" />
          <span className={`lcd text-[9px] ${limiterGain < 0.97 ? 'text-warn' : 'text-ink-400'}`} title="Réduction de gain du limiteur Master (protection anti-saturation)">
            LIM {limiterGain < 0.999 ? `${(20 * Math.log10(Math.max(limiterGain, 1e-4))).toFixed(1)}dB` : '0dB'}
          </span>
          <div className="flex flex-col items-center gap-0 rounded-md border border-ink-600 px-1 py-1">
            <span className="label">Casque</span>
            <Knob size={dense ? 19 : 24} value={m.cueMix} bipolar={false} onChange={(v) => { setM('cueMix', v); setMixer('cue_mix', v); }} label="Cue↔Mst" color="#f59e0b" />
            <Knob size={dense ? 19 : 24} value={m.headphone} bipolar={false} center={0.8} onChange={(v) => { setM('headphone', v); setMixer('headphone', v); }} label="Vol." color="#f59e0b" />
            <button className={`btn !h-5 !px-1.5 !text-[9px] ${m.splitCue ? 'on' : ''}`} onClick={() => { setM('splitCue', !m.splitCue); setMixer('split_cue', !m.splitCue); }} title="Split cue : préécoute à gauche, Master à droite (casque mono)">
              Split
            </button>
          </div>
          {audio && !audio.cue_available && !dense && (
            <span className="max-w-[80px] text-center text-[9px] leading-tight text-warn" title={audio.cue_message} data-testid="cue-unavailable">
              ⚠ Pas de sortie casque dédiée
            </span>
          )}
        </div>
        <Strip ch={1} />
      </div>
      <div className={`flex w-full items-center gap-1 ${dense ? 'flex-row justify-between [&_.btn]:!h-5 [&_.btn]:!px-1.5 [&_.btn]:!text-[8.5px]' : 'flex-col'}`}>
        <HorizontalFader value={m.crossfader} center={0.5} onChange={setCrossfader} width={dense ? 230 : 300} height={dense ? 22 : 26} testId="crossfader" label="Crossfader" />
        {dense && (
          <select
            className="input !h-5 !w-[78px] !px-0.5 !text-[9px]"
            value={m.curve}
            onChange={(e) => {
              const c = e.target.value as 'smooth' | 'sharp' | 'custom';
              setM('curve', c);
              setMixer('xf_curve', c, undefined, { custom: m.curveCustom, reverse: m.reverse });
            }}
            title="Courbe du crossfader"
            data-testid="xf-curve-select"
          >
            <option value="smooth">Progressive</option>
            <option value="sharp">Rapide</option>
            <option value="custom">Perso</option>
          </select>
        )}
        <div className={`flex items-center gap-1 ${dense ? 'hidden' : ''}`}>
          {(['smooth', 'sharp', 'custom'] as const).map((c) => (
            <button
              key={c}
              className={`btn !h-5 !px-2 !text-[9px] ${m.curve === c ? 'on' : ''}`}
              onClick={() => {
                setM('curve', c);
                setMixer('xf_curve', c, undefined, { custom: m.curveCustom, reverse: m.reverse });
              }}
              data-testid={`xf-${c}`}
            >
              {c === 'smooth' ? 'Progressive' : c === 'sharp' ? 'Rapide' : 'Perso'}
            </button>
          ))}
          <button className={`btn !h-5 !px-2 !text-[9px] ${m.reverse ? 'on' : ''}`} onClick={() => { setM('reverse', !m.reverse); setMixer('xf_curve', m.curve, undefined, { custom: m.curveCustom, reverse: !m.reverse }); }} title="Inverser (hamster)">
            ⇄
          </button>
          {m.curve === 'custom' && (
            <input
              type="range"
              className="hslider w-[90px]"
              min={0}
              max={1}
              step={0.01}
              value={m.curveCustom}
              onChange={(e) => {
                const v = Number(e.target.value);
                setM('curveCustom', v);
                setMixer('xf_curve', 'custom', undefined, { custom: v, reverse: m.reverse });
              }}
              title="Courbe personnalisée : gauche = linéaire, droite = coupure franche"
            />
          )}
        </div>
      </div>
    </div>
  );
});
