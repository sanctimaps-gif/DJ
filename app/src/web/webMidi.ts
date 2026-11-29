// Web edition: DJ controllers through the Web MIDI API (Edge / Chrome).
// Same mapping format and actions as the desktop engine (engine/src/midi.rs,
// controller/handlers.rs), built-in Pioneer DDJ-400 profile, 14-bit faders,
// jog scaling and LED feedback on the controller.
import ddj400 from '../../../engine/crates/engine/profiles/pioneer-ddj-400.json';
import flx4 from '../../../engine/crates/engine/profiles/pioneer-ddj-flx4.json';
import { knobToEq } from '../lib/format';

export interface MapEntry {
  kind: 'note' | 'cc' | 'pitchbend';
  channel: number;
  data1: number;
  action: string;
  control?: 'button' | 'absolute' | 'relative_twos' | 'relative_offset';
  invert?: boolean;
  scale?: number;
  msb14?: boolean;
  led?: boolean;
}

const DECK_ACTIONS = [
  'play', 'cue', 'start', 'sync', 'sync_lock', 'keylock', 'slip', 'brake', 'pfl', 'jog', 'jog_touch', 'jog_search', 'pitch', 'bend_up', 'bend_down',
  'eq_high', 'eq_mid', 'eq_low', 'gain', 'filter', 'volume', 'loop_in', 'loop_out', 'loop_toggle', 'loop_halve', 'loop_double',
  'auto_loop_4', 'auto_loop_8', 'beatjump_back', 'beatjump_fwd', 'load',
];
export const ACTIONS: string[] = [
  ...['a', 'b'].flatMap((d) => [
    ...DECK_ACTIONS.map((a) => `deck.${d}.${a}`),
    ...[1, 2, 3, 4, 5, 6, 7, 8].flatMap((i) => [`deck.${d}.hotcue.${i}`, `deck.${d}.hotcue_delete.${i}`]),
    ...[0.25, 0.5, 1, 2, 4, 8, 16, 32].map((b) => `deck.${d}.loop.${b}`),
    ...[-8, -4, -2, -1, 1, 2, 4, 8].map((b) => `deck.${d}.jump.${b}`),
    ...[1, 2, 3].flatMap((s) => [`fx.${d}.${s}.on`, `fx.${d}.${s}.wet`, `fx.${d}.${s}.p1`]),
  ]),
  'mixer.crossfader', 'mixer.master', 'mixer.cue_mix', 'mixer.headphone', 'browser.scroll', 'browser.up', 'browser.down', 'browser.load_focused',
];

type Profile = { name: string; device_match: string; mapping: MapEntry[]; init_sysex?: number[] };
export const BUILTIN = [ddj400 as Profile, flx4 as Profile];

/** Built-in profile for a port name; other Pioneer DDJ names fall back to the DDJ-400 layout. */
export function builtinFor(port: string): Profile | undefined {
  const lp = port.toLowerCase();
  return BUILTIN.find((b) => lp.includes(b.device_match.toLowerCase())) ?? (/ddj|pioneer/.test(lp) ? BUILTIN[0] : undefined);
}

/** Recognizes a Pioneer DDJ by what it sends (jogs, jog touch, PLAY, CUE on decks 1-2). */
export function looksLikeDdj(m: { kind: string; channel: number; data1: number; value: number }): boolean {
  if (m.channel > 1) return false;
  if (m.kind === 'cc') return (m.data1 === 0x21 || m.data1 === 0x22) && m.value >= 56 && m.value <= 72 && m.value !== 64;
  return m.kind === 'note_on' && (m.data1 === 0x36 || m.data1 === 0x0b || m.data1 === 0x0c);
}

type Req = (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
type Emit = (name: string, data: unknown) => void;

interface Msg {
  kind: 'note_on' | 'note_off' | 'cc' | 'pitch_bend';
  channel: number;
  data1: number;
  value: number;
  value14: number;
}

export function parseMidi(b: ArrayLike<number>): Msg | null {
  const st = b[0] ?? 0;
  const ch = st & 0x0f;
  const d1 = b[1] ?? 0;
  const d2 = b[2] ?? 0;
  let kind: Msg['kind'];
  switch (st & 0xf0) {
    case 0x90:
      kind = d2 === 0 ? 'note_off' : 'note_on';
      break;
    case 0x80:
      kind = 'note_off';
      break;
    case 0xb0:
      kind = 'cc';
      break;
    case 0xe0:
      kind = 'pitch_bend';
      break;
    default:
      return null;
  }
  return { kind, channel: ch, data1: kind === 'pitch_bend' ? 0 : d1, value: d2, value14: (d2 << 7) | d1 };
}

const kindOf = (m: Msg) => (m.kind === 'cc' ? 'cc' : m.kind === 'pitch_bend' ? 'pitchbend' : 'note');

export class WebMidi {
  access: any = null;
  supported = typeof navigator !== 'undefined' && typeof (navigator as any).requestMIDIAccess === 'function';
  learn = false;
  mapping: MapEntry[] = [];
  profileName = '';
  private connected = new Set<string>();
  private lsb = new Map<string, number>();
  private leds = new Map<string, boolean>();
  private status: any = null;
  private mixerPfl = [false, false];
  private fxOn = [[false, false, false], [false, false, false]];
  private jogTouched = [false, false];
  /** Sensitivity: jog edge (bend), platter (scratch), browse rows per click, tempo pickup. */
  opts = { bend: 2.5, scratch: 1, browse: 1, pickup: true };
  setOptions(o: Partial<WebMidi['opts']>) {
    const c = (x: unknown, lo: number, hi: number, d: number) => (typeof x === 'number' && Number.isFinite(x) ? Math.min(hi, Math.max(lo, x)) : d);
    this.opts = { bend: c(o.bend, 0.1, 10, this.opts.bend), scratch: c(o.scratch, 0.1, 5, this.opts.scratch), browse: c(o.browse, 1, 10, this.opts.browse), pickup: typeof o.pickup === 'boolean' ? o.pickup : this.opts.pickup };
    return this.opts;
  }

  constructor(private req: Req, private emit: Emit, saved: MapEntry[] | undefined) {
    if (saved && saved.length) {
      this.mapping = saved;

    }
  }

  async start() {
    if (!this.supported || this.access) return;
    try {
      // SysEx lets NEXUS ask the controller for its fader/knob positions at connection.
      this.access = await (navigator as any).requestMIDIAccess({ sysex: true }).catch(() => (navigator as any).requestMIDIAccess({ sysex: false }));
    } catch (e) {
      this.emit('midi.devices', { connected: [], added: [], removed: [], error: 'Accès MIDI refusé par le navigateur.' });
      return;
    }
    this.access.onstatechange = () => this.refresh();
    this.refresh();
  }

  ports(): string[] {
    if (!this.access) return [];
    return [...this.access.inputs.values()].map((i: any) => i.name as string);
  }

  private refresh() {
    const now = new Set<string>();
    for (const input of this.access.inputs.values()) {
      if (input.state === 'disconnected') continue;
      now.add(input.name);
      input.onmidimessage = (e: any) => this.handle(e.data, input.name);
    }
    const added = [...now].filter((n) => !this.connected.has(n));
    const removed = [...this.connected].filter((n) => !now.has(n));
    this.connected = now;
    if (!added.length && !removed.length) return;
    this.emit('midi.devices', { connected: [...now], added, removed });
    if (added.length) this.leds.clear();
    // Open the controller outputs now so the first lights are not lost.
    for (const o of this.outputsFor()) void o.open?.().catch?.(() => {});
    for (const port of added) {
      // Ask the controller for the current position of every knob / fader,
      // so the software starts in the same state as the hardware.
      const sx = builtinFor(port)?.init_sysex;
      if (sx && this.access.sysexEnabled) setTimeout(() => this.sendTo(port, sx), 250);
    }
    for (const port of added) {
      // Built-in profile: always applied to a recognized controller (a personal
      // profile explicitly chosen by the user is applied after by the UI).
      const p = builtinFor(port);
      if (p) this.applyBuiltin(p, port);
    }
  }

  private outputsFor(port?: string): any[] {
    const first = (n: string) => String(n).split(' ')[0].toLowerCase();
    return [...this.access.outputs.values()].filter((o: any) => o.state !== 'disconnected' && (port ? o.name === port || first(o.name) === first(port) : [...this.connected].some((n) => o.name === n || first(o.name) === first(n))));
  }

  private sendTo(port: string, bytes: number[]) {
    for (const o of this.outputsFor(port)) {
      try {
        o.send(bytes);
      } catch {
        /* port gone */
      }
    }
  }

  /** Soft takeover: after SYNC or a mouse move, the fader must reach the software value first. */
  private pick = new Map<string, { applied: number; at: number; hw: number; waiting: boolean }>();
  private takeOver(action: string, hw: number, sw: number | undefined): boolean {
    const now = performance.now();
    const e = this.pick.get(action);
    const apply = !e || sw === undefined || now - e.at < 400 || Math.abs(e.applied - sw) < 0.01 || Math.abs(hw - sw) < 0.03 || (e.hw - sw) * (hw - sw) <= 0;
    if (apply) this.pick.set(action, { applied: hw, at: now, hw, waiting: false });
    else {
      if (!e.waiting) this.emit('midi.pickup', { action, target: sw, value: hw });
      e.hw = hw;
      e.waiting = true;
    }
    return apply;
  }

  monitor = false;

  private applyBuiltin(p: Profile, port: string, detected = false) {
    this.mapping = p.mapping;
    this.profileName = p.name;

    this.leds.clear();
    this.emit('midi.profile', { name: p.name, port, detected });
  }

  /** "Utiliser le profil intégré": back to the built-in profile of the connected controller. */
  useBuiltin(): { name: string; entries: number } {
    const port = this.ports().find((x) => builtinFor(x)) ?? this.ports()[0] ?? '';
    const p = builtinFor(port) ?? BUILTIN[0];
    this.applyBuiltin(p, port);
    return { name: p.name, entries: p.mapping.length };
  }

  setMapping(m: MapEntry[]) {
    this.mapping = m;

    this.profileName = '';
  }

  /** Raw bytes from a port (or injected for tests). */
  handle(bytes: ArrayLike<number>, port = 'inject') {
    const m = parseMidi(bytes);
    if (!m) return;
    if (this.learn) {
      this.emit('midi.message', { port, message: m });
      return;
    }
    // Unknown port name but a DDJ by its messages, and nothing mapped: use the DDJ-400 profile.
    if (!this.mapping.length && looksLikeDdj(m)) this.applyBuiltin(BUILTIN[0], port, true);
    // 14-bit LSB (cc 0x20..0x3F) of a mapped MSB: remember and wait for the MSB.
    if (m.kind === 'cc' && m.data1 >= 0x20 && m.data1 < 0x40) {
      const msb = m.data1 - 0x20;
      if (this.mapping.some((e) => e.msb14 && e.kind === 'cc' && e.channel === m.channel && e.data1 === msb)) {
        this.lsb.set(`${m.channel}:${msb}`, m.value);
        return;
      }
    }
    const hits: string[] = [];
    for (const e of this.mapping) {
      if (e.kind !== kindOf(m) || e.channel !== m.channel || (m.kind !== 'pitch_bend' && e.data1 !== m.data1)) continue;
      hits.push(e.action);
      void this.exec(e, m);
    }
    if (this.monitor) this.emit('midi.monitor', { port, message: m, actions: hits });
  }

  private value(e: MapEntry, m: Msg): { pressed?: boolean; abs?: number; rel?: number } {
    switch (e.control ?? 'button') {
      case 'button':
        return { pressed: m.kind === 'note_on' || (m.kind === 'cc' && m.value >= 64) };
      case 'absolute': {
        let x = m.kind === 'pitch_bend' ? m.value14 / 16383 : m.value / 127;
        if (e.msb14) x = (m.value * 128 + (this.lsb.get(`${m.channel}:${m.data1}`) ?? 0)) / 16383;
        return { abs: Math.min(1, Math.max(0, e.invert ? 1 - x : x)) };
      }
      case 'relative_twos': {
        const s = m.value >= 64 ? m.value - 128 : m.value;
        return { rel: e.invert ? -s : s };
      }
      case 'relative_offset': {
        const s = m.value - 64;
        return { rel: e.invert ? -s : s };
      }
    }
  }

  private async exec(e: MapEntry, m: Msg) {
    const v = this.value(e, m);
    const parts = e.action.split('.');
    const pressed = v.pressed === true;
    const r = this.req;
    const st = this.status;
    if (parts[0] === 'deck') {
      const deck = parts[1] === 'a' ? 0 : 1;
      const ds = st?.decks?.[deck];
      const what = parts[2];
      const scale = e.scale ?? 1 / 128;
      switch (what) {
        case 'play':
          if (pressed) return r('deck.play', { deck });
          return;
        case 'cue':
          if (v.pressed !== undefined) return r('deck.cue', { deck, pressed: v.pressed });
          return;
        case 'start':
          if (pressed) return r('deck.seek', { deck, pos: 0 });
          return;
        case 'sync':
          if (pressed) return r('deck.sync', { deck });
          return;
        case 'sync_lock':
          if (pressed) return r('deck.sync_lock', { deck, on: !ds?.sync_lock });
          return;
        case 'keylock':
          if (pressed) return r('deck.keylock', { deck, on: !ds?.keylock });
          return;
        case 'slip':
          if (pressed) return r('deck.slip', { deck, on: !ds?.slip });
          return;
        case 'brake':
          if (pressed) return r('deck.brake', { deck, seconds: 1.5 });
          return;
        case 'pfl':
          if (pressed) {
            this.mixerPfl[deck] = !(st?.mixer?.pfl?.[deck] ?? this.mixerPfl[deck]);
            this.emit('midi.control', { action: `deck.${parts[1]}.pfl`, value: this.mixerPfl[deck] ? 1 : 0 });
            return r('mixer.set', { param: 'pfl', ch: deck, value: this.mixerPfl[deck] });
          }
          return;
        case 'jog':
          if (v.rel) return r('deck.jog', { deck, revolutions: v.rel * scale * (this.jogTouched[deck] ? this.opts.scratch : this.opts.bend) });
          return;
        case 'jog_search':
          if (v.rel) return r('deck.jog_search', { deck, revolutions: v.rel * scale });
          return;
        case 'jog_touch':
          if (v.pressed === undefined) return;
          this.jogTouched[deck] = v.pressed;
          return r('deck.jog_touch', { deck, touched: v.pressed });
          return;
        case 'pitch': {
          if (v.abs === undefined) return;
          const range = ds?.pitch_range ?? 0.08;
          const sw = ds?.loaded && range > 0 ? (1 - ds.pitch / range) / 2 : undefined;
          if (this.opts.pickup && !this.takeOver(e.action, v.abs, sw)) return;
          return r('deck.pitch', { deck, pitch: (1 - 2 * v.abs) * range });
        }
        case 'bend_up':
        case 'bend_down':
          return r('deck.bend', { deck, amount: pressed ? (what === 'bend_up' ? 1 : -1) : 0 });
        case 'eq_high':
        case 'eq_mid':
        case 'eq_low':
        case 'gain':
        case 'filter':
        case 'volume': {
          if (v.abs === undefined) return;
          this.emit('midi.control', { action: e.action, value: v.abs });
          const param = what === 'volume' ? 'volume' : what === 'filter' ? 'filter' : what;
          const value = what === 'volume' ? v.abs : what === 'filter' ? v.abs * 2 - 1 : knobToEq(v.abs);
          return r('mixer.set', { param, ch: deck, value });
        }
        case 'loop_in':
        case 'loop_out':
        case 'loop_toggle':
          if (pressed) return r(`deck.${what}`, { deck });
          return;
        case 'loop_halve':
          if (pressed) return r('deck.loop_scale', { deck, factor: 0.5 });
          return;
        case 'loop_double':
          if (pressed) return r('deck.loop_scale', { deck, factor: 2 });
          return;
        case 'auto_loop_4':
        case 'auto_loop_8':
          if (pressed) return r('deck.auto_loop', { deck, beats: what === 'auto_loop_4' ? 4 : 8 });
          return;
        case 'beatjump_back':
        case 'beatjump_fwd':
          if (pressed) return r('deck.beat_jump', { deck, beats: what === 'beatjump_fwd' ? 4 : -4 });
          return;
        case 'loop':
          if (pressed) return r('deck.auto_loop', { deck, beats: Number(parts.slice(3).join('.')) });
          return;
        case 'jump':
          if (pressed) return r('deck.beat_jump', { deck, beats: Number(parts.slice(3).join('.')) });
          return;
        case 'hotcue': {
          const slot = Number(parts[3]) - 1;
          if (v.pressed !== undefined && slot >= 0 && slot < 8) return r('deck.hotcue', { deck, slot, action: v.pressed ? 'press' : 'release' });
          return;
        }
        case 'hotcue_delete': {
          const slot = Number(parts[3]) - 1;
          if (pressed && slot >= 0 && slot < 8) return r('deck.hotcue', { deck, slot, action: 'delete' });
          return;
        }
        case 'load':
          if (pressed) this.emit('midi.action', { action: e.action });
          return;
      }
      return;
    }
    if (parts[0] === 'fx' && parts.length === 4) {
      const unit = parts[1] === 'a' ? 0 : 1;
      const slot = Number(parts[2]) - 1;
      const args: Record<string, unknown> = { unit, slot };
      if (parts[3] === 'on' && pressed) {
        this.fxOn[unit][slot] = !this.fxOn[unit][slot];
        args.on = this.fxOn[unit][slot];
      } else if ((parts[3] === 'wet' || parts[3] === 'p1') && v.abs !== undefined) args[parts[3]] = v.abs;
      else return;
      const state = await r('fx.set', args);
      this.emit('fx.changed', state);
      return;
    }
    if (parts[0] === 'mixer' && v.abs !== undefined) {
      const param = { crossfader: 'crossfader', master: 'master', cue_mix: 'cue_mix', headphone: 'headphone' }[parts[1]];
      if (!param) return;
      this.emit('midi.control', { action: e.action, value: v.abs });
      return r('mixer.set', { param, value: v.abs });
    }
    if (parts[0] === 'browser' && v.pressed !== false) {
      this.emit('midi.action', { action: e.action, delta: Math.round((v.rel ?? 1) * this.opts.browse) });
    }
  }

  /** LED feedback: lights the controller's buttons (and level meters) from the engine status. */
  onStatus(st: any) {
    this.status = st;
    if (!this.access || !st) return;
    const outs = this.outputsFor();
    if (!outs.length) return;
    const now = performance.now();
    // Full refresh every 2 s: a message lost while the port was opening, or a
    // controller that reset its lights, is corrected automatically.
    if (now - this.ledRefresh > 2000) {
      this.ledRefresh = now;
      this.leds.clear();
    }
    const send = (bytes: number[]) => {
      for (const o of outs) {
        try {
          o.send(bytes);
        } catch {
          /* port gone */
        }
      }
    };
    for (const [key, ch, note, on] of ledStates(this.mapping, st, now)) {
      if (this.leds.get(key) === on) continue;
      this.leds.set(key, on);
      send([0x90 | ch, note, on ? 0x7f : 0x00]);
    }
    // Channel level meters.
    const vu = this.profileVu();
    if (vu.length && now - this.vuAt > 50) {
      this.vuAt = now;
      for (const v of vu) {
        const m = st.decks?.[v.deck]?.meter;
        const val = m ? Math.min(127, Math.round(Math.max(m.peak_l, m.peak_r) * 150)) : 0;
        const k = `vu:${v.channel}:${v.cc}`;
        const prev = (this.leds.get(k) as unknown as number) ?? -10;
        if (Math.abs(prev - val) < 2 && !(val === 0 && prev !== 0)) continue;
        (this.leds as Map<string, unknown>).set(k, val);
        send([0xb0 | v.channel, v.cc, val]);
      }
    }
  }

  private ledRefresh = 0;
  private vuAt = 0;
  private profileVu(): { deck: number; channel: number; cc: number }[] {
    const p = BUILTIN.find((b) => b.name === this.profileName);
    return (p as any)?.vu_meter ?? [];
  }

  /** "Tester les lumières": all mapped lights on for 1.5 s. Returns the output ports found. */
  testLights(): string[] {
    const outs = this.outputsFor();
    for (const e of this.mapping) {
      if (!e.led || e.kind !== 'note') continue;
      for (const o of outs) {
        try {
          o.send([0x90 | e.channel, e.data1, 0x7f]);
        } catch {
          /* port gone */
        }
      }
    }
    setTimeout(() => this.leds.clear(), 1500);
    this.ledRefresh = performance.now();
    return outs.map((o: any) => String(o.name));
  }

}

/** Desired LED states [key, channel, note, on] for a mapping and an engine status. */
export function ledStates(mapping: MapEntry[], st: any, now: number): [string, number, number, boolean][] {
  const blink = Math.floor(now / 500) % 2 === 0;
  const out: [string, number, number, boolean][] = [];
  const seen = new Set<string>();
  for (const e of mapping) {
    if (!e.led || e.kind !== 'note') continue;
    const parts = e.action.split('.');
    if (parts[0] !== 'deck') continue;
    const deck = parts[1] === 'a' ? 0 : 1;
    const d = st.decks?.[deck];
    if (!d) continue;
    const atCue = Math.abs(d.position - d.cue_point) < 0.02;
    let on = false;
    switch (parts[2]) {
      case 'play':
        // Pioneer style: solid while playing, blinking when loaded and paused.
        on = d.playing || (d.loaded && blink);
        break;
      case 'cue':
        on = d.loaded && (d.playing ? false : atCue || blink);
        break;
      case 'sync':
      case 'sync_lock':
        on = d.sync_lock;
        break;
      case 'pfl':
        on = !!st.mixer?.pfl?.[deck];
        break;
      case 'loop_in':
      case 'loop_out':
        on = d.loop_active || (d.loop_in_pending != null && d.loop_in_pending >= 0 && blink);
        break;
      case 'loop_toggle':
        on = d.loop_active;
        break;
      case 'loop_halve':
      case 'loop_double':
        on = d.loop_active;
        break;
      case 'hotcue':
        on = d.hot_cues?.[Number(parts[3]) - 1] != null;
        break;
      case 'loop': {
        const len = d.bpm > 0 && d.loop_end > d.loop_start ? ((d.loop_end - d.loop_start) * d.bpm) / 60 : 0;
        on = d.loaded && (!d.loop_active || Math.abs(len - Number(parts.slice(3).join('.'))) < 0.01);
        break;
      }
      case 'jump':
      case 'start':
        on = d.loaded;
        break;
      default:
        continue;
    }
    const key = `${e.channel}:${e.data1}`;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push([key, e.channel, e.data1, on]);
  }
  return out;
}
