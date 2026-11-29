// Settings: Audio, Interface, Library, Controllers (MIDI + keyboard), General.
import { useEffect, useMemo, useState } from 'react';
import { bridge, call, fire } from '../lib/engine';
import { fmtBytes } from '../lib/format';
import { ACTIONS, comboFromEvent, findConflicts, RESERVED, DEFAULT_SHORTCUTS } from '../lib/shortcuts';
import type { AudioConfig, DeviceInfo, MappingEntry, MidiMessage } from '../lib/types';
import { useEngine } from '../store/engine';
import { ControllerWizard, MixxxImportButton } from './ControllerSetup';
import { savePersonalProfile, activateBuiltinProfile } from '../lib/midiProfiles';
import { useLibrary } from '../store/library';
import { DEFAULT_PREFS, useUi } from '../store/ui';

const TABS = [
  ['audio', 'Audio'],
  ['interface', 'Interface'],
  ['library', 'Bibliothèque'],
  ['controllers', 'Contrôleurs'],
  ['general', 'Général'],
] as const;

function Row({ label, children, hint }: { label: string; children: React.ReactNode; hint?: string }) {
  return (
    <div className="grid grid-cols-[220px_1fr] items-start gap-3 py-1.5">
      <div>
        <div className="text-[12px] text-ink-100">{label}</div>
        {hint && <div className="text-[10.5px] leading-snug text-ink-400">{hint}</div>}
      </div>
      <div className="flex flex-wrap items-center gap-2">{children}</div>
    </div>
  );
}

const DEFAULT_CFG: AudioConfig = { host: null, device: null, sample_rate: null, buffer_size: null, master_left: 0, master_right: 1, cue: { mode: 'none' }, null: false };

function AudioTab() {
  const audio = useEngine((s) => s.audio);
  const toast = useUi((s) => s.toast);
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [hosts, setHosts] = useState<string[]>([]);
  const [cfg, setCfg] = useState<AudioConfig>(DEFAULT_CFG);
  const [busy, setBusy] = useState(false);
  const [tone, setTone] = useState(false);
  const [needLabels, setNeedLabels] = useState(false);

  const reload = async () => {
    try {
      const r = await call<any>('audio.devices');
      setDevices(r.devices);
      setHosts(r.hosts);
      setNeedLabels(bridge.platform === 'web' && r.labels === false);
      const st = await call<any>('audio.status');
      setCfg({ ...DEFAULT_CFG, ...st.config });
    } catch (e: any) {
      toast('error', e?.message ?? String(e));
    }
  };
  useEffect(() => {
    void reload();
    return () => fire('audio.test_tone', { freq: 0, level: 0 });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const hostDevices = devices.filter((d) => !cfg.host || d.host === cfg.host);
  const dev = devices.find((d) => d.name === cfg.device && (!cfg.host || d.host === cfg.host)) ?? devices.find((d) => d.is_default);
  const chOptions = (n: number) => Array.from({ length: Math.max(2, n) }, (_, i) => i);
  const pairs = (n: number) => chOptions(n).filter((i) => i % 2 === 0 && i + 1 < Math.max(2, n));
  const apply = async () => {
    setBusy(true);
    try {
      const r = await call<any>('audio.configure', cfg as unknown as Record<string, unknown>);
      useEngine.setState({ audio: r.info });
      toast(r.fallback ? 'warning' : 'success', r.fallback ? 'Périphérique indisponible : sortie de secours utilisée.' : `Audio : ${r.info.device} @ ${r.info.sample_rate} Hz`);
    } catch (e: any) {
      toast('error', e?.message ?? String(e));
    }
    setBusy(false);
  };
  const cue = cfg.cue;
  return (
    <div>
      <div className="mb-3 rounded-md border border-ink-600 bg-ink-900 p-2 text-[12px]" data-testid="audio-status">
        <div>
          <b>Actif :</b> {audio?.device ?? '—'} ({audio?.host}) · {audio?.sample_rate} Hz · {audio?.channels} canaux · {audio?.sample_format} · buffer {audio?.buffer_size ?? 'auto'}
          {audio?.latency_ms ? ` (≈ ${audio.latency_ms.toFixed(1)} ms)` : ''}
        </div>
        <div className={audio?.cue_available ? 'text-ok' : 'text-warn'}>
          {audio?.cue_available ? `Sortie casque indépendante : ${audio.cue_device}` : `⚠ ${audio?.cue_message || 'Pas de sortie casque indépendante.'}`}
        </div>
      </div>
      <Row label="API audio (host)" hint="Windows : WASAPI. macOS : CoreAudio. ASIO non inclus dans cette version.">
        <select className="input" value={cfg.host ?? ''} onChange={(e) => setCfg({ ...cfg, host: e.target.value || null, device: null })}>
          <option value="">Par défaut</option>
          {hosts.map((h) => <option key={h}>{h}</option>)}
        </select>
        <button className="btn" onClick={reload}>⟳ Actualiser</button>
      </Row>
      <Row label="Périphérique de sortie (Master)">
        <select className="input min-w-[320px]" value={cfg.device ?? ''} onChange={(e) => setCfg({ ...cfg, device: e.target.value || null })} data-testid="audio-device">
          <option value="">Périphérique par défaut du système</option>
          {hostDevices.map((d) => (
            <option key={d.host + d.name} value={d.name}>{d.name} — {d.max_channels} canaux{d.is_default ? ' (défaut)' : ''}</option>
          ))}
        </select>
      </Row>
      {bridge.platform === 'web' && (
        <Row label="Carte son du contrôleur" hint="DDJ-400 et autres : choisissez sa sortie ci-dessus. Sortie 4 canaux = Master sur 1/2 et casque sur 3/4.">
          {needLabels ? (
            <button className="btn" data-testid="audio-permit" onClick={async () => { try { await call('audio.permit_labels'); await reload(); } catch (e: any) { toast('warning', e?.message ?? String(e)); } }}>
              Afficher les noms des sorties audio
            </button>
          ) : (
            <span className="text-[11px] text-ink-300">Le navigateur demande une autorisation (micro) uniquement pour révéler les noms des cartes son ; rien n’est enregistré.</span>
          )}
        </Row>
      )}
      <Row label="Fréquence d’échantillonnage">
        <select className="input" value={cfg.sample_rate ?? ''} onChange={(e) => setCfg({ ...cfg, sample_rate: e.target.value ? Number(e.target.value) : null })}>
          <option value="">Défaut du périphérique ({dev?.default_sample_rate ?? '?'} Hz)</option>
          {(dev?.sample_rates ?? [44100, 48000]).map((r) => <option key={r} value={r}>{r} Hz</option>)}
        </select>
      </Row>
      <Row label="Taille du buffer" hint="Plus petit = latence plus faible, mais risque de craquements. 256 à 512 recommandés.">
        <select className="input" value={cfg.buffer_size ?? ''} onChange={(e) => setCfg({ ...cfg, buffer_size: e.target.value ? Number(e.target.value) : null })} data-testid="audio-buffer">
          <option value="">Automatique</option>
          {[64, 128, 256, 512, 1024, 2048].map((b) => <option key={b} value={b}>{b} échantillons ({((b / (cfg.sample_rate ?? dev?.default_sample_rate ?? 48000)) * 1000).toFixed(1)} ms)</option>)}
        </select>
      </Row>
      <Row label="Canaux Master">
        <select className="input" value={cfg.master_left} onChange={(e) => { const l = Number(e.target.value); setCfg({ ...cfg, master_left: l, master_right: l + 1 }); }}>
          {pairs(dev?.max_channels ?? 2).map((i) => <option key={i} value={i}>Sorties {i + 1}-{i + 2}</option>)}
        </select>
      </Row>
      <Row label="Sortie casque (préécoute)" hint="Une préécoute indépendante nécessite une carte multicanale (sorties 3-4…) ou un second périphérique audio.">
        <select
          className="input"
          value={cue.mode}
          onChange={(e) => {
            const m = e.target.value;
            setCfg({ ...cfg, cue: m === 'none' ? { mode: 'none' } : m === 'same_device' ? { mode: 'same_device', left: 2, right: 3 } : { mode: 'device', host: cfg.host, device: devices.find((d) => d.name !== cfg.device)?.name ?? '', left: 0, right: 1 } });
          }}
          data-testid="cue-mode"
        >
          <option value="none">Aucune</option>
          <option value="same_device">Mêmes périphérique, autres canaux</option>
          <option value="device">Autre périphérique audio</option>
        </select>
        {cue.mode === 'same_device' && (
          <select className="input" value={cue.left} onChange={(e) => { const l = Number(e.target.value); setCfg({ ...cfg, cue: { mode: 'same_device', left: l, right: l + 1 } }); }}>
            {pairs(dev?.max_channels ?? 2).filter((i) => i !== cfg.master_left).map((i) => <option key={i} value={i}>Sorties {i + 1}-{i + 2}</option>)}
          </select>
        )}
        {cue.mode === 'same_device' && (dev?.max_channels ?? 2) < 4 && <span className="text-[11px] text-warn">⚠ Ce périphérique n’a que {dev?.max_channels ?? 2} canaux : préécoute indisponible.</span>}
        {cue.mode === 'device' && (
          <select className="input min-w-[260px]" value={cue.device} onChange={(e) => setCfg({ ...cfg, cue: { ...cue, device: e.target.value } })}>
            {devices.filter((d) => d.name !== cfg.device).map((d) => <option key={d.host + d.name} value={d.name}>{d.name}</option>)}
          </select>
        )}
        {cue.mode === 'device' && <span className="text-[10.5px] text-ink-400">Deux horloges distinctes : une compensation de dérive est appliquée (micro-corrections possibles).</span>}
      </Row>
      <Row label="Test">
        <button className={`btn ${tone ? 'on' : ''}`} onClick={() => { fire('audio.test_tone', { freq: tone ? 0 : 440, level: tone ? 0 : 0.15 }); setTone(!tone); }}>
          {tone ? '■ Arrêter le son test' : '▶ Son test 440 Hz (Master)'}
        </button>
        <button className="btn" onClick={() => setCfg({ ...cfg, null: !cfg.null })}>{cfg.null ? 'Sortie silencieuse : OUI' : 'Sortie silencieuse : non'}</button>
      </Row>
      <div className="mt-3 flex justify-end">
        <button className="btn on" disabled={busy} onClick={apply} data-testid="audio-apply">{busy ? 'Application…' : 'Appliquer'}</button>
      </div>
    </div>
  );
}

function InterfaceTab() {
  const { prefs, setPrefs } = useUi();
  return (
    <div>
      <Row label="Thème">
        {(['midnight', 'neon', 'contrast'] as const).map((t) => (
          <button key={t} className={`btn ${prefs.theme === t ? 'on' : ''}`} onClick={() => setPrefs({ theme: t })}>{t === 'midnight' ? 'Minuit' : t === 'neon' ? 'Néon' : 'Contraste élevé'}</button>
        ))}
      </Row>
      <Row label="Luminosité">
        <input type="range" className="hslider w-64" min={0.6} max={1.3} step={0.01} value={prefs.brightness} onChange={(e) => setPrefs({ brightness: Number(e.target.value) })} />
        <span className="lcd text-[11px]">{Math.round(prefs.brightness * 100)}%</span>
      </Row>
      <Row label="Hauteur des waveforms">
        <input type="range" className="hslider w-64" min={50} max={180} step={2} value={prefs.waveformHeight} onChange={(e) => setPrefs({ waveformHeight: Number(e.target.value) })} />
        <span className="lcd text-[11px]">{prefs.waveformHeight}px / platine</span>
      </Row>
      <Row label="Disposition" hint="Compacte : masque les effets pour les petits écrans.">
        {(['standard', 'compact'] as const).map((l) => (
          <button key={l} className={`btn ${prefs.layout === l ? 'on' : ''}`} onClick={() => setPrefs({ layout: l })}>{l === 'standard' ? 'Standard' : 'Compacte'}</button>
        ))}
      </Row>
      <Row label="Couleurs des platines">
        <label className="flex items-center gap-1 text-[12px]">A <input type="color" value={prefs.deckColorA} onChange={(e) => setPrefs({ deckColorA: e.target.value })} /></label>
        <label className="flex items-center gap-1 text-[12px]">B <input type="color" value={prefs.deckColorB} onChange={(e) => setPrefs({ deckColorB: e.target.value })} /></label>
        <button className="btn" onClick={() => setPrefs({ deckColorA: DEFAULT_PREFS.deckColorA, deckColorB: DEFAULT_PREFS.deckColorB })}>Par défaut</button>
      </Row>
      <Row label="Suggestions harmoniques" hint="Inclure les transitions « énergie » (+2, +7) : plus audacieuses, moins sûres.">
        <label className="flex items-center gap-1 text-[12px]"><input type="checkbox" checked={prefs.energyKeys} onChange={(e) => setPrefs({ energyKeys: e.target.checked })} /> Inclure +2 / +7</label>
      </Row>
    </div>
  );
}

function LibraryTab() {
  const { prefs, setPrefs, toast } = useUi();
  const { folders, loadFolders, volumes } = useLibrary();
  const [stats, setStats] = useState<any>(null);
  useEffect(() => {
    void call('library.stats').then(setStats).catch(() => {});
    void loadFolders();
  }, [loadFolders]);
  return (
    <div>
      {stats && <div className="mb-2 text-[12px] text-ink-300">{stats.tracks} morceaux · {stats.analyzed} analysés · {stats.missing} manquants · {stats.playlists} playlists · {stats.artists} artistes</div>}
      <Row label="Dossiers musicaux" hint="Les fichiers restent à leur emplacement d’origine : rien n’est copié.">
        <div className="flex w-full flex-col gap-1">
          {folders.map((f) => (
            <div key={f} className="flex items-center gap-2 text-[12px]">
              <span className="flex-1 truncate">{f}</span>
              <button className="btn !h-6" onClick={async () => { await call('library.remove_folder', { path: f }); void loadFolders(); }}>Retirer</button>
            </div>
          ))}
          <div className="flex gap-1">
            <button className="btn" onClick={async () => { const p = await bridge.openFolder(); if (p) { await call('library.add_folder', { path: p, analyze: prefs.autoAnalyze }); void loadFolders(); toast('success', 'Dossier ajouté.'); } }}>＋ Ajouter un dossier</button>
            <button className="btn" onClick={() => fire('library.refresh', { analyze: prefs.autoAnalyze })}>⟳ Actualiser la bibliothèque</button>
          </div>
        </div>
      </Row>
      <CopyRow />
      <Row label="Analyse automatique" hint="BPM, tonalité, grille rythmique, transitoires et waveform calculés à l’import.">
        <label className="flex items-center gap-1 text-[12px]"><input type="checkbox" checked={prefs.autoAnalyze} onChange={(e) => setPrefs({ autoAnalyze: e.target.checked })} /> Analyser les nouveaux morceaux</label>
      </Row>
      <Row label="Plage de détection BPM" hint="Appliquée au prochain démarrage du moteur.">
        <input className="input !w-20" type="number" value={prefs.bpmMin} onChange={(e) => { const v = Number(e.target.value); setPrefs({ bpmMin: v }); fire('settings.set', { key: 'analysis.bpm_min', value: v }); }} />
        <span>à</span>
        <input className="input !w-20" type="number" value={prefs.bpmMax} onChange={(e) => { const v = Number(e.target.value); setPrefs({ bpmMax: v }); fire('settings.set', { key: 'analysis.bpm_max', value: v }); }} />
      </Row>
      <Row label="Cache">
        <button className="btn" onClick={async () => { const r = await call<any>('library.clear_cache'); toast('success', `Cache des waveforms vidé (${fmtBytes(r.freed_bytes)}).`); }}>Vider le cache des waveforms</button>
      </Row>
      <Row label="Fichiers manquants">
        <button className="btn" onClick={async () => { const r = await call<any>('library.check_missing'); toast('info', `${r.missing} manquant(s), ${r.restored} retrouvé(s).`); }}>Vérifier</button>
        <button className="btn" onClick={async () => { const p = await bridge.openFolder('Où chercher les fichiers déplacés ?'); if (p) { const r = await call<any>('library.relocate', { root: p }); toast('success', `${r.relocated} fichier(s) relocalisé(s).`); } }}>Rechercher les fichiers déplacés…</button>
      </Row>
      <Row label="Clés USB" hint="« Identifier » écrit un petit fichier .nexusdj-volume à la racine pour reconnaître la clé à coup sûr. Aucun fichier n’est jamais supprimé.">
        <div className="flex w-full flex-col gap-1">
          {volumes.filter((v) => v.removable).map((v) => (
            <div key={v.key} className="flex items-center gap-2 text-[12px]">
              <span className="flex-1">{v.label} — {v.mount_point} ({fmtBytes(v.available_bytes)} libres)</span>
              <button className="btn !h-6" onClick={async () => { try { await call('volumes.tag', { mount: v.mount_point }); toast('success', 'Clé identifiée.'); } catch (e: any) { toast('error', e?.message); } }}>Identifier</button>
            </div>
          ))}
          {volumes.filter((v) => v.removable).length === 0 && <span className="text-[12px] text-ink-400">Aucune clé détectée.</span>}
        </div>
      </Row>
    </div>
  );
}

function CopyRow() {
  const [on, setOn] = useState(true);
  const [dir, setDir] = useState('');
  useEffect(() => {
    void call<Record<string, any>>('settings.get_all').then((s) => setOn(s['library.copy_removable'] !== false));
    void call<string>('library.music_dir').then(setDir).catch(() => {});
  }, []);
  return (
    <Row label="Morceaux des clés USB" hint={`Copiés dans NEXUS DJ à l’import : ils restent jouables quand la clé est retirée. Dossier : ${dir || '…'}`}>
      <label className="flex items-center gap-1 text-[12px]" data-testid="copy-removable">
        <input type="checkbox" checked={on} onChange={(e) => { setOn(e.target.checked); fire('settings.set', { key: 'library.copy_removable', value: e.target.checked }); }} />
        Copier dans l’application les morceaux importés depuis une clé USB ou un disque externe
      </label>
    </Row>
  );
}

const MIDI_KIND: Record<MidiMessage['kind'], MappingEntry['kind']> = { note_on: 'note', note_off: 'note', cc: 'cc', pitch_bend: 'pitchbend' };

/** Applies a mapping and keeps it as the personal profile of the connected controller. */
async function commitMapping(next: MappingEntry[]) {
  await call('midi.set_mapping', { mapping: next });
  useEngine.setState({ midiProfile: '' });
  const port = useEngine.getState().midiPorts[0];
  if (port) await savePersonalProfile(`${port} (perso)`, port, next);
}

/** Live view of what the controller sends and what NEXUS does with it. */
function MidiMonitor() {
  const [rows, setRows] = useState<{ t: number; port: string; msg: string; actions: string[] }[]>([]);
  useEffect(() => {
    fire('midi.monitor', { on: true });
    const off = bridge.onEvent((name, d) => {
      if (name !== 'midi.monitor') return;
      const m = d.message;
      const msg = `${m.kind === 'cc' ? 'CC' : m.kind === 'pitch_bend' ? 'PB' : m.kind === 'note_off' ? 'Note off' : 'Note'} canal ${m.channel + 1} n°${m.data1} = ${m.value}`;
      setRows((r) => [{ t: Date.now() + Math.random(), port: d.port, msg, actions: d.actions }, ...r].slice(0, 8));
    });
    return () => {
      off?.();
      fire('midi.monitor', { on: false });
    };
  }, []);
  return (
    <div className="mb-2 rounded-md border border-ink-600 p-2" data-testid="midi-monitor">
      <div className="label mb-1">Moniteur : touchez une commande de la platine</div>
      {rows.length === 0 && <div className="text-[11px] text-ink-400">Rien reçu pour l’instant. Si rien n’apparaît quand vous appuyez sur la platine : câble USB, autorisation MIDI du navigateur (Chrome / Edge), ou un autre logiciel DJ (Rekordbox) qui occupe la platine — fermez-le.</div>}
      {rows.map((r) => (
        <div key={r.t} className="flex gap-2 text-[11px]">
          <span className="lcd w-44 text-ink-300">{r.msg}</span>
          <span className={r.actions.length ? 'text-ok' : 'text-warn'}>{r.actions.length ? `→ ${r.actions.join(', ')}` : '→ aucune action (commande non reconnue)'}</span>
        </div>
      ))}
    </div>
  );
}

function ControllerSensitivity({ onMapping }: { onMapping: (m: MappingEntry[]) => void }) {
  const { prefs, setPrefs, toast } = useUi();
  const flip = async (re: RegExp, label: string) => {
    const m = await call<MappingEntry[]>('midi.get_mapping');
    let n = 0;
    const next = m.map((e) => (re.test(e.action) && e.control !== 'button' ? (n++, { ...e, invert: !e.invert }) : e));
    if (!n) return toast('warning', `Aucune commande « ${label} » dans le mapping actuel.`);
    await commitMapping(next);
    onMapping(next);
    toast('success', `${label} : sens inversé (${n} commande${n > 1 ? 's' : ''}), enregistré pour cette platine.`);
  };
  const o = { ...DEFAULT_PREFS.controller, ...(prefs.controller ?? {}) };
  const set = (p: Partial<typeof o>) => {
    const next = { ...o, ...p };
    setPrefs({ controller: next });
    fire('midi.options', next);
  };
  const slider = (label: string, key: 'bend' | 'scratch' | 'browse', min: number, max: number, step: number, hint: string) => (
    <label className="flex items-center gap-2 text-[11.5px]" title={hint}>
      <span className="w-36 text-ink-200">{label}</span>
      <input type="range" min={min} max={max} step={step} value={o[key]} onChange={(e) => set({ [key]: Number(e.target.value) })} className="flex-1" data-testid={`sens-${key}`} />
      <span className="lcd w-10 text-right">×{o[key]}</span>
    </label>
  );
  return (
    <div className="mb-2 space-y-1 rounded-md border border-ink-600 p-2">
      <div className="label">Sensibilité de la platine</div>
      {slider('Jog : pitch bend (bord)', 'bend', 0.5, 8, 0.5, 'Force du ralenti / accéléré quand on tourne le bord du jog pendant la lecture.')}
      {slider('Jog : scratch (dessus)', 'scratch', 0.5, 3, 0.25, '×1 = comme un vinyle (un tour de jog = un tour de disque).')}
      {slider('Navigation (BROWSE)', 'browse', 1, 5, 1, 'Nombre de morceaux sautés par cran de l’encodeur.')}
      <label className="flex items-center gap-2 text-[11.5px]" title="Après un SYNC ou un réglage à la souris, le fader de tempo reprend la main sans saut quand il atteint la valeur actuelle.">
        <input type="checkbox" checked={o.pickup} onChange={(e) => set({ pickup: e.target.checked })} /> Tempo sans saut (pickup) après SYNC / souris
      </label>
      <div className="flex flex-wrap items-center gap-1 pt-1 text-[11px]">
        <span className="text-ink-300">Une commande va à l’envers ?</span>
        <button className="btn !h-6" onClick={() => flip(/\.pitch$/, 'Tempo')} data-testid="flip-tempo">⇅ Tempo</button>
        <button className="btn !h-6" onClick={() => flip(/\.(jog|jog_search)$/, 'Jogs')} data-testid="flip-jog">⇅ Jogs</button>
        <button className="btn !h-6" onClick={() => flip(/^browser\.scroll$/, 'Navigation')}>⇅ Navigation</button>
        <button className="btn !h-6" onClick={() => flip(/\.filter$/, 'Filtre')}>⇅ Filtre</button>
        <button className="btn !h-6" onClick={() => flip(/crossfader$/, 'Crossfader')}>⇅ Crossfader</button>
      </div>
    </div>
  );
}

function ControllersTab() {
  const { prefs, setPrefs, toast } = useUi();
  const ports = useEngine((s) => s.midiPorts);
  const midiProfile = useEngine((s) => s.midiProfile);
  const [mapping, setMapping] = useState<MappingEntry[]>([]);
  const [actions, setActions] = useState<string[]>([]);
  const [learnAction, setLearnAction] = useState<string | null>(null);
  const [learnControl, setLearnControl] = useState<MappingEntry['control']>('button');
  const [profiles, setProfiles] = useState<any[]>([]);
  const [builtin, setBuiltin] = useState<{ name: string; device_match: string; mapping: MappingEntry[] }[]>([]);
  const [profileName, setProfileName] = useState('Mon contrôleur');
  const [capture, setCapture] = useState<string | null>(null);
  const [filter, setFilter] = useState('');
  const [wizard, setWizard] = useState(false);

  useEffect(() => {
    void call<MappingEntry[]>('midi.get_mapping').then(setMapping).catch(() => {});
    void call<string[]>('midi.actions').then(setActions).catch(() => {});
    void call<any[]>('midi.profiles').then(setProfiles).catch(() => {});
    void call<any[]>('midi.builtin').then(setBuiltin).catch(() => {});
  }, []);
  useEffect(() => {
    void call<MappingEntry[]>('midi.get_mapping').then(setMapping).catch(() => {});
  }, [midiProfile, ports]);

  useEffect(() => {
    if (!learnAction) return;
    fire('midi.learn', { on: true });
    const off = bridge.onEvent((name, data) => {
      if (name !== 'midi.message') return;
      const m: MidiMessage = data.message;
      if (m.kind === 'note_off') return;
      const entry: MappingEntry = { kind: MIDI_KIND[m.kind], channel: m.channel, data1: m.data1, action: learnAction, control: m.kind === 'cc' && learnControl === 'button' ? 'absolute' : learnControl };
      const next = [...mapping.filter((e) => !(e.kind === entry.kind && e.channel === entry.channel && e.data1 === entry.data1)), entry];
      setMapping(next);
      void call('midi.set_mapping', { mapping: next });
      toast('success', `${learnAction} ← ${entry.kind} ch${entry.channel + 1} #${entry.data1}`);
      setLearnAction(null);
    });
    return () => {
      off?.();
      fire('midi.learn', { on: false });
    };
  }, [learnAction, learnControl, mapping, toast]);

  const conflicts = useMemo(() => findConflicts(prefs.shortcuts), [prefs.shortcuts]);
  useEffect(() => {
    if (!capture) return;
    const h = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === 'Escape') return setCapture(null);
      const combo = comboFromEvent(e);
      if (!combo) return;
      if (RESERVED.has(combo)) {
        toast('warning', `${combo} est réservé par le système.`);
        return;
      }
      setPrefs({ shortcuts: { ...prefs.shortcuts, [capture]: combo === 'Backspace' ? '' : combo } });
      setCapture(null);
    };
    window.addEventListener('keydown', h, true);
    return () => window.removeEventListener('keydown', h, true);
  }, [capture, prefs.shortcuts, setPrefs, toast]);

  return (
    <div className="grid grid-cols-2 gap-4">
      <div>
        <h4 className="label mb-1">Contrôleurs MIDI</h4>
        <div className="mb-2 text-[12px] text-ink-300">{ports.length ? `Connectés : ${ports.join(', ')}` : 'Aucun contrôleur MIDI détecté (branchement à chaud pris en charge).'}</div>
        <div className="mb-2 flex flex-wrap items-center gap-2 rounded-md border border-ink-600 bg-ink-900 p-2 text-[12px]" data-testid="midi-profile-status">
          <span className="flex-1">
            Profil utilisé : <b>{midiProfile ? `${midiProfile} (intégré à l’application)` : mapping.length ? `personnel (${mapping.length} commandes)` : 'aucun'}</b>
          </span>
          <button
            className="btn on"
            data-testid="use-builtin"
            onClick={async () => {
              const r = await activateBuiltinProfile();
              setMapping(await call('midi.get_mapping'));
              toast('success', `Profil intégré « ${r.name} » activé (${r.entries} commandes).`);
            }}
          >
            Utiliser le profil intégré DDJ-400
          </button>
          <button
            className="btn"
            data-testid="test-lights"
            onClick={async () => {
              const r = await call<{ outputs: string[] }>('midi.test_lights');
              if (r.outputs.length) toast('success', `Lumières envoyées à : ${r.outputs.join(', ')}. Elles doivent toutes s’allumer 1 à 2 secondes.`, 6000);
              else toast('warning', 'Aucune sortie vers la platine : rebranchez le câble USB, fermez Rekordbox s’il est ouvert, puis rechargez la page.', 9000);
            }}
          >
            💡 Tester les lumières
          </button>
        </div>
        <MidiMonitor />
        <div className="mb-2 flex flex-wrap items-center gap-1 rounded-md border border-turq/40 bg-turq/5 p-2">
          <button className="btn on" style={{ ['--accent' as any]: 'var(--color-turq)' }} onClick={() => setWizard(true)} data-testid="midi-wizard-open">🎛 Configurer ma platine (tout modèle)</button>
          <MixxxImportButton onDone={setMapping} />
          <span className="w-full text-[10.5px] text-ink-400">Pioneer DDJ (400, FLX4 et autres DDJ) : rien à faire, profil intégré automatique — reconnue même par ses messages. Autre marque : « Configurer ma platine » (2 minutes, aucun fichier à importer).</span>
        </div>
        <ControllerSensitivity onMapping={setMapping} />
        {wizard && <ControllerWizard onClose={() => setWizard(false)} onDone={setMapping} />}
        <div className="mb-2 flex flex-wrap items-center gap-1">
          <select className="input min-w-[200px]" value={learnAction ?? ''} onChange={(e) => setLearnAction(e.target.value || null)} data-testid="midi-learn-action">
            <option value="">— Apprendre : choisir une action —</option>
            {actions.map((a) => <option key={a} value={a}>{a}</option>)}
          </select>
          <select className="input" value={learnControl} onChange={(e) => setLearnControl(e.target.value as MappingEntry['control'])}>
            <option value="button">Bouton</option>
            <option value="absolute">Potentiomètre / fader</option>
            <option value="relative_twos">Encodeur relatif (complément à 2)</option>
            <option value="relative_offset">Encodeur relatif (centré 64)</option>
          </select>
          {learnAction && <span className="text-[11px] text-turq">Bougez la commande sur le contrôleur…</span>}
        </div>
        <div className="scroll-thin max-h-[260px] overflow-auto rounded border border-ink-600">
          {mapping.length === 0 && <div className="p-2 text-[12px] text-ink-400">Aucun mapping. Utilisez l’apprentissage MIDI ci-dessus.</div>}
          {mapping.map((m, i) => (
            <div key={i} className="flex items-center gap-2 border-b border-ink-700 px-2 py-0.5 text-[11.5px]">
              <span className="lcd w-28 text-ink-300">{m.kind} ch{m.channel + 1} #{m.data1}</span>
              <span className="flex-1">{m.action}</span>
              <span className="text-ink-400">{m.control}</span>
              {m.control !== 'button' && (
                <button className={`btn !h-5 !px-1 !text-[9.5px] ${m.invert ? 'on' : ''}`} title="Inverser le sens de cette commande (+ ↔ −)" onClick={() => { const n = mapping.map((x, k) => (k === i ? { ...x, invert: !x.invert } : x)); setMapping(n); void commitMapping(n); }} data-testid={`invert-${i}`}>
                  ⇅ {m.invert ? 'inversé' : 'sens'}
                </button>
              )}
              <button className="text-ink-300 hover:text-danger" onClick={() => { const n = mapping.filter((_, k) => k !== i); setMapping(n); void commitMapping(n); }}>✕</button>
            </div>
          ))}
        </div>
        <div className="mt-2 flex flex-wrap items-center gap-1">
          <input className="input" value={profileName} onChange={(e) => setProfileName(e.target.value)} />
          <button className="btn" onClick={async () => { await savePersonalProfile(profileName, ports[0] ?? '', mapping); setProfiles(await call('midi.profiles')); toast('success', 'Profil MIDI enregistré (utilisé à chaque branchement de cette platine).'); }}>Enregistrer le profil</button>
          <select className="input" value="" onChange={async (e) => { if (e.target.value.startsWith('builtin:')) { const r = await activateBuiltinProfile(); setMapping(await call('midi.get_mapping')); toast('success', `Profil intégré « ${r.name} » activé.`); return; } const p = profiles.find((x) => String(x.id) === e.target.value); if (p) { setMapping(p.mapping); await commitMapping(p.mapping); toast('success', `Profil « ${p.name} » chargé.`); } }}>
            <option value="">Charger un profil…</option>
            {builtin.map((p, i) => <option key={'b' + i} value={'builtin:' + i}>{p.name} (intégré)</option>)}
            {profiles.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        </div>
        <p className="mt-2 text-[10.5px] text-ink-400">Profils intégrés : Pioneer DDJ-400 et DDJ-FLX4 (activés automatiquement au branchement, voyants compris). Autres contrôleurs : apprentissage MIDI ci-dessus (voir docs/MIDI.md).{bridge.platform === 'web' ? ' Version web : Edge ou Chrome requis (Web MIDI), autorisez l’accès MIDI quand le navigateur le demande.' : ''}</p>
      </div>
      <div>
        <div className="mb-1 flex items-center gap-2">
          <h4 className="label">Raccourcis clavier</h4>
          <input className="input !h-6 flex-1" placeholder="Filtrer…" value={filter} onChange={(e) => setFilter(e.target.value)} />
          <button className="btn !h-6" onClick={() => setPrefs({ shortcuts: DEFAULT_SHORTCUTS })}>Défauts</button>
        </div>
        <div className="scroll-thin max-h-[380px] overflow-auto rounded border border-ink-600">
          {ACTIONS.filter((a) => a.label.toLowerCase().includes(filter.toLowerCase())).map((a) => {
            const combo = prefs.shortcuts[a.id] ?? '';
            const conflict = combo && conflicts[combo];
            return (
              <div key={a.id} className="flex items-center gap-2 border-b border-ink-700 px-2 py-0.5 text-[11.5px]">
                <span className="flex-1">{a.label}</span>
                <button className={`lcd min-w-[110px] rounded border px-1.5 py-0.5 text-[11px] ${capture === a.id ? 'border-turq text-turq' : conflict ? 'border-warn text-warn' : 'border-ink-600'}`} onClick={() => setCapture(a.id)} title={conflict ? `Conflit avec : ${conflicts[combo].filter((x) => x !== a.id).join(', ')}` : 'Cliquer puis appuyer sur la touche (Retour arrière = aucun)'}>
                  {capture === a.id ? 'Appuyez…' : combo || '—'}
                </button>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

function GeneralTab() {
  const { prefs, setPrefs, toast } = useUi();
  const [auto, setAuto] = useState(true);
  useEffect(() => {
    void call<Record<string, any>>('settings.get_all').then((s) => setAuto(s['general.auto_backup'] !== false));
  }, []);
  return (
    <div>
      <Row label="Langue">
        <select className="input" value={prefs.language} onChange={(e) => setPrefs({ language: e.target.value as 'fr' | 'en' })}>
          <option value="fr">Français</option>
          <option value="en">English</option>
        </select>
      </Row>
      <Row label="Démarrage" hint="Recharge les morceaux des platines de la dernière session (en pause).">
        <label className="flex items-center gap-1 text-[12px]"><input type="checkbox" checked={prefs.restoreSession} onChange={(e) => setPrefs({ restoreSession: e.target.checked })} /> Restaurer la dernière session</label>
      </Row>
      <Row label="Sauvegarde" hint="Une sauvegarde automatique quotidienne est conservée (7 dernières).">
        <button className="btn" onClick={async () => { const p = await bridge.saveBackup(); if (p) { await call('library.backup', { path: p }); toast('success', `Bibliothèque sauvegardée : ${p}`); } }} data-testid="backup">Sauvegarder maintenant…</button>
        <button className="btn" onClick={async () => { const p = await bridge.openBackup(); if (!p) return; if (!(await bridge.confirm('Restaurer cette sauvegarde ?', 'La bibliothèque actuelle sera remplacée (une copie de sécurité est faite automatiquement).'))) return; try { await call('library.restore', { path: p }); toast('success', 'Bibliothèque restaurée.'); void useLibrary.getState().refresh(); void useLibrary.getState().loadPlaylists(); } catch (e: any) { toast('error', e?.message ?? String(e)); } }}>Restaurer…</button>
        <label className="flex items-center gap-1 text-[12px]"><input type="checkbox" checked={auto} onChange={(e) => { setAuto(e.target.checked); fire('settings.set', { key: 'general.auto_backup', value: e.target.checked }); }} /> Sauvegarde automatique</label>
      </Row>
      <Row label="Historique">
        <button className="btn" onClick={async () => { if (await bridge.confirm('Effacer tout l’historique de lecture ?')) { await call('library.history_clear'); toast('success', 'Historique effacé.'); } }}>Effacer l’historique</button>
      </Row>
      <Row label="Journaux">
        <button className="btn" onClick={() => bridge.openLogs()}>Ouvrir le dossier des journaux</button>
      </Row>
    </div>
  );
}

export function SettingsModal() {
  const { settingsOpen, settingsTab, closeSettings } = useUi();
  if (!settingsOpen) return null;
  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/65" onPointerDown={closeSettings}>
      <div className="panel flex h-[min(720px,90vh)] w-[min(1080px,94vw)] flex-col overflow-hidden" onPointerDown={(e) => e.stopPropagation()} data-testid="settings">
        <div className="flex items-center border-b border-ink-600 px-3">
          <h2 className="mr-4 text-[15px] font-semibold">Paramètres</h2>
          {TABS.map(([id, label]) => (
            <button key={id} className={`h-10 px-3 text-[12px] font-semibold ${settingsTab === id ? 'border-b-2 border-electric text-white' : 'text-ink-300 hover:text-white'}`} onClick={() => useUi.setState({ settingsTab: id })} data-testid={`tab-${id}`}>
              {label}
            </button>
          ))}
          <div className="flex-1" />
          <button className="btn btn-ghost" onClick={closeSettings}>✕</button>
        </div>
        <div className="scroll-thin min-h-0 flex-1 overflow-auto p-4">
          {settingsTab === 'audio' && <AudioTab />}
          {settingsTab === 'interface' && <InterfaceTab />}
          {settingsTab === 'library' && <LibraryTab />}
          {settingsTab === 'controllers' && <ControllersTab />}
          {settingsTab === 'general' && <GeneralTab />}
        </div>
      </div>
    </div>
  );
}
