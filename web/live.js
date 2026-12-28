// The page: takes the stream apart, keeps picture and sound at the same moment, sends what the driver does.
import { Scene } from './scene.js';
import { Sound, CLIP } from './sound.js';
import * as panel from './panel.js';
import { link, inBrowser } from './link.js';

const $ = id => document.getElementById(id), RATE = 48000;
const wish = { throttle: 0, ignition: 0, gear: 0, brake: 0, dyno: 0, speed: 1 };
const SPEEDS = [[1, 'Real'], [.25, '1/4'], [.05, '1/20'], [.01, '1/100'], [.002, '1/500'], [0, 'Pause']];
let on = false, meta = null, frames = [], last = null, engines = [], file = null, changed = {}, foot = 0, floor = false;
const sound = new Sound();
let scene; try { scene = new Scene($('view')); } catch (e) { note('No 3D picture: ' + e.message); throw e; }
window.live = { sound, scene, wish, get meta() { return meta; }, get last() { return last; }, get frames() { return frames; } };

function note(t) { if ($('note').textContent !== t) $('note').textContent = t; }
function lost(t) { on = false; const b = document.createElement('button'); b.textContent = 'Start again here'; b.onclick = () => begin(); $('note').replaceChildren(t, b); }

// ---- stream
class Frame {
  constructor(buf) {
    this.at = new DataView(buf).getFloat64(0, true); const f = this.f = new Float32Array(buf, 8), m = meta; let o = m.scalars.length; this.s = {}; m.scalars.forEach((k, i) => this.s[k] = f[i]);
    this.c0 = o; o += m.offsets.length * m.cyl.length; this.n0 = o; o += m.nodes.length * 2; this.cells = f.subarray(o);
  }
  cyl(i, k) { return this.f[this.c0 + i * meta.cyl.length + meta.where[k]]; }
  node(i) { return [this.f[this.n0 + 2 * i], this.f[this.n0 + 2 * i + 1]]; }
}
function take(kind, buf) {
  if (kind === 0) {
    meta = JSON.parse(new TextDecoder().decode(buf)); meta.where = Object.fromEntries(meta.cyl.map((k, i) => [k, i])); frames = []; last = null; panel.forget();
    scene.setup(meta); if (JSON.stringify(sound.groups) !== JSON.stringify(meta.groups)) sound.setup(meta.groups); listen(); gears(); note('');
  } else if (kind === 1) { frames.push(new Frame(buf)); if (frames.length > 400) frames.splice(0, 200); } // (nobody looks: a hidden tab draws nothing)
  else if (kind === 2) { const at = new DataView(buf).getFloat64(0, true), x = new Float32Array(buf.slice(8)); scene.hear(at, x, meta.groups.length); sound.push(at, x); }
  else if (kind === 3) note('Not possible: ' + new TextDecoder().decode(buf));
}
// messages arrive in pieces of any size
let got = [], size = 0;
function feed(value) {
  got.push(value); size += value.length;
  while (size >= 8) {
    let a = got[0]; if (got.length > 1) { a = new Uint8Array(size); let k = 0; for (const g of got) { a.set(g, k); k += g.length; } } got = [a];
    const d = new DataView(a.buffer, a.byteOffset), n = d.getUint32(4, true); if (size < 8 + n) break;
    take(d.getUint32(0, true), a.slice(8, 8 + n).buffer); a = a.subarray(8 + n); size = a.length; got = size ? [a] : [];
  }
}
async function begin() {
  note(''); got = []; size = 0; sound.pos = 0; sound.end = 0; sound.at = performance.now(); sound.live = false; sound.groups = null; wish.ignition = 0; key(); on = true;
  await link.start(build(), feed, lost); tell();
}
function tell() { if (on) link.control({ ...wish, played: Math.max(0, sound.now()) }); }
setInterval(tell, 40);

// ---- what is asked for
const build = () => { const e = JSON.parse(JSON.stringify(file)); for (const [p, v] of Object.entries(changed)) panel.put(e, p, v); if ($('grid').value) e.grid = JSON.parse($('grid').value); e.mech ??= {}; if (!('mech.hard' in changed)) panel.put(e, 'mech.hard', $('hard').checked ? file.mech?.hard ?? .7 : 0); return e; };
let wait = 0;
function apply(p, v) { if (v === undefined) delete changed[p]; else changed[p] = v; $('reset').disabled = !Object.keys(changed).length; clearTimeout(wait); wait = setTimeout(() => { note('Building the engine …'); link.change(build()).catch(() => {}); }, 250); }
let asked = 0;
async function listen() {
  const p = $('place').value, me = ++asked, L = meta.engine.listener, pos = p === 'far' ? [-4, 1.6, 16] : L.pos; scene.ears = [p === 'cabin' ? [-.38, 1.17, .36] : pos];
  try { const b = await link.responses(meta.engine, pos, L.ground, p === 'far' || p === 'street' ? $('blur').checked ? 'blur' : 'street' : p); if (me === asked) sound.responses(b, p); } catch (e) { if (me === asked) note('Sound from this place failed: ' + e.message); }
}
function press(box, v) { for (const b of $(box).children) b.setAttribute('aria-pressed', b.dataset.v === String(v)); }
function key() { $('key').setAttribute('aria-pressed', !!wish.ignition); }
function gas() { wish.throttle = floor ? 1 : foot; $('tval').textContent = Math.round(wish.throttle * 100) + ' %'; tell(); }
function gears() { const g = $('gears'); if (g.children.length !== meta.gears.length + 1) g.replaceChildren(...['N', ...meta.gears.map((_, i) => i + 1)].map((t, i) => { const b = document.createElement('button'); b.textContent = t; b.dataset.v = i; b.ariaLabel = i ? 'Gear ' + i : 'Neutral'; b.onclick = () => { wish.gear = i; press('gears', i); tell(); }; return b; })); press('gears', wish.gear); }
function time(v) { wish.speed = v; sound.setSpeed(v); frames = frames.filter(f => f.at >= sound.now() - 64); press('speeds', v); legend(); panel.forget(); tell(); }

$('key').onclick = async () => { wish.ignition = wish.ignition ? 0 : 1; key(); tell(); try { await sound.start(); } catch (e) { note('No sound: ' + e.message); } };
$('throttle').oninput = () => { foot = $('throttle').value / 100; gas(); };
const brake = v => { wish.brake = v; $('brake').setAttribute('aria-pressed', !!v); tell(); };
$('brake').onpointerdown = () => brake(1); for (const k of ['pointerup', 'pointerleave', 'blur']) $('brake').addEventListener(k, () => wish.brake && brake(0));
const typing = e => e.target.matches('input[type=number], select');
addEventListener('keydown', e => { if (e.repeat || typing(e) || e.ctrlKey || e.metaKey) return; if (e.code === 'KeyW') { floor = true; gas(); } if (e.code === 'KeyS') brake(1); });
addEventListener('keyup', e => { if (e.code === 'KeyW') { floor = false; gas(); } if (e.code === 'KeyS') brake(0); });
addEventListener('blur', () => { if (floor) { floor = false; gas(); } if (wish.brake) brake(0); });
const hold = () => { $('hval').textContent = $('dyno').value + ' rpm'; wish.dyno = $('hold').checked ? +$('dyno').value : 0; tell(); }; $('hold').onchange = hold; $('dyno').oninput = hold;
$('vol').oninput = () => sound.setVolume(+$('vol').value);
const clip = v => { if (v) $('clip').value = v; $('clipped').textContent = $('clip').value + ' dB'; sound.record($('cuts').checked, +$('clip').value); }; clip(CLIP[$('place').value]);
$('place').onchange = () => { clip(CLIP[$('place').value]); listen(); }; $('clip').oninput = () => clip(); $('cuts').onchange = () => clip(); $('blur').onchange = () => listen();
$('hard').onchange = () => apply('', undefined);
$('speeds').replaceChildren(...SPEEDS.map(([v, t]) => { const b = document.createElement('button'); b.textContent = t; b.dataset.v = v; b.onclick = () => time(v); return b; }));
$('looks').onclick = e => { const v = e.target.dataset.v; if (v) scene.look(v); };
$('kinds').onclick = e => { const v = e.target.dataset.v; if (v) { scene.show.kind = +v; press('kinds', v); legend(); } };
document.querySelectorAll('[data-s]').forEach(c => c.onchange = () => { scene.show[c.dataset.s] = c.checked; });
$('mix').replaceChildren(...[['exhaust', 'Exhaust'], ['intake', 'Intake'], ['mech', 'Engine block'], ['body', 'Bodywork']].map(([k, t]) => { const l = document.createElement('label'), i = document.createElement('input'); l.className = 'mix'; i.type = 'range'; i.min = 0; i.max = 2; i.step = .05; i.value = 1; i.oninput = () => { sound.setStem(k, +i.value); scene.stemsOn[k] = +i.value; }; l.append(t, i); return l; }));
$('engine').onchange = () => { file = engines.find(e => e.name === $('engine').value).data; changed = {}; panel.data(file, changed, apply); note('Building the engine …'); link.change(build()).catch(() => {}); };
$('grid').onchange = () => apply('', undefined);
$('reset').onclick = () => { changed = {}; panel.data(file, changed, apply); apply('', undefined); };

// ---- legend
const two = x => { const m = (a, b, t) => a.map((q, i) => q + (b[i] - q) * t), s = (a, b, t) => { t = Math.max(0, Math.min(1, (t - a) / (b - a))); return t * t * (3 - 2 * t); }, a = Math.abs(x); return m([.30, .31, .32], x > 0 ? m([.93, .36, .16], [1, .8, .42], s(.55, 1, a)) : m([.16, .47, .86], [.62, .9, 1], s(.55, 1, a)), s(0, .5, a)); };
const heat = x => { const m = (a, b, t) => a.map((q, i) => q + (b[i] - q) * t); return x < .5 ? m([.17, .16, .19], [.72, .20, .07], x * 2) : m([.72, .20, .07], [1, .9, .62], x * 2 - 1); };
function legend() {
  const band = (c, f) => { const x = $(c).getContext('2d'); for (let i = 0; i < 256; i++) { x.fillStyle = `rgb(${f(i / 255).map(v => Math.round(Math.min(1, v) * 255))})`; x.fillRect(i, 0, 1, 1); } }, ends = (e, ...t) => $(e).replaceChildren(...t.map(q => { const s = document.createElement('span'); s.textContent = q; return s; }));
  const slow = wish.speed <= .13, mean = slow ? '' : ', mean', k = scene.show.kind;
  $('l1').textContent = ['Pressure in the pipes (small ones stretched)', 'Temperature in the pipes', 'Gas speed in the pipes'][k] + mean; band('c1', k === 1 ? heat : x => two(x * 2 - 1)); ends('e1', ...[['-1 bar', '0', '+1 bar'], ['20 °C', '', '1300 °C'], ['350 m/s back', '0', 'out 350 m/s']][k]);
  if (k === 0) ends('e1', '-1 bar', '0', '+1 bar (cylinders +80)'); else if (k === 1) ends('e1', '20 °C', '1300 °C (cylinders 2300)');
  $('l2').textContent = slow ? 'Sound waves around the car' : 'Loudness around the car (slow time down to see the waves)'; band('c2', slow ? x => two(x * 2 - 1) : x => heat(x * .9)); if (slow) ends('e2', 'below', 'above air pressure'); else ends('e2', '60 dB', '120 dB');
}

// ---- pictures
let before = performance.now(), slowCount = 0, tags = [];
function tick(t) {
  requestAnimationFrame(tick); const dt = Math.min(.1, (t - before) / 1000); before = t; if (!meta) return scene.draw(null);
  const now = sound.now(); let next = null; while (frames.length && frames[0].at <= now) { next = frames.shift(); panel.cycle(next, meta.offsets.length); } if (!last && !next && frames.length) next = frames[0];
  const step = next && last ? Math.max(0, next.at - last.at) / RATE : 0; if (next) last = next; if (!last) return;
  const f = last; f.now = now; f.speed = wish.speed; f.dt = step; f.ears = scene.ears; scene.draw(f);
  panel.dials(f.s, meta.engine.limiter_rpm, dt);
  if (++slowCount % 6 === 0) { panel.tables(f, meta.offsets.length); panel.plots(meta.offsets.length, sound.level()); const run = f.s.rpm > 500; $('key').textContent = !wish.ignition ? 'Start' : run ? 'Stop' : f.s.starter > .1 ? 'Starter turns' : 'Ignition on'; $('key').classList.toggle('turning', f.s.starter > .1); }
  const box = $('tags'), L = scene.show.labels ? scene.labels() : []; while (tags.length < L.length) { const s = document.createElement('span'); box.append(s); tags.push(s); }
  tags.forEach((s, i) => { const p = L[i] && scene.onPage(L[i][1]); s.hidden = !p; if (p) { if (s.textContent !== L[i][0]) s.textContent = L[i][0]; s.style.transform = `translate(${p[0].toFixed(1)}px, ${p[1].toFixed(1)}px) translate(-50%, -50%)`; } });
}

(async () => {
  try { engines = await link.engines(); } catch { return note('No connection to the simulator.'); }
  $('grid').replaceChildren(...[['Fine', { over: 2, dx: .022 }], ['Light', { over: 1, dx: .035 }]].map(([t, g]) => new Option(t, JSON.stringify(g)))); $('grid').selectedIndex = inBrowser ? 1 : 0; $('more').hidden = inBrowser; if (inBrowser) $('toPlaces').href = 'places.html';
  $('engine').replaceChildren(...engines.map(e => new Option(e.data.title, e.name))); file = engines[0].data; $('engine').value = engines[0].name;
  panel.data(file, changed, apply); press('speeds', 1); press('kinds', 0); legend(); scene.look('exhaust'); requestAnimationFrame(tick); begin();
})();
