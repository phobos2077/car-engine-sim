// The simulator as WebAssembly in a background thread. Messages in: {change}, {control}, {responses, id}, {place, id}, {voice, id}; out: {bytes} as the
// program would stream them, {responses, id}, {place, id} or {refused, id}, {failed}.
const enc = new TextEncoder();
let x, seen = 0, cost = 0, running = false, waiting = [];

const put = o => { const b = enc.encode(JSON.stringify(o)), p = x.buffer(b.length); new Uint8Array(x.memory.buffer, p, b.length).set(b); return b.length; };
const get = n => new Uint8Array(x.memory.buffer, x.buffer(0), n).slice();
const send = n => { if (n) { const b = get(n); postMessage({ bytes: b }, [b.buffer]); } };

function take(m) {
  if (m.change) { send(x.change(put(m.change))); if (!running) { running = true; pump(); } }
  if (m.control) { x.control(put(m.control)); speed = m.control.speed; seen = performance.now(); }
  if (m.place || m.voice) { const b = get(m.voice ? x.voice(put(m.voice)) : x.place(put(m.place))), ok = b[0] === 1, o = b.slice(4); postMessage(ok ? { id: m.id, place: o.buffer } : { id: m.id, refused: new TextDecoder().decode(o) }); }
  if (m.responses) { const n = x.responses(put(m.responses)), b = n ? get(n).buffer : null; postMessage({ id: m.id, responses: b }, b ? [b] : []); }
}
let speed = 1;
// an engine that cannot be calculated ends this copy of the simulator; the page starts another
const guard = f => { try { return f(); } catch (e) { running = false; postMessage({ failed: String(e.message || e) }); } };

function pump() {
  if (!running) return;
  let more = false;
  guard(() => {
    for (let i = 0; i < 3; i++) {
      const t = performance.now(), n = x.block((t - seen) / 1000, cost); more = n > 0; if (!n) break;
      send(n); if (speed === 1) cost += .02 * ((performance.now() - t) / 10 - cost);
    }
  });
  if (more) again.port2.postMessage(0); else setTimeout(pump, 3);
}
// (timers are slowed down when they follow each other; messages are not)
const again = new MessageChannel(); again.port1.onmessage = pump;

onmessage = ({ data }) => { if (x) guard(() => take(data)); else waiting.push(data); };
(async () => {
  try {
    const r = await fetch(new URL('engine_sim.wasm', import.meta.url)); if (!r.ok) throw Error('engine_sim.wasm is missing');
    x = (await WebAssembly.instantiate(await r.arrayBuffer(), {})).instance.exports; waiting.forEach(m => guard(() => take(m))); waiting = [];
  } catch (e) { postMessage({ failed: String(e.message || e) }); }
})();
