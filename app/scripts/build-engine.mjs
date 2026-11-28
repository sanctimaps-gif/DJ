// Builds the Rust engine in release mode and copies it to resources/bin.
// Usage: node scripts/build-engine.mjs [--target <rust-triple>]
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, chmodSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const engineDir = path.join(here, '..', '..', 'engine');
const ti = process.argv.indexOf('--target');
const target = ti > 0 ? process.argv[ti + 1] : null;
const args = ['build', '--release', '-p', 'nexus-engine'];
if (target) args.push('--target', target);
execFileSync('cargo', args, { cwd: engineDir, stdio: 'inherit' });
const win = target ? target.includes('windows') : process.platform === 'win32';
const exe = win ? 'nexus-engine.exe' : 'nexus-engine';
const targetDir = process.env.CARGO_TARGET_DIR ? path.resolve(engineDir, process.env.CARGO_TARGET_DIR) : path.join(engineDir, 'target');
const src = path.join(targetDir, ...(target ? [target] : []), 'release', exe);
const outDir = path.join(here, '..', 'resources', 'bin');
mkdirSync(outDir, { recursive: true });
copyFileSync(src, path.join(outDir, exe));
if (!win) chmodSync(path.join(outDir, exe), 0o755);
console.log(`engine copied to ${path.join(outDir, exe)}`);
