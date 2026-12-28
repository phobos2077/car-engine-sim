// Plays the stream: every source on its own channel, slowed down with the picture, then through the way from that source to
// both ears (impulse responses from the simulator). Its playing position is the clock of the whole page.
const RATE = 48000;
const WORKLET = `
class Player extends AudioWorkletProcessor {
  constructor(o) {
    super(); this.n = o.processorOptions.channels; this.size = 1 << 17; this.ring = Array.from({ length: this.n }, () => new Float32Array(this.size));
    this.pos = 0; this.end = 0; this.speed = 1; this.go = false; this.gaps = 0; this.k = 0; this.fade = 0;
    this.port.onmessage = ({ data: m }) => {
      if (m.sound) { const { start, sound } = m, c = sound.length / this.n; for (let g = 0; g < this.n; g++) for (let i = 0; i < c; i++) this.ring[g][(start + i) % this.size] = sound[g * c + i]; this.end = start + c; }
      if (m.speed !== undefined) { this.speed = m.speed; }
      if (m.seek !== undefined) { this.pos = m.seek; this.go = false; }
    };
  }
  process(_, [out]) {
    const len = out[0].length, v = this.speed, mask = this.size - 1;
    if (!this.go && this.end - this.pos > Math.max(8, .05 * v * ${RATE})) this.go = true;
    for (let i = 0; i < len; i++) {
      const run = this.go && v > 0;
      if (run && this.pos + v + 2 >= this.end) { this.go = false; this.gaps++; }
      this.fade += ((run && this.go ? 1 : 0) - this.fade) * .01;
      const a = Math.floor(this.pos), f = this.pos - a;
      for (let g = 0; g < this.n; g++) { const r = this.ring[g], x = r[a & mask]; out[g][i] = this.fade * (x + (r[(a + 1) & mask] - x) * f); }
      if (run && this.go) this.pos += v;
    }
    if (++this.k % 4 === 0) this.port.postMessage({ pos: this.pos, time: currentTime + len / ${RATE}, gaps: this.gaps });
    return true;
  }
}
registerProcessor('player', Player);`;

// pressure (Pa) that fills the loudspeaker, per place
// the same for a recorder that is cut off above (dB)
export const CLIP = { street: 103, cabin: 113, open: 102, far: 92 };
const OVER = 16, CUT = Float32Array.from({ length: 16385 }, (_, i) => { const v = (i / 8192 - 1) * OVER, a = Math.abs(v); return .9 * Math.sign(v) * (a < .8 ? a : 1 - .2 * Math.exp(-(a - .8) / .2)); });
const FULL = { street: 3, cabin: 8, open: 2.5, far: 1.2 };

export class Sound {
  constructor() { this.stems = { exhaust: 1, intake: 1, mech: 1, body: 1 }; this.volume = 1; this.speed = 1; this.pos = 0; this.at = performance.now(); this.end = 0; this.gaps = 0; this.place = 'street'; this.clip = 103; this.cuts = true; }

  async start() {
    if (this.ctx) return this.ctx.resume();
    const ctx = this.ctx = new AudioContext({ sampleRate: RATE, latencyHint: 'interactive' });
    await ctx.audioWorklet.addModule(URL.createObjectURL(new Blob([WORKLET], { type: 'text/javascript' })));
    this.out = ctx.createGain(); this.last = ctx.createGain(); this.last.gain.value = this.volume; this.drive = ctx.createGain(); const cut = ctx.createWaveShaper(); cut.curve = CUT; cut.oversample = '4x';
    const low = ctx.createBiquadFilter(), top = ctx.createDynamicsCompressor();
    low.type = 'highpass'; low.frequency.value = 22; top.threshold.value = -9; top.knee.value = 9; top.ratio.value = 8; top.attack.value = .002; top.release.value = .15;
    // recorder: a fixed level, louder is cut off; or levelled: the loudest moments are turned down softly
    this.ways2 = [ctx.createGain(), ctx.createGain()]; this.out.connect(low); low.connect(top).connect(this.ways2[0]).connect(this.last); low.connect(this.drive).connect(cut).connect(this.ways2[1]).connect(this.last); this.last.connect(ctx.destination); this.record();
    this.look = ctx.createAnalyser(); this.look.fftSize = 2048; this.last.connect(this.look);
    await ctx.resume(); this.build();
  }

  // engine data arrived: `groups` = [{name, stem}]
  setup(groups) { this.groups = groups; this.build(); }
  build() {
    if (!this.ctx || !this.out || !this.groups) return;
    this.player?.disconnect(); this.ways?.forEach(w => w.gain.disconnect());
    const n = this.groups.length, c = this.ctx;
    const node = this.player = new AudioWorkletNode(c, 'player', { numberOfInputs: 0, outputChannelCount: [n], processorOptions: { channels: n } });
    this.live = false;
    node.port.onmessage = ({ data: m }) => { if (node !== this.player || c.state !== 'running') return; this.pos = m.pos; this.at = performance.now() + (m.time - c.currentTime) * 1000; this.live = true; this.gaps = m.gaps; };
    node.port.postMessage({ seek: this.now(), speed: this.speed });
    const split = c.createChannelSplitter(n); node.connect(split);
    this.ways = this.groups.map((g, i) => { const way = c.createConvolver(), gain = c.createGain(); way.normalize = false; gain.gain.value = this.stems[g.stem] ?? 1; split.connect(way, i); way.connect(gain).connect(this.out); return { way, gain, stem: g.stem }; });
    if (this.resp) this.apply();
  }
  // answer of /responses: how each source reaches the ears
  responses(buf, place) {
    const d = new DataView(buf), n = d.getUint32(0, true), len = d.getUint32(4, true); this.resp = { n, len, x: new Float32Array(buf, 8) }; this.place = place; this.apply();
  }
  apply() {
    if (!this.ways || this.resp.n !== this.ways.length) return;
    const { len, x } = this.resp, k = 1 / FULL[this.place]; this.record();
    this.ways.forEach((w, g) => { const b = this.ctx.createBuffer(2, Math.max(len, 1), RATE); for (const e of [0, 1]) { const o = b.getChannelData(e); for (let i = 0; i < len; i++) o[i] = k * x[(2 * g + e) * len + i]; } w.way.buffer = b; });
  }

  push(start, sound) { this.end = start + sound.length / this.groups.length; this.player?.port.postMessage({ start, sound }); }
  // what is waiting was calculated for the old speed: skip most of it, or slow motion would answer seconds late
  setSpeed(v) { this.pos = Math.max(this.now(), this.end - Math.max(.12 * v * RATE, 24)); this.at = performance.now(); this.speed = v; this.player?.port.postMessage({ speed: v, seek: this.pos }); }
  record(cuts = this.cuts, clip = this.clip) {
    this.cuts = cuts; this.clip = clip; if (!this.ways2) return; const t = this.ctx.currentTime;
    this.ways2.forEach((g, i) => g.gain.setTargetAtTime(i === +cuts ? 1 : 0, t, .02)); this.drive.gain.setTargetAtTime(FULL[this.place] / (2e-5 * 10 ** (clip / 20) * OVER), t, .02);
  }
  setVolume(v) { this.volume = v; if (this.last) this.last.gain.setTargetAtTime(v, this.ctx.currentTime, .02); }
  setStem(s, v) { this.stems[s] = v; this.ways?.forEach(w => w.stem === s && w.gain.gain.setTargetAtTime(v, this.ctx.currentTime, .02)); }
  // sample that is heard (or, before the first click, shown) right now
  now() {
    const t = performance.now(), p = this.pos + Math.max(0, t - this.at) / 1000 * RATE * this.speed;
    if (this.live && this.ctx.state === 'running') return Math.min(p, this.end);
    this.pos = Math.min(p, this.end); this.at = t; return this.pos;
  }
  level() { if (!this.look) return null; const x = this.wave ??= new Float32Array(2048); this.look.getFloatTimeDomainData(x); return x; }
}
