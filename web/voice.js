// The page of the voice: orders to the body, its sound, and the picture that follows the sound.
import { link, inBrowser } from './link.js';
import { Body } from './body.js';

const $ = s => document.querySelector(s), FS = 48000, LETTERS = ['A', 'O', 'U', 'E', 'I'], clamp = (x, a, b) => Math.max(a, Math.min(b, x));
const note = t => { $('#note').textContent = t; };
if (inBrowser) $('#toPlaces').href = 'places.html';
let body; try { body = new Body($('#view')); } catch (e) { note(`No 3D picture: ${e.message}. The voice works without it.`); }

// ---- the voice: asked for piece by piece, a little ahead of what is heard
let voices = [], voice, id = 0, busy = false, made = 0, now = 0, speed = 1, quiet = 0, broken = false, epoch = 0;
const wish = { on: false, shape: { A: 1 }, pitch: 110, push: 600, gap: 0, body: .25, nose: 0, vibrato: 0, unrest: 1, breathe: true, close: null };
let text = null, talk = false, hush = false; // words to say, being said (then the program moves the mouth), to be broken off
let plan = []; // orders to come: [sample, wish]
let film = [], state = null, past = new Float32Array(FS * 30), wrote = 0;
let ctx, out, dry, wet, conv, heardFrom = 0; // sample 0 of the voice plays at this time of the audio clock

function sound() {
  if (ctx) { if (ctx.state === 'suspended') ctx.resume(); return; }
  ctx = new AudioContext({ sampleRate: FS, latencyHint: 'interactive' }); out = ctx.createGain(); dry = ctx.createGain(); wet = ctx.createGain(); conv = ctx.createConvolver(); conv.normalize = false;
  // a recorder that rounds off what is too loud
  const round = ctx.createWaveShaper(), n = 2048; round.curve = Float32Array.from({ length: n }, (_, i) => { const x = (i / (n - 1) * 2 - 1) * 2, a = Math.abs(x); return Math.sign(x) * (a < .6 ? a : .6 + .4 * Math.tanh((a - .6) / .4)); });
  const half = ctx.createGain(); half.gain.value = .5; out.connect(half); half.connect(round); round.connect(ctx.destination); dry.connect(out); conv.connect(wet); wet.connect(out); room(); volume(); heardFrom = ctx.currentTime + .1 - made / FS;
}
const volume = () => { if (out) out.gain.value = 4 * (+$('#vol').value) ** 2; };
async function room() {
  const e = rooms[+$('#room').value - 1]; if (!ctx) return; if (!e) { dry.gain.value = 1; wet.gain.value = 0; return; }
  try { const x = new Float32Array(await link.voice({ echo: e.data, far: 1.2 }), 4); const b = ctx.createBuffer(1, x.length, FS); b.copyToChannel(x, 0); conv.buffer = b; dry.gain.value = 0; wet.gain.value = 1.2; } catch (x) { note(String(x.message || x)); }
}

async function ask() {
  if (busy || broken || !voice) return;
  const live = speed === 1, lead = live ? (ctx && ctx.state === 'running' ? .11 * FS : 0) : speed * FS * .12 + 24;
  if (live && !ctx) return;
  if (made - now > lead) return;
  // nobody speaks and the breath is back: rest
  if (live && !wish.on && !plan.length && !talk && quiet > FS * .6 && state && state.air > voice.airways.air * 990) { now = made; return; }
  busy = true; const mine = epoch;
  try {
    const n = live ? 1200 : clamp(Math.ceil(speed * FS * .05), 12, 1200), every = live ? 6 : Math.max(1, Math.round(speed * FS / 90));
    while (plan.length && plan[0][0] <= made) Object.assign(wish, plan.shift()[1]), shown();
    const q = id ? { id } : { voice, over: inBrowser ? 2 : 4 }, w = { ...wish }, more = {}; if (hush) { more.hush = 1; hush = false; } const asked = text; if (asked) { Object.assign(more, asked); text = null; }
    if (talk) for (const k of ['on', 'shape', 'close']) delete w[k];
    const b = await link.voice({ ...q, wish: w, ...more, n, film: every });
    if (mine !== epoch) return;
    const h = new DataView(b).getUint32(0, true), s = JSON.parse(new TextDecoder().decode(new Uint8Array(b, 4, h))), at = Math.ceil((4 + h) / 4) * 4, x = new Float32Array(b, at); id = s.id; state = s; if (talk && !text && !(s.left > 0)) talk = false; s.air = +s.air;
    const P = s.picture, k0 = 3 * n; for (let i = 0, m = Math.floor((x.length - k0) / P); i < m; i++) film.push({ at: made + (i + 1) * every, s, x: x.subarray(k0 + i * P, k0 + (i + 1) * P) });
    while (film.length > 1500) film.splice(0, 500);
    if (body) body.hear(made, x.subarray(0, k0), n);
    const m = new Float32Array(n); let top = 0; for (let i = 0; i < n; i++) { m[i] = x[i] + x[n + i] + x[2 * n + i]; top = Math.max(top, Math.abs(m[i])); past[(wrote + i) % past.length] = m[i]; } wrote += n;
    quiet = wish.on || talk || top > 2e-3 ? 0 : quiet + n;
    if (live) { const a = ctx.createBufferSource(), c = ctx.createBuffer(1, n, FS); c.copyToChannel(m, 0); a.buffer = c; let t = heardFrom + made / FS; if (t < ctx.currentTime + .005) { heardFrom += ctx.currentTime + .05 - t; t = heardFrom + made / FS; } a.connect(dry); a.connect(conv); a.start(t); }
    made += n;
  } catch (e) { if (mine === epoch && id && /has gone/.test(e.message)) id = 0; /* the program was started anew: another one takes over */ else if (mine === epoch && talk && !(state?.left > 0) && /^(no sound|nothing to say|too long|words to sing|a song needs|a phrase needs|note |no note)/.test(e.message)) { talk = false; note(e.message); } else if (mine === epoch) { broken = true; note(`The voice stopped: ${e.message || e}. Choose a voice again to go on.`); } } finally { busy = false; }
  clock(); ask(); // until there is enough ahead, however slow the picture is
}
const clock = () => { if (speed === 1 && ctx) now = clamp((ctx.currentTime - (ctx.outputLatency || 0) - heardFrom) * FS, 0, made); };
setInterval(() => { if (speed === 1) { clock(); ask(); } }, 15);
function restart() { epoch++; id = 0; made = now = wrote = 0; film = []; plan = []; text = null; talk = hush = false; wish.close = null; quiet = 0; broken = false; state = null; note(''); if (ctx) heardFrom = ctx.currentTime + .08; }

// ---- what is shown: in slow motion the moment itself; at full speed one swing of the folds, stretched, as doctors see it with a flashing light
let phase = 0, last = performance.now();
function picture() {
  if (!film.length) return null;
  const find = t => { let a = 0, b = film.length - 1; while (a < b) { const m = (a + b + 1) >> 1; if (film[m].at <= t) a = m; else b = m - 1; } return film[a]; };
  const f = find(now); if (speed < 1 || !(f.s.pitch > 0)) return f;
  const T = FS / f.s.pitch, k = film.indexOf(f), area = i => film[i].x.at(-3); let hi = 0, lo = 1e9; for (let i = Math.max(0, k - Math.ceil(T / 6) - 2); i <= k; i++) { hi = Math.max(hi, area(i)); lo = Math.min(lo, area(i)); }
  const mid = (hi + lo) / 2; let i = k - Math.ceil(T / 6); while (i > 1 && !(area(i) >= mid && area(i - 1) < mid)) i--; return i > 1 ? find(film[i].at + (phase % 1) * T) : f;
}
function frame(t) {
  requestAnimationFrame(frame); const dt = Math.min(.1, (t - last) / 1000); last = t; phase += dt * .7;
  if (speed === 1) clock(); else now = Math.min(made, now + dt * speed * FS);
  ask();
  const f = picture(); if (!body) return; if (!f) { body.draw(null); return; }
  const n = f.s.slices, x = f.x, at = x.length - 4 - 4 * n;
  body.draw({ now, speed, dt: dt * speed, press: x.subarray(0, at), edges: x.subarray(at, at + 4 * n), slices: n, len: f.s.folds, area: f.s.area, nose: f.s.nose, gap: f.s.gap * 1e-3, air: f.s.air, flow: speed < 1 ? x.at(-4) : f.s.push > 60 ? 150 * Math.min(1, f.s.push / 500) : f.s.push < -30 ? -500 : 0 });
  tags(); if (t - drawn > 60) { drawn = t; plots(f); }
}
let drawn = 0;
function tags() {
  const box = $('#tags'), L = body.show.labels ? body.labels() : []; while (box.children.length < L.length) box.append(document.createElement('span'));
  [...box.children].forEach((e, i) => { const p = L[i] && body.onPage(L[i][1]); e.hidden = !p; if (p) { if (e.textContent !== L[i][0]) e.textContent = L[i][0]; e.style.transform = `translate(${p[0] + 8}px, ${p[1] - 8}px)`; } });
}

// ---- plots
const paper = c => { const d = Math.min(devicePixelRatio || 1, 2), w = c.clientWidth, h = c.clientHeight; if (c.width !== Math.round(w * d) || c.height !== Math.round(h * d)) { c.width = Math.round(w * d); c.height = Math.round(h * d); } const g = c.getContext('2d'); g.setTransform(d, 0, 0, d, 0, 0); g.clearRect(0, 0, w, h); g.font = '11px "Segoe UI", system-ui, sans-serif'; return [g, w, h]; };
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) [re[i], re[j]] = [re[j], re[i]]; } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l; for (let k = 0; k < l / 2; k++) { const c = Math.cos(a * k), s = Math.sin(a * k); for (let i = k; i < n; i += l) { const j = i + l / 2, x = re[j] * c - im[j] * s, y = re[j] * s + im[j] * c; re[j] = re[i] - x; im[j] = im[i] - y; re[i] += x; im[i] += y; } } } }
function plots(f) {
  { const [g, w, h] = paper($('#flow')), from = now - .03 * FS, F = film.filter(p => p.at >= from && p.at <= now), X = p => (p.at - from) / (.03 * FS) * w; const top = Math.max(200, ...F.map(p => p.x.at(-4))), wide = Math.max(8, ...F.map(p => p.x.at(-3))); g.strokeStyle = '#2e3133'; g.beginPath(); g.moveTo(0, h - 14); g.lineTo(w, h - 14); g.stroke();
    for (const [k, m, c] of [[-3, wide, '#8a8f8f'], [-4, top, '#f08a3c']]) { g.strokeStyle = c; g.lineWidth = 1.6; g.beginPath(); F.forEach((p, i) => { const y = h - 14 - p.x.at(k) / m * (h - 32); i ? g.lineTo(X(p), y) : g.moveTo(X(p), y); }); g.stroke(); } g.fillStyle = '#a2a5a4'; g.fillText(`${Math.round(top)} ml/s, ${wide.toFixed(0)} mm²`, 6, 13); }
  { const [g, w, h] = paper($('#tone')), n = 4096, re = new Float64Array(n), im = new Float64Array(n), end = Math.min(wrote, Math.round(wrote - (made - now))); if (end > n) for (let i = 0; i < n; i++) re[i] = past[(end - n + i) % past.length] * (.5 - .5 * Math.cos(2 * Math.PI * i / n)); fft(re, im);
    const m = Math.round(8000 / FS * n), y = v => h - 14 - clamp((v + 8) / 78, 0, 1) * (h - 20); g.fillStyle = '#2e3133'; for (const k of [1, 2, 3, 4, 5, 6, 7]) g.fillRect(k / 8 * w, 0, 1, h - 14); g.fillStyle = '#a2a5a4'; for (const k of [1, 2, 4, 6]) g.fillText(k + ' kHz', k / 8 * w + 3, h - 3);
    g.strokeStyle = '#72cc9e'; g.lineWidth = 1.2; g.beginPath(); for (let i = 1; i < m; i++) { const v = 20 * Math.log10(Math.hypot(re[i], im[i]) * 4 / n / 2.83 / 2e-5 + 1e-9); i > 1 ? g.lineTo(i / m * w, y(v)) : g.moveTo(i / m * w, y(v)); } g.stroke(); }
  $('#said').textContent = f.s.saying ?? ''; const s = f.s, rows = [['Pitch', s.pitch > 0 && s.on ? `${s.pitch.toFixed(0)} Hz` : 'silent'], ['Pressure in the lungs', `${(s.push / 1000).toFixed(2)} kPa`], ['Air left in the lungs', `${s.air.toFixed(1)} l`], ['Length of the folds', `${(s.folds * 1e3).toFixed(1)} mm`], ['Glottis to lips', `${(s.length * 100).toFixed(1)} cm`]];
  $('#now tbody').innerHTML = rows.map(r => `<tr><td>${r[0]}</td><td>${r[1]}</td></tr>`).join(''); pad();
}
let at = null; // where on the map
const spots = () => { const w = voice.wanted; return LETTERS.map(l => ({ l, x: Math.log(w[l][1]), y: Math.log(w[l][0]) })); };
function map() { const S = spots(), x0 = Math.min(...S.map(s => s.x)), x1 = Math.max(...S.map(s => s.x)), y0 = Math.min(...S.map(s => s.y)), y1 = Math.max(...S.map(s => s.y)); return S.map(s => ({ l: s.l, x: .12 + .76 * (x1 - s.x) / (x1 - x0), y: .14 + .72 * (s.y - y0) / (y1 - y0) })); }
function pad() {
  if (!voice) return; const [g, w, h] = paper($('#pad')), S = map(), all = Object.values(wish.shape).reduce((a, b) => a + b, 0) || 1; let x = 0, y = 0;
  g.strokeStyle = '#2e3133'; g.lineWidth = 1; g.beginPath(); for (const l of ['I', 'E', 'A', 'O', 'U', 'I']) { const s = S.find(q => q.l === l); g.lineTo(s.x * w, s.y * h); } g.stroke();
  for (const s of S) { const k = (wish.shape[s.l] ?? 0) / all; x += k * s.x; y += k * s.y; g.fillStyle = k > .5 ? '#ecebe6' : '#a2a5a4'; g.font = '600 20px "Segoe UI", system-ui, sans-serif'; g.textAlign = 'center'; g.fillText(s.l, s.x * w, s.y * h + 7); } g.textAlign = 'left';
  g.strokeStyle = wish.on ? '#f08a3c' : '#6b7072'; g.lineWidth = 2.5; g.beginPath(); g.arc((at ? at[0] : x) * w, (at ? at[1] : y) * h, 17, 0, 7); g.stroke();
}
const between = (x, y) => { const S = map(), o = {}; for (const s of S) { const d = Math.hypot(s.x - x, (s.y - y) * .8); o[s.l] = 1 / (d * d + .0008) ** 1.4; } const top = Math.max(...Object.values(o)); for (const k in o) { o[k] /= top; if (o[k] < .03) delete o[k]; } return o; };

// ---- orders
const held = new Set(); let keep = false, base = null, after = 0;
function shown() { document.querySelectorAll('#vowels button').forEach(b => b.setAttribute('aria-pressed', String(wish.on && (wish.shape[b.textContent] ?? 0) > .5))); for (const k of KNOBS) k.show?.(); }
function speak(on, shape) { if (on) { sound(); quiet = 0; if (speed === 1 && !broken) note(''); } plan = []; if (talk) { talk = false; text = null; hush = true; } wish.close = null; clearTimeout(after); if (base) { Object.assign(wish, base); base = null; } if (shape) wish.shape = shape; wish.on = on; shown(); }
const mix = () => Object.fromEntries([...held].map(l => [l, 1]));
const down = l => { at = null; held.add(l); speak(true, mix()); }, up = l => { if (!held.delete(l)) return; if (held.size) speak(true, mix()); else if (!keep) speak(false); };
for (const l of LETTERS) { const b = document.createElement('button'); b.textContent = l; b.setAttribute('aria-pressed', 'false'); $('#vowels').append(b); b.onpointerdown = e => { b.setPointerCapture(e.pointerId); down(l); }; b.onpointerup = b.onpointercancel = () => up(l); b.onkeydown = e => { if (e.key === 'Enter' && !e.repeat) down(l); }; b.onkeyup = e => { if (e.key === 'Enter') up(l); }; b.onblur = () => up(l); }
// consonants: held = the mouth is shut or narrow, let go = it opens into the vowel
const CLOSES = ['M', 'N', 'L', 'R', 'V', 'Z', 'ZH', 'B', 'D', 'G', 'F', 'S', 'SH', 'X', 'H', 'P', 'T', 'K'], KEYS = Object.fromEntries(CLOSES.filter(c => c.length === 1).map(c => [c, c]));
const shut = c => { if (!voice?.consonants?.[c]) return; const go = wish.on; if (!go) speak(true); else clearTimeout(after); wish.close = c; closes(); }, open = c => { if (wish.close !== c) return; wish.close = null; closes(); clearTimeout(after); if (!keep && !held.size) after = setTimeout(() => speak(false), 260); };
const closes = () => document.querySelectorAll('#closes button').forEach(b => b.setAttribute('aria-pressed', String(b.textContent === wish.close)));
for (const c of CLOSES) { const b = document.createElement('button'); b.textContent = c; b.setAttribute('aria-pressed', 'false'); $('#closes').append(b); b.onpointerdown = e => { b.setPointerCapture(e.pointerId); shut(c); }; b.onpointerup = b.onpointercancel = () => open(c); b.onkeydown = e => { if (e.key === 'Enter' && !e.repeat) shut(c); }; b.onkeyup = e => { if (e.key === 'Enter') open(c); }; b.onblur = () => open(c); }
const say = (t, song) => { speak(false); held.clear(); keep = false; $('#keep').setAttribute('aria-pressed', 'false'); note(''); if (!song && !t.trim()) return; if (speed === 1) sound(); quiet = 0; hush = false; at = null; text = song ? { phrase: song, words: t } : { say: t }; talk = true; };
$('#hush').onclick = () => { held.clear(); keep = false; $('#keep').setAttribute('aria-pressed', 'false'); speak(false); };
// phrases and songs: the words can be changed and are kept in this browser, for every phrase its own
const OWN = { name: 'own', data: { title: 'Own words', say: 'MAMA PAPA LIMONADA' } }, kept = { get: n => { try { return localStorage.getItem('words:' + n); } catch { return null; } }, set: (n, t) => { try { if (t === null) localStorage.removeItem('words:' + n); else localStorage.setItem('words:' + n, t); } catch { /* not kept then */ } } };
const phrase = () => phrases[+$('#phrase').value] ?? OWN, written = p => p.data.notes ? (p.data.words === 'LA' ? '' : p.data.words ?? '') : p.data.say ?? '';
function pick() {
  const p = phrase(), sung = !!p.data.notes, t = $('#text'); t.value = kept.get(p.name) ?? written(p); t.rows = sung || p.data.hint ? 4 : 1; t.placeholder = p.data.hint ? p.data.hint : sung ? 'Paste the words of the song here, line by line; they are kept. Empty: la la la' : 'Latin or Russian letters';
  $('#play').textContent = sung ? 'Sing' : 'Say it'; $('#how').textContent = sung ? 'One line of text for every line of the melody. “Припев” or “Chorus” above the chorus; written once, it comes after every verse.' : 'Latin or Russian letters. SH, ZH, X as in “loch”; an accent (а́ or а\') marks the stress.';
}
$('#phrase').onchange = () => { if (talk) speak(false); pick(); };
$('#text').oninput = () => { const p = phrase(), t = $('#text').value; kept.set(p.name, t === written(p) || !t.trim() ? null : t); };
$('#phrases').onsubmit = e => { e.preventDefault(); const p = phrase(), t = $('#text').value; if (p.data.notes) say(t, p.data); else if (!(t.trim() || written(p))) note('There are no words yet: paste them into the field first.'); else say(t.trim() ? t : written(p)); };
$('#text').onkeydown = e => { if (e.key === 'Enter' && (e.ctrlKey || !phrase().data.notes && !phrase().data.hint && !e.shiftKey)) { e.preventDefault(); $('#phrases').requestSubmit(); } };
addEventListener('keydown', e => { if (e.ctrlKey || e.metaKey || e.altKey || e.target.matches('select, textarea')) return; const l = e.code.replace('Key', ''); if (KEYS[l]) { if (!e.repeat) shut(l); e.preventDefault(); } else if (LETTERS.includes(l)) { if (!e.repeat) down(l); e.preventDefault(); } else if ((e.key === 'ArrowUp' || e.key === 'ArrowDown') && !e.target.matches('input, canvas')) { wish.pitch = clamp(wish.pitch * 2 ** ((e.key === 'ArrowUp' ? 1 : -1) / 12), ...KNOBS[0].range()); shown(); e.preventDefault(); } });
addEventListener('keyup', e => { const l = e.code.replace('Key', ''); if (KEYS[l]) open(l); else up(l); }); addEventListener('blur', () => { for (const l of [...held]) up(l); });
$('#keep').onclick = e => { keep = !keep; e.currentTarget.setAttribute('aria-pressed', String(keep)); speak(keep); };
{ const c = $('#pad'), go = e => { const r = c.getBoundingClientRect(); at = [clamp((e.clientX - r.left) / r.width, .03, .97), clamp((e.clientY - r.top) / r.height, .05, .95)]; speak(true, between(...at)); }; c.onpointerdown = e => { c.setPointerCapture(e.pointerId); go(e); }; c.onpointermove = e => { if (c.hasPointerCapture(e.pointerId)) go(e); }; c.onpointerup = c.onpointercancel = () => { if (!keep) speak(false); }; }

const KNOBS = [
  { k: 'pitch', t: 'Pitch', range: () => voice ? [voice.pitch * .7, voice.pitch * 2.1] : [80, 230], step: 1, f: v => `${v.toFixed(0)} Hz` },
  { k: 'push', t: 'Breath: soft to loud', range: () => [.65 * (voice?.push ?? 600), 2.2 * (voice?.push ?? 600)], step: 5, f: v => `${(v / 1000).toFixed(2)} kPa` },
  { k: 'gap', t: 'Folds: pressed to breathy', range: () => [-.08, .6], step: .01, f: v => v > .02 ? `${(2 * v).toFixed(2)} mm apart at the back` : v < 0 ? 'pressed' : 'just touching' },
  { k: 'body', t: 'Muscle in the folds: thin to full', range: () => [.05, .6], step: .01, f: v => `${(v * 100).toFixed(0)} %` },
  { k: 'nose', t: 'Soft palate: way to the nose', range: () => [0, 1], step: .01, f: v => v ? `${(v * 100).toFixed(0)} % open` : 'shut' },
  { k: 'vibrato', t: 'Vibrato', range: () => [0, .05], step: .001, f: v => v ? `${(v * 100).toFixed(1)} %` : 'none' },
  { k: 'unrest', t: 'Unrest of the muscles', range: () => [0, 4], step: .1, f: v => v === 1 ? 'natural' : `${v.toFixed(1)} x` },
];
for (const k of KNOBS) { const l = document.createElement('label'); l.className = 's'; l.innerHTML = `<span>${k.t}</span><output></output><input type="range">`; $('#knobs').append(l); const i = l.querySelector('input'), o = l.querySelector('output'); k.show = () => { [i.min, i.max] = k.range(); i.step = k.step; i.value = wish[k.k]; o.textContent = k.f(wish[k.k]); }; i.oninput = () => { wish[k.k] = +i.value; if (base && k.k in base) base[k.k] = +i.value; o.textContent = k.f(wish[k.k]); }; }

// a written phrase as orders over time
document.querySelectorAll('[data-say]').forEach(b => b.onclick = () => {
  speak(false); const p = wish.pitch, before = { pitch: p, vibrato: wish.vibrato }; keep = false; $('#keep').setAttribute('aria-pressed', 'false'); sound(); at = null; base = before; quiet = 0; let t = made + .1 * FS; const add = (dt, o) => { plan.push([t, o]); t += dt * FS; }, one = l => ({ [l]: 1 }), what = b.dataset.say, lo = voice.pitch;
  if (what === 'siren') { add(.1, { shape: one('A') }); for (let i = 0; i <= 60; i++) add(.055, { on: true, pitch: lo * 2 ** (.95 * Math.sin(Math.PI * i / 60) ** 1.2) }); }
  else if (what === 'tune') { add(.1, { shape: one('A') }); [[0, .4, 'A'], [2, .4, 'A'], [4, .4, 'O'], [5, .4, 'O'], [7, .75, 'E'], [9, .4, 'A'], [7, .4, 'E'], [4, .75, 'O'], [5, .4, 'U'], [2, .4, 'I'], [0, 1.1, 'A']].forEach(([s, d, l]) => add(d, { on: true, shape: one(l), pitch: lo * 2 ** (s / 12), vibrato: d > .7 ? .02 : .008 })); }
  else for (const w of what.split(' ')) { add(.12, { shape: one(w[0]) }); [...w].forEach((l, i) => { add(.3, { on: true, shape: one(l), pitch: p * 1.04 }); add(w.length > 1 ? .4 : .32, { pitch: p }); if (i === w.length - 1) add(.18, { pitch: p * .92 }); }); add(.38, { on: false }); }
  add(0, { on: false }); add(.2, {}); plan.push([t, before]);
});
$('#save').onclick = () => {
  const n = Math.min(wrote, past.length); let a = 0; const x = new Float32Array(n); for (let i = 0; i < n; i++) { x[i] = past[(wrote - n + i) % past.length]; a = Math.max(a, Math.abs(x[i])); } if (!a) { note('Nothing said yet.'); return; }
  let i0 = 0, i1 = n; while (Math.abs(x[i0]) < a * .003) i0++; while (Math.abs(x[i1 - 1]) < a * .003) i1--; i0 = Math.max(0, i0 - 2400); i1 = Math.min(n, i1 + 4800); const m = i1 - i0, b = new DataView(new ArrayBuffer(44 + 2 * m)), s = (o, t) => [...t].forEach((c, i) => b.setUint8(o + i, c.charCodeAt(0)));
  s(0, 'RIFF'); b.setUint32(4, 36 + 2 * m, true); s(8, 'WAVEfmt '); b.setUint32(16, 16, true); b.setUint16(20, 1, true); b.setUint16(22, 1, true); b.setUint32(24, FS, true); b.setUint32(28, 2 * FS, true); b.setUint16(32, 2, true); b.setUint16(34, 16, true); s(36, 'data'); b.setUint32(40, 2 * m, true); for (let i = 0; i < m; i++) b.setInt16(44 + 2 * i, x[i0 + i] / a * 29000, true);
  const l = document.createElement('a'); l.href = URL.createObjectURL(new Blob([b], { type: 'audio/wav' })); l.download = 'voice.wav'; l.click(); setTimeout(() => URL.revokeObjectURL(l.href), 5e3);
};

// ---- views, speed, choice
const press = (g, b) => g.querySelectorAll('button').forEach(x => x.setAttribute('aria-pressed', String(x === b)));
document.querySelectorAll('#looks button').forEach(b => b.onclick = () => { body?.look(b.dataset.v); press($('#looks'), b); });
document.querySelectorAll('[data-s]').forEach(i => i.onchange = () => { if (body) body.show[i.dataset.s] = i.checked; });
for (const [t, v] of [['Real time', 1], ['1/20', 1 / 20], ['1/100', 1 / 100], ['1/500', 1 / 500], ['1/2000', 1 / 2000]]) { const b = document.createElement('button'); b.textContent = t; b.setAttribute('aria-pressed', String(v === 1)); $('#speeds').append(b); b.onclick = () => { press($('#speeds'), b); speed = v; if (v === 1) { now = made; if (ctx) heardFrom = ctx.currentTime + .08 - made / FS; note(''); } else note('Slow motion is silent. Hold a vowel, use “Keep sounding” or let it say a word to see it at work.'); }; }
$('#vol').oninput = volume; $('#room').onchange = () => { sound(); room(); };
let rooms = [], phrases = [];
function choose(i) { voice = voices[i].data; restart(); Object.assign(wish, { on: false, pitch: voice.pitch, push: voice.push, gap: voice.gap ?? 0, body: voice.body ?? .25 }); keep = false; $('#keep').setAttribute('aria-pressed', 'false'); body?.setup(voice); shown(); first(); }
// one still picture before anybody speaks
async function first() { const mine = epoch; try { const b = await link.voice({ voice, over: 2, wish: { shape: { A: 1 }, on: false }, n: 4800, film: 4800 }), h = new DataView(b).getUint32(0, true), s = JSON.parse(new TextDecoder().decode(new Uint8Array(b, 4, h))), x = new Float32Array(b, Math.ceil((4 + h) / 4) * 4); if (mine === epoch && !film.length) film.push({ at: 0, s, x: x.subarray(3 * 4800) }); } catch (e) { note(String(e.message || e)); } }
(async () => {
  try {
    [voices, rooms, phrases] = await Promise.all([link.voices(), link.environments(), link.phrases()]); phrases.push(OWN);
    $('#phrase').innerHTML = phrases.map((p, i) => `<option value="${i}">${p.data.title ?? p.name}</option>`).join(''); pick();
    $('#who').innerHTML = voices.map((v, i) => `<option value="${i}">${v.data.title ?? v.name}</option>`).join(''); $('#who').onchange = e => choose(+e.target.value);
    $('#room').innerHTML = '<option value="0">None: the mouth alone</option>' + rooms.map((r, i) => `<option value="${i + 1}">${r.data.title ?? r.name}</option>`).join('');
    choose(0); const b = $('#looks button'); press($('#looks'), b); body?.look('head'); requestAnimationFrame(frame);
  } catch (e) { console.error(e); note('No connection to the simulator.'); }
})();
if (location.hash === '#test') window.test = { get state() { return state; }, get film() { return film; }, get made() { return made; }, get now() { return now; }, wish, body, speak, say, get talk() { return talk; } };
