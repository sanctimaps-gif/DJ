// Web edition: import a whole folder (USB key with sub-folders) through the
// "Importer un dossier" button, then check analysis and that the tracks
// stay playable after the "key" is gone (they are stored in the app).
// Usage: node e2e/web-import-e2e.mjs <folder> <outDir> [baseUrl]
import { createRequire } from 'node:module';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
const require = createRequire(import.meta.url);
let pw;
try {
  pw = require('playwright');
} catch {
  pw = require('/opt/node-tools/node_modules/playwright');
}
const folder = path.resolve(process.argv[2]);
const out = process.argv[3] ?? 'test-results';
const base = process.argv[4] ?? 'http://127.0.0.1:8765/web/';
const expected = fs.readdirSync(folder, { recursive: true }).filter((f) => /\.(mp3|flac|wav|m4a|ogg|aiff?)$/i.test(String(f))).length;

const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'nexus-web-profile-'));
const launch = () => pw.chromium.launchPersistentContext(profile, { viewport: { width: 1680, height: 1000 } });
const assert = (c, m) => {
  if (!c) throw new Error(m);
};

let ctx = await launch();
let p = ctx.pages()[0] ?? (await ctx.newPage());
const errs = [];
p.on('pageerror', (e) => errs.push(e.message));
await p.goto(base);
await p.waitForFunction(() => window.__nexusWeb?.audioState && window.__nexusWeb.audioState !== 'starting', null, { timeout: 20000 });
if (await p.locator('[data-testid=audio-unlock]').count()) await p.click('[data-testid=audio-unlock] button');

// Click "Importer un dossier" and pick the USB folder in the browser's dialog.
const [chooser] = await Promise.all([p.waitForEvent('filechooser'), p.click('[data-testid=import-folder]')]);
await chooser.setFiles(folder);
await p.waitForFunction((n) => new RegExp(`^${n} titres`).test(document.querySelector('[data-testid=track-count]')?.textContent?.trim() || ''), expected, { timeout: 60000 });
console.log(`✔ dossier importé : ${expected} morceaux (sous-dossiers compris, fichier .txt ignoré)`);
await p.waitForFunction(() => ![...document.querySelectorAll('[data-testid^=row-]')].some((r) => r.textContent.includes('…')), null, { timeout: 120000 });
const rows = await p.evaluate(() => [...document.querySelectorAll('[data-testid^=row-]')].map((r) => r.textContent));
if (fs.existsSync(path.join(folder, 'Musique/House/DJ Alpha - Night Drive.flac'))) assert(rows.some((r) => r.includes('Night Drive') && r.includes('DJ Alpha')), 'artist/title from file name');
assert(rows.some((r) => r.includes('128.0') && r.includes('8A')), 'analysis BPM/key');
console.log('✔ analyse terminée (BPM / tonalité affichés)');
await p.screenshot({ path: `${out}/web-import-folder.png` });
await ctx.close();

// "Remove the key": rename the folder, restart the browser app → still there & playable.
const moved = folder + '_retiree';
fs.renameSync(folder, moved);
try {
  ctx = await launch();
  p = ctx.pages()[0] ?? (await ctx.newPage());
  p.on('pageerror', (e) => errs.push(e.message));
  await p.goto(base);
  await p.waitForFunction(() => window.__nexusWeb?.audioState && window.__nexusWeb.audioState !== 'starting', null, { timeout: 20000 });
  if (await p.locator('[data-testid=audio-unlock]').count()) await p.click('[data-testid=audio-unlock] button');
  await p.waitForFunction((n) => new RegExp(`^${n} titres`).test(document.querySelector('[data-testid=track-count]')?.textContent?.trim() || ''), expected, { timeout: 20000 });
  const i = Math.max(0, await p.evaluate(() => [...document.querySelectorAll('[data-testid^=row-]')].findIndex((r) => r.textContent.includes('Night Drive'))));
  await p.dblclick(`[data-testid=row-${i}]`);
  await p.waitForFunction(() => !document.querySelector('[data-testid=play-0]').disabled, null, { timeout: 20000 });
  await p.click('[data-testid=play-0]');
  await p.waitForTimeout(1500);
  const el = await p.textContent('[data-testid=elapsed-0]');
  assert(el && el.trim() !== '00:00.0', 'track plays after the key is removed');
  console.log(`✔ clé retirée + appli relancée : ${expected} morceaux toujours là, lecture OK (${el.trim()})`);
  await ctx.close();
} finally {
  fs.renameSync(moved, folder);
}
assert(errs.length === 0, errs.join(' | '));
console.log('✔ aucune erreur');
