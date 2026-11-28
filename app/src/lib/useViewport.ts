import { useEffect, useState } from 'react';

/** Window size, updated on resize. */
export function useViewport() {
  const [v, setV] = useState(() => ({ w: typeof window !== 'undefined' ? window.innerWidth : 1600, h: typeof window !== 'undefined' ? window.innerHeight : 1000 }));
  useEffect(() => {
    const h = () => setV({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener('resize', h);
    return () => window.removeEventListener('resize', h);
  }, []);
  return v;
}

/** Compact layout so decks, mixer and library all fit without scrolling. */
export function useDense() {
  return useViewport().h < 960;
}
