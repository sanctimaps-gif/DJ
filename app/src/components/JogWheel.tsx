// Interactive jog wheel. Rotation is driven by the real playback position
// (1 revolution = 1.8 s, 33⅓ rpm). Touching the platter in Vinyl mode
// scratches (engine moves the playhead from the hand motion); the outer ring
// (or CDJ mode while playing) pitch-bends; Shift + drag = fast search.
import { memo, useEffect, useRef } from 'react';
import { fire } from '../lib/engine';
import { livePosition, useEngine } from '../store/engine';
import { useUi } from '../store/ui';

export const JogWheel = memo(function JogWheel({ deck, size = 190 }: { deck: number; size?: number }) {
  const platter = useRef<HTMLDivElement>(null);
  const ring = useRef<SVGCircleElement>(null);
  const vinyl = useEngine((s) => s.status?.decks[deck]?.vinyl_mode ?? true);
  const touched = useEngine((s) => s.status?.decks[deck]?.jog_touched ?? false);
  const color = useUi((s) => (deck === 0 ? s.prefs.deckColorA : s.prefs.deckColorB));

  useEffect(() => {
    let raf = 0;
    const circ = 2 * Math.PI * (size / 2 - 4);
    const draw = () => {
      raf = requestAnimationFrame(draw);
      const pos = livePosition(deck);
      if (platter.current) platter.current.style.transform = `rotate(${((pos / 1.8) * 360) % 360}deg)`;
      const s = useEngine.getState().status?.decks[deck];
      if (ring.current && s) {
        const f = s.duration > 0 ? pos / s.duration : 0;
        ring.current.style.strokeDasharray = `${f * circ} ${circ}`;
      }
    };
    draw();
    return () => cancelAnimationFrame(raf);
  }, [deck, size]);

  const onDown = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    const r = el.getBoundingClientRect();
    const cx = r.left + r.width / 2;
    const cy = r.top + r.height / 2;
    const dist = Math.hypot(e.clientX - cx, e.clientY - cy) / (r.width / 2);
    if (dist > 1.02) return;
    el.setPointerCapture(e.pointerId);
    useUi.setState({ focusedDeck: deck });
    const s = useEngine.getState().status?.decks[deck];
    const outer = dist > 0.8;
    const search = e.shiftKey;
    const touch = !outer && !search && (s?.vinyl_mode ?? true);
    if (touch) fire('deck.jog_touch', { deck, touched: true });
    let last = Math.atan2(e.clientY - cy, e.clientX - cx);
    const move = (ev: PointerEvent) => {
      const a = Math.atan2(ev.clientY - cy, ev.clientX - cx);
      let d = a - last;
      if (d > Math.PI) d -= 2 * Math.PI;
      if (d < -Math.PI) d += 2 * Math.PI;
      last = a;
      const revs = d / (2 * Math.PI);
      if (Math.abs(revs) < 1e-5) return;
      if (search) fire('deck.jog_search', { deck, revolutions: revs });
      else fire('deck.jog', { deck, revolutions: revs });
    };
    const up = () => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      el.removeEventListener('pointercancel', up);
      if (touch) fire('deck.jog_touch', { deck, touched: false });
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);
  };

  const R = size / 2;
  return (
    <div className="relative" style={{ width: size, height: size }} data-testid={`jog-${deck}`}>
      <svg width={size} height={size} className="absolute inset-0 -rotate-90">
        <circle cx={R} cy={R} r={R - 4} stroke="var(--color-ink-700)" strokeWidth={4} fill="none" />
        <circle ref={ring} cx={R} cy={R} r={R - 4} stroke={color} strokeWidth={4} fill="none" strokeLinecap="round" style={{ filter: `drop-shadow(0 0 4px ${color})` }} />
      </svg>
      <div
        className="absolute rounded-full"
        style={{ inset: 10, background: 'radial-gradient(circle, #1b1f2c 0%, #0b0d13 70%)', boxShadow: 'inset 0 0 0 1px #ffffff10, 0 10px 30px #000c' }}
        onPointerDown={onDown}
      >
        <div
          ref={platter}
          className="absolute inset-[8%] rounded-full"
          style={{
            background: `repeating-radial-gradient(circle, #10131b 0 2px, #151924 2px 4px)`,
            boxShadow: touched ? `0 0 0 2px ${color}, 0 0 24px -4px ${color}` : 'inset 0 0 20px #000',
            cursor: vinyl ? 'grab' : 'pointer',
          }}
        >
          <div className="absolute left-1/2 top-[4%] h-[16%] w-[5px] -translate-x-1/2 rounded-full" style={{ background: color, boxShadow: `0 0 10px ${color}` }} />
          <div className="absolute inset-[30%] rounded-full border border-white/10" style={{ background: 'radial-gradient(circle,#232838,#0e1118)' }} />
        </div>
        <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center">
          <span className="label !text-[9px]" style={{ color }}>{vinyl ? 'VINYL' : 'CDJ'}</span>
          <span className="text-[10px] font-bold text-ink-200">{deck === 0 ? 'A' : 'B'}</span>
        </div>
      </div>
    </div>
  );
});
