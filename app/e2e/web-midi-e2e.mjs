// Web edition + Pioneer DDJ-400 over Web MIDI (simulated device: the browser's
// MIDI and sound card APIs are replaced by fakes that behave like a DDJ-400).
// Usage: node e2e/web-midi-e2e.mjs <outDir> [baseUrl]
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
let pw;
try {
  pw = require('playwright');
} catch {
  pw = require('/opt/node-tools/node_modules/playwright');
}
const out = process.argv[2] ?? 'test-results';
const base = process.argv[3] ?? 'http://127.0.0.1:8765/web/';
const results = [];
const test = async (name, fn) => {
  try {
    await fn();
    results.push(true);
    console.log('  ✔', name);
  } catch (e) {
    results.push(false);
    console.log('  ✘', name, '—', String(e.message).split('\n')[0]);
  }
};
const assert = (c, m) => {
  if (!c) throw new Error(m);
};

const b = await pw.chromium.launch();
const ctx = await b.newContext({ viewport: { width: 1366, height: 657 } });
await ctx.addInitScript(() => {
  const sent = [];
  const input = { name: 'DDJ-400', state: 'connected', onmidimessage: null };
  const output = { name: 'DDJ-400', state: 'connected', send: (d) => sent.push([...d]) };
  const access = { inputs: new Map([['in', input]]), outputs: new Map([['out', output]]), onstatechange: null };
  window.__fakeMidi = { sent, input, send: (bytes) => input.onmidimessage?.({ data: new Uint8Array(bytes) }) };
  navigator.requestMIDIAccess = async () => access;
  const devs = [
    { kind: 'audiooutput', deviceId: 'default', label: 'Par défaut', groupId: '' },
    { kind: 'audiooutput', deviceId: 'ddj-id', label: 'Haut-parleurs (DDJ-400)', groupId: '' },
  ];
  navigator.mediaDevices.enumerateDevices = async () => devs;
  window.__sink = '';
  AudioContext.prototype.setSinkId = async function (id) {
    window.__sink = id;
  };
  Object.defineProperty(AudioDestinationNode.prototype, 'maxChannelCount', { get: () => (window.__sink === 'ddj-id' ? 4 : 2) });
});
const p = await ctx.newPage();
const errs = [];
p.on('pageerror', (e) => errs.push(e.message));
await p.goto(base);
await p.waitForFunction(() => window.__nexusWeb?.audioState && window.__nexusWeb.audioState !== 'starting', null, { timeout: 20000 });
const st = () => p.evaluate(() => window.__nexusWeb.lastStatus);
const midi = (bytes) => p.evaluate((b) => window.__fakeMidi.send(b), bytes);
const wait = (ms) => p.waitForTimeout(ms);

await test('DDJ-400 détectée → profil intégré activé', async () => {
  await p.waitForFunction(() => window.__nexusWeb.midi?.profileName === 'Pioneer DDJ-400', null, { timeout: 5000 });
  await p.waitForFunction(() => document.body.textContent.includes('MIDI ●'), null, { timeout: 5000 });
});

await test('son envoyé vers la carte son de la DDJ-400 (casque sur 3/4)', async () => {
  await p.waitForFunction(() => window.__sink === 'ddj-id', null, { timeout: 5000 });
  const a = await p.evaluate(() => window.__nexusWeb.request('audio.status'));
  assert(a.info.cue_available && a.info.channels === 4, JSON.stringify(a.info));
});

await test('démo chargée (bouton LOAD de la platine B)', async () => {
  await p.click('[data-testid=load-demo]');
  await p.waitForFunction(() => document.querySelectorAll('[data-testid^=row-]').length === 2 && ![...document.querySelectorAll('[data-testid^=row-]')].some((r) => r.textContent.includes('…')), null, { timeout: 60000 });
  await p.click('[data-testid=row-0]');
  await p.click('[data-testid=pick-a]');
  await p.waitForFunction(() => !document.querySelector('[data-testid=play-0]').disabled, null, { timeout: 20000 });
  // Browse encoder (+1) then LOAD B (ch7 note 0x47).
  await midi([0xb6, 0x40, 0x01]);
  await midi([0x96, 0x47, 0x7f]);
  await midi([0x96, 0x47, 0x00]);
  await p.waitForFunction(() => !document.querySelector('[data-testid=play-1]').disabled, null, { timeout: 20000 });
});

await test('PLAY A depuis le contrôleur + voyant PLAY allumé', async () => {
  await midi([0x90, 0x0b, 0x7f]);
  await midi([0x90, 0x0b, 0x00]);
  await wait(500);
  assert((await st()).decks[0].playing, 'deck A playing');
  const led = await p.evaluate(() => window.__fakeMidi.sent.some((m) => m[0] === 0x90 && m[1] === 0x0b && m[2] === 0x7f));
  assert(led, 'LED play on');
});

await test('tempo 14 bits (MSB + LSB)', async () => {
  await midi([0xb0, 0x20, 0x00]); // LSB pitch
  await midi([0xb0, 0x00, 0x00]); // fader at the top = −range (Pioneer convention)
  await wait(300);
  const d = (await st()).decks[0];
  assert(Math.abs(d.pitch + d.pitch_range) < 0.002, `pitch ${d.pitch} range ${d.pitch_range}`);
  await midi([0xb0, 0x20, 0x00]);
  await midi([0xb0, 0x00, 0x40]); // centre
  await wait(300);
  assert(Math.abs((await st()).decks[0].pitch) < 0.002, 'pitch centred');
});

await test('volume / EQ / crossfader bougent aussi dans l’interface', async () => {
  await midi([0xb0, 0x33, 0x00]);
  await midi([0xb0, 0x13, 0x20]); // volume A ≈ 0.25
  await midi([0xb6, 0x3f, 0x00]);
  await midi([0xb6, 0x1f, 0x7f]); // crossfader right
  await wait(300);
  const s = await st();
  assert(Math.abs(s.mixer.crossfader - 1) < 0.01, `xf ${s.mixer.crossfader}`);
  const xf = await p.evaluate(() => window.__nexusStores?.engine?.getState?.().mixer.crossfader);
  if (xf !== undefined) assert(Math.abs(xf - 1) < 0.01, `ui xf ${xf}`);
});

await test('pad HOT CUE 1 posé + voyant allumé', async () => {
  await midi([0x97, 0x00, 0x7f]);
  await midi([0x97, 0x00, 0x00]);
  await wait(400);
  const s = await st();
  assert(s.decks[0].hot_cues[0] != null, 'hot cue 1 set');
  const led = await p.evaluate(() => window.__fakeMidi.sent.some((m) => m[0] === 0x97 && m[1] === 0x00 && m[2] === 0x7f));
  assert(led, 'pad LED');
});

await test('pad BEAT LOOP 4 temps', async () => {
  await midi([0x97, 0x64, 0x7f]);
  await midi([0x97, 0x64, 0x00]);
  await wait(400);
  const d = (await st()).decks[0];
  const beats = ((d.loop_end - d.loop_start) * d.bpm) / 60;
  assert(d.loop_active && Math.abs(beats - 4) < 0.05, `loop ${beats}`);
  await midi([0x90, 0x4d, 0x7f]); // RELOOP/EXIT
  await midi([0x90, 0x4d, 0x00]);
  await wait(300);
  assert(!(await st()).decks[0].loop_active, 'loop exited');
});

await test('jog : scratch quand on touche le plateau', async () => {
  const before = (await st()).decks[0].position;
  await midi([0x90, 0x36, 0x7f]); // touch
  for (let i = 0; i < 30; i++) await midi([0xb0, 0x22, 0x50]); // +16 ticks each
  await wait(300);
  await midi([0x90, 0x36, 0x00]);
  const after = (await st()).decks[0].position;
  assert(after - before > 0.3, `moved ${after - before}s`);
});

await test('paramètres : profil intégré listé', async () => {
  const builtin = await p.evaluate(() => window.__nexusWeb.request('midi.builtin'));
  const map = await p.evaluate(() => window.__nexusWeb.request('midi.get_mapping'));
  assert(builtin[0].name === 'Pioneer DDJ-400' && map.length > 100, `${builtin.length} / ${map.length}`);
});

await p.screenshot({ path: `${out}/web-ddj400.png` });
await test('aucune erreur JavaScript', async () => assert(errs.length === 0, errs.join(' | ')));
await b.close();
const ok = results.filter(Boolean).length;
console.log(`\n${ok}/${results.length} tests web MIDI OK`);
process.exit(ok === results.length ? 0 : 1);
