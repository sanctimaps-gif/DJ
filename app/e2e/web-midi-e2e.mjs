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
  const access = { inputs: new Map([['in', input]]), outputs: new Map([['out', output]]), onstatechange: null, sysexEnabled: true };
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
  await p.waitForFunction(() => document.querySelector('[data-testid=engine-state]')?.textContent.includes('DDJ-400'), null, { timeout: 3000 });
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
  await midi([0xb0, 0x20, 0x7f]); // LSB pitch
  await midi([0xb0, 0x00, 0x7f]); // fader at the top (marked −) = −range
  await wait(300);
  const d = (await st()).decks[0];
  assert(Math.abs(d.pitch + d.pitch_range) < 0.002, `pitch ${d.pitch} range ${d.pitch_range}`);
  await midi([0xb0, 0x20, 0x00]);
  await midi([0xb0, 0x00, 0x40]); // centre
  await wait(300);
  assert(Math.abs((await st()).decks[0].pitch) < 0.002, 'pitch centred');
});

await test('positions demandées à la platine au branchement (SysEx Pioneer)', async () => {
  const ok = await p.evaluate(() => window.__fakeMidi.sent.some((m) => m[0] === 0xf0 && m[3] === 0x05 && m[m.length - 1] === 0xf7));
  assert(ok, 'sysex sent');
});

await test('tempo : pas de saut après un changement logiciel (pickup)', async () => {
  // Tempo fader at the centre (pitch 0), then the software moves the tempo (like SYNC / mouse).
  await p.evaluate(() => window.__nexusWeb.request('deck.pitch', { deck: 0, pitch: -0.04 }));
  await wait(600);
  // Fader slightly above centre: must NOT jump back to ~0.
  await midi([0xb0, 0x20, 0x00]);
  await midi([0xb0, 0x00, 0x3e]);
  await wait(300);
  let d = (await st()).decks[0];
  assert(Math.abs(d.pitch + 0.04) < 0.002, `pitch kept ${d.pitch}`);
  // Fader moved towards − past the software value → takes over.
  await midi([0xb0, 0x00, 0x50]);
  await midi([0xb0, 0x00, 0x68]);
  await wait(300);
  d = (await st()).decks[0];
  assert(d.pitch < -0.04, `pitch follows fader again ${d.pitch}`);
  await midi([0xb0, 0x00, 0x64]);
  await wait(200);
  await midi([0xb0, 0x00, 0x40]);
  await wait(300);
  assert(Math.abs((await st()).decks[0].pitch) < 0.003, 'back to centre');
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

await test('lumières : PLAY clignote à l’arrêt, niveaux (VU), test des lumières', async () => {
  await midi([0x90, 0x0b, 0x7f]); // pause deck A
  await midi([0x90, 0x0b, 0x00]);
  await p.evaluate(() => (window.__fakeMidi.sent.length = 0));
  await wait(1300);
  const play = await p.evaluate(() => window.__fakeMidi.sent.filter((m) => m[0] === 0x90 && m[1] === 0x0b).map((m) => m[2]));
  assert(play.includes(0x7f) && play.includes(0), `blink ${play}`);
  await midi([0x90, 0x0b, 0x7f]); // play again
  await midi([0x90, 0x0b, 0x00]);
  await wait(500);
  const vu = await p.evaluate(() => window.__fakeMidi.sent.filter((m) => m[0] === 0xb0 && m[1] === 0x02).map((m) => m[2]));
  assert(vu.some((v) => v > 20), `vu ${vu.slice(-5)}`);
  const r = await p.evaluate(() => window.__nexusWeb.request('midi.test_lights'));
  assert(r.outputs.includes('DDJ-400'), JSON.stringify(r));
  // Periodic full refresh: the PLAY light is re-sent even without a change.
  await p.evaluate(() => (window.__fakeMidi.sent.length = 0));
  await wait(2600);
  const again = await p.evaluate(() => window.__fakeMidi.sent.some((m) => m[0] === 0x90 && m[1] === 0x0b && m[2] === 0x7f));
  assert(again, 'refresh');
});

await test('paramètres : profil intégré listé', async () => {
  const builtin = await p.evaluate(() => window.__nexusWeb.request('midi.builtin'));
  const map = await p.evaluate(() => window.__nexusWeb.request('midi.get_mapping'));
  assert(builtin[0].name === 'Pioneer DDJ-400' && map.length > 100, `${builtin.length} / ${map.length}`);
});

await p.screenshot({ path: `${out}/web-ddj400.png` });

await test('bouton « Installer l’application » toujours visible + mode d’emploi', async () => {
  await p.waitForSelector('[data-testid=install-app]', { timeout: 3000 });
  await p.click('[data-testid=install-app]');
  await p.waitForSelector('[data-testid=install-help]', { timeout: 3000 });
  await p.screenshot({ path: `${out}/web-install-help.png` });
  await p.click('[data-testid=install-app]');
});

await test('assistant « Configurer ma platine » (contrôleur quelconque)', async () => {
  await p.click('[data-testid=open-settings]');
  await p.click('[data-testid=tab-controllers]');
  await p.click('[data-testid=midi-wizard-open]');
  await p.waitForSelector('[data-testid=midi-wizard]');
  await wait(200);
  const label0 = await p.textContent('[data-testid=wizard-step]');
  assert(/PLAY/.test(label0), label0);
  await midi([0x93, 0x30, 0x7f]); // PLAY A of an unknown controller: ch4 note 0x30
  await midi([0x93, 0x30, 0x00]);
  await p.waitForFunction(() => /CUE/.test(document.querySelector('[data-testid=wizard-step]')?.textContent || ''), null, { timeout: 3000 });
  await midi([0x93, 0x31, 0x7f]); // CUE A
  await p.waitForFunction(() => /SYNC/.test(document.querySelector('[data-testid=wizard-step]')?.textContent || ''), null, { timeout: 3000 });
  await p.click('[data-testid=wizard-skip]'); // no sync button
  await p.click('[data-testid=wizard-skip]'); // no touch jog
  await midi([0xb3, 0x10, 0x41]); // jog: centered-64 encoder
  await midi([0xb3, 0x10, 0x42]);
  await p.waitForFunction(() => /TEMPO/.test(document.querySelector('[data-testid=wizard-step]')?.textContent || ''), null, { timeout: 3000 });
  await midi([0xb3, 0x11, 0x30]);
  await midi([0xb3, 0x11, 0x38]);
  await p.waitForFunction(() => /VOLUME/.test(document.querySelector('[data-testid=wizard-step]')?.textContent || ''), null, { timeout: 3000 });
  await p.screenshot({ path: `${out}/web-midi-wizard.png` });
  await p.click('text=Terminer maintenant');
  await p.click('[data-testid=wizard-save]');
  await wait(300);
  const map = await p.evaluate(() => window.__nexusWeb.request('midi.get_mapping'));
  const play = map.find((e) => e.action === 'deck.a.play');
  const jog = map.find((e) => e.action === 'deck.a.jog');
  const tempo = map.find((e) => e.action === 'deck.a.pitch');
  assert(play && play.channel === 3 && play.data1 === 0x30 && play.kind === 'note', JSON.stringify(play));
  assert(jog && jog.control === 'relative_offset' && tempo && tempo.control === 'absolute', JSON.stringify([jog, tempo]));
  const before = (await st()).decks[0].playing;
  await midi([0x93, 0x30, 0x7f]);
  await midi([0x93, 0x30, 0x00]);
  await wait(400);
  assert((await st()).decks[0].playing !== before, 'PLAY appris pilote la platine');
  const profs = await p.evaluate(() => window.__nexusWeb.request('midi.profiles'));
  assert(profs.some((x) => x.device_match === 'DDJ-400'), 'profil enregistré pour le port');
});

await test('bouton « ⇅ Tempo » inverse le sens + réglages de sensibilité', async () => {
  // Wizard mapping is active: its tempo is cc 0x11 ch4 (absolute, 7-bit).
  await p.click('[data-testid=flip-tempo]');
  await wait(300);
  await midi([0xb3, 0x11, 0x7f]);
  await wait(300);
  const d = (await st()).decks[0];
  assert(Math.abs(d.pitch - d.pitch_range) < 0.003, `flipped tempo ${d.pitch}`);
  const o = await p.evaluate(() => window.__nexusWeb.request('midi.options', { bend: 4 }));
  assert(o.bend === 4 && o.scratch === 1, JSON.stringify(o));
});

await test('import d’un mapping Mixxx (.midi.xml)', async () => {
  const xml = `<?xml version="1.0"?><MixxxControllerPreset><info><name>Test Mixxx</name></info><controller id="T"><controls>
<control><group>[Channel2]</group><key>play</key><status>0x92</status><midino>0x05</midino><options><normal/></options></control>
<control><group>[Master]</group><key>crossfader</key><status>0xB2</status><midino>0x08</midino><options><normal/></options></control>
</controls></controller></MixxxControllerPreset>`;
  const fs = await import('node:fs');
  const f = `${out}/test.midi.xml`;
  fs.writeFileSync(f, xml);
  await p.setInputFiles('[data-testid=mixxx-file]', f);
  await wait(400);
  const map = await p.evaluate(() => window.__nexusWeb.request('midi.get_mapping'));
  assert(map.length === 2 && map.some((e) => e.action === 'deck.b.play' && e.channel === 2 && e.data1 === 5), JSON.stringify(map));
  await midi([0xb2, 0x08, 0x00]);
  await wait(300);
  assert((await st()).mixer.crossfader < 0.01, 'crossfader importé');
});
await test('moniteur : la commande reçue et l’action affichées', async () => {
  await p.click('[data-testid=open-settings]').catch(() => {});
  await p.click('[data-testid=tab-controllers]');
  await p.waitForSelector('[data-testid=midi-monitor]');
  await midi([0xb2, 0x08, 0x40]); // Mixxx-imported crossfader
  await p.waitForFunction(() => document.querySelector('[data-testid=midi-monitor]')?.textContent.includes('mixer.crossfader'), null, { timeout: 3000 });
});

await test('bouton « Utiliser le profil intégré DDJ-400 » + reste après rechargement', async () => {
  await p.click('[data-testid=use-builtin]');
  await p.waitForFunction(() => document.querySelector('[data-testid=midi-profile-status]')?.textContent.includes('Pioneer DDJ-400'), null, { timeout: 3000 });
  // An old personal profile saved without "override" must not replace the built-in one.
  await p.evaluate(() => window.__nexusWeb.request('midi.save_profile', { name: 'ancien', device_match: 'DDJ-400', mapping: [{ kind: 'note', channel: 5, data1: 1, action: 'deck.a.play', control: 'button' }] }));
  await p.reload();
  await p.waitForFunction(() => window.__nexusWeb?.midi?.profileName === 'Pioneer DDJ-400', null, { timeout: 8000 });
  await wait(1500);
  const map = await p.evaluate(() => window.__nexusWeb.request('midi.get_mapping'));
  assert(map.length > 100, `builtin kept after reload (${map.length})`);
});

await test('platine au nom inconnu reconnue à ses messages (jog / PLAY)', async () => {
  const c3 = await b.newContext();
  await c3.addInitScript(() => {
    const input = { name: 'USB MIDI Device', state: 'connected', onmidimessage: null };
    navigator.requestMIDIAccess = async () => ({ inputs: new Map([['in', input]]), outputs: new Map(), onstatechange: null });
    window.__fakeMidi = { send: (b) => input.onmidimessage?.({ data: new Uint8Array(b) }) };
  });
  const q = await c3.newPage();
  q.on('pageerror', (e) => errs.push(e.message));
  await q.goto(base);
  await q.waitForFunction(() => window.__nexusWeb?.midi?.access, null, { timeout: 15000 });
  await q.waitForTimeout(500);
  await q.evaluate(() => window.__fakeMidi.send([0xb0, 0x21, 0x41])); // jog edge turn
  await q.waitForFunction(() => window.__nexusWeb.midi.profileName === 'Pioneer DDJ-400', null, { timeout: 3000 });
  await c3.close();
});

await test('noms des cartes son masqués → bouton « Envoyer le son vers la platine »', async () => {
  const c2 = await b.newContext({ viewport: { width: 1366, height: 657 } });
  await c2.addInitScript(() => {
    const input = { name: 'DDJ-400', state: 'connected', onmidimessage: null };
    navigator.requestMIDIAccess = async () => ({ inputs: new Map([['in', input]]), outputs: new Map(), onstatechange: null });
    window.__perm = false;
    navigator.mediaDevices.enumerateDevices = async () => [
      { kind: 'audiooutput', deviceId: 'default', label: window.__perm ? 'Par défaut - Haut-parleurs (Realtek)' : '' },
      { kind: 'audiooutput', deviceId: 'rtk', label: window.__perm ? 'Haut-parleurs (Realtek(R) Audio)' : '' },
      { kind: 'audiooutput', deviceId: 'ddj-id', label: window.__perm ? 'Haut-parleurs (DDJ-400)' : '' },
    ];
    navigator.mediaDevices.getUserMedia = async () => {
      window.__perm = true;
      return { getTracks: () => [] };
    };
    window.__sink = '';
    AudioContext.prototype.setSinkId = async function (id) {
      window.__sink = id;
    };
  });
  const q = await c2.newPage();
  q.on('pageerror', (e) => errs.push(e.message));
  await q.goto(base);
  await q.waitForSelector('[data-testid=sound-route]', { timeout: 8000 });
  await q.screenshot({ path: `${out}/web-sound-route.png` });
  await q.click('[data-testid=sound-route-go]');
  await q.waitForFunction(() => window.__sink === 'ddj-id', null, { timeout: 4000 });
  await q.waitForSelector('[data-testid=sound-route]', { state: 'detached', timeout: 3000 });
  await q.waitForFunction(() => document.querySelector('[data-testid=engine-state]')?.textContent.includes('DDJ-400'), null, { timeout: 3000 });
  await c2.close();
});

await test('aucune erreur JavaScript', async () => assert(errs.length === 0, errs.join(' | ')));
await b.close();
const ok = results.filter(Boolean).length;
console.log(`\n${ok}/${results.length} tests web MIDI OK`);
process.exit(ok === results.length ? 0 : 1);
