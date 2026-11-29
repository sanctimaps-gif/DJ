// Personal controller profiles vs built-in ones (DDJ-400 / FLX4):
// a built-in profile is always used for its controller unless the user
// explicitly saved a personal profile for it ("override").
import { call } from './engine';
import type { MappingEntry } from './types';
import { builtinFor } from '../web/webMidi';

export { builtinFor };

async function overrides(): Promise<string[]> {
  const s = await call<Record<string, unknown>>('settings.get_all').catch(() => ({}) as Record<string, unknown>);
  return Array.isArray(s['midi.overrides']) ? (s['midi.overrides'] as string[]) : [];
}

/** Saves a personal profile for a controller and makes it take precedence over the built-in one. */
export async function savePersonalProfile(name: string, port: string, mapping: MappingEntry[]) {
  await call('midi.save_profile', { name, device_match: port, mapping });
  const o = (await overrides()).filter((x) => x !== name);
  await call('settings.set', { key: 'midi.overrides', value: [...o, name] });
}

/** Back to the built-in profile: personal profiles stop overriding it. */
export async function activateBuiltinProfile() {
  await call('settings.set', { key: 'midi.overrides', value: [] });
  return call<{ name: string; entries: number }>('midi.use_builtin');
}

/** Profile to apply for a newly connected port, if any. */
export async function personalProfileFor(port: string): Promise<any | null> {
  const profiles = (await call<any[]>('midi.profiles').catch(() => [])) ?? [];
  const lp = port.toLowerCase();
  const mine = profiles.filter((x) => x.device_match && lp.includes(String(x.device_match).toLowerCase()));
  if (!mine.length) return null;
  if (!builtinFor(port)) return mine[mine.length - 1];
  const o = await overrides();
  return mine.filter((x) => o.includes(x.name)).pop() ?? null;
}
