// Import of Mixxx controller mappings (*.midi.xml, published for hundreds of
// controllers) into NEXUS DJ mapping entries. Only direct bindings are
// converted; script functions (<key>Vendor.function</key>) cannot run here and
// are counted as skipped (typically jogs or shift layers on some controllers).
import type { MappingEntry } from './types';

export interface MixxxImport {
  name: string;
  mapping: MappingEntry[];
  converted: number;
  skipped: number;
  skippedKeys: string[];
}

const BUTTONS: Record<string, string> = {
  play: 'play',
  cue_default: 'cue',
  cue_gotoandplay: 'cue',
  start: 'start',
  start_stop: 'start',
  beatsync: 'sync',
  sync_enabled: 'sync_lock',
  sync_master: 'sync_lock',
  sync_leader: 'sync_lock',
  pfl: 'pfl',
  keylock: 'keylock',
  slip_enabled: 'slip',
  rate_temp_up: 'bend_up',
  rate_temp_down: 'bend_down',
  loop_in: 'loop_in',
  loop_out: 'loop_out',
  reloop_toggle: 'loop_toggle',
  reloop_exit: 'loop_toggle',
  reloop_andstop: 'loop_toggle',
  loop_halve: 'loop_halve',
  loop_double: 'loop_double',
  LoadSelectedTrack: 'load',
};
const ABSOLUTE: Record<string, string> = { rate: 'pitch', volume: 'volume', pregain: 'gain' };

function deckOf(group: string): string | null {
  const m = /^\[Channel([1-4])\]$/.exec(group);
  if (!m) return null;
  return m[1] === '1' || m[1] === '3' ? 'a' : 'b';
}

/** Maps a Mixxx (group, key) to a NEXUS action and its natural control type. */
export function mixxxAction(group: string, key: string): { action: string; kind: 'button' | 'absolute' | 'relative' } | null {
  const deck = deckOf(group);
  if (deck) {
    if (BUTTONS[key]) return { action: `deck.${deck}.${BUTTONS[key]}`, kind: 'button' };
    if (ABSOLUTE[key]) return { action: `deck.${deck}.${ABSOLUTE[key]}`, kind: 'absolute' };
    if (key === 'jog') return { action: `deck.${deck}.jog`, kind: 'relative' };
    let m = /^hotcue_([1-8])_(activate|clear)$/.exec(key);
    if (m) return { action: `deck.${deck}.${m[2] === 'clear' ? 'hotcue_delete' : 'hotcue'}.${m[1]}`, kind: 'button' };
    m = /^beatloop_([\d.]+)_(activate|toggle)$/.exec(key);
    if (m) return { action: `deck.${deck}.loop.${Number(m[1])}`, kind: 'button' };
    m = /^beatlooproll_([\d.]+)_activate$/.exec(key);
    if (m) return { action: `deck.${deck}.loop.${Number(m[1])}`, kind: 'button' };
    m = /^beatjump_([\d.]+)_(forward|backward)$/.exec(key);
    if (m) return { action: `deck.${deck}.jump.${m[2] === 'backward' ? -Number(m[1]) : Number(m[1])}`, kind: 'button' };
    if (key === 'beatjump_forward' || key === 'beatjump_backward') return { action: `deck.${deck}.${key === 'beatjump_forward' ? 'beatjump_fwd' : 'beatjump_back'}`, kind: 'button' };
    return null;
  }
  let m = /^\[EqualizerRack1_\[Channel([1-4])\]_Effect1\]$/.exec(group);
  if (m) {
    const d = deckOf(`[Channel${m[1]}]`)!;
    const band = { parameter1: 'eq_low', parameter2: 'eq_mid', parameter3: 'eq_high' }[key];
    return band ? { action: `deck.${d}.${band}`, kind: 'absolute' } : null;
  }
  m = /^\[QuickEffectRack1_\[Channel([1-4])\]\]$/.exec(group);
  if (m && key === 'super1') return { action: `deck.${deckOf(`[Channel${m[1]}]`)}.filter`, kind: 'absolute' };
  if (group === '[Master]' || group === '[Mixer]') {
    const a = { crossfader: 'mixer.crossfader', volume: 'mixer.master', gain: 'mixer.master', headMix: 'mixer.cue_mix', headVolume: 'mixer.headphone', headGain: 'mixer.headphone' }[key];
    return a ? { action: a, kind: 'absolute' } : null;
  }
  if (group === '[Library]' || group === '[Playlist]') {
    if (['MoveVertical', 'SelectTrackKnob', 'ScrollVertical'].includes(key)) return { action: 'browser.scroll', kind: 'relative' };
    if (['MoveDown', 'SelectNextTrack'].includes(key)) return { action: 'browser.down', kind: 'button' };
    if (['MoveUp', 'SelectPrevTrack'].includes(key)) return { action: 'browser.up', kind: 'button' };
    if (['GoToItem', 'LoadSelectedIntoFirstStopped'].includes(key)) return { action: 'browser.load_focused', kind: 'button' };
  }
  return null;
}

const num = (s: string | null | undefined) => {
  if (!s) return NaN;
  const t = s.trim();
  return t.toLowerCase().startsWith('0x') ? parseInt(t, 16) : parseInt(t, 10);
};

export function parseMixxx(xml: string): MixxxImport {
  const doc = new DOMParser().parseFromString(xml, 'application/xml');
  if (doc.querySelector('parsererror') || !doc.querySelector('MixxxControllerPreset, MixxxMIDIPreset')) throw new Error('Ce fichier n’est pas un mapping Mixxx (.midi.xml).');
  const name = doc.querySelector('info > name')?.textContent?.trim() || 'Contrôleur (Mixxx)';
  const txt = (el: Element, tag: string) => el.querySelector(tag)?.textContent?.trim() ?? '';
  const leds = new Set<string>();
  for (const o of doc.querySelectorAll('outputs > output')) {
    const st = num(txt(o, 'status'));
    const no = num(txt(o, 'midino'));
    if (!Number.isNaN(st) && !Number.isNaN(no)) leds.add(`${st & 0x0f}:${no}`);
  }
  const mapping: MappingEntry[] = [];
  const seen = new Set<string>();
  let skipped = 0;
  const skippedKeys = new Set<string>();
  for (const c of doc.querySelectorAll('controls > control')) {
    const group = txt(c, 'group');
    const key = txt(c, 'key');
    const status = num(txt(c, 'status'));
    const midino = num(txt(c, 'midino'));
    const opts = new Set([...(c.querySelector('options')?.children ?? [])].map((o) => o.tagName.toLowerCase()));
    if (Number.isNaN(status) || opts.has('fourteen-bit-lsb')) continue;
    const a = opts.has('script-binding') || key.includes('.') ? null : mixxxAction(group, key);
    if (!a) {
      skipped++;
      skippedKeys.add(key);
      continue;
    }
    const hi = status & 0xf0;
    const kind: MappingEntry['kind'] = hi === 0xb0 ? 'cc' : hi === 0xe0 ? 'pitchbend' : 'note';
    if (hi !== 0x80 && hi !== 0x90 && hi !== 0xb0 && hi !== 0xe0) continue;
    const channel = status & 0x0f;
    const data1 = kind === 'pitchbend' ? 0 : midino;
    const id = `${kind}:${channel}:${data1}:${a.action}`;
    if (seen.has(id)) continue;
    seen.add(id);
    const invert = opts.has('invert');
    const e: MappingEntry = {
      kind,
      channel,
      data1,
      action: a.action,
      control: a.kind === 'button' ? 'button' : a.kind === 'absolute' ? 'absolute' : opts.has('selectknob') ? 'relative_twos' : 'relative_offset',
    };
    // Mixxx "rate": MIDI 0 = slower; NEXUS pitch: 0 = faster → inverted by default.
    const inv = a.action.endsWith('.pitch') ? !invert : invert;
    if (inv) e.invert = true;
    if (opts.has('fourteen-bit-msb')) e.msb14 = true;
    if (kind === 'note' && leds.has(`${channel}:${midino}`)) e.led = true;
    mapping.push(e);
  }
  return { name, mapping, converted: mapping.length, skipped, skippedKeys: [...skippedKeys].slice(0, 30) };
}

/** Guided setup ("assistant"): classifies the burst of messages a control sent. */
export function classify(msgs: { kind: string; channel: number; data1: number; value: number }[], want: 'button' | 'absolute' | 'relative'): MappingEntry | null {
  let first = msgs.find((m) => (want === 'button' ? m.kind === 'note_on' || m.kind === 'cc' : m.kind !== 'note_off' && (want === 'relative' ? m.kind === 'cc' : true)));
  if (!first) return null;
  // 14-bit faders send MSB (n) + LSB (n + 32): keep the MSB whatever the order.
  if (want === 'absolute' && first.kind === 'cc' && first.data1 >= 0x20 && first.data1 < 0x40) {
    const f = first;
    first = msgs.find((m) => m.kind === 'cc' && m.channel === f.channel && m.data1 === f.data1 - 0x20) ?? first;
  }
  const kind: MappingEntry['kind'] = first.kind === 'cc' ? 'cc' : first.kind === 'pitch_bend' ? 'pitchbend' : 'note';
  const same = msgs.filter((m) => m.kind === first.kind && m.channel === first.channel && m.data1 === first.data1);
  const base = { kind, channel: first.channel, data1: kind === 'pitchbend' ? 0 : first.data1 };
  if (want === 'button' || kind === 'note') return { ...base, control: 'button', action: '' } as MappingEntry;
  if (kind === 'pitchbend') return { ...base, control: 'absolute', action: '' } as MappingEntry;
  if (want === 'relative') {
    const vals = same.map((m) => m.value);
    const twos = vals.every((v) => (v >= 1 && v <= 24) || (v >= 104 && v <= 127));
    return { ...base, control: twos ? 'relative_twos' : 'relative_offset', action: '' } as MappingEntry;
  }
  const lsb = msgs.some((m) => m.kind === 'cc' && m.channel === first.channel && m.data1 === first.data1 + 0x20);
  const e: MappingEntry = { ...base, control: 'absolute', action: '' };
  if (first.data1 < 0x20 && lsb) e.msb14 = true;
  return e;
}
