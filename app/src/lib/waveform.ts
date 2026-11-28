// Decoding of the engine's compact waveform format (NXWF v1).

export interface WaveformData {
  pps: number;
  length: number;
  peak: Uint8Array;
  low: Uint8Array;
  mid: Uint8Array;
  high: Uint8Array;
}

export function decodeWaveform(b64: string | null | undefined): WaveformData | null {
  if (!b64) return null;
  let bin: string;
  try {
    bin = atob(b64);
  } catch {
    return null;
  }
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  if (bytes.length < 16 || bytes[0] !== 0x4e || bytes[1] !== 0x58 || bytes[2] !== 0x57 || bytes[3] !== 0x46) return null;
  const dv = new DataView(bytes.buffer);
  const pps = dv.getFloat32(8, true);
  const n = dv.getUint32(12, true);
  if (bytes.length !== 16 + 4 * n) return null;
  const o = 16;
  return {
    pps,
    length: n,
    peak: bytes.subarray(o, o + n),
    low: bytes.subarray(o + n, o + 2 * n),
    mid: bytes.subarray(o + 2 * n, o + 3 * n),
    high: bytes.subarray(o + 3 * n, o + 4 * n),
  };
}

/** Max of a band over [a, b) points (for zoomed-out rendering). */
export function bandMax(band: Uint8Array, a: number, b: number): number {
  let m = 0;
  const s = Math.max(0, Math.floor(a));
  const e = Math.min(band.length, Math.max(s + 1, Math.ceil(b)));
  for (let i = s; i < e; i++) if (band[i] > m) m = band[i];
  return m;
}
