export function fmtTime(sec: number, tenths = true): string {
  if (!Number.isFinite(sec) || sec < 0) sec = 0;
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  const t = Math.floor((sec * 10) % 10);
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}${tenths ? '.' + t : ''}`;
}

export function fmtBpm(b: number | null | undefined): string {
  if (!b || !Number.isFinite(b) || b <= 0) return '--.-';
  return b.toFixed(b >= 100 ? 1 : 2);
}

export function fmtPitch(p: number): string {
  const v = p * 100;
  return `${v >= 0 ? '+' : ''}${v.toFixed(2)}%`;
}

export function fmtBytes(n: number): string {
  if (n >= 1e12) return `${(n / 1e12).toFixed(1)} To`;
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} Go`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(0)} Mo`;
  return `${Math.round(n / 1e3)} Ko`;
}

export function toDb(lin: number): number {
  return lin <= 1e-6 ? -120 : 20 * Math.log10(lin);
}

/** Knob 0..1 → EQ linear gain (0 = kill, .5 = 0 dB, 1 = +6 dB). Mirrors the engine's MIDI mapping. */
export function knobToEq(x: number): number {
  x = Math.min(1, Math.max(0, x));
  if (x < 0.02) return 0;
  if (x <= 0.5) return Math.pow(10, (((x - 0.5) / 0.48) * 40) / 20);
  return Math.pow(10, (((x - 0.5) / 0.5) * 6) / 20);
}

export function eqKnobLabel(x: number): string {
  if (x < 0.02) return 'KILL';
  const db = toDb(knobToEq(x));
  return `${db >= 0 ? '+' : ''}${db.toFixed(1)} dB`;
}

export const DECK_NAMES = ['A', 'B'] as const;
