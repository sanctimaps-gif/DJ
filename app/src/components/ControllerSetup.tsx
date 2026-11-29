// "Configurer ma platine": guided setup for ANY MIDI controller (the user
// moves each control when asked; the control type is detected automatically),
// plus import of Mixxx mappings (*.midi.xml) published for most controllers.
import { useEffect, useRef, useState } from 'react';
import { bridge, call, fire } from '../lib/engine';
import { classify, parseMixxx } from '../lib/mixxx';
import { savePersonalProfile } from '../lib/midiProfiles';
import type { MappingEntry } from '../lib/types';
import { useEngine } from '../store/engine';
import { useUi } from '../store/ui';

type Want = 'button' | 'absolute' | 'relative';
interface Step {
  action: string;
  label: string;
  want: Want;
}

const deckSteps = (d: 'a' | 'b', L: string): Step[] => [
  { action: `deck.${d}.play`, label: `Platine ${L} : appuyez sur PLAY`, want: 'button' },
  { action: `deck.${d}.cue`, label: `Platine ${L} : appuyez sur CUE`, want: 'button' },
  { action: `deck.${d}.sync`, label: `Platine ${L} : appuyez sur SYNC`, want: 'button' },
  { action: `deck.${d}.jog_touch`, label: `Platine ${L} : posez la main sur le dessus du jog (sans tourner)`, want: 'button' },
  { action: `deck.${d}.jog`, label: `Platine ${L} : tournez le jog (par le dessus)`, want: 'relative' },
  { action: `deck.${d}.pitch`, label: `Platine ${L} : bougez le fader de TEMPO`, want: 'absolute' },
  { action: `deck.${d}.volume`, label: `Platine ${L} : bougez le fader de VOLUME`, want: 'absolute' },
  { action: `deck.${d}.gain`, label: `Platine ${L} : tournez le bouton GAIN / TRIM`, want: 'absolute' },
  { action: `deck.${d}.eq_high`, label: `Platine ${L} : tournez l’EQ HIGH (aigus)`, want: 'absolute' },
  { action: `deck.${d}.eq_mid`, label: `Platine ${L} : tournez l’EQ MID (médiums)`, want: 'absolute' },
  { action: `deck.${d}.eq_low`, label: `Platine ${L} : tournez l’EQ LOW (basses)`, want: 'absolute' },
  { action: `deck.${d}.filter`, label: `Platine ${L} : tournez le FILTRE`, want: 'absolute' },
  { action: `deck.${d}.pfl`, label: `Platine ${L} : appuyez sur le bouton CASQUE (CUE / PFL)`, want: 'button' },
  { action: `deck.${d}.load`, label: `Appuyez sur LOAD de la platine ${L}`, want: 'button' },
  { action: `deck.${d}.loop_in`, label: `Platine ${L} : appuyez sur LOOP IN`, want: 'button' },
  { action: `deck.${d}.loop_out`, label: `Platine ${L} : appuyez sur LOOP OUT`, want: 'button' },
  { action: `deck.${d}.loop_toggle`, label: `Platine ${L} : appuyez sur RELOOP / EXIT`, want: 'button' },
  ...[1, 2, 3, 4].map((i) => ({ action: `deck.${d}.hotcue.${i}`, label: `Platine ${L} : appuyez sur le pad ${i} (mode HOT CUE)`, want: 'button' as Want })),
];
const STEPS: Step[] = [
  ...deckSteps('a', 'A (gauche)'),
  ...deckSteps('b', 'B (droite)'),
  { action: 'mixer.crossfader', label: 'Bougez le CROSSFADER', want: 'absolute' },
  { action: 'browser.scroll', label: 'Tournez l’encodeur de navigation (BROWSE)', want: 'relative' },
  { action: 'browser.load_focused', label: 'Appuyez sur l’encodeur de navigation (s’il se clique)', want: 'button' },
];

interface RawMsg {
  kind: string;
  channel: number;
  data1: number;
  value: number;
}

export function ControllerWizard({ onClose, onDone }: { onClose: () => void; onDone: (m: MappingEntry[]) => void }) {
  const ports = useEngine((s) => s.midiPorts);
  const toast = useUi((s) => s.toast);
  const [i, setI] = useState(0);
  const [map, setMap] = useState<MappingEntry[]>([]);
  const [got, setGot] = useState<string>('');
  const buf = useRef<RawMsg[]>([]);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const step = STEPS[i];

  useEffect(() => {
    fire('midi.learn', { on: true });
    return () => fire('midi.learn', { on: false });
  }, []);

  useEffect(() => {
    if (!step) return;
    buf.current = [];
    const off = bridge.onEvent((name, data) => {
      if (name !== 'midi.message') return;
      const m = data.message as RawMsg;
      if (step.want !== 'button' && m.kind === 'note_off') return;
      buf.current.push(m);
      if (timer.current) return;
      // Collect the burst (faders send several values, 14-bit sends MSB+LSB).
      timer.current = setTimeout(() => {
        timer.current = null;
        const e = classify(buf.current, step.want);
        buf.current = [];
        if (!e) return;
        // A jog-touch note arriving while asked to turn the jog is ignored by classify (want=relative → cc only).
        e.action = step.action;
        if (step.action.endsWith('.jog')) e.scale = 1 / 128;
        setMap((prev) => [...prev.filter((x) => x.action !== e.action && !(x.kind === e.kind && x.channel === e.channel && x.data1 === e.data1 && x.control === e.control && e.kind !== 'note')), e]);
        setGot(`${e.kind} canal ${e.channel + 1} n°${e.data1}${e.msb14 ? ' (14 bits)' : ''}`);
        setTimeout(() => {
          setGot('');
          setI((k) => k + 1);
        }, 450);
      }, step.want === 'button' ? 120 : 450);
    });
    return () => {
      off?.();
      if (timer.current) clearTimeout(timer.current);
      timer.current = null;
    };
  }, [step]);

  const finish = async () => {
    const port = ports[0] ?? '';
    // A built-in profile is active (DDJ-400…): only the learned controls replace its entries.
    const base = useEngine.getState().midiProfile ? await call<MappingEntry[]>('midi.get_mapping') : [];
    const learned = new Set(map.map((e) => e.action));
    const keys = new Set(map.map((e) => `${e.kind}:${e.channel}:${e.data1}`));
    const merged = [...base.filter((e) => !learned.has(e.action) && !keys.has(`${e.kind}:${e.channel}:${e.data1}`)), ...map];
    await call('midi.set_mapping', { mapping: merged });
    useEngine.setState({ midiProfile: '' });
    await savePersonalProfile(port ? `${port} (perso)` : 'Mon contrôleur', port, merged);
    toast('success', `Platine configurée (${map.length} commandes apprises) : ce profil se recharge tout seul à chaque branchement.`, 7000);
    onDone(merged);
    onClose();
  };

  return (
    <div className="fixed inset-0 z-[60] flex items-center justify-center bg-black/60" data-testid="midi-wizard">
      <div className="w-[520px] max-w-[94vw] rounded-xl border border-ink-600 bg-ink-900 p-4 shadow-2xl">
        <div className="mb-2 flex items-center justify-between">
          <b className="text-[14px]">Configurer ma platine {ports[0] ? `— ${ports[0]}` : ''}</b>
          <button className="text-ink-300 hover:text-ink-100" onClick={onClose}>✕</button>
        </div>
        {!ports.length && <div className="mb-2 rounded bg-warn/15 p-2 text-[12px] text-warn">Aucun contrôleur détecté : branchez-le en USB (et autorisez l’accès MIDI si le navigateur le demande).</div>}
        {step ? (
          <>
            <div className="mb-1 text-[11px] text-ink-400">Étape {i + 1} / {STEPS.length}</div>
            <div className="mb-3 h-1.5 rounded bg-ink-700"><div className="h-full rounded bg-turq" style={{ width: `${(i / STEPS.length) * 100}%` }} /></div>
            <div className="mb-3 min-h-[48px] text-[16px] font-semibold text-white" data-testid="wizard-step">{step.label}</div>
            <div className="mb-3 h-5 text-[12px] text-ok">{got && `✓ ${got}`}</div>
            <div className="flex gap-2">
              <button className="btn" disabled={i === 0} onClick={() => setI((k) => Math.max(0, k - 1))}>← Retour</button>
              <button className="btn" onClick={() => setI((k) => k + 1)} data-testid="wizard-skip">Passer (pas sur ma platine)</button>
              <div className="flex-1" />
              <button className="btn" onClick={() => setI(STEPS.length)}>Terminer maintenant</button>
            </div>
          </>
        ) : (
          <>
            <div className="mb-3 text-[13px]">{map.length} commandes apprises. Les autres (pads supplémentaires, effets…) peuvent être ajoutées une par une avec l’apprentissage MIDI.</div>
            <button className="btn on" onClick={finish} data-testid="wizard-save">Enregistrer et utiliser</button>
          </>
        )}
      </div>
    </div>
  );
}

/** Import a Mixxx mapping file (*.midi.xml). */
export function MixxxImportButton({ onDone }: { onDone: (m: MappingEntry[]) => void }) {
  const toast = useUi((s) => s.toast);
  const ports = useEngine((s) => s.midiPorts);
  const input = useRef<HTMLInputElement>(null);
  return (
    <>
      <button className="btn" onClick={() => input.current?.click()} data-testid="mixxx-import" title="Mixxx publie des mappings gratuits pour la plupart des contrôleurs (fichiers .midi.xml).">
        Avancé : fichier Mixxx (.xml)
      </button>
      <input
        ref={input}
        type="file"
        accept=".xml"
        className="hidden"
        data-testid="mixxx-file"
        onChange={async (e) => {
          const f = e.target.files?.[0];
          e.target.value = '';
          if (!f) return;
          try {
            const r = parseMixxx(await f.text());
            if (!r.converted) throw new Error('Aucune commande directe dans ce fichier (tout passe par des scripts Mixxx) : utilisez « Configurer ma platine ».');
            await call('midi.set_mapping', { mapping: r.mapping });
            useEngine.setState({ midiProfile: '' });
            await savePersonalProfile(r.name, ports[0] ?? '', r.mapping);
            onDone(r.mapping);
            toast(
              r.skipped ? 'warning' : 'success',
              `« ${r.name} » importé : ${r.converted} commandes.${r.skipped ? ` ${r.skipped} commandes scriptées non reprises (souvent jogs/shift) : complétez avec « Configurer ma platine ».` : ''}`,
              9000,
            );
          } catch (err: any) {
            toast('error', err?.message ?? String(err));
          }
        }}
      />
    </>
  );
}
