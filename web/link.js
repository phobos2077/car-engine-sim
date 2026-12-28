// The way from the page to the simulator: the program on this computer, or WebAssembly in a worker (browser version).
// Both: engines(), start(engine, onBytes, onLost), control(wish), change(engine), responses(engine, pos, ground, place).
class Program {
  async engines() { return (await fetch('api/engines')).json(); }
  async start(engine, onBytes, onLost) {
    this.stop(); const me = this.run = {}, lost = t => { if (me === this.run) { this.id = 0; onLost(t); } };
    try {
      this.id = (await (await fetch('api/live', { method: 'POST', body: JSON.stringify(engine) })).json()).id;
      const r = this.reader = (await fetch(`api/live/${this.id}/stream`)).body.getReader(); this.lost = lost;
      (async () => { try { for (;;) { const { done, value } = await r.read(); if (me !== this.run) return; if (done) break; onBytes(value); } lost('The engine has stopped answering. '); } catch (e) { console.error(e); lost('No connection to the simulator. '); } })();
    } catch (e) { console.error(e); lost('No connection to the simulator. '); }
  }
  stop() { this.run = null; this.reader?.cancel().catch(() => {}); this.reader = null; }
  async post(path, body) { if (!this.id) return; const r = await fetch(`api/live/${this.id}/${path}`, { method: 'POST', body: JSON.stringify(body) }); if (r.status === 404) this.lost?.('This engine was replaced by another page. '); }
  async control(w) { if (this.busy) return; this.busy = true; try { await this.post('control', w); } catch { /* the stream reports it */ } this.busy = false; }
  change(engine) { return this.post('engine', engine); }
  async environments() { return (await fetch('api/environments')).json(); }
  async guns() { return (await fetch('api/guns')).json(); }
  async place(q) { const r = await fetch('api/place', { method: 'POST', body: JSON.stringify(q) }); if (!r.ok) throw Error(await r.text()); return r.arrayBuffer(); }
  async voices() { return (await fetch('api/voices')).json(); }
  async phrases() { return (await fetch('api/phrases')).json(); }
  async voice(q) { const r = await fetch('api/voice', { method: 'POST', body: JSON.stringify(q) }); if (!r.ok) throw Error(await r.text()); return r.arrayBuffer(); }
  async responses(engine, pos, ground, place) { const r = await fetch(`api/live/${this.id}/responses/${pos.join(',')}/${ground}/${place}`); if (!r.ok) throw Error(await r.text()); return r.arrayBuffer(); }
}

class Browser {
  worker(on) { const w = new Worker(new URL('engine-worker.js', import.meta.url), { type: 'module' }); w.onmessage = e => on(e.data); w.onerror = e => on({ failed: e.message || 'the worker did not start' }); return w; }
  async engines() { return (await fetch(new URL('engines.json', import.meta.url))).json(); }
  async environments() { return (await fetch(new URL('environments.json', import.meta.url))).json(); }
  async guns() { return (await fetch(new URL('guns.json', import.meta.url))).json(); }
  async voices() { return (await fetch(new URL('voices.json', import.meta.url))).json(); }
  async phrases() { return (await fetch(new URL('phrases.json', import.meta.url))).json(); }
  async start(engine, onBytes, onLost) { this.w?.terminate(); const w = this.w = this.worker(m => { if (w !== this.w) return; if (m.bytes) onBytes(m.bytes); if (m.failed) { console.error(m.failed); onLost('The calculation stopped. '); } }); w.postMessage({ change: engine }); }
  async control(w) { this.w?.postMessage({ control: w }); }
  async change(engine) { this.w?.postMessage({ change: engine }); }
  // echoes take a second or two: in a worker of their own, so that the engine runs on
  responses(engine, pos, ground, place) { return this.ask({ responses: { engine, pos, ground, place } }); }
  place(q) { return this.ask({ place: q }); }
  voice(q) { return this.ask({ voice: q }); }
  ask(what) {
    this.asked ??= new Map(); this.n = (this.n ?? 0) + 1; this.w2 ??= this.worker(m => { const all = [...this.asked.values()]; if (m.failed) { this.w2.terminate(); this.w2 = null; this.asked.clear(); all.forEach(a => a[1](Error(m.failed))); return; } const a = this.asked.get(m.id); this.asked.delete(m.id); if (m.responses || m.place) a[0](m.responses ?? m.place); else a[1](Error(m.refused ?? 'no echo for this place')); });
    return new Promise((ok, no) => { this.asked.set(this.n, [ok, no]); this.w2.postMessage({ id: this.n, ...what }); });
  }
}
export const inBrowser = 'browser' in document.documentElement.dataset;
export const link = inBrowser ? new Browser() : new Program();
