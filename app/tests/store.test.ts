import { describe, expect, it, vi, beforeEach } from 'vitest';

const calls: [string, any][] = [];
vi.mock('../src/lib/engine', () => ({
  bridge: { onEvent: () => () => {}, onEngineState: () => () => {}, onFullscreen: () => () => {} },
  call: vi.fn(async (cmd: string, args: any) => {
    calls.push([cmd, args]);
    if (cmd === 'library.query') return { total: 0, rows: [] };
    return null;
  }),
  fire: vi.fn((cmd: string, args: any) => calls.push([cmd, args])),
}));

import { useLibrary } from '../src/store/library';
import { useEngine, livePosition } from '../src/store/engine';
import { setEqKnob, togglePfl } from '../src/store/actions';
import { useUi } from '../src/store/ui';

beforeEach(() => {
  calls.length = 0;
});

describe('library store', () => {
  it('cycles sort asc → desc → none, shift adds secondary', () => {
    const s = useLibrary.getState();
    s.toggleSort('bpm', false);
    expect(useLibrary.getState().sort).toEqual([{ column: 'bpm', desc: false }]);
    useLibrary.getState().toggleSort('bpm', false);
    expect(useLibrary.getState().sort).toEqual([{ column: 'bpm', desc: true }]);
    useLibrary.getState().toggleSort('title', true);
    expect(useLibrary.getState().sort).toEqual([{ column: 'bpm', desc: true }, { column: 'title', desc: false }]);
    useLibrary.getState().toggleSort('bpm', false);
    expect(useLibrary.getState().sort).toEqual([{ column: 'bpm', desc: false }]);
  });
  it('sends filters in the query', async () => {
    useLibrary.getState().setFilters({ bpmMin: 120, camelot: ['8A'] });
    await new Promise((r) => setTimeout(r, 0));
    const q = calls.filter((c) => c[0] === 'library.query').pop()![1];
    expect(q.bpm_min).toBe(120);
    expect(q.camelot).toEqual(['8A']);
  });
});

describe('mixer actions', () => {
  it('EQ knob sends linear gain and keeps knob state', () => {
    setEqKnob('low', 1, 0);
    expect(useEngine.getState().mixer.low[1]).toBe(0);
    expect(calls).toContainEqual(['mixer.set', { param: 'eq_low', value: 0, ch: 1 }]);
  });
  it('PFL warns when no independent headphone output', () => {
    useEngine.setState({ audio: { cue_available: false, cue_message: 'pas de casque' } as any });
    togglePfl(0);
    expect(useUi.getState().toasts.some((t) => t.text.includes('pas de casque'))).toBe(true);
  });
});

describe('position interpolation', () => {
  it('extrapolates while playing, clamps to duration', () => {
    const deck = { position: 10, duration: 10.05, playing: true, scratching: false, speed: 1 } as any;
    useEngine.setState({ status: { decks: [deck, deck] } as any, statusAt: performance.now() - 100 });
    expect(livePosition(0)).toBeCloseTo(10.05, 3);
  });
});
