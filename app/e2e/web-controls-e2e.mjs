// Web edition: Rekordbox-style controls (pad modes, SLIP, KEY SYNC, MASTER,
// TAP, BRAKE, stems, REC, rating) at a laptop-size window.
// Usage: node e2e/web-controls-e2e.mjs <outDir> [baseUrl]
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
const ctx = await b.newContext({ viewport: { width: 1366, height: 657 }, acceptDownloads: true });
const p = await ctx.newPage();
const errs = [];
p.on('pageerror', (e) => errs.push(e.message));
await p.goto(base);
await p.waitForFunction(() => window.__nexusWeb?.audioState && window.__nexusWeb.audioState !== 'starting', null, { timeout: 20000 });
if (await p.locator('[data-testid=audio-unlock]').count()) await p.click('[data-testid=audio-unlock] button');
const st = () => p.evaluate(() => window.__nexusWeb.lastStatus);
const wait = (ms) => p.waitForTimeout(ms);

await test('démo chargée sur A et B, lecture', async () => {
  await p.click('[data-testid=load-demo]');
  await p.waitForFunction(() => document.querySelectorAll('[data-testid^=row-]').length === 2 && ![...document.querySelectorAll('[data-testid^=row-]')].some((r) => r.textContent.includes('…')), null, { timeout: 60000 });
  await p.click('[data-testid=row-0]');
  await p.click('[data-testid=pick-a]');
  await p.waitForFunction(() => !document.querySelector('[data-testid=play-0]').disabled, null, { timeout: 20000 });
  await p.click('[data-testid=row-1]');
  await p.click('[data-testid=pick-b]');
  await p.waitForFunction(() => !document.querySelector('[data-testid=play-1]').disabled, null, { timeout: 20000 });
  await p.click('[data-testid=play-0]');
  await p.click('[data-testid=play-1]');
  await wait(600);
  const s = await st();
  assert(s.decks[0].playing && s.decks[1].playing, 'both playing');
});

await test('clic sur un morceau → choix platine A / B', async () => {
  await p.click('[data-testid=row-0]');
  await p.waitForSelector('[data-testid=load-picker]', { timeout: 3000 });
  await p.screenshot({ path: `${out}/web-load-picker.png` });
  await p.keyboard.press('Escape');
  await p.waitForSelector('[data-testid=load-picker]', { state: 'detached', timeout: 3000 });
});

await test('tout tient à l’écran (pas de défilement)', async () => {
  const m = await p.evaluate(() => ({ scroll: document.documentElement.scrollHeight - innerHeight, row: document.querySelector('[data-testid=row-0]').getBoundingClientRect().bottom <= innerHeight }));
  assert(m.scroll === 0 && m.row, JSON.stringify(m));
});

await test('MASTER (B suit le tempo de A)', async () => {
  await p.click('[data-testid=master-0]');
  await wait(400);
  const s = await st();
  assert(s.decks[1].sync_lock && Math.abs(s.decks[1].current_bpm - s.decks[0].current_bpm) < 0.05, `bpm ${s.decks[0].current_bpm} / ${s.decks[1].current_bpm}`);
});

await test('KEY SYNC (B transposé vers la tonalité de A)', async () => {
  await p.click('[data-testid=keysync-1]');
  await wait(300);
  const s = await st();
  assert(Math.abs(s.decks[1].key_shift) > 0.05, `key_shift ${s.decks[1].key_shift}`);
});

await test('pads BEAT JUMP', async () => {
  await p.click('[data-testid=padmode-0-jump]');
  const p0 = (await st()).decks[0].position;
  await p.click('[data-testid=padjump-0-8]');
  await wait(300);
  const p1 = (await st()).decks[0].position;
  assert(p1 - p0 > 3, `jump ${p1 - p0}`);
});

await test('pads BEAT LOOP', async () => {
  await p.click('[data-testid=padmode-0-loop]');
  await p.click('[data-testid=padloop-0-2]');
  await wait(300);
  assert((await st()).decks[0].loop_active, 'loop active');
});

await test('SLIP : après la boucle, reprise là où le morceau serait', async () => {
  await p.click('[data-testid=padloop-0-2]'); // exit
  await p.click('[data-testid=slip-0]');
  await p.click('[data-testid=padloop-0-1]');
  await wait(2500);
  const s = await st();
  assert(s.decks[0].slip_active, 'slip active');
  const shadow = s.decks[0].slip_position;
  await p.click('[data-testid=padloop-0-1]');
  await wait(250);
  const pos = (await st()).decks[0].position;
  assert(Math.abs(pos - shadow) < 0.6, `pos ${pos} vs shadow ${shadow}`);
});

await test('hot cues A–H', async () => {
  await p.click('[data-testid=padmode-0-hotcue]');
  assert((await p.textContent('[data-testid=hotcue-0-0]')).trim() === 'A', 'label A');
  await p.click('[data-testid=hotcue-0-0]');
  await wait(300);
  assert((await st()).decks[0].hot_cues[0] != null, 'hot cue set');
});

await test('stems : coupe la basse / la voix', async () => {
  await p.click('[data-testid=stem-0-bass]');
  await p.click('[data-testid=stem-0-vocal]');
  await wait(300);
  const cls = await p.getAttribute('[data-testid=stem-0-bass]', 'style');
  assert(cls.includes('line-through'), 'stem shown muted');
  await p.click('[data-testid=stem-0-bass]');
  await p.click('[data-testid=stem-0-vocal]');
});

await test('TAP tempo', async () => {
  for (let i = 0; i < 5; i++) {
    await p.click('[data-testid=tap-1]');
    await wait(480);
  }
  await wait(400);
  const t = await p.textContent('[data-testid=toasts]');
  assert(/TAP : \d+\.\d\d BPM/.test(t), t);
});

await test('REC : enregistrement du mix téléchargé', async () => {
  await p.click('[data-testid=rec]');
  await wait(2200);
  const [dl] = await Promise.all([p.waitForEvent('download', { timeout: 15000 }), p.click('[data-testid=rec]')]);
  const path = await dl.path();
  const size = (await import('node:fs')).statSync(path).size;
  assert(size > 5000, `size ${size}`);
  console.log('     fichier', dl.suggestedFilename(), size, 'octets');
});

await test('BRAKE : ralentit puis s’arrête', async () => {
  await p.click('[data-testid=brake-1]');
  await wait(300);
  assert((await st()).decks[1].braking, 'braking');
  await wait(1800);
  assert(!(await st()).decks[1].playing, 'stopped');
});

await test('note (étoiles) dans la bibliothèque', async () => {
  const id = await p.evaluate(() => window.__nexusWeb.request('library.query', {}).then((r) => r.rows[0].id));
  await p.click(`[data-testid=rate-${id}-4]`);
  await wait(400);
  const r = await p.evaluate(() => window.__nexusWeb.request('library.query', {}).then((r) => r.rows[0].rating));
  assert(r === 4, `rating ${r}`);
});

await test('section Ordinateur présente', async () => {
  assert((await p.locator('[data-testid=fs-add]').count()) === 1, 'fs add button');
});

await p.screenshot({ path: `${out}/web-controls-1366x657.png` });
await test('aucune erreur JavaScript', async () => assert(errs.length === 0, errs.join(' | ')));
await b.close();
console.log(`${results.filter(Boolean).length}/${results.length} réussis`);
process.exit(results.every(Boolean) ? 0 : 1);
