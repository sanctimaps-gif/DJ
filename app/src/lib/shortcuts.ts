// Configurable keyboard shortcuts.
// Bindings are strings like "Space", "Shift+Q", "Ctrl+ArrowLeft".

export interface ShortcutAction {
  id: string;
  label: string;
  /** "press" fires on keydown only; "hold" also fires on keyup. */
  mode: 'press' | 'hold';
}

const deckActions = (d: 'A' | 'B'): ShortcutAction[] => [
  { id: `deck.${d}.play`, label: `Play/Pause ${d}`, mode: 'press' },
  { id: `deck.${d}.cue`, label: `Cue ${d}`, mode: 'hold' },
  { id: `deck.${d}.sync`, label: `Sync ${d}`, mode: 'press' },
  { id: `deck.${d}.load`, label: `Charger la sélection sur ${d}`, mode: 'press' },
  { id: `deck.${d}.loop4`, label: `Loop 4 temps ${d}`, mode: 'press' },
  { id: `deck.${d}.loop_exit`, label: `Reloop / Exit ${d}`, mode: 'press' },
  { id: `deck.${d}.jump_back`, label: `Beat jump −4 ${d}`, mode: 'press' },
  { id: `deck.${d}.jump_fwd`, label: `Beat jump +4 ${d}`, mode: 'press' },
  { id: `deck.${d}.bend_down`, label: `Pitch bend − ${d}`, mode: 'hold' },
  { id: `deck.${d}.bend_up`, label: `Pitch bend + ${d}`, mode: 'hold' },
  { id: `deck.${d}.pfl`, label: `Préécoute ${d}`, mode: 'press' },
  { id: `deck.${d}.fx1`, label: `Effet 1 ${d}`, mode: 'press' },
  ...Array.from({ length: 8 }, (_, i) => ({ id: `deck.${d}.hotcue.${i + 1}`, label: `Hot cue ${i + 1} ${d}`, mode: 'hold' as const })),
];

export const ACTIONS: ShortcutAction[] = [
  { id: 'deck.focused.play', label: 'Play/Pause (platine active)', mode: 'press' },
  ...deckActions('A'),
  ...deckActions('B'),
  { id: 'mixer.xf_left', label: 'Crossfader ← (pas)', mode: 'press' },
  { id: 'mixer.xf_right', label: 'Crossfader → (pas)', mode: 'press' },
  { id: 'mixer.xf_center', label: 'Crossfader au centre', mode: 'press' },
  { id: 'library.search', label: 'Rechercher dans la bibliothèque', mode: 'press' },
  { id: 'app.fullscreen', label: 'Plein écran', mode: 'press' },
];

export const DEFAULT_SHORTCUTS: Record<string, string> = {
  'deck.focused.play': 'Space',
  'deck.A.play': 'Z',
  'deck.A.cue': 'A',
  'deck.A.sync': 'S',
  'deck.A.load': 'Shift+ArrowLeft',
  'deck.A.loop4': 'Q',
  'deck.A.loop_exit': 'W',
  'deck.A.jump_back': 'E',
  'deck.A.jump_fwd': 'R',
  'deck.A.bend_down': 'D',
  'deck.A.bend_up': 'F',
  'deck.A.pfl': 'C',
  'deck.A.fx1': 'V',
  'deck.A.hotcue.1': '1',
  'deck.A.hotcue.2': '2',
  'deck.A.hotcue.3': '3',
  'deck.A.hotcue.4': '4',
  'deck.B.play': 'M',
  'deck.B.cue': 'J',
  'deck.B.sync': 'K',
  'deck.B.load': 'Shift+ArrowRight',
  'deck.B.loop4': 'U',
  'deck.B.loop_exit': 'I',
  'deck.B.jump_back': 'O',
  'deck.B.jump_fwd': 'P',
  'deck.B.bend_down': 'H',
  'deck.B.bend_up': 'L',
  'deck.B.pfl': 'N',
  'deck.B.fx1': 'B',
  'deck.B.hotcue.1': '7',
  'deck.B.hotcue.2': '8',
  'deck.B.hotcue.3': '9',
  'deck.B.hotcue.4': '0',
  'mixer.xf_left': 'ArrowLeft',
  'mixer.xf_right': 'ArrowRight',
  'mixer.xf_center': 'ArrowDown',
  'library.search': 'Ctrl+F',
  'app.fullscreen': 'F11',
};

/** Combos reserved by the OS / Electron that must not be bound. */
export const RESERVED = new Set(['Ctrl+Q', 'Ctrl+W', 'Ctrl+R', 'Ctrl+Shift+R', 'Ctrl+Shift+I', 'Alt+F4', 'Ctrl+Tab', 'Meta+Q', 'Meta+W', 'Meta+H', 'Meta+M', 'Meta+Tab', 'Ctrl+C', 'Ctrl+V', 'Ctrl+X', 'Ctrl+Z', 'Ctrl+A', 'Meta+C', 'Meta+V', 'Meta+X', 'Meta+Z', 'Meta+A']);

export function comboFromEvent(e: { key: string; code?: string; ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }): string {
  let key = e.key;
  if (key === ' ') key = 'Space';
  // Use the physical digit / letter so Shift doesn't change the key name.
  if (e.code && /^Key[A-Z]$/.test(e.code)) key = e.code.slice(3);
  else if (e.code && /^Digit\d$/.test(e.code)) key = e.code.slice(5);
  else if (key.length === 1) key = key.toUpperCase();
  if (['Control', 'Shift', 'Alt', 'Meta'].includes(key)) return '';
  const parts: string[] = [];
  if (e.ctrlKey) parts.push('Ctrl');
  if (e.altKey) parts.push('Alt');
  if (e.shiftKey) parts.push('Shift');
  if (e.metaKey) parts.push('Meta');
  parts.push(key);
  return parts.join('+');
}

/** Returns the action ids bound to the same combo (conflicts). */
export function findConflicts(map: Record<string, string>): Record<string, string[]> {
  const byCombo: Record<string, string[]> = {};
  for (const [action, combo] of Object.entries(map)) {
    if (!combo) continue;
    (byCombo[combo] ??= []).push(action);
  }
  return Object.fromEntries(Object.entries(byCombo).filter(([, v]) => v.length > 1));
}

export function invert(map: Record<string, string>): Map<string, string> {
  const m = new Map<string, string>();
  for (const [action, combo] of Object.entries(map)) if (combo) m.set(combo, action);
  return m;
}
