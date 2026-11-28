import { describe, expect, it } from 'vitest';
import { camelotToKeyName, compatibility, compatibleKeys, parseCamelot } from '../src/lib/harmonic';
import { eqKnobLabel, fmtBpm, fmtPitch, fmtTime, knobToEq } from '../src/lib/format';
import { comboFromEvent, DEFAULT_SHORTCUTS, findConflicts, RESERVED } from '../src/lib/shortcuts';
import { bandMax, decodeWaveform } from '../src/lib/waveform';
import { isSafeArtworkHash, validateRequest } from '../electron/ipc-validate';

describe('harmonic (Camelot)', () => {
  it('parses codes', () => {
    expect(parseCamelot('8A')).toEqual({ n: 8, l: 'A' });
    expect(parseCamelot('12b')).toEqual({ n: 12, l: 'B' });
    expect(parseCamelot('13A')).toBeNull();
    expect(parseCamelot('')).toBeNull();
  });
  it('suggests compatible keys for 8A', () => {
    expect(compatibleKeys('8A').sort()).toEqual(['7A', '8A', '8B', '9A'].sort());
    expect(compatibleKeys('12A')).toContain('1A');
    expect(compatibleKeys('1B')).toContain('12B');
    expect(compatibleKeys('8A', true)).toEqual(expect.arrayContaining(['10A', '3A']));
  });
  it('classifies relations', () => {
    expect(compatibility('8A', '8A')).toBe('perfect');
    expect(compatibility('8A', '9A')).toBe('adjacent');
    expect(compatibility('8A', '8B')).toBe('relative');
    expect(compatibility('8A', '10A')).toBe('energy');
    expect(compatibility('8A', '2B')).toBe('none');
  });
  it('names keys', () => {
    expect(camelotToKeyName('8A')).toBe('Am');
    expect(camelotToKeyName('8B')).toBe('C');
    expect(camelotToKeyName('11A')).toBe('F#m');
  });
});

describe('format', () => {
  it('formats time, bpm, pitch', () => {
    expect(fmtTime(75.34)).toBe('01:15.3');
    expect(fmtTime(-1)).toBe('00:00.0');
    expect(fmtBpm(128)).toBe('128.0');
    expect(fmtBpm(0)).toBe('--.-');
    expect(fmtPitch(0.0525)).toBe('+5.25%');
  });
  it('EQ knob law matches the engine', () => {
    expect(knobToEq(0)).toBe(0);
    expect(knobToEq(0.5)).toBeCloseTo(1, 6);
    expect(20 * Math.log10(knobToEq(1))).toBeCloseTo(6, 3);
    expect(eqKnobLabel(0)).toBe('KILL');
  });
});

describe('shortcuts', () => {
  it('builds combos from events', () => {
    expect(comboFromEvent({ key: ' ', code: 'Space', ctrlKey: false, shiftKey: false, altKey: false, metaKey: false })).toBe('Space');
    expect(comboFromEvent({ key: 'Q', code: 'KeyQ', ctrlKey: false, shiftKey: true, altKey: false, metaKey: false })).toBe('Shift+Q');
    expect(comboFromEvent({ key: '&', code: 'Digit1', ctrlKey: false, shiftKey: false, altKey: false, metaKey: false })).toBe('1');
    expect(comboFromEvent({ key: 'Shift', code: 'ShiftLeft', ctrlKey: false, shiftKey: true, altKey: false, metaKey: false })).toBe('');
  });
  it('defaults have no conflicts and avoid reserved combos', () => {
    expect(findConflicts(DEFAULT_SHORTCUTS)).toEqual({});
    for (const c of Object.values(DEFAULT_SHORTCUTS)) expect(RESERVED.has(c)).toBe(false);
  });
  it('detects conflicts', () => {
    expect(findConflicts({ a: 'X', b: 'X', c: 'Y' })).toEqual({ X: ['a', 'b'] });
  });
});

describe('waveform decoding', () => {
  it('decodes NXWF v1', () => {
    const n = 4;
    const buf = new Uint8Array(16 + 4 * n);
    buf.set([0x4e, 0x58, 0x57, 0x46]);
    const dv = new DataView(buf.buffer);
    dv.setUint32(4, 1, true);
    dv.setFloat32(8, 150, true);
    dv.setUint32(12, n, true);
    buf.set([1, 2, 3, 4], 16);
    buf.set([10, 20, 30, 40], 20);
    const b64 = btoa(String.fromCharCode(...buf));
    const w = decodeWaveform(b64)!;
    expect(w.pps).toBe(150);
    expect(Array.from(w.peak)).toEqual([1, 2, 3, 4]);
    expect(Array.from(w.low)).toEqual([10, 20, 30, 40]);
    expect(bandMax(w.low, 1, 3)).toBe(30);
    expect(decodeWaveform('bad!!')).toBeNull();
    expect(decodeWaveform(btoa('XXXX0000000000000000'))).toBeNull();
  });
});

describe('IPC validation (main process)', () => {
  it('accepts valid commands', () => {
    expect(validateRequest('deck.play', { deck: 0 }, false).cmd).toBe('deck.play');
  });
  it('rejects unsafe commands and payloads', () => {
    expect(() => validateRequest('engine.shutdown', {}, false)).toThrow();
    expect(() => validateRequest('midi.inject', {}, false)).toThrow();
    expect(() => validateRequest('midi.inject', {}, true)).not.toThrow();
    expect(() => validateRequest('fs.readFile', {}, false)).toThrow();
    expect(() => validateRequest('deck.play;rm', {}, false)).toThrow();
    expect(() => validateRequest('deck.play', [1, 2], false)).toThrow();
    expect(() => validateRequest('deck.play', { x: 'a'.repeat(600_000) }, false)).toThrow();
    expect(() => validateRequest(42, {}, false)).toThrow();
  });
  it('validates artwork hashes', () => {
    expect(isSafeArtworkHash('0123abcd0123abcd')).toBe(true);
    expect(isSafeArtworkHash('../../etc')).toBe(false);
  });
});
