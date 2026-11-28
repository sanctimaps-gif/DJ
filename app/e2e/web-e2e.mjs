// E2E test of the web edition (GitHub Pages build in ../web), desktop and phone.
// Usage: serve the repo root (e.g. `python3 -m http.server 8765` in the repo)
// then: node e2e/web-e2e.mjs <outDir> [desktop|phone] [baseUrl]
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
let pw;
try {
  pw = require('playwright');
} catch {
  pw = require('/opt/node-tools/node_modules/playwright');
}
const { chromium, devices } = pw;
const out = process.argv[2] ?? 'test-results';
const mode = process.argv[3] ?? 'desktop';
const base = process.argv[4] ?? 'http://127.0.0.1:8765/web/';

const browser = await chromium.launch({ args: ['--autoplay-policy=user-gesture-required'] });
const ctx = mode === 'phone' ? await browser.newContext({ ...devices['iPhone 14'] }) : await browser.newContext({ viewport: { width: 1680, height: 1000 } });
const p = await ctx.newPage();
const errs = [];
p.on('pageerror', (e) => errs.push(e.message));
p.on('console', (m) => m.type() === 'error' && errs.push(m.text()));
await p.goto(base);
// The unlock screen appears only while the browser keeps audio suspended
// (iOS / autoplay policies); in that case tap it like a user would.
await p.waitForFunction(() => window.__nexusWeb?.audioState && window.__nexusWeb.audioState !== 'starting', null, { timeout: 20000 });
await p.screenshot({ path: `${out}/web-${mode}-0-start.png` });
if (await p.locator('[data-testid=audio-unlock]').count()) {
  await p.click('[data-testid=audio-unlock] button');
  await p.waitForSelector('[data-testid=audio-unlock]', { state: 'detached', timeout: 10000 });
}

if (mode === 'phone') {
  await p.click('[data-testid=tab-library]');
  await p.click('[data-testid=mload-demo]');
  await p.waitForFunction(() => document.querySelectorAll('[data-testid^=mrow-]').length === 2 && ![...document.querySelectorAll('[data-testid^=mrow-]')].some((r) => r.textContent.includes('…')), null, { timeout: 90000 });
  await p.screenshot({ path: `${out}/web-${mode}-1-library.png` });
  await p.click('[data-testid=mload-a-0]');
  await p.waitForTimeout(500);
  await p.click('[data-testid=mload-b-1]');
  await p.click('[data-testid=tab-mix]');
  await p.waitForFunction(() => !document.querySelector('[data-testid=mplay-1]').disabled, null, { timeout: 20000 });
  await p.click('[data-testid=mplay-0]');
  await p.click('[data-testid=mplay-1]');
  await p.click('[data-testid=msync-1]');
} else {
  await p.click('[data-testid=load-demo]');
  await p.waitForFunction(() => /2 titres/.test(document.querySelector('[data-testid=track-count]')?.textContent || ''), null, { timeout: 20000 });
  await p.waitForFunction(() => ![...document.querySelectorAll('[data-testid^=row-]')].some((r) => r.textContent.includes('…')), null, { timeout: 90000 });
  await p.dblclick('[data-testid=row-0]');
  await p.waitForTimeout(500);
  await p.click('[data-testid=row-1]', { button: 'right' });
  await p.click('[data-testid=ctx-load-b]');
  await p.waitForFunction(() => !document.querySelector('[data-testid=play-1]').disabled, null, { timeout: 20000 });
  await p.click('[data-testid=play-0]');
  await p.click('[data-testid=play-1]');
  await p.click('[data-testid=sync-1]');
  await p.click('[data-testid=autoloop-0-4]');
  await p.click('[data-testid=hotcue-0-0]');
  await p.click('[data-testid=fx-on-1-0]');
}
await p.waitForTimeout(3000);
const read = (id) => p.evaluate((id) => document.querySelector(`[data-testid=${id}]`)?.textContent?.trim(), id);
const result = { bpmA: await read('bpm-0'), bpmB: await read('bpm-1'), keyA: await read('key-0'), keyB: await read('key-1'), elapsedA: await read('elapsed-0'), elapsedB: await read('elapsed-1') };
console.log(mode, JSON.stringify(result));
await p.screenshot({ path: `${out}/web-${mode}-2-mix.png`, fullPage: mode === 'phone' });
console.log('errors:', JSON.stringify(errs));
await browser.close();
const ok = result.elapsedA && result.elapsedA !== '00:00.0' && result.elapsedB !== '00:00.0' && errs.length === 0;
process.exit(ok ? 0 : 1);
