// Builds the web edition (GitHub Pages): Rust engine → WebAssembly, then the
// React UI. Output: ../web (served by GitHub Pages; the repo root index.html
// redirects there).
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const app = path.join(here, '..');
const engine = path.join(app, '..', 'engine');
execFileSync('cargo', ['build', '--release', '-p', 'nexus-web', '--target', 'wasm32-unknown-unknown'], { cwd: engine, stdio: 'inherit' });
const targetDir = process.env.CARGO_TARGET_DIR ? path.resolve(engine, process.env.CARGO_TARGET_DIR) : path.join(engine, 'target');
copyFileSync(path.join(targetDir, 'wasm32-unknown-unknown', 'release', 'nexus_web.wasm'), path.join(app, 'public', 'nexus_web.wasm'));
const out = path.join(app, '..', 'web');
execFileSync('npx', ['vite', 'build', '--outDir', out, '--emptyOutDir'], { cwd: app, stdio: 'inherit', shell: process.platform === 'win32' });
mkdirSync(out, { recursive: true });
writeFileSync(path.join(out, '.nojekyll'), '');
console.log(`web edition built in ${out}`);
