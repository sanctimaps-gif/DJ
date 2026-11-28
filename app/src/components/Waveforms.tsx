// Waveform displays rendered from the real audio analysis (3-band peaks).
import { memo, useEffect, useRef, useState } from 'react';
import { fire } from '../lib/engine';
import { bandMax, WaveformData } from '../lib/waveform';
import { livePosition, useEngine } from '../store/engine';
import { useUi } from '../store/ui';

const BAND = { low: '#2f7bff', mid: '#14e0c8', high: '#eef3ff' };

function useCanvasSize(ref: React.RefObject<HTMLCanvasElement | null>) {
  const [size, setSize] = useState({ w: 0, h: 0 });
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(() => {
      const r = el.getBoundingClientRect();
      setSize({ w: Math.max(1, Math.floor(r.width)), h: Math.max(1, Math.floor(r.height)) });
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, [ref]);
  return size;
}

function deckColor(d: number) {
  const p = useUi.getState().prefs;
  return d === 0 ? p.deckColorA : p.deckColorB;
}

/** Draws one deck's scrolling detail lane into ctx (CSS pixel units). */
function drawLane(ctx: CanvasRenderingContext2D, d: number, x0: number, y0: number, W: number, H: number, pxPerSec: number, overlay = false) {
  const st = useEngine.getState();
  const meta = st.decks[d];
  const s = st.status?.decks[d];
  const wf: WaveformData | null = meta.waveform;
  const cx = x0 + W / 2;
  const mid = y0 + H / 2;
  if (!overlay) {
    ctx.fillStyle = '#07090f';
    ctx.fillRect(x0, y0, W, H);
  }
  if (!wf || !s?.loaded) {
    if (!overlay) {
      ctx.fillStyle = '#4a526b';
      ctx.font = '600 11px system-ui';
      ctx.textAlign = 'center';
      ctx.fillText(meta.loading ? 'Chargement…' : `Platine ${d ? 'B' : 'A'} — aucun morceau`, cx, mid + 4);
    }
    return;
  }
  const pos = livePosition(d);
  const pps = wf.pps;
  const color = deckColor(d);

  // Loop region
  if (s.loop_end > s.loop_start) {
    const a = cx + (s.loop_start - pos) * pxPerSec;
    const b = cx + (s.loop_end - pos) * pxPerSec;
    ctx.fillStyle = s.loop_active ? '#14e0c826' : '#14e0c80f';
    ctx.fillRect(Math.max(x0, a), y0, Math.min(x0 + W, b) - Math.max(x0, a), H);
  }

  // Beat grid
  const bpm = s.bpm;
  if (bpm > 0) {
    const period = 60 / bpm;
    const tStart = pos - (cx - x0) / pxPerSec;
    const tEnd = pos + (x0 + W - cx) / pxPerSec;
    let k = Math.ceil((tStart - s.first_beat) / period);
    const minSpacing = period * pxPerSec;
    for (let t = s.first_beat + k * period; t < tEnd; t += period, k++) {
      const x = cx + (t - pos) * pxPerSec;
      const bar = ((k % 4) + 4) % 4 === 0;
      if (!bar && minSpacing < 6) continue;
      ctx.fillStyle = bar ? '#ffffff38' : '#ffffff14';
      ctx.fillRect(Math.round(x), y0, bar ? 1.5 : 1, H);
    }
  }

  // Waveform columns (Path2D per band, mirrored)
  const scale = (H / 2 - 2) / 255;
  const pLow = new Path2D();
  const pMid = new Path2D();
  const pHigh = new Path2D();
  const step = 1;
  for (let x = 0; x < W; x += step) {
    const t = pos + (x0 + x - cx) / pxPerSec;
    if (t < 0) continue;
    const i0 = t * pps;
    if (i0 >= wf.length) break;
    const i1 = (t + step / pxPerSec) * pps;
    const lo = bandMax(wf.low, i0, i1) * scale;
    const mi = bandMax(wf.mid, i0, i1) * scale * 0.85;
    const hi = bandMax(wf.high, i0, i1) * scale * 0.7;
    const X = x0 + x;
    pLow.rect(X, mid - lo, step, lo * 2);
    pMid.rect(X, mid - mi, step, mi * 2);
    pHigh.rect(X, mid - hi, step, hi * 2);
  }
  ctx.globalAlpha = overlay ? 0.55 : 1;
  ctx.fillStyle = overlay ? color : BAND.low;
  ctx.fill(pLow);
  ctx.fillStyle = overlay ? color : BAND.mid;
  ctx.globalAlpha = overlay ? 0.35 : 0.9;
  ctx.fill(pMid);
  ctx.globalAlpha = overlay ? 0.3 : 0.85;
  ctx.fillStyle = BAND.high;
  ctx.fill(pHigh);
  ctx.globalAlpha = 1;

  // Played part dimming
  if (!overlay) {
    ctx.fillStyle = '#05060a66';
    ctx.fillRect(x0, y0, cx - x0, H);
  }

  // Transients (only when zoomed in)
  const tr = meta.analysis?.transients;
  if (tr && pxPerSec > 180 && !overlay) {
    ctx.fillStyle = '#f59e0baa';
    const tStart = pos - W / 2 / pxPerSec;
    const tEnd = pos + W / 2 / pxPerSec;
    for (const t of tr) {
      if (t < tStart || t > tEnd) continue;
      const x = cx + (t - pos) * pxPerSec;
      ctx.fillRect(x, y0 + H - 5, 1, 5);
    }
  }

  // Cue point
  const cxCue = cx + (s.cue_point - pos) * pxPerSec;
  if (cxCue > x0 && cxCue < x0 + W) {
    ctx.fillStyle = '#f59e0b';
    ctx.beginPath();
    ctx.moveTo(cxCue - 5, y0);
    ctx.lineTo(cxCue + 5, y0);
    ctx.lineTo(cxCue, y0 + 7);
    ctx.fill();
  }
  // Hot cues
  s.hot_cues.forEach((h, slot) => {
    if (h == null) return;
    const x = cx + (h - pos) * pxPerSec;
    if (x < x0 - 20 || x > x0 + W) return;
    const c = meta.hotCues.find((c) => c.slot === slot)?.color || '#3b82f6';
    ctx.fillStyle = c;
    ctx.fillRect(x, y0, 1.5, H);
    ctx.fillRect(x, y0 + H - 13, 14, 13);
    ctx.fillStyle = '#000';
    ctx.font = '700 10px system-ui';
    ctx.textAlign = 'left';
    ctx.fillText(String(slot + 1), x + 4, y0 + H - 3);
  });

  // Playhead
  ctx.fillStyle = '#ff3b5c';
  ctx.fillRect(cx - 1, y0, 2, H);
  ctx.fillStyle = color;
  ctx.fillRect(x0, y0, 3, H);
}

interface StackProps {
  height: number;
}

export const WaveformStack = memo(function WaveformStack({ height }: StackProps) {
  const cv = useRef<HTMLCanvasElement>(null);
  const size = useCanvasSize(cv);
  const zoom = useUi((s) => s.prefs.waveZoom);
  const [mode, setMode] = useState<'stack' | 'overlay'>('stack');
  const zoomRef = useRef(zoom);
  zoomRef.current = zoom;
  const modeRef = useRef(mode);
  modeRef.current = mode;

  useEffect(() => {
    let raf = 0;
    const draw = () => {
      raf = requestAnimationFrame(draw);
      const c = cv.current;
      if (!c || size.w < 2) return;
      const dpr = window.devicePixelRatio || 1;
      if (c.width !== size.w * dpr || c.height !== size.h * dpr) {
        c.width = size.w * dpr;
        c.height = size.h * dpr;
      }
      const ctx = c.getContext('2d');
      if (!ctx) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, size.w, size.h);
      const pxPerSec = 110 * zoomRef.current;
      if (modeRef.current === 'stack') {
        const h = (size.h - 2) / 2;
        drawLane(ctx, 0, 0, 0, size.w, h, pxPerSec);
        drawLane(ctx, 1, 0, h + 2, size.w, h, pxPerSec);
      } else {
        ctx.fillStyle = '#07090f';
        ctx.fillRect(0, 0, size.w, size.h);
        drawLane(ctx, 0, 0, 0, size.w, size.h, pxPerSec, true);
        drawLane(ctx, 1, 0, 0, size.w, size.h, pxPerSec, true);
        ctx.fillStyle = '#ff3b5c';
        ctx.fillRect(size.w / 2 - 1, 0, 2, size.h);
      }
    };
    draw();
    return () => cancelAnimationFrame(raf);
  }, [size]);

  // Drag on a lane: seek when paused, scratch when playing.
  const onPointerDown = (e: React.PointerEvent) => {
    const r = cv.current!.getBoundingClientRect();
    const deck = mode === 'stack' ? (e.clientY - r.top > r.height / 2 ? 1 : 0) : useUi.getState().focusedDeck;
    const st = useEngine.getState().status?.decks[deck];
    if (!st?.loaded) return;
    useUi.setState({ focusedDeck: deck });
    const pxPerSec = 110 * zoom;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const scratch = st.playing;
    if (scratch) {
      fire('deck.jog_mode', { deck, mode: 'vinyl' });
      fire('deck.jog_touch', { deck, touched: true });
    }
    let last = e.clientX;
    let target = st.position;
    const move = (ev: PointerEvent) => {
      const dx = ev.clientX - last;
      last = ev.clientX;
      const dt = -dx / pxPerSec;
      if (scratch) fire('deck.jog', { deck, revolutions: dt / 1.8 });
      else {
        target = Math.max(0, Math.min(st.duration, target + dt));
        fire('deck.seek', { deck, pos: target });
      }
    };
    const up = () => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      if (scratch) {
        fire('deck.jog_touch', { deck, touched: false });
        const vinyl = useEngine.getState().status?.decks[deck]?.vinyl_mode;
        if (vinyl === false) fire('deck.jog_mode', { deck, mode: 'cdj' });
      }
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
  };

  const setZoom = (z: number) => useUi.getState().setPrefs({ waveZoom: Math.min(8, Math.max(0.25, z)) });
  return (
    <div className="relative" style={{ height }}>
      <canvas
        ref={cv}
        className="h-full w-full cursor-grab rounded-lg border border-ink-600 active:cursor-grabbing"
        onPointerDown={onPointerDown}
        onWheel={(e) => setZoom(zoom * (e.deltaY > 0 ? 0.87 : 1.15))}
        data-testid="waveform-detail"
      />
      <div className="absolute right-2 top-1.5 flex gap-1">
        <button className="btn btn-ghost !h-6 !px-2" onClick={() => setMode(mode === 'stack' ? 'overlay' : 'stack')} title="Vue séparée / superposée">
          {mode === 'stack' ? 'Superposer' : 'Séparer'}
        </button>
        <button className="btn btn-ghost !h-6 !px-2" onClick={() => setZoom(zoom / 1.5)} title="Dézoomer">−</button>
        <span className="lcd self-center text-[10px] text-ink-300">×{zoom.toFixed(2)}</span>
        <button className="btn btn-ghost !h-6 !px-2" onClick={() => setZoom(zoom * 1.5)} title="Zoomer">+</button>
      </div>
    </div>
  );
});

/** Full-track overview; click to seek. */
export const Overview = memo(function Overview({ deck, height = 34 }: { deck: number; height?: number }) {
  const cv = useRef<HTMLCanvasElement>(null);
  const size = useCanvasSize(cv);
  const wf = useEngine((s) => s.decks[deck].waveform);
  const off = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    if (!wf || size.w < 2) {
      off.current = null;
      return;
    }
    const dpr = window.devicePixelRatio || 1;
    const o = document.createElement('canvas');
    o.width = size.w * dpr;
    o.height = size.h * dpr;
    const ctx = o.getContext('2d')!;
    ctx.scale(dpr, dpr);
    const per = wf.length / size.w;
    const mid = size.h / 2;
    const sc = (size.h / 2 - 1) / 255;
    for (let x = 0; x < size.w; x++) {
      const a = x * per;
      const b = a + per;
      const lo = bandMax(wf.low, a, b) * sc;
      const mi = bandMax(wf.mid, a, b) * sc * 0.85;
      const hi = bandMax(wf.high, a, b) * sc * 0.7;
      ctx.fillStyle = BAND.low;
      ctx.fillRect(x, mid - lo, 1, lo * 2);
      ctx.fillStyle = BAND.mid;
      ctx.fillRect(x, mid - mi, 1, mi * 2);
      ctx.fillStyle = BAND.high;
      ctx.fillRect(x, mid - hi, 1, hi * 2);
    }
    off.current = o;
  }, [wf, size]);

  useEffect(() => {
    let raf = 0;
    const draw = () => {
      raf = requestAnimationFrame(draw);
      const c = cv.current;
      if (!c || size.w < 2) return;
      const dpr = window.devicePixelRatio || 1;
      if (c.width !== size.w * dpr) {
        c.width = size.w * dpr;
        c.height = size.h * dpr;
      }
      const ctx = c.getContext('2d')!;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.fillStyle = '#07090f';
      ctx.fillRect(0, 0, size.w, size.h);
      const st = useEngine.getState();
      const s = st.status?.decks[deck];
      if (off.current) ctx.drawImage(off.current, 0, 0, size.w, size.h);
      if (!s?.loaded || s.duration <= 0) return;
      const pos = livePosition(deck);
      const px = (t: number) => (t / s.duration) * size.w;
      ctx.fillStyle = '#05060aa0';
      ctx.fillRect(0, 0, px(pos), size.h);
      if (s.loop_end > s.loop_start) {
        ctx.fillStyle = s.loop_active ? '#14e0c855' : '#14e0c822';
        ctx.fillRect(px(s.loop_start), 0, Math.max(2, px(s.loop_end) - px(s.loop_start)), size.h);
      }
      s.hot_cues.forEach((h, slot) => {
        if (h == null) return;
        ctx.fillStyle = st.decks[deck].hotCues.find((c) => c.slot === slot)?.color || '#3b82f6';
        ctx.fillRect(px(h), 0, 2, size.h);
      });
      ctx.fillStyle = '#f59e0b';
      ctx.fillRect(px(s.cue_point), 0, 1, size.h);
      // remaining-time warning (last 30 s) blinks the border
      const remain = s.duration - pos;
      if (remain < 30 && s.playing && Math.floor(performance.now() / 400) % 2 === 0) {
        ctx.strokeStyle = '#ef4444';
        ctx.lineWidth = 2;
        ctx.strokeRect(1, 1, size.w - 2, size.h - 2);
      }
      ctx.fillStyle = '#fff';
      ctx.fillRect(px(pos) - 1, 0, 2, size.h);
    };
    draw();
    return () => cancelAnimationFrame(raf);
  }, [size, deck]);

  return (
    <canvas
      ref={cv}
      className="w-full cursor-pointer rounded-md border border-ink-600"
      style={{ height }}
      data-testid={`overview-${deck}`}
      onPointerDown={(e) => {
        const s = useEngine.getState().status?.decks[deck];
        if (!s?.loaded) return;
        const r = cv.current!.getBoundingClientRect();
        fire('deck.seek', { deck, pos: ((e.clientX - r.left) / r.width) * s.duration });
      }}
    />
  );
});
