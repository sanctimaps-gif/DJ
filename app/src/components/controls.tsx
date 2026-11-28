// Reusable musical controls: Knob, VerticalFader, HorizontalFader, VuMeter, Button.
import { memo, useCallback, useEffect, useRef } from 'react';
import { useEngine } from '../store/engine';

function useDrag(onDelta: (dx: number, dy: number, e: PointerEvent) => void, onEnd?: () => void) {
  return useCallback(
    (e: React.PointerEvent) => {
      if (e.button !== 0) return;
      e.preventDefault();
      const el = e.currentTarget as HTMLElement;
      el.setPointerCapture(e.pointerId);
      let lx = e.clientX;
      let ly = e.clientY;
      const move = (ev: PointerEvent) => {
        onDelta(ev.clientX - lx, ev.clientY - ly, ev);
        lx = ev.clientX;
        ly = ev.clientY;
      };
      const up = () => {
        el.removeEventListener('pointermove', move);
        el.removeEventListener('pointerup', up);
        el.removeEventListener('pointercancel', up);
        onEnd?.();
      };
      el.addEventListener('pointermove', move);
      el.addEventListener('pointerup', up);
      el.addEventListener('pointercancel', up);
    },
    [onDelta, onEnd],
  );
}

interface KnobProps {
  value: number; // 0..1
  onChange(v: number): void;
  label?: string;
  size?: number;
  center?: number; // default / detent value (double-click)
  bipolar?: boolean;
  color?: string;
  display?: string;
  testId?: string;
  kill?: boolean;
}

export const Knob = memo(function Knob({ value, onChange, label, size = 38, center = 0.5, bipolar = true, color = 'var(--color-electric)', display, testId, kill }: KnobProps) {
  const ref = useRef(value);
  ref.current = value;
  const onDown = useDrag((_dx, dy, ev) => {
    const fine = ev.shiftKey ? 0.002 : 0.006;
    let v = Math.min(1, Math.max(0, ref.current - dy * fine));
    // Magnetic detent at the centre.
    if (bipolar && Math.abs(v - center) < 0.012) v = center;
    onChange(v);
  });
  const angle = -135 + value * 270;
  const r = size / 2 - 3;
  const arc = (a0: number, a1: number) => {
    const p = (a: number) => {
      const t = ((a - 90) * Math.PI) / 180;
      return [size / 2 + r * Math.cos(t), size / 2 + r * Math.sin(t)];
    };
    const [x0, y0] = p(a0);
    const [x1, y1] = p(a1);
    const large = Math.abs(a1 - a0) > 180 ? 1 : 0;
    const sweep = a1 > a0 ? 1 : 0;
    return `M ${x0} ${y0} A ${r} ${r} 0 ${large} ${sweep} ${x1} ${y1}`;
  };
  const from = bipolar ? -135 + center * 270 : -135;
  const killed = kill && value < 0.02;
  return (
    <div className="flex shrink-0 flex-col items-center gap-0.5" data-testid={testId}>
      <div
        className="relative cursor-ns-resize"
        style={{ width: size, height: size }}
        onPointerDown={onDown}
        onDoubleClick={() => onChange(center)}
        onWheel={(e) => onChange(Math.min(1, Math.max(0, value - Math.sign(e.deltaY) * 0.02)))}
        title={display ?? `${Math.round(value * 100)}%`}
        role="slider"
        aria-label={label}
        aria-valuenow={Math.round(value * 100)}
      >
        <svg width={size} height={size} className="absolute inset-0">
          <path d={arc(-135, 135)} stroke="var(--color-ink-600)" strokeWidth={3} fill="none" strokeLinecap="round" />
          {Math.abs(angle - from) > 0.5 && <path d={arc(Math.min(from, angle), Math.max(from, angle))} stroke={killed ? 'var(--color-danger)' : color} strokeWidth={3} fill="none" strokeLinecap="round" />}
        </svg>
        <div
          className="absolute rounded-full"
          style={{
            inset: 6,
            background: 'radial-gradient(circle at 35% 30%, #3a4158, #161a25 70%)',
            boxShadow: '0 3px 6px #000a, inset 0 1px 0 #ffffff20',
            transform: `rotate(${angle}deg)`,
          }}
        >
          <div className="absolute left-1/2 top-[3px] h-[35%] w-[2px] -translate-x-1/2 rounded bg-white/90" />
        </div>
      </div>
      {label && <span className={`label ${killed ? '!text-[var(--color-danger)]' : ''}`}>{killed ? 'KILL' : label}</span>}
    </div>
  );
});

interface FaderProps {
  value: number; // 0..1 (top = 1)
  onChange(v: number): void;
  height?: number;
  width?: number;
  center?: number;
  color?: string;
  invert?: boolean;
  testId?: string;
  label?: string;
}

export const VerticalFader = memo(function VerticalFader({ value, onChange, height = 150, width = 34, center, color = 'var(--color-electric)', testId, label }: FaderProps) {
  const ref = useRef(value);
  ref.current = value;
  const track = height - 26;
  const onDown = useDrag((_dx, dy, ev) => {
    const fine = ev.shiftKey ? 0.25 : 1;
    let v = Math.min(1, Math.max(0, ref.current - (dy * fine) / track));
    if (center !== undefined && Math.abs(v - center) < 0.008) v = center;
    onChange(v);
  });
  const top = (1 - value) * track;
  return (
    <div
      className="relative cursor-ns-resize select-none"
      style={{ width, height }}
      onPointerDown={onDown}
      onDoubleClick={() => center !== undefined && onChange(center)}
      onWheel={(e) => onChange(Math.min(1, Math.max(0, value - Math.sign(e.deltaY) * 0.01)))}
      data-testid={testId}
      role="slider"
      aria-label={label}
      aria-valuenow={Math.round(value * 1000) / 1000}
    >
      <div className="absolute left-1/2 top-[13px] w-[4px] -translate-x-1/2 rounded bg-ink-950 shadow-[inset_0_1px_2px_#000]" style={{ height: track }} />
      {Array.from({ length: 11 }, (_, i) => (
        <div key={i} className="absolute left-0 h-px w-[7px] bg-ink-500" style={{ top: 13 + (i * track) / 10 }} />
      ))}
      {center !== undefined && <div className="absolute right-0 h-[2px] w-[9px] bg-turq/70" style={{ top: 12 + (1 - center) * track }} />}
      <div
        className="absolute left-0 right-0 rounded-[5px]"
        style={{ top, height: 26, background: 'linear-gradient(180deg,#525b78,#262b3b 45%,#1a1e2b 55%,#3a4157)', boxShadow: `0 4px 10px #000c, inset 0 1px 0 #ffffff30` }}
      >
        <div className="absolute left-1 right-1 top-1/2 h-[2px] -translate-y-1/2" style={{ background: color, boxShadow: `0 0 6px ${color}` }} />
      </div>
    </div>
  );
});

export const HorizontalFader = memo(function HorizontalFader({ value, onChange, width = 240, height = 34, center, color = 'var(--color-turq)', testId, label }: FaderProps) {
  const ref = useRef(value);
  ref.current = value;
  const track = width - 30;
  const onDown = useDrag((dx, _dy, ev) => {
    const fine = ev.shiftKey ? 0.25 : 1;
    let v = Math.min(1, Math.max(0, ref.current + (dx * fine) / track));
    if (center !== undefined && Math.abs(v - center) < 0.01) v = center;
    onChange(v);
  });
  return (
    <div
      className="relative cursor-ew-resize select-none"
      style={{ width, height }}
      onPointerDown={onDown}
      onDoubleClick={() => center !== undefined && onChange(center)}
      data-testid={testId}
      role="slider"
      aria-label={label}
      aria-valuenow={Math.round(value * 1000) / 1000}
    >
      <div className="absolute top-1/2 h-[5px] -translate-y-1/2 rounded bg-ink-950 shadow-[inset_0_1px_2px_#000]" style={{ left: 15, width: track }} />
      {Array.from({ length: 9 }, (_, i) => (
        <div key={i} className="absolute bottom-0 h-[6px] w-px bg-ink-500" style={{ left: 15 + (i * track) / 8 }} />
      ))}
      <div
        className="absolute top-0 bottom-0 w-[30px] rounded-[5px]"
        style={{ left: value * track, background: 'linear-gradient(90deg,#525b78,#262b3b 45%,#1a1e2b 55%,#3a4157)', boxShadow: '0 4px 10px #000c, inset 0 1px 0 #ffffff30' }}
      >
        <div className="absolute top-1 bottom-1 left-1/2 w-[2px] -translate-x-1/2" style={{ background: color, boxShadow: `0 0 6px ${color}` }} />
      </div>
    </div>
  );
});

/** Stereo VU meter fed directly from the status store (no React re-render). */
export const VuMeter = memo(function VuMeter({ source, height = 150, testId }: { source: (s: any) => any; height?: number; testId?: string }) {
  const cv = useRef<HTMLCanvasElement>(null);
  const hold = useRef({ l: 0, r: 0, tl: 0, tr: 0, clip: 0 });
  useEffect(() => {
    let raf = 0;
    const draw = () => {
      raf = requestAnimationFrame(draw);
      const c = cv.current;
      if (!c) return;
      const ctx = c.getContext('2d');
      if (!ctx) return;
      const st = useEngine.getState().status;
      const m = st ? source(st) : null;
      const W = c.width;
      const H = c.height;
      ctx.clearRect(0, 0, W, H);
      const toY = (lin: number) => {
        const db = lin <= 1e-5 ? -60 : 20 * Math.log10(lin);
        const t = Math.min(1, Math.max(0, (db + 48) / 51)); // -48..+3 dB
        return H - t * H;
      };
      const now = performance.now();
      const h = hold.current;
      const bars: [number, 'l' | 'r', 'tl' | 'tr'][] = [
        [m?.peak_l ?? 0, 'l', 'tl'],
        [m?.peak_r ?? 0, 'r', 'tr'],
      ];
      if (m?.clip) h.clip = now;
      const bw = (W - 3) / 2;
      bars.forEach(([v, k, tk], i) => {
        if (v >= h[k] || now - h[tk] > 1200) {
          h[k] = v;
          h[tk] = now;
        }
        const x = i * (bw + 3);
        const y = toY(v);
        const segs = 28;
        for (let s = 0; s < segs; s++) {
          const sy = H - ((s + 1) * H) / segs;
          if (sy + H / segs < y) continue;
          const t = s / segs;
          ctx.fillStyle = t > 0.9 ? '#ef4444' : t > 0.78 ? '#f59e0b' : t > 0.55 ? '#14e0c8' : '#2f7bff';
          ctx.fillRect(x, sy + 1, bw, H / segs - 1.5);
        }
        ctx.fillStyle = '#ffffffcc';
        ctx.fillRect(x, toY(h[k]), bw, 2);
      });
      const clipOn = now - h.clip < 1500;
      c.dataset.clip = clipOn ? '1' : '0';
      c.style.boxShadow = clipOn ? '0 -3px 0 #ef4444' : 'none';
    };
    draw();
    return () => cancelAnimationFrame(raf);
  }, [source]);
  return <canvas ref={cv} width={14} height={height} style={{ width: 14, height }} className="rounded-sm bg-ink-950" data-testid={testId} />;
});

export function Led({ on, color = 'var(--color-turq)' }: { on: boolean; color?: string }) {
  return <span className="inline-block h-1.5 w-1.5 rounded-full" style={{ background: on ? color : 'var(--color-ink-600)', boxShadow: on ? `0 0 6px ${color}` : 'none' }} />;
}
