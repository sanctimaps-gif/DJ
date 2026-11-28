// End-to-end tests: launches the real Electron app (with the real native
// engine on the silent "null" audio backend) and drives the UI.
// Run: xvfb-run -a npm run e2e   (Linux CI)   |   npm run e2e (desktop)
import { createRequire } from 'node:module';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const here = path.dirname(fileURLToPath(import.meta.url));
const appDir = path.join(here, '..');
let playwright;
try {
  playwright = require('playwright');
} catch {
  playwright = require('/opt/node-tools/node_modules/playwright');
}
const { _electron } = playwright;
const electronPath = require('electron');
const fixtures = path.resolve(appDir, '..', 'engine', 'fixtures');
const outDir = path.join(appDir, 'test-results');
fs.mkdirSync(outDir, { recursive: true });

const results = [];
async function test(name, fn) {
  const t0 = Date.now();
  try {
    await fn();
    results.push({ name, ok: true, ms: Date.now() - t0 });
    console.log(`  ✔ ${name}`);
  } catch (e) {
    results.push({ name, ok: false, ms: Date.now() - t0, error: String(e?.message ?? e) });
    console.log(`  ✘ ${name}\n      ${String(e?.message ?? e).split('\n')[0]}`);
  }
}
const assert = (c, m) => {
  if (!c) throw new Error(m);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const userData = fs.mkdtempSync(path.join(os.tmpdir(), 'nexus-e2e-'));
// NEXUS_E2E_EXECUTABLE=release/linux-unpacked/nexus-dj tests the *packaged* app.
const packaged = process.env.NEXUS_E2E_EXECUTABLE;
const app = await _electron.launch({
  executablePath: packaged ? path.resolve(appDir, packaged) : electronPath,
  args: packaged ? ['--no-sandbox'] : [appDir, '--no-sandbox'],
  env: { ...process.env, NEXUS_NULL_AUDIO: '1', NEXUS_TEST_MODE: '1', NEXUS_USER_DATA: userData },
});
const page = await app.firstWindow();
const errors = [];
page.on('pageerror', (e) => errors.push(e.message + ' @ ' + (e.stack ?? '').split('\n').slice(1, 4).join(' <- ')));
page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));

const req = (cmd, args = {}) => page.evaluate(([c, a]) => window.nexus.request(c, a), [cmd, args]);
const status = () => req('engine.status');
async function waitFor(fn, ms = 10000, msg = 'condition') {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    try {
      last = await fn();
      if (last) return last;
    } catch (e) {
      last = e;
    }
    await sleep(100);
  }
  throw new Error(`timeout waiting for ${msg} (last: ${JSON.stringify(last)?.slice(0, 200)})`);
}
const rowIndexOf = async (pathPart) =>
  page.evaluate((p) => {
    const rows = [...document.querySelectorAll('[data-testid^=row-]')];
    const r = rows.find((el) => el.textContent.includes(p));
    return r ? Number(r.dataset.testid.slice(4)) : -1;
  }, pathPart);

console.log('NEXUS DJ — tests E2E');

await test('le moteur démarre et l’interface s’affiche', async () => {
  await page.waitForSelector('[data-testid=app]');
  await waitFor(async () => (await page.textContent('[data-testid=engine-state]')).includes('Sortie silencieuse'), 15000, 'engine ready');
  const s = await waitFor(status, 5000, 'status');
  assert(s.decks.length === 2, 'two decks');
});

await test('import d’un dossier + analyse BPM / tonalité', async () => {
  const r = await req('library.import', { paths: [fixtures], analyze: true });
  assert(r.added >= 10, `added ${r.added}`);
  await waitFor(async () => (await req('library.analysis_status')).pending === 0, 60000, 'analysis');
  await page.click('[data-testid=src-collection]');
  await waitFor(async () => (await page.textContent('[data-testid=track-count]')).includes(`${r.added} titres`), 8000, 'table count');
});

await test('tri BPM croissant / décroissant et multicritère', async () => {
  await page.click('[data-testid=col-bpm]');
  await sleep(400);
  const first = await page.textContent('[data-testid=row-0]');
  assert(first.includes('100.0'), `first row should be 100 BPM: ${first}`);
  await page.click('[data-testid=col-bpm]');
  await sleep(400);
  const desc = await page.textContent('[data-testid=row-0]');
  assert(desc.includes('128.0'), `desc first row: ${desc}`);
  await page.click('[data-testid=col-title]', { modifiers: ['Shift'] });
  await sleep(300);
  const hdr = await page.textContent('[data-testid=col-title]');
  assert(hdr.includes('2'), 'secondary sort indicator');
});

await test('recherche', async () => {
  await page.fill('[data-testid=search]', 'loop100');
  await waitFor(async () => (await page.textContent('[data-testid=track-count]')).trim() === '1 titres', 5000, 'search result');
  await page.fill('[data-testid=search]', '');
  await sleep(500);
});

await test('chargement platine A (double-clic) et platine B (menu contextuel)', async () => {
  const ia = await rowIndexOf('loop128_am.flac');
  assert(ia >= 0, 'flac row');
  await page.dblclick(`[data-testid=row-${ia}]`);
  await waitFor(async () => (await page.textContent('[data-testid=deck-title-0]')).includes('Fixture Loop'), 10000, 'deck A loaded');
  const ib = await rowIndexOf('loop100_c.wav');
  await page.click(`[data-testid=row-${ib}]`, { button: 'right' });
  await page.click('[data-testid=ctx-load-b]');
  await waitFor(async () => (await page.textContent('[data-testid=deck-title-1]')).includes('loop100_c'), 10000, 'deck B loaded');
  assert((await page.textContent('[data-testid=bpm-0]')).includes('128'), 'BPM A shown');
  assert((await page.textContent('[data-testid=key-0]')).includes('8A'), 'Camelot A shown');
  assert((await page.textContent('[data-testid=key-1]')).includes('8B'), 'Camelot B shown');
});

await test('lecture simultanée et pause indépendante', async () => {
  await page.click('[data-testid=play-0]');
  await page.click('[data-testid=play-1]');
  await sleep(800);
  let s = await status();
  assert(s.decks[0].playing && s.decks[1].playing, 'both playing');
  assert(s.mixer.master_meter.peak_l > 0.05, 'master signal');
  await page.click('[data-testid=play-1]');
  await sleep(300);
  const p1 = (await status()).decks[1].position;
  await sleep(500);
  s = await status();
  assert(!s.decks[1].playing && Math.abs(s.decks[1].position - p1) < 0.01, 'B paused');
  assert(s.decks[0].playing, 'A still playing');
});

await test('temps écoulé / restant affichés', async () => {
  const e = await page.textContent('[data-testid=elapsed-0]');
  assert(/^\d\d:\d\d\.\d$/.test(e.trim()) && e.trim() !== '00:00.0', `elapsed ${e}`);
  const r = await page.textContent('[data-testid=remaining-0]');
  assert(r.trim().startsWith('-'), 'remaining');
});

await test('cue (CDJ) : retour au point de cue', async () => {
  await page.click('[data-testid=cue-0]');
  await sleep(300);
  const s = await status();
  assert(!s.decks[0].playing, 'cue stops playback');
  assert(Math.abs(s.decks[0].position - s.decks[0].cue_point) < 0.02, 'at cue point');
});

await test('sync B → A', async () => {
  await page.click('[data-testid=sync-1]');
  await sleep(300);
  const s = await status();
  assert(Math.abs(s.decks[1].current_bpm - 128) < 0.05 || Math.abs(s.decks[1].current_bpm - 64) < 0.05, `B bpm ${s.decks[1].current_bpm}`);
});

await test('pitch fader (glisser)', async () => {
  const box = await page.locator('[data-testid=pitch-fader-0]').boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 - 30, { steps: 5 });
  await page.mouse.up();
  await sleep(200);
  const s = await status();
  assert(s.decks[0].pitch < -0.005, `pitch ${s.decks[0].pitch}`);
  await req('deck.pitch', { deck: 0, pitch: 0 });
});

await test('crossfader (glisser vers A)', async () => {
  const box = await page.locator('[data-testid=crossfader]').boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + 2, box.y + box.height / 2, { steps: 8 });
  await page.mouse.up();
  await sleep(200);
  const s = await status();
  assert(s.mixer.crossfader < 0.05, `xf ${s.mixer.crossfader}`);
  await page.dblclick('[data-testid=crossfader]');
  await sleep(200);
  assert(Math.abs((await status()).mixer.crossfader - 0.5) < 0.01, 'double-click centers');
});

await test('EQ kill (bouton rotatif) et volume', async () => {
  const box = await page.locator('[data-testid=eq-low-0] [role=slider]').boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 + 150, { steps: 6 });
  await page.mouse.up();
  assert((await page.textContent('[data-testid=eq-low-0]')).includes('KILL'), 'kill label');
  await page.dblclick('[data-testid=eq-low-0] [role=slider]');
  const vb = await page.locator('[data-testid=volume-0]').boundingBox();
  await page.mouse.move(vb.x + vb.width / 2, vb.y + 15);
  await page.mouse.down();
  await page.mouse.move(vb.x + vb.width / 2, vb.y + vb.height, { steps: 6 });
  await page.mouse.up();
  await page.click('[data-testid=play-0]');
  await sleep(600);
  const s = await status();
  assert(s.mixer.master_meter.peak_l < 0.02, `fader down should silence master: ${s.mixer.master_meter.peak_l}`);
  await req('mixer.set', { param: 'volume', ch: 0, value: 1 });
});

await test('PFL : avertissement si pas de sortie casque', async () => {
  await page.click('[data-testid=pfl-0]');
  await waitFor(async () => (await page.textContent('[data-testid=toasts]')).includes('casque'), 3000, 'cue warning toast: ' + (await page.textContent('[data-testid=toasts]')) + ' / ' + JSON.stringify(await page.evaluate(() => document.querySelector('[data-testid=pfl-0]')?.className)));
  await page.click('[data-testid=pfl-0]');
});

await test('hot cues : pose, saut, persistance', async () => {
  await page.click('[data-testid=hotcue-0-0]');
  await waitFor(async () => (await status()).decks[0].hot_cues[0] != null, 3000, 'hot cue set');
  const cuePos = (await status()).decks[0].hot_cues[0];
  await req('deck.seek', { deck: 0, pos: 9 });
  await sleep(200);
  await page.click('[data-testid=hotcue-0-0]');
  await sleep(250);
  const p = (await status()).decks[0].position;
  assert(Math.abs(p - cuePos) < 0.5, `jumped to cue ${p} vs ${cuePos}`);
  const s0 = await status();
  const tr = await req('library.track', { id: s0.decks[0].track_id });
  assert(tr.hot_cues.length >= 1, 'persisted in SQLite');
});

await test('loops : auto-loop 4 temps, sortie, beat jump', async () => {
  await page.click('[data-testid=autoloop-0-4]');
  await sleep(300);
  let s = await status();
  assert(s.decks[0].loop_active, 'loop active');
  assert(Math.abs((s.decks[0].loop_end - s.decks[0].loop_start) - 4 * 60 / 128) < 0.01, 'loop length');
  await page.click('[data-testid=reloop-0]');
  await sleep(200);
  s = await status();
  assert(!s.decks[0].loop_active, 'loop exited');
  const p0 = s.decks[0].position;
  await page.click('[data-testid=jumpback-0]');
  await sleep(300);
  s = await status();
  assert(s.decks[0].position < p0, 'beat jump back');
});

await test('effets : activation Echo', async () => {
  await page.click('[data-testid=fx-on-0-0]');
  await sleep(200);
  assert((await page.getAttribute('[data-testid=fx-on-0-0]', 'class')).includes('on'), 'fx button lit');
  await page.click('[data-testid=fx-on-0-0]');
});

await test('playlist : création, ajout (menu), renommage', async () => {
  await page.click('[data-testid=playlist-new]');
  await page.fill('[data-testid=playlist-name]', 'Warm-up');
  await page.press('[data-testid=playlist-name]', 'Enter');
  await waitFor(() => page.locator('[data-testid="playlist-Warm-up"]').count(), 4000, 'playlist created');
  await page.click('[data-testid=src-collection]');
  await sleep(300);
  await page.click('[data-testid=row-0]', { button: 'right' });
  await page.click('[data-testid="ctx-pl-Warm-up"]');
  await sleep(400);
  const pls = await req('playlist.list');
  assert(pls.find((p) => p.name === 'Warm-up')?.track_count === 1, 'track added');
});

await test('recherche harmonique (compatibles avec A)', async () => {
  await page.click('[data-testid=src-collection]');
  await page.click('[data-testid=harmonic-a]');
  await sleep(500);
  const count = await page.textContent('[data-testid=track-count]');
  assert(!count.includes(' 0 titres'), 'some compatible tracks');
  const keys = await page.evaluate(() => [...document.querySelectorAll('[data-testid^=row-]')].map((r) => r.textContent));
  assert(keys.every((k) => /(7A|8A|9A|8B)/.test(k)), 'only compatible keys');
});

await test('raccourci clavier Espace = play/pause platine active', async () => {
  await page.click('[data-testid=deck-0]', { position: { x: 5, y: 5 } });
  const before = (await status()).decks[0].playing;
  await page.keyboard.press('Space');
  await sleep(250);
  assert((await status()).decks[0].playing !== before, 'space toggled');
});

await test('paramètres : ouverture des onglets', async () => {
  await page.click('[data-testid=open-settings]');
  await page.waitForSelector('[data-testid=audio-status]');
  for (const t of ['interface', 'library', 'controllers', 'general', 'audio']) await page.click(`[data-testid=tab-${t}]`);
  assert((await page.textContent('[data-testid=audio-status]')).includes('48000'), 'audio info');
  await page.keyboard.press('Escape');
  await page.mouse.click(5, 990);
});

await test('commande refusée par la validation IPC', async () => {
  const r = await page.evaluate(() => window.nexus.request('engine.shutdown').then(() => 'ok', (e) => e.message));
  assert(r.includes('refus'), `should be refused: ${r}`);
  const r2 = await page.evaluate(() => window.nexus.request('deck.play', { deck: 99 }).then(() => 'ok', (e) => e.message));
  assert(r2.includes('out of range'), r2);
});

await test('aucune erreur JavaScript', async () => {
  const real = errors.filter((e) => !/Autofill|devtools/i.test(e));
  assert(real.length === 0, real.join(' | '));
});

await page.screenshot({ path: path.join(outDir, 'e2e-final.png') });
await app.close();

const failed = results.filter((r) => !r.ok);
fs.writeFileSync(path.join(outDir, 'e2e-results.json'), JSON.stringify(results, null, 2));
console.log(`\n${results.length - failed.length}/${results.length} tests E2E réussis`);
process.exit(failed.length ? 1 : 0);
