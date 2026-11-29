import { memo, useEffect, useState } from 'react';
import { bridge, call, isWeb } from '../lib/engine';
import { useEngine } from '../store/engine';
import { useUi } from '../store/ui';

function Clock() {
  const [t, setT] = useState(() => new Date());
  useEffect(() => {
    const id = setInterval(() => setT(new Date()), 1000);
    return () => clearInterval(id);
  }, []);
  return <span className="lcd text-[13px] text-ink-200">{t.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' })}</span>;
}

let deferredPrompt: any = null;
if (typeof window !== 'undefined') {
  window.addEventListener('beforeinstallprompt', (e) => {
    e.preventDefault();
    deferredPrompt = e;
    window.dispatchEvent(new Event('nexus:installable'));
  });
}

function installHelp(): { title: string; steps: string[] } {
  const ua = navigator.userAgent;
  if (/iPhone|iPad|iPod/.test(ua)) return { title: 'iPhone / iPad (Safari)', steps: ['Touchez le bouton Partager (carré avec une flèche) en bas de Safari.', 'Choisissez « Sur l’écran d’accueil ».', 'Touchez « Ajouter » : NEXUS DJ apparaît comme une application.'] };
  if (/Android/.test(ua)) return { title: 'Android (Chrome)', steps: ['Ouvrez le menu ⋮ de Chrome.', 'Touchez « Installer l’application » (ou « Ajouter à l’écran d’accueil »).'] };
  if (/Edg\//.test(ua)) return { title: 'Microsoft Edge', steps: ['Cliquez sur le menu … en haut à droite.', 'Applications → « Installer ce site en tant qu’application ».', 'Cliquez « Installer » : NEXUS DJ s’ouvre dans sa propre fenêtre, avec une icône sur le bureau et dans le menu Démarrer.'] };
  if (/Firefox\//.test(ua)) return { title: 'Firefox', steps: ['Firefox ne sait pas installer un site comme application, ni utiliser une platine (MIDI).', 'Ouvrez ce site dans Microsoft Edge ou Google Chrome, puis cliquez à nouveau sur « Installer l’application ».'] };
  if (/Safari\//.test(ua) && !/Chrome\//.test(ua)) return { title: 'Safari (Mac)', steps: ['Menu Fichier → « Ajouter au Dock ».', 'Pour utiliser une platine, préférez Chrome ou Edge (Safari ne gère pas le MIDI).'] };
  return { title: 'Google Chrome', steps: ['Cliquez sur l’icône d’installation (écran avec une flèche) à droite de la barre d’adresse,', 'ou menu ⋮ → « Caster, enregistrer et partager » → « Installer la page en tant qu’application ».', 'Cliquez « Installer » : NEXUS DJ s’ouvre dans sa propre fenêtre, avec une icône sur le bureau.'] };
}

/** "Install the app" button (web edition): always visible. Uses the browser's
 * install prompt when available, otherwise shows the steps for this browser. */
export function InstallButton({ className = '' }: { className?: string }) {
  const [, setCan] = useState(!!deferredPrompt);
  const [help, setHelp] = useState(false);
  const [installed, setInstalled] = useState(() => typeof window !== 'undefined' && (window.matchMedia?.('(display-mode: standalone)').matches || (navigator as any).standalone === true));
  useEffect(() => {
    const h = () => setCan(true);
    const done = () => setInstalled(true);
    window.addEventListener('nexus:installable', h);
    window.addEventListener('appinstalled', done);
    return () => {
      window.removeEventListener('nexus:installable', h);
      window.removeEventListener('appinstalled', done);
    };
  }, []);
  if (!isWeb) return null;
  const info = installHelp();
  return (
    <span className="relative">
      <button
        className={`btn on ${className}`}
        style={{ ['--accent' as any]: installed ? 'var(--color-ok, #22c55e)' : 'var(--color-turq)' }}
        onClick={async () => {
          if (installed) {
            useUi.getState().toast('success', 'NEXUS DJ est déjà installée comme application sur cet appareil.');
            return;
          }
          if (deferredPrompt) {
            deferredPrompt.prompt();
            const r = await deferredPrompt.userChoice.catch(() => null);
            deferredPrompt = null;
            setCan(false);
            if (r?.outcome === 'accepted') setInstalled(true);
            return;
          }
          setHelp((h) => !h);
        }}
        data-testid="install-app"
        title="Installer NEXUS DJ comme une application (fenêtre dédiée, icône sur le bureau et dans le menu Démarrer)"
      >
        {installed ? '✓ Application installée' : '⬇ Installer l’application'}
      </button>
      {help && (
        <div className="absolute right-0 top-full z-50 mt-1 w-[min(340px,92vw)] rounded-lg border border-ink-600 bg-ink-900 p-3 text-[12px] shadow-xl" data-testid="install-help">
          <div className="mb-1 flex items-center justify-between">
            <b>Installer NEXUS DJ — {info.title}</b>
            <button className="text-ink-300 hover:text-ink-100" onClick={() => setHelp(false)}>✕</button>
          </div>
          <ol className="list-decimal space-y-1 pl-4 text-ink-200">
            {info.steps.map((s) => <li key={s}>{s}</li>)}
          </ol>
          <p className="mt-2 text-[10.5px] text-ink-400">Vos morceaux importés restent dans l’application installée (même stockage que le site).</p>
        </div>
      )}
    </span>
  );
}

/** Mix recording (desktop: WAV file; web: downloaded audio file). */
function RecButton() {
  const [on, setOn] = useState(false);
  const [t0, setT0] = useState(0);
  const [, tick] = useState(0);
  useEffect(() => {
    if (!on) return;
    const id = setInterval(() => tick((x) => x + 1), 500);
    return () => clearInterval(id);
  }, [on]);
  const toggle = async () => {
    try {
      const r = await call<any>('engine.record', { on: !on });
      setOn(r.recording);
      if (r.recording) setT0(Date.now());
      else if (r.path) {
        useUi.getState().toast('success', `Mix enregistré (${Math.round(r.seconds ?? 0)} s) : ${r.path}`, 9000);
        if (!isWeb) void bridge.showItem(r.path);
      }
    } catch (e: any) {
      useUi.getState().toast('error', e?.message ?? String(e));
    }
  };
  const el = Math.floor((Date.now() - t0) / 1000);
  return (
    <button className={`btn ${on ? 'on' : ''}`} style={{ ['--accent' as any]: '#ef4444' }} onClick={toggle} title="Enregistrer le mix (sortie Master)" data-testid="rec">
      ● {on ? `${String(Math.floor(el / 60)).padStart(2, '0')}:${String(el % 60).padStart(2, '0')}` : 'REC'}
    </button>
  );
}

export const TopBar = memo(function TopBar() {
  const audio = useEngine((s) => s.audio);
  const engineState = useEngine((s) => s.engineState);
  const load = useEngine((s) => s.status?.dsp_load ?? 0);
  const loadMax = useEngine((s) => s.status?.dsp_load_max ?? 0);
  const pending = useEngine((s) => s.analysisPending);
  const midi = useEngine((s) => s.midiPorts);
  const { openSettings, fullscreen } = useUi();
  const ok = engineState === 'ready';
  return (
    <div className="flex h-10 shrink-0 items-center gap-3 border-b border-ink-600 bg-ink-900/80 px-3 max-[960px]:h-8 [@media(max-height:959px)]:h-8" data-testid="topbar">
      <div className="flex items-center gap-2">
        <div className="h-5 w-5 rounded-md" style={{ background: 'conic-gradient(from 200deg, #2f7bff, #a855f7, #14e0c8, #2f7bff)', boxShadow: '0 0 14px #2f7bff88' }} />
        <span className="text-[14px] font-black tracking-[0.18em] text-white">NEXUS<span className="text-electric">DJ</span></span>
        <span className="rounded border border-ink-500 px-1 text-[9px] font-bold tracking-widest text-ink-300">PRO 1.0</span>
      </div>
      <div className="mx-2 h-5 w-px bg-ink-600" />
      <div className="flex cursor-pointer items-center gap-1.5 text-[11px] hover:opacity-80" data-testid="engine-state" onClick={() => useUi.getState().openSettings('audio')} title={audio ? `Sortie son : ${audio.device} — cliquer pour changer` : ''}>
        <span className={`h-2 w-2 rounded-full ${ok ? (audio?.backend === 'null' ? 'bg-warn' : 'bg-ok') : engineState === 'crashed' ? 'bg-danger' : 'bg-ink-400'}`} />
        <span className="max-w-[300px] truncate text-ink-200">{ok ? audio?.device ?? 'Audio' : engineState === 'crashed' ? 'Moteur arrêté' : 'Démarrage du moteur…'}</span>
        {audio && <span className="lcd text-ink-400">{audio.sample_rate / 1000} kHz{audio.buffer_size ? ` · ${audio.buffer_size}` : ''}{audio.latency_ms ? ` · ${audio.latency_ms.toFixed(1)} ms` : ''}</span>}
        {audio && !audio.cue_available && <span className="rounded bg-warn/15 px-1 text-[10px] text-warn" title={audio.cue_message}>Casque : non dédié</span>}
      </div>
      <div className="flex items-center gap-1 text-[11px] text-ink-300" title="Charge DSP du moteur audio (moyenne / pic)">
        DSP <span className={`lcd ${loadMax > 0.7 ? 'text-danger' : loadMax > 0.45 ? 'text-warn' : 'text-ink-200'}`}>{(load * 100).toFixed(0)}%</span>
        <span className="lcd text-ink-400">/{(loadMax * 100).toFixed(0)}%</span>
      </div>
      {pending > 0 && <span className="text-[11px] text-turq">Analyse : {pending} en attente</span>}
      {midi.length > 0 && <span className="text-[11px] text-ink-300" title={midi.join(', ')}>MIDI ● {midi.length}</span>}
      <div className="flex-1" />
      <RecButton />
      <InstallButton />
      <Clock />
      <button className="btn btn-ghost" onClick={() => bridge.toggleFullscreen()} title="Plein écran (F11)">{fullscreen ? '⤡' : '⤢'}</button>
      <button className="btn" onClick={() => openSettings()} data-testid="open-settings">⚙ Paramètres</button>
    </div>
  );
});

export function Toasts() {
  const { toasts, dismiss } = useUi();
  return (
    <div className="pointer-events-none fixed left-1/2 top-11 z-50 flex w-[420px] max-w-[92vw] -translate-x-1/2 flex-col gap-1.5" data-testid="toasts">
      {toasts.map((t) => (
        <div
          key={t.id}
          className="toast-in pointer-events-auto rounded-lg border px-3 py-2 text-[12px] shadow-xl"
          style={{
            background: '#0f121bf0',
            borderColor: t.kind === 'error' ? '#ef4444' : t.kind === 'warning' ? '#f59e0b' : t.kind === 'success' ? '#22c55e' : '#2f7bff',
          }}
          onClick={() => dismiss(t.id)}
        >
          {t.text}
        </div>
      ))}
    </div>
  );
}
