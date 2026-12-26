// Dials, tables, plots and the editable engine data.
const $ = id => document.getElementById(id), P0 = 101325;
const el = (t, c, ...k) => { const e = document.createElement(t); if (c) e.className = c; e.append(...k); return e; };
const fit = c => { const d = Math.min(devicePixelRatio || 1, 2), w = c.clientWidth, h = c.clientHeight; if (c.width !== Math.round(w * d) || c.height !== Math.round(h * d)) { c.width = Math.round(w * d); c.height = Math.round(h * d); } const x = c.getContext('2d'); x.setTransform(d, 0, 0, d, 0, 0); x.clearRect(0, 0, w, h); return [x, w, h]; };
const INK = '#ecebe6', SOFT = '#a2a5a4', HOT = '#f08a3c', FONT = '"Segoe UI", system-ui, sans-serif';

function dial(x, cx, cy, r, lo, hi, step, small, v, red, name, text) {
  const A = q => (.75 + 1.5 * (Math.max(lo, Math.min(hi, q)) - lo) / (hi - lo)) * Math.PI, ray = (a, r0, r1) => { x.beginPath(); x.moveTo(cx + Math.cos(a) * r0, cy + Math.sin(a) * r0); x.lineTo(cx + Math.cos(a) * r1, cy + Math.sin(a) * r1); x.stroke(); };
  x.lineCap = 'butt'; x.strokeStyle = '#33383b'; x.lineWidth = r * .05; x.beginPath(); x.arc(cx, cy, r * .97, A(lo), A(hi)); x.stroke();
  if (red < hi) { x.strokeStyle = '#d8452e'; x.beginPath(); x.arc(cx, cy, r * .97, A(red), A(hi)); x.stroke(); }
  for (let q = lo, i = 0; q <= hi + 1e-9; q += step / small, i++) { const big = i % small === 0; x.strokeStyle = q >= red ? '#ff7d66' : INK; x.lineWidth = big ? 2 : 1; ray(A(q), r * (big ? .82 : .88), r * .94); if (big) { x.fillStyle = q >= red ? '#ff7d66' : INK; x.font = `${Math.round(r * .15)}px ${FONT}`; x.textAlign = 'center'; x.textBaseline = 'middle'; x.fillText(+(name === 'rpm x 1000' ? q / 1000 : q).toFixed(1), cx + Math.cos(A(q)) * r * .67, cy + Math.sin(A(q)) * r * .67); } }
  x.fillStyle = SOFT; x.font = `12px ${FONT}`; x.fillText(name, cx, cy + (r < 80 ? r * .98 : r * .40)); x.fillStyle = INK; x.font = `600 ${Math.round(r * .22)}px ${FONT}`; x.fillText(text, cx, cy + r * (r < 80 ? .58 : .66));
  x.strokeStyle = HOT; x.lineWidth = Math.max(2.5, r * .03); x.lineCap = 'round'; ray(A(v), -r * .14, r * .84); x.fillStyle = '#3b4043'; x.beginPath(); x.arc(cx, cy, r * .09, 0, 7); x.fill();
}
let shown = 0, boost = 0;
export function dials(s, limiter, dt) {
  const [x, w] = fit($('dials')), k = Math.min(1, dt * 14); shown += (s.rpm - shown) * k; boost += ((s.map - P0) / 1e5 - boost) * k;
  dial(x, w * .37, 142, Math.min(132, w * .36), 0, 8000, 1000, 5, shown, limiter, 'rpm x 1000', Math.round(shown / 10) * 10);
  dial(x, w * .855, 62, Math.min(54, w * .14), -1, 1.5, .5, 5, boost, 9, 'boost, bar', boost.toFixed(2));
  dial(x, w * .855, 196, Math.min(54, w * .14), 0, 200, 50, 5, s.speed * 3.6, 999, 'km/h', Math.round(s.speed * 3.6));
}

const deg = k => k - 273.15, bar = p => (p / 1e5).toFixed(2) + ' bar', C = t => Math.round(deg(t)) + ' °C';
const NOW = [
  ['Power, torque', s => `${Math.round(s.torque_mean * s.rpm * Math.PI / 30 / 1000)} kW, ${Math.round(s.torque_mean)} Nm`], ['Load on the crank', s => Math.round(s.load) + ' Nm'], ['Crank angle', s => Math.round(s.theta * 180 / Math.PI) + '° of 720°'],
  ['Throttle plate', s => Math.round(s.throttle * 100) + ' %'], ['Manifold', s => `${bar(s.map)}, ${C(s.plenum_t)}`], ['Before the blower', s => `${bar(s.upper_p)}, ${C(s.upper_t)}`], ['Blower takes', s => Math.abs(Math.round(s.blower_torque)) + ' Nm'],
  ['Air in, gas out', s => `${Math.round(s.intake_flow * -1000)}, ${Math.round(s.exhaust_flow * 1000)} l/s`], ['Idle air screw', s => s.idle_trim.toFixed(2) + ' x'], ['Fuel film on the walls', s => (s.film * 1e6).toFixed(0) + ' mg'],
  ['Hottest exhaust pipe', s => C(s.pipe_wall)], ['Burnt in the exhaust', s => (s.afterfire * 1000).toFixed(2) + ' g'], ['Missed ignitions', s => Math.round(s.misfires)], ['Starter, limiter', s => `${s.starter > .1 ? 'turning' : 'off'}, ${s.cut ? 'cutting' : 'off'}`],
  ['Engine rocks', s => `${(s.engine_roll * 180 / Math.PI).toFixed(3)}°, ${(s.engine_heave * 1000).toFixed(2)} mm`], ['Exhaust pipe shakes', s => (s.pipe_shift * 1e6).toFixed(0) + ' µm'], ['Loose shield', s => `${(Math.max(0, s.shield_gap) * 1e6).toFixed(0)} µm off, ${Math.round(s.knocks)} knocks`],
  ['Computing time', s => Math.round(s.cost * 100) + ' % of real time' + (s.cost > .95 ? ': too slow, try Light' : '')],
];
let cells = null, rows = null, old = null;
export function tables(f, n) {
  if (!cells) { cells = NOW.map(([l]) => { const v = el('td'); $('now').tBodies[0].append(el('tr', '', el('td', '', l), v)); return v; }); }
  NOW.forEach(([, g], i) => { const t = String(g(f.s)); if (cells[i].textContent !== t) cells[i].textContent = t; });
  if (!rows || rows.length !== n) { const b = $('cyls').tBodies[0]; b.replaceChildren(); rows = Array.from({ length: n }, (_, i) => { const r = el('tr', '', el('td', '', String(i + 1))), c = [0, 1, 2, 3, 4].map(() => el('td')); r.append(...c); b.append(r); return c; }); }
  rows.forEach((r, i) => { const y = k => f.cyl(i, k), v = [(y('p') / 1e5).toFixed(1), Math.round(deg(y('t'))), y('burnt') > 0 ? Math.round(y('burnt') * 100) + ' %' : '–', `${(Math.max(0, y('lift_in')) * 1000).toFixed(1)} / ${(Math.max(0, y('lift_ex')) * 1000).toFixed(1)}`, Math.round(y('misfires'))]; v.forEach((t, k) => r[k].textContent = t); });
}

// pressure of every cylinder over its own cycle, drawn as it comes in
let trace = [];
export function forget() { trace = []; }
export function cycle(f, n) { const o = []; for (let i = 0; i < n; i++) o.push([f.cyl(i, 'phi'), f.cyl(i, 'p')]); trace.push(o); if (trace.length > 420) trace.shift(); }
export function plots(n, wave, slow) {
  { const [x, w, h] = fit($('pv')), top = Math.max(20e5, ...trace.flat().map(q => q[1])) * 1.05, X = a => ((a / Math.PI * 180 + 360) % 720) / 720 * w, Y = p => h - 16 - p / top * (h - 24); x.font = `11px ${FONT}`; x.fillStyle = SOFT; x.strokeStyle = '#2e3133'; x.textAlign = 'center';
    [['intake', 90], ['compression', 270], ['power', 450], ['exhaust', 630]].forEach(([t, a], i) => { x.fillText(t, a / 720 * w, h - 4); if (i) { x.beginPath(); x.moveTo(i * w / 4, 0); x.lineTo(i * w / 4, h - 16); x.stroke(); } });
    trace.forEach((o, k) => { x.globalAlpha = .12 + .5 * (k / trace.length) ** 2; x.fillStyle = HOT; o.forEach(([a, p]) => x.fillRect(X(a) - 1, Y(p) - 1, 2, 2)); }); x.globalAlpha = 1;
    (trace.at(-1) ?? []).forEach(([a, p], i) => { x.fillStyle = INK; x.beginPath(); x.arc(X(a), Y(p), 3, 0, 7); x.fill(); x.fillText(i + 1, X(a), Math.max(10, Y(p) - 6)); });
    $('pvtext').textContent = `Pressure in every cylinder over its cycle, up to ${Math.round(top / 1e5)} bar. White dots: now.`; }
  { const [x, w, h] = fit($('wave')); x.strokeStyle = '#2e3133'; x.beginPath(); x.moveTo(0, h / 2); x.lineTo(w, h / 2); x.stroke(); if (wave) { x.strokeStyle = INK; x.lineWidth = 1.2; x.beginPath(); for (let i = 0; i < 1920; i += 2) x.lineTo(i / 1920 * w, h / 2 - Math.max(-1, Math.min(1, wave[i])) * h * .48); x.stroke(); } }
}

// ---- engine data: key -> name, unit, factor from the file to the page
const N = {
  bore: ['Bore', 'mm', 1000], stroke: ['Stroke', 'mm', 1000], rod: ['Connecting rod', 'mm', 1000], compression: ['Compression', ': 1'], piston_mass: ['Piston with pin', 'kg'], cylinders: ['Cylinders', ''], firing_order: ['Firing order', ''],
  inertia: ['Flywheel and crank', 'kg m²'], fmep: ['Friction: fixed, per 1000 rpm, squared', 'bar'], idle_rpm: ['Idle speed', 'rpm'], idle_trim: ['Idle air at the start', 'x'], limiter_rpm: ['Rev limiter', 'rpm'], afr: ['Air to fuel', ': 1'], tolerance: ['Differences between cylinders', '%', 100],
  in_open: ['Intake opens', '°'], in_close: ['Intake closes', '°'], in_lift: ['Intake lift', 'mm', 1000], ex_open: ['Exhaust opens', '°'], ex_close: ['Exhaust closes', '°'], ex_lift: ['Exhaust lift', 'mm', 1000], lash: ['Valve clearance', 'mm', 1000], shape: ['Fullness of the cam', ''],
  in_d: ['Intake valve', 'mm', 1000], in_port: ['Intake port', 'mm', 1000], ex_d: ['Exhaust valve', 'mm', 1000], ex_port: ['Exhaust port', 'mm', 1000], cd: ['Flow factor', ''],
  advance: ['Advance: idle °, full °, from rpm, vacuum °', ''], burn_deg: ['Burn duration', '°'], variation: ['Variation between cycles', 'x'], thin_misfire: ['Misfires with thin charge', ''],
  mouth_len: ['Mouth, length', 'mm', 1000], mouth_d: ['Mouth, width', 'mm', 1000], throat_d: ['Throttle, width', 'mm', 1000], throttle_cd: ['Throttle flow factor', ''], idle_area: ['Idle air opening', 'mm²', 1e6], upper_volume: ['Volume before the blower', 'l', 1000], plenum_volume: ['Manifold volume', 'l', 1000], runner_len: ['Runners, length', 'mm', 1000], runner_d: ['Runners, width', 'mm', 1000],
  ratio: ['Speed against the crank', 'x'], pockets: ['Pockets per turn', ''], litres_per_rev: ['Air per turn', 'l'], port_area: ['Port opening', 'cm²', 1e4], leak_area: ['Leak past the rotors', 'mm²', 1e6], gear_teeth: ['Gear teeth', ''], belt_teeth: ['Belt teeth', ''],
  friction: ['Wall friction', ''], wall_loss: ['Sound lost at the wall', 'x'], flame_speed: ['Flame speed', 'm/s'], mix_time: ['Burning time', 'ms', 1000], hot_spots: ['Glowing spots', '1/s'], self_ignition: ['Ignites by itself', '%', 100], afterfire: ['After-fire, 1 = on', ''],
  len: ['Length', 'mm', 1000], d: ['Width along the pipe', 'mm', 1000], wall: ['Wall at the start', 'K'], liner: ['Silencer: from, to, width m, resistance', ''],
  torque: ['Torque', 'Nm'], free_rpm: ['Speed without load', 'rpm'], seed: ['Pattern of modes', ''], piston_clearance: ['Piston clearance', 'µm', 1e6],
  on: ['Bodywork, 1 = on', ''], engine_mass: ['Engine', 'kg'], engine_roll_inertia: ['Engine against rolling', 'kg m²'], mount_stiffness: ['Mount stiffness', 'kN/m', .001], panel_share: ['Force that reaches the sheet metal', '%', 100], pipe_mass: ['Exhaust pipe', 'kg'], pipe_hz: ['Pipe on its brackets', 'Hz'], loose_preload: ['Spring on the loose shield', 'm/s²'], hood_gap: ['Gap around the hood', 'm²'], window_area: ['Open window, each side', 'm²'],
  throttle: ['Throttle hiss', '%', 100], valve_jet: ['Hiss at the valves', '%', 100], pipe: ['Turbulence in the pipes', '%', 100], exit_jet: ['Jet noise at the mouth', 'x 1e-4', 1e4], mass: ['Mass', 'kg'], wheel_radius: ['Wheel radius', 'mm', 1000], drag: ['Air drag', 'kg/m'], roll: ['Rolling resistance', '%', 100], clutch: ['Clutch holds', 'Nm'], pos: ['Place: right, up, back', 'm'], axis: ['Points to', ''], radius: ['Radius', 'mm', 1000], gain: ['Strength', 'x'], bay: ['Under the hood, 1 = yes', ''],
};
const PARTS = { '': 'Engine', cam: 'Camshaft', valve: 'Valves', spark: 'Ignition and burning', intake: 'Intake', 'intake.blower': 'Blower', exhaust: 'Exhaust gas', 'exhaust.nodes': 'Joints of the exhaust', 'exhaust.pipes': 'Exhaust pipes', starter: 'Starter', mech: 'Metal parts', body: 'Mounts and bodywork', cabin: 'Cabin', noise: 'Turbulence and hiss', car: 'Car', place: 'Where the sources sit' };
export const get = (o, p) => p.split('.').reduce((v, k) => v?.[k], o);
export const put = (o, p, v) => { const k = p.split('.'), l = k.pop(); k.reduce((x, y) => x[y], o)[l] = v; };
const text = (v, f) => String(+(v * f).toPrecision(5));
// `file`: as loaded, `changed`: path -> value, `apply(path, value)`
export function data(file, changed, apply) {
  const was = [...$('data').querySelectorAll('details')].filter(d => d.open).map(d => d.dataset.p), box = $('data'); box.replaceChildren();
  const field = (p, v0, f, many, name) => { const i = el('input', many ? 'many' : ''), now = () => p in changed ? changed[p] : v0; i.type = 'number'; i.step = 'any'; i.ariaLabel = name; const show = () => { i.value = text(now(), f); i.classList.toggle('changed', p in changed); }; show(); i.onchange = () => { const v = i.valueAsNumber / f; if (!Number.isFinite(v)) return show(); apply(p, text(v, f) === text(v0, f) ? undefined : v); show(); }; return i; };
  const line = (into, p, k, v, title) => {
    const [name, unit = '', f = 1] = N[k] ?? [title ?? k], vals = []; const walk = (x, q) => Array.isArray(x) ? x.forEach((y, i) => walk(y, q + '.' + i)) : vals.push([q, x]); walk(v, p);
    if (vals.some(q => typeof q[1] !== 'number')) return; const u = el('i', '', unit ? ' ' + unit : ''); into.append(el('div', 'row', el('span', '', title ?? name, u), el('div', '', ...vals.map(([q, x], i) => field(q, x, f, vals.length > 1, `${title ?? name}${vals.length > 1 ? ' ' + (i + 1) : ''}`)))));
  };
  const part = (p, o) => {
    const into = el('div'), d = el('details', '', el('summary', '', PARTS[p] ?? p), into); d.dataset.p = p; d.open = was.includes(p) || (!was.length && p === ''); const deeper = [];
    if (Array.isArray(o)) o.forEach((q, i) => { into.append(el('div', 'soft', `${q.from.replace('cyl:', 'cylinder ')} → ${q.to.replace('open:', 'outside: ')}`)); for (const k of ['len', 'd', 'wall', 'liner']) if (k in q) line(into, `${p}.${i}.${k}`, k, q[k]); });
    else for (const [k, v] of Object.entries(o)) {
      const q = p ? p + '.' + k : k; if (['title', 'view', 'listener', 'note', 'grid'].includes(k)) continue;
      if (p === 'exhaust.nodes') { into.append(el('div', 'row', el('span', '', k, el('i', '', ' l')), el('div', '', field(q, v, 1000, false, k)))); continue; }
      if (p === 'place') { into.append(el('div', 'soft', k)); for (const [m, x] of Object.entries(v)) line(into, `${q}.${m}`, m, x); continue; }
      if (typeof v === 'number' || (Array.isArray(v) && typeof v[0] !== 'object')) line(into, q, k, v); else if (v && typeof v === 'object') deeper.push([q, v]);
    }
    if (into.children.length) box.append(d); deeper.forEach(x => part(...x));
  };
  part('', file); $('reset').disabled = !Object.keys(changed).length;
}
