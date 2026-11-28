// NEXUS DJ — Web Worker: decoding (Symphonia), tags (Lofty) and analysis
// (BPM / key / waveform) using the engine compiled to WebAssembly.
let ex = null;
const ready = fetch(new URL('nexus_web.wasm', self.location.href))
  .then((r) => r.arrayBuffer())
  .then((b) => WebAssembly.instantiate(b, {}))
  .then((r) => (ex = r.instance.exports));

const str = (len) => new TextDecoder().decode(new Uint8Array(ex.memory.buffer, ex.nx_out_ptr(), len).slice());
function put(bytes) {
  const p = ex.nx_alloc_u8(bytes.length);
  new Uint8Array(ex.memory.buffer, p, bytes.length).set(bytes);
  return p;
}

self.onmessage = async (e) => {
  await ready;
  const { id, op } = e.data;
  try {
    if (op === 'tags') {
      const b = new Uint8Array(e.data.bytes);
      const p = put(b);
      const len = ex.an_tags(p, b.length);
      ex.nx_free_u8(p, b.length);
      self.postMessage({ id, ok: true, result: JSON.parse(str(len)) });
    } else if (op === 'decode' || op === 'analyzeFile') {
      const b = new Uint8Array(e.data.bytes);
      const p = put(b);
      const ext = new TextEncoder().encode(e.data.ext || '');
      const ep = put(ext);
      const frames = ex.an_decode(p, b.length, ep, ext.length, e.data.sr || 0);
      ex.nx_free_u8(p, b.length);
      ex.nx_free_u8(ep, ext.length);
      const msg = str(ex.nx_out_len());
      if (!frames) throw new Error(msg || 'décodage impossible');
      const sr = Number(msg) || e.data.sr;
      if (op === 'decode') {
        const left = new Float32Array(ex.memory.buffer, ex.an_left(), frames).slice();
        const right = new Float32Array(ex.memory.buffer, ex.an_right(), frames).slice();
        self.postMessage({ id, ok: true, result: { left, right, sr } }, [left.buffer, right.buffer]);
      } else {
        const len = ex.an_analyze(ex.an_left(), ex.an_right(), frames, sr);
        self.postMessage({ id, ok: true, result: JSON.parse(str(len)) });
      }
    } else if (op === 'analyzePcm') {
      const { left, right, sr } = e.data;
      const n = left.length;
      const lp = ex.nx_alloc_f32(n);
      new Float32Array(ex.memory.buffer, lp, n).set(left);
      const rp = ex.nx_alloc_f32(n);
      new Float32Array(ex.memory.buffer, rp, n).set(right);
      const len = ex.an_analyze(lp, rp, n, sr);
      const res = JSON.parse(str(len));
      ex.nx_free_f32(lp, n);
      ex.nx_free_f32(rp, n);
      self.postMessage({ id, ok: true, result: res });
    }
  } catch (err) {
    self.postMessage({ id, ok: false, error: String(err && err.message ? err.message : err) });
  }
};
