import { useEffect } from 'react';
import { fire } from './engine';
import { comboFromEvent, invert, ACTIONS } from './shortcuts';
import { cue, loadSelected, setCrossfader, sync, toggleFx, togglePfl, togglePlay } from '../store/actions';
import { useEngine } from '../store/engine';
import { useUi } from '../store/ui';
import { bridge } from './engine';

const modeOf = new Map(ACTIONS.map((a) => [a.id, a.mode]));

function run(action: string, down: boolean) {
  const m = /^deck\.(A|B|focused)\.(.+)$/.exec(action);
  if (m) {
    const deck = m[1] === 'focused' ? useUi.getState().focusedDeck : m[1] === 'A' ? 0 : 1;
    const what = m[2];
    if (what === 'cue') return cue(deck, down);
    if (what === 'bend_up') return fire('deck.bend', { deck, amount: down ? 1 : 0 });
    if (what === 'bend_down') return fire('deck.bend', { deck, amount: down ? -1 : 0 });
    const hc = /^hotcue\.(\d)$/.exec(what);
    if (hc) return fire('deck.hotcue', { deck, slot: Number(hc[1]) - 1, action: down ? 'press' : 'release' });
    if (!down) return;
    switch (what) {
      case 'play':
        return togglePlay(deck);
      case 'sync':
        return sync(deck);
      case 'load':
        return loadSelected(deck);
      case 'loop4':
        return fire('deck.auto_loop', { deck, beats: 4 });
      case 'loop_exit':
        return fire('deck.loop_toggle', { deck });
      case 'jump_back':
        return fire('deck.beat_jump', { deck, beats: -4 });
      case 'jump_fwd':
        return fire('deck.beat_jump', { deck, beats: 4 });
      case 'pfl':
        return togglePfl(deck);
      case 'fx1':
        return toggleFx(deck, 0);
    }
    return;
  }
  if (!down) return;
  const step = useUi.getState().prefs.xfStep;
  const xf = useEngine.getState().mixer.crossfader;
  switch (action) {
    case 'mixer.xf_left':
      return setCrossfader(xf - step);
    case 'mixer.xf_right':
      return setCrossfader(xf + step);
    case 'mixer.xf_center':
      return setCrossfader(0.5);
    case 'library.search':
      return window.dispatchEvent(new Event('nexus:focus-search'));
    case 'app.fullscreen':
      return bridge.toggleFullscreen();
  }
}

/** Global keyboard shortcuts (ignored while typing in inputs). */
export function useShortcuts() {
  useEffect(() => {
    const held = new Set<string>();
    const isTyping = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      return !!t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable);
    };
    const down = (e: KeyboardEvent) => {
      if (e.key === 'Shift') useUi.setState({ shift: true });
      if (isTyping(e) || useUi.getState().settingsOpen) return;
      const combo = comboFromEvent(e);
      const action = invert(useUi.getState().prefs.shortcuts).get(combo);
      if (!action) return;
      e.preventDefault();
      if (e.repeat || held.has(combo)) return;
      held.add(combo);
      run(action, true);
    };
    const up = (e: KeyboardEvent) => {
      if (e.key === 'Shift') useUi.setState({ shift: false });
      // Release every held combo using this key (modifiers may have changed).
      for (const combo of [...held]) {
        const key = combo.split('+').pop();
        const cur = comboFromEvent({ key: e.key, code: e.code, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false }).split('+').pop();
        if (key === cur) {
          held.delete(combo);
          const action = invert(useUi.getState().prefs.shortcuts).get(combo);
          if (action && modeOf.get(action) === 'hold') run(action, false);
        }
      }
    };
    const blur = () => {
      for (const combo of held) {
        const action = invert(useUi.getState().prefs.shortcuts).get(combo);
        if (action && modeOf.get(action) === 'hold') run(action, false);
      }
      held.clear();
      useUi.setState({ shift: false });
    };
    window.addEventListener('keydown', down);
    window.addEventListener('keyup', up);
    window.addEventListener('blur', blur);
    return () => {
      window.removeEventListener('keydown', down);
      window.removeEventListener('keyup', up);
      window.removeEventListener('blur', blur);
    };
  }, []);
}
