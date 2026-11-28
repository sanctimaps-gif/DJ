// User actions shared by the UI, keyboard shortcuts and MIDI UI-actions.
import { bridge, call, fire, webBridge } from '../lib/engine';
import { knobToEq } from '../lib/format';
import { useEngine } from './engine';
import { useLibrary } from './library';
import { useUi } from './ui';

export const deckIndex = (d: 'A' | 'B' | string) => (d === 'A' || d === 'a' ? 0 : 1);

export function loadTrack(deck: number, trackId: number, play = false) {
  const st = useEngine.getState().status?.decks[deck];
  if (st?.playing && st.loaded) {
    useUi.getState().toast('warning', `Platine ${deck ? 'B' : 'A'} en lecture : chargement refusé (mettez en pause d'abord).`);
    return;
  }
  useEngine.getState().setDeck(deck, { loading: true, error: null });
  fire('deck.load', { deck, track_id: trackId, play });
}

export function loadPath(deck: number, path: string) {
  const st = useEngine.getState().status?.decks[deck];
  if (st?.playing && st.loaded) {
    useUi.getState().toast('warning', `Platine ${deck ? 'B' : 'A'} en lecture : chargement refusé.`);
    return;
  }
  useEngine.getState().setDeck(deck, { loading: true, error: null });
  fire('deck.load', { deck, path });
}

export function loadSelected(deck: number) {
  const { selected, rows } = useLibrary.getState();
  const id = selected[0] ?? rows[0]?.id;
  if (id) loadTrack(deck, id);
}

export const togglePlay = (deck: number) => fire('deck.play', { deck });
export const cue = (deck: number, pressed: boolean) => fire('deck.cue', { deck, pressed });
export const sync = (deck: number) => fire('deck.sync', { deck });

export function setMixer(param: string, value: number | boolean | string, ch?: number, extra?: Record<string, unknown>) {
  fire('mixer.set', { param, value, ...(ch !== undefined ? { ch } : {}), ...(extra ?? {}) });
}

/** Mixer knob helpers: UI stores normalized knob values, engine gets gains. */
export function setEqKnob(band: 'high' | 'mid' | 'low', ch: number, v: number) {
  useEngine.getState().setMixer(band, v, ch);
  setMixer(`eq_${band}`, knobToEq(v), ch);
}
export function setGainKnob(ch: number, v: number) {
  useEngine.getState().setMixer('gain', v, ch);
  setMixer('gain', knobToEq(v), ch);
}
export function setFilterKnob(ch: number, v: number) {
  useEngine.getState().setMixer('filter', v, ch);
  setMixer('filter', v * 2 - 1, ch);
}
export function setVolume(ch: number, v: number) {
  useEngine.getState().setMixer('volume', v, ch);
  setMixer('volume', v, ch);
}
export function setCrossfader(v: number) {
  v = Math.min(1, Math.max(0, v));
  useEngine.getState().setMixer('crossfader', v);
  setMixer('crossfader', v);
}
export function togglePfl(ch: number) {
  const on = !useEngine.getState().mixer.pfl[ch];
  useEngine.getState().setMixer('pfl', on, ch);
  setMixer('pfl', on, ch);
  const audio = useEngine.getState().audio;
  if (on && audio && !audio.cue_available) {
    useUi.getState().toast('warning', 'Préécoute casque : ' + (audio.cue_message || 'aucune sortie casque indépendante : la préécoute n’est pas audible séparément du Master.'), 7000);
  }
}

export function toggleFx(unit: number, slot: number) {
  const s = useEngine.getState().fx[unit][slot];
  useEngine.getState().setFx(unit, slot, { kind: s.kind, on: !s.on });
}

export async function importFolder() {
  const p = await bridge.openFolder('Importer un dossier musical');
  if (!p) return;
  useUi.getState().toast('info', `Analyse du dossier ${p}…`);
  try {
    const r = await call<any>('library.add_folder', { path: p, analyze: useUi.getState().prefs.autoAnalyze });
    useUi.getState().toast('success', `${r.added} morceau(x) ajouté(s), ${r.unchanged} inchangé(s), ${r.relinked} retrouvé(s)${r.copied ? ` — ${r.copied} copié(s) dans l’application` : ''}.`);
  } catch (e: any) {
    useUi.getState().toast('error', `Import impossible : ${e?.message ?? e}`);
  }
  void useLibrary.getState().loadFolders();
}

export async function importFiles() {
  const files = await bridge.openFiles();
  if (!files || files.length === 0) return;
  try {
    const r = await call<any>('library.import', { paths: files, analyze: useUi.getState().prefs.autoAnalyze });
    useUi.getState().toast('success', `${r.added} morceau(x) ajouté(s).`);
  } catch (e: any) {
    useUi.getState().toast('error', `Import impossible : ${e?.message ?? e}`);
  }
}

export async function importPath(path: string) {
  try {
    const r = await call<any>('library.import', { paths: [path], analyze: useUi.getState().prefs.autoAnalyze });
    useUi.getState().toast('success', `${r.added} morceau(x) ajouté(s) depuis ${path}${r.copied ? ` — ${r.copied} copié(s) dans l’application : ils resteront disponibles sans la clé` : ''}.`, 7000);
  } catch (e: any) {
    useUi.getState().toast('error', `Import impossible : ${e?.message ?? e}`);
  }
}

export async function loadDemo() {
  useUi.getState().toast('info', 'Import des morceaux de démo…');
  try {
    const r = await call<any>('library.load_demo');
    useUi.getState().toast('success', `${r.added} morceau(x) de démo ajouté(s) — analyse en cours.`);
  } catch (e: any) {
    useUi.getState().toast('error', `Démo indisponible : ${e?.message ?? e}`);
  }
}

/** Import files / folders dragged from Windows Explorer, a USB key, Finder… */
export async function importDropped(dt: DataTransfer) {
  const ui = useUi.getState();
  try {
    let args: Record<string, unknown> | null = null;
    if (webBridge) {
      const tok = await webBridge.tokenForDrop(dt);
      if (tok) args = { paths: [tok] };
    } else if (bridge.pathForFile) {
      const paths = Array.from(dt.files).map((f) => bridge.pathForFile!(f)).filter(Boolean);
      if (paths.length) args = { paths };
    }
    if (!args) return ui.toast('warning', 'Aucun fichier à importer.');
    ui.toast('info', 'Import en cours…');
    const r = await call<any>('library.import', { ...args, analyze: ui.prefs.autoAnalyze });
    ui.toast(r.added ? 'success' : 'warning', `${r.added} morceau(x) ajouté(s)${r.unchanged ? `, ${r.unchanged} déjà présent(s)` : ''}${r.failed ? `, ${r.failed} illisible(s)` : ''}${r.copied ? ` — ${r.copied} copié(s) dans l’application` : ''}.`, 7000);
  } catch (e: any) {
    ui.toast('error', `Import impossible : ${e?.message ?? e}`);
  }
}
