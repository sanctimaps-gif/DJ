// Web: one-click banner to send the sound to the controller's sound card
// (e.g. a speaker plugged into the DDJ-400 MASTER output).
import { call, isWeb } from '../lib/engine';
import { useEngine } from '../store/engine';
import { useUi } from '../store/ui';

export function SoundRoute() {
  const port = useEngine((s) => s.sinkNeeded);
  const device = useEngine((s) => s.audio?.device ?? '');
  if (!isWeb || !port) return null;
  const go = async () => {
    try {
      const r = await call<any>('audio.route_controller', { port });
      useEngine.setState({ audio: r.info, sinkNeeded: null });
      useUi.getState().toast('success', `Le son sort maintenant par ${r.info.device} (sortie MASTER → votre enceinte). Montez le bouton MASTER LEVEL de la platine.`, 9000);
    } catch (e: any) {
      useUi.getState().toast('error', e?.message ?? String(e), 12000);
    }
  };
  return (
    <div className="fixed bottom-3 left-1/2 z-40 flex w-[min(640px,94vw)] -translate-x-1/2 items-center gap-2 rounded-lg border border-turq/60 bg-ink-900/95 px-3 py-2 text-[12px] shadow-xl" data-testid="sound-route">
      <span className="text-[18px]">🔊</span>
      <span className="flex-1">
        <b>{port}</b> branchée. Le son sort encore par : <i>{device || 'l’ordinateur'}</i>.
      </span>
      <button className="btn on" style={{ ['--accent' as any]: 'var(--color-turq)' }} onClick={go} data-testid="sound-route-go">
        Envoyer le son vers la platine
      </button>
      <button className="text-ink-300 hover:text-ink-100" onClick={() => useEngine.setState({ sinkNeeded: null })} title="Garder la sortie actuelle">✕</button>
    </div>
  );
}
