/**
 * Validation of renderer → main IPC payloads. The engine re-validates every
 * argument; this layer restricts *which* commands the renderer may send.
 */

const CMD_RE = /^(engine|audio|deck|mixer|fx|library|playlist|volumes|settings|midi)\.[a-z_]{2,32}$/;
const BLOCKED = new Set(['engine.shutdown']);
const TEST_ONLY = new Set(['midi.inject']);
export const MAX_ARGS_BYTES = 512 * 1024;

export function validateRequest(cmd: unknown, args: unknown, testMode: boolean): { cmd: string; args: Record<string, unknown> } {
  if (typeof cmd !== 'string' || !CMD_RE.test(cmd)) throw new Error('commande refusée');
  if (BLOCKED.has(cmd)) throw new Error('commande refusée');
  if (TEST_ONLY.has(cmd) && !testMode) throw new Error('commande réservée aux tests');
  const a = args ?? {};
  if (typeof a !== 'object' || Array.isArray(a) || a === null) throw new Error('arguments invalides');
  const proto = Object.getPrototypeOf(a);
  if (proto !== Object.prototype && proto !== null) throw new Error('arguments invalides');
  const size = JSON.stringify(a).length;
  if (size > MAX_ARGS_BYTES) throw new Error('arguments trop volumineux');
  return { cmd, args: a as Record<string, unknown> };
}

export function isSafeArtworkHash(h: string): boolean {
  return /^[0-9a-f]{8,32}$/.test(h);
}
