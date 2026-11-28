import { describe, expect, it } from 'vitest';
import { classify, parseMixxx } from '../src/lib/mixxx';

const XML = `<?xml version="1.0" encoding="utf-8"?>
<MixxxControllerPreset mixxxVersion="2.3" schemaVersion="1">
  <info><name>Exemple DJ Controller</name></info>
  <controller id="EX">
    <scriptfiles><file filename="ex.js" functionprefix="EX"/></scriptfiles>
    <controls>
      <control><group>[Channel1]</group><key>play</key><status>0x90</status><midino>0x0B</midino><options><normal/></options></control>
      <control><group>[Channel2]</group><key>cue_default</key><status>0x91</status><midino>0x0C</midino><options><normal/></options></control>
      <control><group>[Channel1]</group><key>rate</key><status>0xB0</status><midino>0x00</midino><options><fourteen-bit-msb/></options></control>
      <control><group>[Channel1]</group><key>rate</key><status>0xB0</status><midino>0x20</midino><options><fourteen-bit-lsb/></options></control>
      <control><group>[EqualizerRack1_[Channel2]_Effect1]</group><key>parameter3</key><status>0xB1</status><midino>0x07</midino><options><normal/></options></control>
      <control><group>[Master]</group><key>crossfader</key><status>0xB6</status><midino>0x1F</midino><options><normal/></options></control>
      <control><group>[Channel1]</group><key>hotcue_3_activate</key><status>0x97</status><midino>0x02</midino><options><normal/></options></control>
      <control><group>[Channel1]</group><key>beatloop_4_activate</key><status>0x97</status><midino>0x63</midino><options><normal/></options></control>
      <control><group>[Library]</group><key>MoveVertical</key><status>0xB6</status><midino>0x40</midino><options><selectknob/></options></control>
      <control><group>[Channel1]</group><key>EX.jogTurn</key><status>0xB0</status><midino>0x21</midino><options><script-binding/></options></control>
    </controls>
    <outputs>
      <output><group>[Channel1]</group><key>play_indicator</key><status>0x90</status><midino>0x0B</midino><on>0x7F</on><off>0x00</off></output>
    </outputs>
  </controller>
</MixxxControllerPreset>`;

describe('import Mixxx', () => {
  it('convertit les commandes directes', () => {
    const r = parseMixxx(XML);
    expect(r.name).toBe('Exemple DJ Controller');
    expect(r.skipped).toBe(1);
    const by = (a: string) => r.mapping.find((e) => e.action === a)!;
    expect(by('deck.a.play')).toMatchObject({ kind: 'note', channel: 0, data1: 11, control: 'button', led: true });
    expect(by('deck.b.cue')).toMatchObject({ channel: 1, data1: 12 });
    expect(by('deck.a.pitch')).toMatchObject({ kind: 'cc', msb14: true, invert: true });
    expect(by('deck.b.eq_high')).toMatchObject({ channel: 1, data1: 7, control: 'absolute' });
    expect(by('mixer.crossfader')).toMatchObject({ channel: 6, data1: 31 });
    expect(by('deck.a.hotcue.3')).toMatchObject({ channel: 7, data1: 2 });
    expect(by('deck.a.loop.4')).toBeTruthy();
    expect(by('browser.scroll').control).toBe('relative_twos');
    expect(r.mapping.filter((e) => e.action === 'deck.a.pitch')).toHaveLength(1);
  });
  it('refuse un fichier qui n’est pas un mapping Mixxx', () => {
    expect(() => parseMixxx('<html></html>')).toThrow();
  });
});

describe('assistant : détection du type de commande', () => {
  it('bouton, fader 14 bits, encodeurs', () => {
    expect(classify([{ kind: 'note_on', channel: 2, data1: 5, value: 127 }], 'button')).toMatchObject({ kind: 'note', control: 'button', channel: 2, data1: 5 });
    const fader = [0x33, 0x13].flatMap((d, i) => [{ kind: 'cc', channel: 0, data1: d, value: 10 + i }]);
    expect(classify([...fader, { kind: 'cc', channel: 0, data1: 0x13, value: 20 }], 'absolute')).toMatchObject({ data1: 0x13, control: 'absolute', msb14: true });
    expect(classify([{ kind: 'cc', channel: 0, data1: 33, value: 65 }, { kind: 'cc', channel: 0, data1: 33, value: 66 }], 'relative')!.control).toBe('relative_offset');
    expect(classify([{ kind: 'cc', channel: 0, data1: 33, value: 1 }, { kind: 'cc', channel: 0, data1: 33, value: 127 }], 'relative')!.control).toBe('relative_twos');
    expect(classify([{ kind: 'note_on', channel: 0, data1: 54, value: 127 }, { kind: 'cc', channel: 0, data1: 34, value: 66 }], 'relative')).toMatchObject({ kind: 'cc', data1: 34 });
  });
});
