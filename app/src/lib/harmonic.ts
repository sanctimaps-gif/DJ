// Camelot wheel helpers for harmonic mixing suggestions.
// The suggestions follow common harmonic-mixing rules; they are guidance,
// never a guarantee that two tracks sound good together.

export type Compat = 'perfect' | 'adjacent' | 'relative' | 'energy' | 'none';

export function parseCamelot(c: string | null | undefined): { n: number; l: 'A' | 'B' } | null {
  if (!c) return null;
  const m = /^(\d{1,2})([ABab])$/.exec(c.trim());
  if (!m) return null;
  const n = Number(m[1]);
  if (n < 1 || n > 12) return null;
  return { n, l: m[2].toUpperCase() as 'A' | 'B' };
}

const wrap = (n: number) => ((((n - 1) % 12) + 12) % 12) + 1;

export function compatibility(a: string, b: string): Compat {
  const x = parseCamelot(a);
  const y = parseCamelot(b);
  if (!x || !y) return 'none';
  const d = (((y.n - x.n) % 12) + 12) % 12;
  if (x.l === y.l) {
    if (d === 0) return 'perfect';
    if (d === 1 || d === 11) return 'adjacent';
    if (d === 2 || d === 7) return 'energy';
    return 'none';
  }
  return d === 0 ? 'relative' : 'none';
}

/** Camelot codes considered compatible with `c`. `energy` adds +2 / +7 moves. */
export function compatibleKeys(c: string, energy = false): string[] {
  const k = parseCamelot(c);
  if (!k) return [];
  const other = k.l === 'A' ? 'B' : 'A';
  const out = [`${k.n}${k.l}`, `${wrap(k.n + 1)}${k.l}`, `${wrap(k.n - 1)}${k.l}`, `${k.n}${other}`];
  if (energy) out.push(`${wrap(k.n + 2)}${k.l}`, `${wrap(k.n + 7)}${k.l}`);
  return out;
}

const MAJOR = ['B', 'F#', 'Db', 'Ab', 'Eb', 'Bb', 'F', 'C', 'G', 'D', 'A', 'E'];
const MINOR = ['G#m', 'D#m', 'Bbm', 'Fm', 'Cm', 'Gm', 'Dm', 'Am', 'Em', 'Bm', 'F#m', 'C#m'];

export function camelotToKeyName(c: string): string {
  const k = parseCamelot(c);
  if (!k) return '';
  return k.l === 'B' ? MAJOR[k.n - 1] : MINOR[k.n - 1];
}

/** Hue for a Camelot number (wheel colours). */
export function camelotColor(c: string): string {
  const k = parseCamelot(c);
  if (!k) return '#4b5563';
  const hue = ((k.n - 1) * 30 + 200) % 360;
  return `hsl(${hue} ${k.l === 'A' ? 70 : 85}% ${k.l === 'A' ? 55 : 62}%)`;
}

export const COMPAT_LABEL: Record<Compat, string> = {
  perfect: 'Même tonalité',
  adjacent: 'Voisine (±1)',
  relative: 'Relative maj./min.',
  energy: 'Énergie (+2/+7, risqué)',
  none: 'Non compatible',
};
