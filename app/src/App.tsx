import { useEffect } from 'react';
import { DeckControls, DeckHeader } from './components/Deck';
import { Library } from './components/Library';
import { Mixer } from './components/Mixer';
import { SettingsModal } from './components/Settings';
import { Toasts, TopBar } from './components/TopBar';
import { WaveformStack } from './components/Waveforms';
import { useShortcuts } from './lib/useShortcuts';
import { useEngine } from './store/engine';
import { useUi } from './store/ui';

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
  return (
    <div className="flex h-full flex-col" data-testid="app">
      <TopBar />
      <div className="flex min-h-0 flex-1 flex-col gap-2 p-2">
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
    </div>
  );
}
