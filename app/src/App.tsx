import { useEffect } from 'react';
import { DeckControls, DeckHeader } from './components/Deck';
import { Library } from './components/Library';
import { Mixer } from './components/Mixer';
import { SettingsModal } from './components/Settings';
import { Toasts, TopBar } from './components/TopBar';
import { WaveformStack } from './components/Waveforms';
import { useShortcuts } from './lib/useShortcuts';
import { useEngine } from './store/engine';
import { MobileLayout, useIsMobile } from './components/Mobile';
import { webBridge } from './lib/engine';
import { useUi } from './store/ui';

/** Browsers (iOS in particular) only start audio after a user gesture. */
function AudioUnlock() {
  const state = useEngine((s) => s.webAudioState);
  if (!webBridge || state === 'running') return null;
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-6" data-testid="audio-unlock">
      <button
        className="panel flex max-w-sm flex-col items-center gap-3 p-6 text-center"
        onClick={() => void webBridge?.ctx?.resume()}
      >
        <div className="h-14 w-14 rounded-2xl" style={{ background: 'conic-gradient(from 200deg, #2f7bff, #a855f7, #14e0c8, #2f7bff)', boxShadow: '0 0 30px #2f7bff88' }} />
        <span className="text-[18px] font-black tracking-[0.16em] text-white">NEXUS<span className="text-electric">DJ</span></span>
        <span className="text-[15px] font-semibold text-white">Touchez pour activer le son</span>
        <span className="text-[12px] text-ink-300">Version web : le moteur audio de NEXUS DJ tourne dans votre navigateur. Vos morceaux restent sur votre appareil.</span>
      </button>
    </div>
  );
}

function EngineOverlay() {
  const state = useEngine((s) => s.engineState);
  const info = useEngine((s) => s.engineInfo);
  if (state === 'ready') return null;
  return (
    <div className="pointer-events-none fixed inset-x-0 top-12 z-30 flex justify-center">
      <div className={`rounded-lg border px-4 py-2 text-[12px] ${state === 'crashed' ? 'border-danger bg-danger/15' : 'border-ink-500 bg-ink-800'}`} data-testid="engine-overlay">
        {state === 'crashed' ? info || 'Moteur audio arrêté.' : 'Démarrage du moteur audio…'}
      </div>
    </div>
  );
}

export default function App() {
  useShortcuts();
  const prefs = useUi((s) => s.prefs);
  useEffect(() => {
    document.documentElement.dataset.theme = prefs.theme;
    document.documentElement.style.setProperty('--brightness', String(prefs.brightness));
    document.documentElement.style.setProperty('--deck-a', prefs.deckColorA);
    document.documentElement.style.setProperty('--deck-b', prefs.deckColorB);
    document.documentElement.lang = prefs.language;
  }, [prefs]);
  const compact = prefs.layout === 'compact';
  const mobile = useIsMobile();
  if (mobile)
    return (
      <>
        <MobileLayout />
        <SettingsModal />
        <Toasts />
        <EngineOverlay />
        <AudioUnlock />
      </>
    );
  return (
    <div className="flex h-full flex-col" data-testid="app">
      <TopBar />
      <div className="scroll-thin flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto p-2">
        <div className="flex shrink-0 gap-2">
          <DeckHeader deck={0} />
          <DeckHeader deck={1} />
        </div>
        <div className="shrink-0">
          <WaveformStack height={prefs.waveformHeight * 2 + 2} />
        </div>
        <div className={`flex shrink-0 gap-2 ${compact ? '[&_[data-testid^=fx-]]:hidden' : ''}`}>
          <DeckControls deck={0} />
          <Mixer />
          <DeckControls deck={1} />
        </div>
        <Library />
      </div>
      <SettingsModal />
      <Toasts />
      <EngineOverlay />
      <AudioUnlock />
    </div>
  );
}
