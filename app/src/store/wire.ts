// Connects engine events to the stores. Called once at startup.
import { bridge, call, fire } from '../lib/engine';
import { decodeWaveform } from '../lib/waveform';
import type { VolumeInfo } from '../lib/types';
import { DEFAULT_PREFS, useUi } from './ui';
import { useEngine } from './engine';
import { useLibrary } from './library';
import { loadSelected } from './actions';
import { fmtBytes } from '../lib/format';
import { personalProfileFor } from '../lib/midiProfiles';

let refreshTimer: ReturnType<typeof setTimeout> | null = null;
function scheduleRefresh(ms = 400) {
  if (refreshTimer) clearTimeout(refreshTimer);
  refreshTimer = setTimeout(() => {
    void useLibrary.getState().refresh();
    void useLibrary.getState().loadPlaylists();
    void useLibrary.getState().loadDistinct();
  }, ms);
}

let audioVersion = 0;

export async function initialSync() {
  const lib = useLibrary.getState();
  try {
    const settings = await call<Record<string, any>>('settings.get_all');
    if (settings['ui.prefs']) useUi.getState().setPrefs({ ...DEFAULT_PREFS, ...settings['ui.prefs'], shortcuts: { ...DEFAULT_PREFS.shortcuts, ...(settings['ui.prefs'].shortcuts ?? {}) } }, false);
    void call<string>('midi.profile_name').then((n) => useEngine.setState({ midiProfile: n || '' })).catch(() => {});
    fire('midi.options', { ...DEFAULT_PREFS.controller, ...(useUi.getState().prefs.controller ?? {}) });
    const session = settings['session.decks'] as { deck: number; track_id: number; position: number }[] | undefined;
    if (useUi.getState().prefs.restoreSession && Array.isArray(session)) {
      for (const s of session) if (s?.track_id) fire('deck.load', { deck: s.deck, track_id: s.track_id, start_at: s.position });
    }
  } catch {
    /* engine not ready */
  }
  try {
    const v0 = audioVersion;
    const a = await call<any>('audio.status');
    // Ignore if the output changed meanwhile (e.g. controller sound card picked automatically).
    if (v0 === audioVersion) useEngine.setState({ audio: a.info });
    const v = await call<VolumeInfo[]>('volumes.list');
    lib.setVolumes(v);
  } catch {
    /* ignore */
  }
  // Re-apply UI mixer / FX state (the engine may have restarted with defaults).
  pushMixerState();
  await Promise.all([lib.refresh(), lib.loadPlaylists(), lib.loadFolders(), lib.loadDistinct()]);
}

export function wire() {
  const ui = () => useUi.getState();
  const eng = () => useEngine.getState();

  bridge.onEngineState((state, info) => {
    useEngine.setState({ engineState: state, engineInfo: info });
    if (state === 'crashed') ui().toast('error', info || 'Le moteur audio s’est arrêté', 8000);
    if (state === 'ready') void initialSync();
  });

  bridge.onFullscreen((on) => useUi.setState({ fullscreen: on }));

  bridge.onEvent((name, data) => {
    switch (name) {
      case 'status':
        eng().setStatus(data);
        break;
      case 'web.audio_state':
        useEngine.setState({ webAudioState: data.state });
        break;
      case 'ready':
        useEngine.setState({ engineState: 'ready', audio: data.audio, midiPorts: data.midi_ports ?? [] });
        break;
      case 'deck.loading':
        eng().setDeck(data.deck, { loading: true, error: null, loadId: data.load_id });
        break;
      case 'deck.loaded':
        eng().onLoaded(data);
        persistSession();
        break;
      case 'deck.analyzed': {
        const wf = decodeWaveform(data.waveform);
        eng().setDeck(data.deck, { analysis: data.analysis, track: data.track, ...(wf ? { waveform: wf } : {}) });
        scheduleRefresh();
        break;
      }
      case 'deck.load_error':
        eng().setDeck(data.deck, { loading: false, error: data.message });
        ui().toast('error', `Platine ${data.deck ? 'B' : 'A'} : ${data.message}`, 7000);
        break;
      case 'deck.hotcues':
        eng().setDeck(data.deck, { hotCues: data.hot_cues });
        break;
      case 'deck.media_lost':
        ui().toast('warning', `Platine ${data.deck ? 'B' : 'A'} : ${data.message}`, 8000);
        break;
      case 'audio.device':
        useEngine.setState({ audioState: data.state, audioMessage: data.message ?? '', ...(data.info ? { audio: data.info } : {}) });
        if (data.message) ui().toast(data.state === 'running' ? 'success' : 'warning', data.message, 7000);
        break;
      case 'analysis.done':
        useEngine.setState({ analysisPending: data.remaining });
        scheduleRefresh(data.remaining > 0 ? 1500 : 200);
        break;
      case 'library.changed':
      case 'library.history_changed':
        scheduleRefresh();
        break;
      case 'library.scan_progress':
        useLibrary.setState({ scanProgress: { done: data.done, total: data.total } });
        if (data.done >= data.total) setTimeout(() => useLibrary.setState({ scanProgress: null }), 1500);
        break;
      case 'volumes.changed': {
        useLibrary.getState().setVolumes(data.volumes);
        if (!data.initial) {
          for (const v of data.unmounted ?? []) ui().toast('warning', `Support « ${v.label} » déconnecté — ${data.tracks_unavailable} morceau(x) marqué(s) indisponible(s). Métadonnées et playlists conservées.`, 8000);
          for (const v of data.mounted ?? []) {
            if (v.removable) ui().toast('success', `Support « ${v.label} » connecté (${fmtBytes(v.available_bytes)} libres)${data.tracks_restored ? ` — ${data.tracks_restored} morceau(x) restauré(s)` : ''}.`, 6000);
          }
          scheduleRefresh(100);
        }
        break;
      }
      case 'midi.devices':
        useEngine.setState({ midiPorts: data.connected, ...(data.connected?.length ? {} : { sinkNeeded: null }) });
        for (const p of data.added ?? []) ui().toast('info', `Contrôleur MIDI connecté : ${p}`);
        if (data.added?.length) void applySavedProfile(data.added);
        for (const p of data.removed ?? []) ui().toast('warning', `Contrôleur MIDI déconnecté : ${p}`);
        break;
      case 'midi.profile':
        useEngine.setState({ midiProfile: data.name });
        ui().toast('success', data.detected ? `Platine reconnue à ses messages : profil intégré « ${data.name} » activé.` : `Profil intégré « ${data.name} » activé pour ${data.port} — le contrôleur pilote NEXUS DJ.`, 6000);
        break;
      case 'web.notice':
        ui().toast(data.level, data.text, 9000);
        break;
      case 'midi.pickup': {
        const what = /pitch$/.test(data.action) ? `Tempo ${data.action.includes('.a.') ? 'A' : 'B'}` : 'Crossfader';
        const up = data.target > data.value;
        const dir = /pitch$/.test(data.action) ? (up ? '↑ vers le haut' : '↓ vers le bas') : up ? '→ vers la droite' : '← vers la gauche';
        ui().toast('info', `${what} : le logiciel est ailleurs (SYNC ou souris). Ramenez le fader ${dir} jusqu’à la valeur actuelle, il reprendra la main sans saut.`, 3500);
        break;
      }
      case 'web.sink_needed':
        useEngine.setState({ sinkNeeded: data.port });
        break;
      case 'audio.changed':
        audioVersion++;
        useEngine.setState({ audio: data.info });
        break;
      case 'midi.action':
        if (data.action?.endsWith('.load')) loadSelected(data.action.startsWith('deck.a') ? 0 : 1);
        if (data.action === 'browser.load_focused') {
          const st = eng().status;
          loadSelected(st?.decks[0]?.playing && !st?.decks[1]?.playing ? 1 : 0);
        }
        if (data.action === 'browser.scroll' || data.action === 'browser.down' || data.action === 'browser.up') moveSelection(data.action === 'browser.up' ? -1 : data.delta || 1);
        break;
      case 'midi.control':
        applyMidiControl(data.action, data.value);
        break;
      case 'fx.changed': {
        const fx = eng().fx.map((u) => u.slice());
        fx[data.unit][data.slot] = { kind: data.kind, on: data.on, wet: data.wet, p1: data.p1, p2: data.p2, beats: data.beats, bpm_sync: data.bpm_sync };
        useEngine.setState({ fx });
        break;
      }
      default:
        break;
    }
  });
}

import { knobToEq } from '../lib/format';

export function pushMixerState() {
  const { mixer: m, fx } = useEngine.getState();
  for (const ch of [0, 1]) {
    fire('mixer.set', { param: 'gain', ch, value: knobToEq(m.gain[ch]) });
    fire('mixer.set', { param: 'eq_high', ch, value: knobToEq(m.high[ch]) });
    fire('mixer.set', { param: 'eq_mid', ch, value: knobToEq(m.mid[ch]) });
    fire('mixer.set', { param: 'eq_low', ch, value: knobToEq(m.low[ch]) });
    fire('mixer.set', { param: 'filter', ch, value: m.filter[ch] * 2 - 1 });
    fire('mixer.set', { param: 'volume', ch, value: m.volume[ch] });
    fire('mixer.set', { param: 'pfl', ch, value: m.pfl[ch] });
    fx[ch].forEach((s, slot) => s.on && fire('fx.set', { unit: ch, slot, ...s }));
  }
  fire('mixer.set', { param: 'crossfader', value: m.crossfader });
  fire('mixer.set', { param: 'xf_curve', value: m.curve, custom: m.curveCustom, reverse: m.reverse });
  fire('mixer.set', { param: 'master', value: m.master });
  fire('mixer.set', { param: 'cue_mix', value: m.cueMix });
  fire('mixer.set', { param: 'headphone', value: m.headphone });
  fire('mixer.set', { param: 'split_cue', value: m.splitCue });
}

/** A personal profile saved for this controller (assistant / import) is reloaded when it is plugged in. */
async function applySavedProfile(ports: string[]) {
  try {
    for (const port of ports) {
      const p = await personalProfileFor(port);
      if (p) {
        await call('midi.set_mapping', { mapping: p.mapping });
        useUi.getState().toast('success', `Profil personnel « ${p.name} » chargé pour ${port}.`, 5000);
        return;
      }
    }
  } catch {
    /* no profiles */
  }
}

function moveSelection(delta: number) {
  const { rows, selected, select } = useLibrary.getState();
  if (!rows.length) return;
  const i = Math.max(0, rows.findIndex((r) => r.id === selected[0]));
  const n = Math.min(rows.length - 1, Math.max(0, i + delta));
  select([rows[n].id], rows[n].id);
}

function applyMidiControl(action: string, v: number) {
  const m = /^deck\.([ab])\.(eq_high|eq_mid|eq_low|gain|filter|volume)$/.exec(action);
  const e = useEngine.getState();
  const p = /^deck\.([ab])\.pfl$/.exec(action);
  if (p) {
    e.setMixer('pfl', v > 0.5, p[1] === 'a' ? 0 : 1);
    return;
  }
  if (m) {
    const ch = m[1] === 'a' ? 0 : 1;
    const key = ({ eq_high: 'high', eq_mid: 'mid', eq_low: 'low', gain: 'gain', filter: 'filter', volume: 'volume' } as const)[m[2] as 'eq_high'];
    e.setMixer(key, v, ch);
  } else if (action === 'mixer.crossfader') e.setMixer('crossfader', v);
  else if (action === 'mixer.master') e.setMixer('master', v);
  else if (action === 'mixer.cue_mix') e.setMixer('cueMix', v);
  else if (action === 'mixer.headphone') e.setMixer('headphone', v);
}

let sessionTimer: ReturnType<typeof setInterval> | null = null;
function persistSession() {
  const save = () => {
    const st = useEngine.getState();
    const decks = st.decks.map((d, i) => ({ deck: i, track_id: d.track?.id ?? 0, position: st.status?.decks[i]?.position ?? 0 })).filter((d) => d.track_id);
    fire('settings.set', { key: 'session.decks', value: decks });
  };
  save();
  sessionTimer ??= setInterval(save, 15000);
}
