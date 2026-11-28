import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import './styles/index.css';
import { wire, initialSync } from './store/wire';
import { bridge, isWeb } from './lib/engine';
import { useEngine } from './store/engine';

wire();
// If the engine was already ready before the window loaded, sync now.
void bridge.info().then((i) => {
  if (i.ready) {
    useEngine.setState({ engineState: 'ready', audio: (i.ready as any).audio, midiPorts: (i.ready as any).midi_ports ?? [] });
    void initialSync();
  }
});

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);

// Web edition: installable app (Chrome / Edge « Installer NEXUS DJ ») + offline start.
if (isWeb && 'serviceWorker' in navigator && location.protocol !== 'file:') {
  window.addEventListener('load', () => void navigator.serviceWorker.register('sw.js').catch(() => {}));
}
