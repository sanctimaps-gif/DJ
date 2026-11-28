// NEXUS DJ — AudioWorklet running the native Rust engine compiled to WebAssembly.
// The same DeckEngine / MixerEngine / effects code as the desktop application.
class NexusProcessor extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const { bytes } = options.processorOptions;
    this.ex = new WebAssembly.Instance(new WebAssembly.Module(bytes), {}).exports;
    this.ex.nx_engine_new(sampleRate);
    this.quanta = 0;
    this.cueOut = false;
    this.port.onmessage = (e) => this.onMessage(e.data);
    this.port.postMessage({ t: 'ready', sampleRate });
  }
  f32(ptr, n) {
    return new Float32Array(this.ex.memory.buffer, ptr, n);
  }
  onMessage(m) {
    const ex = this.ex;
    switch (m.t) {
      case 'cue_out':
        this.cueOut = !!m.on;
        break;
      case 'cmd':
        ex.nx_cmd(m.op, m.d ?? 0, m.a ?? 0, m.b ?? 0, m.c ?? 0);
        break;
      case 'fx':
        ex.nx_fx_params(m.unit, m.slot, m.wet, m.p1, m.p2, m.beats, m.sync ? 1 : 0);
        break;
      case 'load': {
        const n = m.left.length;
        const lp = ex.nx_alloc_f32(n);
        this.f32(lp, n).set(m.left);
        const rp = ex.nx_alloc_f32(n);
        this.f32(rp, n).set(m.right);
        const hp = ex.nx_alloc_u8(64);
        const hc = new Float64Array(ex.memory.buffer, hp, 8);
        for (let i = 0; i < 8; i++) hc[i] = m.hotCues[i] ?? NaN;
        ex.nx_load(m.deck, lp, rp, n, sampleRate, m.loadId, m.trackId, m.bpm, m.firstBeat, m.cue, m.startAt, m.play ? 1 : 0, hp, m.loopStart ?? 0, m.loopEnd ?? 0);
        ex.nx_free_u8(hp, 64);
        break;
      }
    }
  }
  process(_inputs, outputs) {
    const out = outputs[0];
    const n = out[0].length;
    const p = this.ex.nx_render(n);
    const buf = this.f32(p, 4 * n);
    out[0].set(buf.subarray(0, n));
    if (out[1]) out[1].set(buf.subarray(n, 2 * n));
    // Channels 3/4 = headphone cue (4-channel controller sound cards, e.g. DDJ-400).
    if (out[3]) {
      if (this.cueOut) {
        out[2].set(buf.subarray(2 * n, 3 * n));
        out[3].set(buf.subarray(3 * n, 4 * n));
      } else {
        out[2].fill(0);
        out[3].fill(0);
      }
    }
    if (++this.quanta % 10 === 0) {
      const len = this.ex.nx_status_json();
      if (len) {
        const bytes = new Uint8Array(this.ex.memory.buffer, this.ex.nx_out_ptr(), len);
        let s = '';
        for (let i = 0; i < len; i += 8192) s += String.fromCharCode.apply(null, bytes.subarray(i, Math.min(len, i + 8192)));
        this.port.postMessage({ t: 'status', json: s });
      }
    }
    return true;
  }
}
registerProcessor('nexus-engine', NexusProcessor);
