// Environments: any place from environments/*.json with a sound in it. The simulator answers with the finished sound and with
// every arrival; the picture is drawn from the same mirror images, bushes and vibrations.
import { V, M, program, mesh, box, pulled, ball, orbit } from './gl.js';
import { link, inBrowser } from './link.js';

const $ = id => document.getElementById(id), C = 343, RATE = 48000, IMG = 48, SMALL = 48, LONG = 3000;
const SOURCES = [['pulse', 'Short pulse, like a clap'], ['rifle', 'Rifle bullet flying past'], ['pistol', '9 mm bullet, barely faster than sound'], ['revolver', '.38 bullet, slower than sound'], ['drum', 'Steel drum falls'], ['pot', 'Clay pot falls'], ['grenade', 'Grenade falls']];
const SPEEDS = [[.0002, '1/5000'], [.001, '1/1000'], [1 / 300, '1/300'], [.01, '1/100'], [1 / 30, '1/30'], [1, 'real']], SIDES = ['Left', 'Right', 'Ground', 'Ceiling', 'Front', 'Back'];
const TINT = ['#ecebe6', '#f0a04c', '#d9583f', '#6fb7e6'], tint = n => n === 0 ? 0 : n === 9 ? 3 : n === 1 ? 1 : 2, RGB = TINT.map(c => [1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16) / 255));
let envs = [], guns = [], gun = null, env, source = 'pulse', knob = {}, ear = [0, 0, 0], from = [0, 0, 0], got = null, t = 0, speed = 1 / 30, run = true, show = { ground: true, walls: true, upright: false, rays: true };
const isBullet = () => ['rifle', 'pistol', 'revolver'].includes(source), isThing = () => ['drum', 'pot', 'grenade'].includes(source), isGun = () => source.startsWith('gun:');
const note = x => { $('note').textContent = x ?? ''; }, clamp = (x, a, b) => Math.max(a, Math.min(b, x));
const press = (id, v) => $(id).querySelectorAll('button').forEach(b => b.setAttribute('aria-pressed', b.dataset.v === String(v)));

// ---- the picture
const canvas = $('view'), gl = canvas.getContext('webgl2', { antialias: true, alpha: false }); if (!gl) note('This browser has no WebGL 2.');
const eye = { yaw: -.7, tilt: .5, far: 14, to: [0, .8, 0] }; let goal = null, pv;
orbit(canvas, eye, [.4, 120], () => { goal = null; });
const LIGHT = 'vec3 lit(vec3 c, vec3 n, vec3 to) { return c * (.42 + .40 * max(dot(n, normalize(vec3(-.4,.9,.5))), 0.) + .20 * max(dot(n, to), 0.)); }';
const solid = program(gl, 'layout(location=0) in vec3 p; layout(location=1) in vec3 n; uniform mat4 pv, m; out vec3 w, nn; void main() { vec4 q = m * vec4(p, 1.); w = q.xyz; nn = mat3(m) * (n / vec3(dot(m[0].xyz,m[0].xyz), dot(m[1].xyz,m[1].xyz), dot(m[2].xyz,m[2].xyz))); gl_Position = pv * q; }',
  LIGHT + 'in vec3 w, nn; uniform vec3 eye; uniform vec4 color; uniform float rim; out vec4 o; void main() { vec3 to = normalize(eye - w), n = normalize(nn); if (dot(n, to) < 0.) n = -n; float e = pow(1. - abs(dot(n, to)), 2.); o = vec4(lit(color.rgb, n, to), min(1., color.a + rim * e)); }');
const line = program(gl, 'layout(location=0) in vec3 p; layout(location=1) in vec4 c; uniform mat4 pv; out vec4 k; void main() { gl_Position = pv * vec4(p, 1.); k = c; }', 'in vec4 k; out vec4 o; void main() { o = k; }');
// sound on any flat face: every mirror image, and every small thing once the sound has reached it
const field = program(gl, 'layout(location=0) in vec2 p; uniform mat4 pv; uniform vec3 mid, ax, ay; out vec3 w; out vec2 at; void main() { w = mid + ax * p.x + ay * p.y; at = p; gl_Position = pv * vec4(w, 1.); }', `
in vec3 w; in vec2 at; uniform vec3 base, ear; uniform vec4 img[${IMG}], small[${SMALL}]; uniform float way[${IMG}], aimed; uniform float hit[${SMALL}]; uniform int images, smalls, kind; uniform float t, v, lag, full, fine, wide, solidity, fade; uniform sampler2D wave; out vec4 o;
float own(float s, float r) { if (s < 0.) return 0.; float d = max(length(vec2(dFdx(r), dFdy(r))) / ${C}., 1e-5), x = s * 12000.; if (x > ${LONG - 2}.) return 0.; int row = d > 1.2e-3 ? 2 : d > 3e-4 ? 1 : 0, i = int(x); return mix(texelFetch(wave, ivec2(i, row), 0).r, texelFetch(wave, ivec2(i + 1, row), 0).r, fract(x)); }
float aim(float c) { return aimed < .5 ? 1. : (.78 * c + sqrt(1. - .6084 * (1. - c * c))) / .626; }
float shock(float s) { return s < 0. || s > wide ? 0. : (1. - 2. * s / wide) * smoothstep(0., .08, s / wide) * smoothstep(0., .08, 1. - s / wide); }
vec3 two(float x) { float a = abs(x); vec3 c = x > 0. ? mix(vec3(.93,.36,.16), vec3(1.,.84,.50), smoothstep(.5,1.,a)) : mix(vec3(.16,.47,.86), vec3(.66,.92,1.), smoothstep(.5,1.,a)); return c; }
void main() {
  float p = 0.;
  if (kind == 0) for (int i = 0; i < images; i++) { float r = max(distance(w, img[i].xyz), .1); p += img[i].w / r * aim((w.z - img[i].z) / r * way[i]) * own(t - r / ${C}., r); }
  else if (kind == 1) for (int i = 0; i < images; i++) { float b = max(distance(w.xy, img[i].xy), .1); p += img[i].w * pow(b, -.75) * shock(t - (w.z - ear.z) / v - b * lag); }
  else { float r = max(distance(w, vec3(img[0].xy, ear.z + v * t)), .15); p = .5 / r * (.6 + .4 * sin(r * 20. - t * 4000.)); }
  for (int i = 0; i < smalls; i++) { float r = max(distance(w, small[i].xyz), .25), s = t - hit[i] - r / ${C}.; if (s > 0.) p += 5. * small[i].w / r * (kind == 0 ? own(s, r) : shock(s)); }
  float x = p / full, a = min(1., log(1. + 40. * abs(x)) / log(41.)), edge = fade > 0. ? 1. - smoothstep(.55, 1., length(at)) : 1.;
  vec2 g = abs(fract(vec2(dot(w, vec3(1., 0., 0.)), abs(w.y - ear.y) < 0. ? 0. : w.z) - .5) - .5) / fwidth(vec2(w.x, w.z)); float net = fade > 0. ? .05 * (1. - min(min(g.x, g.y), 1.)) * step(fwidth(w.x) + fwidth(w.z), .3) : 0.;
  vec3 c = mix(base + net, two(sign(x) * a), smoothstep(.02, .6, a)); o = vec4(c, edge * max(solidity, smoothstep(.05, .7, a) * .92)); }`);
const S = (s, p = [3, 3]) => mesh(gl, s[0], p, s[1]), cube = S(box()), can = S(pulled(28, () => 1)), orb = S(ball(12)), flat = mesh(gl, [-1, -1, 1, -1, 1, 1, -1, 1], [2], [0, 1, 2, 0, 2, 3]), rays = mesh(gl, new Float32Array(7 * 4096), [3, 4]);
const cone = (() => { const d = [], ix = []; for (let i = 0; i <= 64; i++) { const a = i / 32 * Math.PI, c = Math.cos(a), s = Math.sin(a); d.push(0, 0, 0, c, s, .7, c, s, -1, c, s, .7); if (i < 64) ix.push(2 * i, 2 * i + 1, 2 * i + 3); } return S([d, ix]); })();
const wave = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, wave); gl.texStorage2D(gl.TEXTURE_2D, 1, gl.R32F, LONG, 3); for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.NEAREST);

const thing = { mesh: null };
function shape(g) {   // the thing that fell, its walls moving in the slow vibrations, much enlarged
  thing.mesh?.free(); thing.mesh = null; const b = g?.blow; if (!b) return; const n = b.rings.length, seg = 56, ix = [];
  for (let i = 0; i < seg; i++) for (let j = 0; j < n - 1; j++) { const k = i * n + j, l = ((i + 1) % seg) * n + j; ix.push(k, k + 1, l, l, k + 1, l + 1); }
  thing.data = new Float32Array(seg * n * 6); thing.mesh = mesh(gl, thing.data, [3, 3], ix); thing.seg = seg;
  thing.r = Math.max(...b.rings.map(r => r[0])); thing.nrm = b.rings.map((_, j) => { const p = b.rings[Math.max(0, j - 1)], q = b.rings[Math.min(n - 1, j + 1)], d = [q[0] - p[0], q[1] - p[1]], l = Math.hypot(...d) || 1; return [d[1] / l, -d[0] / l]; });
  const big = b.modes.reduce((s, m) => s + (Math.hypot(m[4], m[5] / m[0]) * Math.max(...m.slice(6).map(Math.abs))) ** 2, 0) ** .5; thing.grow = big > 0 ? clamp(.16 * thing.r / big, 1, 1e5) : 0;
}
function bend(b, time) {
  const n = b.rings.length, a = new Float32Array(n * thing.seg), s = Math.max(0, time - b.free), into = time < 0 ? 0 : clamp(time / b.free, 0, 1);
  if (into > 0) for (const m of b.modes) { const [w, z, k, o, q, v] = m, wd = w * Math.sqrt(1 - z * z), x = thing.grow * into * Math.exp(-z * w * s) * (q * Math.cos(wd * s) + (v + z * w * q) / wd * Math.sin(wd * s)); if (Math.abs(x) < 1e-7) continue; for (let i = 0; i < thing.seg; i++) { const c = x * Math.cos(k * i / thing.seg * 2 * Math.PI - o * Math.PI / 2); for (let j = 0; j < n; j++) a[i * n + j] += c * m[6 + j]; } }
  for (let i = 0, p = 0; i < thing.seg; i++) { const c = Math.cos(i / thing.seg * 2 * Math.PI), e = Math.sin(i / thing.seg * 2 * Math.PI); for (let j = 0; j < n; j++) { const [r, y] = b.rings[j], [u, h] = thing.nrm[j], d = a[i * n + j], q = r + u * d; thing.data.set([q * c, y + h * d, q * e, u * c, h, u * e], p); p += 6; } }
  gl.bindBuffer(gl.ARRAY_BUFFER, thing.mesh.vb); gl.bufferSubData(gl.ARRAY_BUFFER, 0, thing.data);
}
const turn = ([w, x, y, z], o) => M.frame([1 - 2 * (y * y + z * z), 2 * (x * y + w * z), 2 * (x * z - w * y)], [2 * (x * y - w * z), 1 - 2 * (x * x + z * z), 2 * (y * z + w * x)], [2 * (x * z + w * y), 2 * (y * z - w * x), 1 - 2 * (x * x + y * y)], o);
function body(b, time) {   // before the blow it falls, after it it jumps; the next blow is not calculated
  const speed0 = knob.speed ?? 3, s = time - b.free; let y, q = b.pose0, dx = 0, dz = 0;
  if (time < 0) y = b.up0 - speed0 * time; else if (s < 0) { y = b.up0 + (b.up - b.up0) * time / b.free; }
  else {
    const back = Math.max(0, (b.vel[1] + Math.sqrt(Math.max(0, b.vel[1] ** 2 + 19.6 * Math.max(0, b.up - b.up0)))) / 9.81), k = Math.min(s, Math.max(back, .02)); y = Math.max(b.up + b.vel[1] * k - 4.905 * k * k, Math.min(b.up, b.up0)); dx = b.vel[0] * k; dz = b.vel[2] * k;
    const a = V.len(b.turn) * k / 2, n = V.norm(b.turn), [w1, x1, y1, z1] = b.pose, [w2, x2, y2, z2] = [Math.cos(a), ...V.mul(n, Math.sin(a))]; q = [w1 * w2 - x1 * x2 - y1 * y2 - z1 * z2, w1 * x2 + x1 * w2 + y1 * z2 - z1 * y2, w1 * y2 - x1 * z2 + y1 * w2 + z1 * x2, w1 * z2 + x1 * y2 - y1 * x2 + z1 * w2];
  }
  return turn(q, [got.from[0] + dx, (env.box[1][0] ?? 0) + y, got.from[2] + dz]);
}

// the gun, its barrel cut open: gas coloured by pressure, the charge, then the pellets on their way
function weapon(g, put) {
  const s = g.shot, [x, y, z] = g.from, L = s.barrel, r = s.bore / 2, steel = [.30, .32, .35], wood = [.36, .23, .14], half = 2 * r + .008, n = s.beam.length;
  // how far the metal is bent here and now, much enlarged
  if (s.grow === undefined) { let m = 0; for (const v of s.bent) m = Math.max(m, Math.abs(v)); s.grow = m ? .007 / (m * 1e-8) : 0; }
  const row = Math.floor(t / s.look), on = t >= 0 && row < s.bent.length / 2 / n, bend = (q, d) => { if (!on) return 0; const p = clamp((q - s.beam[0]) / (s.beam[1] - s.beam[0]), 0, n - 1.001), i = Math.floor(p), f = p - i, at = i => s.bent[(row * n + i) * 2 + d]; return (at(i) * (1 - f) + at(i + 1) * f) * 1e-8 * s.grow; };
  const P = (q, dx = 0, dy = 0) => [x + dx + bend(q, 1), y + dy + bend(q, 0), z + q], tube = (dx, a, b, q, c, k = 1, rim = 0) => put(can, M.span(P(a, dx), P(b, dx), q), c, k, rim), block = (q, dx, dy, size, c, tilt = 0) => put(cube, M.mul(M.move(P(q, dx, dy)), M.mul(M.turnX(tilt), M.move([0, 0, 0], size))), c);
  const paint = { steel, wood, black: [.24, .24, .26] }, wall = gun.barrels === 2 ? r * 1.17 : r + ((gun.wall ?? .003) + (gun.wall_muzzle ?? .002)) / 2;
  if (gun.shape) {
    for (const [q, dx, dy, a, b, c, col, tilt] of gun.shape) block(-L + q, dx, dy, [a, b, c], paint[col] ?? steel, tilt);
    const f = s.bolt.length && t > 0 ? s.bolt[Math.min(s.bolt.length - 1, Math.floor(t / s.bolt_look))] : 0; if (s.bolt.length) block(-L - .055 - f, .016, .004, [.006, .018, .085], [.66, .64, .58]);
  } else {
  for (let i = 0; i < 12; i++) tube(-half, -L + i / 12 * L, -L + (i + 1) / 12 * L, r * 1.17, steel);
  block(-L - .035, -half / 2, -.012, [.052, .052, .075], [.45, .42, .38]); block(-L - .125, -half / 2, -.035, [.034, .042, .13], wood, -.32); block(-L + .08, -half / 2, -.030, [.044, .022, .13], wood);
  }
  // hammer: falls until it meets the primer
  const fall = clamp(t / s.lock, 0, 1) ** 2, [hz, hx, hy] = gun.hammer_at ?? [-.072, -half / 2, .012], h = P(-L + hz + .012 * fall, hx, hy + .012 * (1 - fall)); put(cube, M.mul(M.move(h), M.mul(M.turnX(-.9 + .9 * fall), M.move([0, 0, 0], [.010, .026, .008]))), [.62, .60, .56]);
  const k = clamp(Math.round(t / s.step), 0, s.breech.length - 1), late = t > s.breech.length * s.step, m = Math.floor(s.places * L / (L + s.view)), heat = p => { const q = clamp(Math.log10(Math.max(p, 100) / 100) / 2.9, 0, 1); return [.20 + .8 * q, .20 + .62 * q * q, .24 + .30 * q ** 4]; };
  if (!late && s.fired) for (let i = 0; i < m; i += 2) tube(0, -L + i / m * L, -L + Math.min(m, i + 2) / m * L, r * .96, heat(s.map[k * s.places + i]));
  gl.depthMask(false); for (let i = 0; i < 12; i++) tube(0, -L + i / 12 * L, -L + (i + 1) / 12 * L, wall, steel, .10, .5); gl.depthMask(true);
  if (!s.fired) { tube(0, -L, -L + .012, r * .97, [.72, .58, .30]); return; }
  const at = s.charge[Math.min(k, s.charge.length - 1)];
  if (t < s.out || s.stuck) tube(0, -L + Math.max(0, at - .003), -L + at + .028, r * .97, [.80, .80, .76]);
  else {
    const q = t - s.out, d = s.drag > 0 ? Math.log(1 + s.drag * s.speed * q) / s.drag : s.speed * q, b = clamp(eye.far * .0025, .0042, .06), wide = Math.tan(s.spread * Math.PI / 360);
    for (let i = 0; i < s.pellets; i++) { const a = i * 2.4, e = Math.sqrt((i + .3) / s.pellets), o = r * .7 * e + d * wide * e; put(orb, M.move([x + Math.cos(a) * o, y + Math.sin(a) * o, z + d + .01 * (i % 3)], [b, b, b]), [.78, .78, .80]); }
    const f = Math.exp(-q / .0025); if (f > .02) { const R = Math.max(.02, (s.edge[Math.min(k, s.edge.length - 1)] - L) * 1.1); gl.depthMask(false); put(orb, M.move([x, y, z + R * .7], [R * .8, R * .8, R * 1.25]), [1, .72, .36], .55 * f, .3 * f); gl.depthMask(true); }
  }
}
// pressure in the barrel over time, with the clock
function bore() {
  const s = got?.shot; $('inside').hidden = !s?.fired; if (!s?.fired) return; const c = $('bore'), d = Math.min(devicePixelRatio || 1, 2), W = Math.round(c.clientWidth * d), H = Math.round(c.clientHeight * d); if (!W) return; if (c.width !== W || c.height !== H) { c.width = W; c.height = H; s.pic = null; } const x = c.getContext('2d'), skip = Math.max(0, Math.round(s.lock / s.step) - 6), n = s.breech.length - skip, w = W * .72, y = q => (q / s.step - skip) / n * H, px = q => q / (s.barrel + s.view) * w;
  if (!s.pic) {
    const p = document.createElement('canvas'); p.width = s.places; p.height = n; const o = p.getContext('2d'), m = o.createImageData(s.places, n); s.map.slice(skip * s.places).forEach((v, i) => { const q = clamp(Math.log10(Math.max(v, 30) / 30) / 3.4, 0, 1); m.data.set([255 * clamp(.05 + 1.5 * q, 0, 1), 255 * clamp(1.5 * q - .35, 0, 1), 255 * clamp(q < .3 ? .1 + q : 4 * q - 3, 0, 1), 255], 4 * i); }); o.putImageData(m, 0, 0);
    const u = s.pic = document.createElement('canvas'); u.width = W; u.height = H; const e = u.getContext('2d'); e.drawImage(p, 0, 0, w, H); const line = (a, col) => { e.strokeStyle = col; e.lineWidth = 1.5 * d; e.beginPath(); a.forEach((v, i) => { if (i < skip) return; const q = Math.min(px(v), w); i > skip ? e.lineTo(q, y(i * s.step)) : e.moveTo(q, 0); }); e.stroke(); };
    line(s.edge, '#f08a3c'); line(s.charge, '#ffffff'); e.setLineDash([4 * d, 4 * d]); e.strokeStyle = '#a2a5a4'; e.beginPath(); e.moveTo(px(s.barrel), 0); e.lineTo(px(s.barrel), H); e.stroke(); e.setLineDash([]);
    e.strokeStyle = '#72cc9e'; e.beginPath(); s.breech.forEach((v, i) => { if (i < skip) return; const q = w + 6 * d + v / s.top * (W - w - 14 * d); i > skip ? e.lineTo(q, y(i * s.step)) : e.moveTo(q, 0); }); e.stroke(); e.fillStyle = '#a2a5a4'; e.font = `${11 * d}px "Segoe UI", system-ui, sans-serif`; for (let i = 1; i < (n - 7) * s.step * 1000; i++) e.fillText(`${i} ms`, w + 6 * d, y(s.lock + i / 1000) + 4 * d);
  }
  x.clearRect(0, 0, W, H); x.drawImage(s.pic, 0, 0); if (y(t) <= H && y(t) >= 0) { x.fillStyle = '#72cc9e'; x.fillRect(0, y(t) - d / 2, W, d); }
}
function look(name) {
  const z = got?.ear[2] ?? 0, s = env.view?.far ?? 12, b = env.box, mid = b.map((p, i) => p[0] !== null && p[1] !== null ? (p[0] + p[1]) / 2 : i === 1 ? .8 : (ear[i] + from[i]) / 2);
  goal = { place: { yaw: -.62, tilt: .55, far: s, to: mid }, ear: { yaw: -.9, tilt: .25, far: Math.min(s * .45, 5), to: [...ear] }, top: { yaw: 0, tilt: 1.45, far: s * 1.25, to: [mid[0], 0, z] }, gun: { yaw: 1.15, tilt: .22, far: gun?.barrel > .4 ? 1.15 : .85, to: [from[0], from[1], from[2] - (gun ? gun.barrel * .4 : .1)] } }[name]; press('looks', name);
}
function draw(dt) {
  const dpr = Math.min(devicePixelRatio || 1, 2), W = Math.round(canvas.clientWidth * dpr), H = Math.round(canvas.clientHeight * dpr); if (canvas.width !== W || canvas.height !== H) { canvas.width = W; canvas.height = H; }
  if (goal) { const k = 1 - Math.exp(-dt * 6); for (const n of ['yaw', 'tilt', 'far']) eye[n] += (goal[n] - eye[n]) * k; eye.to = V.mix(eye.to, goal.to, k); if (Math.abs(goal.far - eye.far) < .002 * eye.far && V.len(V.sub(goal.to, eye.to)) < .01) goal = null; }
  gl.viewport(0, 0, W, H); gl.clearColor(.055, .059, .063, 1); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT); if (!got || !env) return;
  const at = V.add(eye.to, V.mul([Math.sin(eye.yaw) * Math.cos(eye.tilt), Math.sin(eye.tilt), Math.cos(eye.yaw) * Math.cos(eye.tilt)], eye.far)); at[1] = Math.max(at[1], (env.box[1][0] ?? 0) - .25 * eye.far * +(env.low[2] === 0));
  pv = M.mul(M.lens(.75, W / H, Math.max(.02, eye.far * .02), 400), M.view(at, eye.to));
  gl.enable(gl.DEPTH_TEST); gl.enable(gl.BLEND); gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
  const use = p => { gl.useProgram(p.p); gl.uniformMatrix4fv(p.u.pv, false, pv); if (p.u.eye) gl.uniform3fv(p.u.eye, at); };
  const put = (m, x, c, a = 1, rim = 0) => { gl.uniformMatrix4fv(solid.u.m, false, x); gl.uniform4f(solid.u.color, ...c, a); gl.uniform1f(solid.u.rim, rim); gl.bindVertexArray(m.vao); gl.drawElements(gl.TRIANGLES, m.n, gl.UNSIGNED_INT, 0); };
  const g = got, big = env.view?.size ?? 20, floor = env.box[1][0] ?? 0, zc = g.ear[2];

  use(solid);
  for (const [x, y, z, s, , k] of g.things) {
    if (Math.abs(z - zc) > big || Math.abs(x) > big * 1.3 || s < .15) continue; const h = s * .5;
    if (k === 0) put(orb, M.move([x, y * .4, z], [h, h * .75, h]), s > .45 ? [.36, .40, .25] : [.45, .40, .32]);
    else if (k === 1) put(cube, M.move([x, Math.max(y, h / 2), z], [.18, s * .35, s]), [.36, .34, .32]); else put(can, M.move([x, 0, z], [.05 + .06 * s, .3 + s, .05 + .06 * s]), [.40, .41, .43]);
  }
  const E = g.ear, inside = floor > 0 || E[1] - floor < 1.2; put(orb, M.move(E, inside ? [.075, .1, .085] : [.09, .12, .1]), [.86, .66, .50]); for (const s of [-1, 1]) put(orb, M.move([E[0] + s * (inside ? .075 : .09), E[1], E[2]], [.018, .035, .022]), [.80, .55, .42]);
  if (!inside) { put(can, M.move([E[0], .85, E[2]], [.19, E[1] - 1.05, .13]), [.28, .36, .42]); put(can, M.move([E[0], 0, E[2]], [.13, .87, .11]), [.20, .22, .25]); }
  if (g.blow && thing.mesh) { bend(g.blow, t); put(thing.mesh, body(g.blow, t), g.blow.thing === 'pot' ? [.72, .40, .26] : g.blow.thing === 'drum' ? [.33, .45, .50] : [.34, .38, .24]); }
  if (g.bullet) { const b = g.bullet, r = clamp(eye.far * .006, .02, .2), z = zc + b.speed * t; put(orb, M.move([b.x, b.y, z], [r, r, r * 3]), [.95, .72, .38]); }
  if (g.shot) weapon(g, put); else if (!g.blow && !g.bullet) put(orb, M.move(g.from, Array(3).fill(clamp(eye.far * .006, .02, .12))), [.95, .72, .38]);
  if (g.windows) for (const x of [0, 1]) { const w = Math.sqrt(g.windows), p = [env.box[0][x], 1.2, .1]; for (const [d, s] of [[[0, w * .36, 0], [.012, .015, w * 1.3]], [[0, -w * .36, 0], [.012, .015, w * 1.3]], [[0, 0, w * .65], [.012, w * .72, .015]], [[0, 0, -w * .65], [.012, w * .72, .015]]]) put(cube, M.move(V.add(p, d), s), [.62, .64, .66]); }

  // flat faces with the sound on them
  use(field); const f = field.u, kind = g.bullet ? (g.bullet.mach > 1 ? 1 : 2) : 0, long = clamp(eye.far * .0035, .06, .6) / C * 3;
  gl.uniform3fv(f.ear, E); gl.uniform1i(f.kind, kind); gl.uniform1f(f.t, t); gl.uniform4fv(f.img, g.img); gl.uniform1i(f.images, kind === 2 ? 1 : g.count); gl.uniform1fv(f.way, g.way); gl.uniform1f(f.aimed, g.aimed ?? 0); gl.uniform4fv(f.small, g.small); gl.uniform1fv(f.hit, g.hit); gl.uniform1i(f.smalls, kind === 2 ? 0 : g.smalls);
  gl.uniform1f(f.v, g.bullet?.speed ?? 1); gl.uniform1f(f.lag, g.bullet?.lag ?? 0); gl.uniform1f(f.wide, Math.max(long, 3e-4)); gl.uniform1f(f.full, kind === 0 ? g.loud * (g.blow ? 2.5 : 1 / Math.max(1, big * .12)) : .8); gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, wave); gl.uniform1i(f.wave, 0);
  const face = (mid, ax, ay, base, a, fade = 0) => { gl.uniform3fv(f.mid, mid); gl.uniform3fv(f.ax, ax); gl.uniform3fv(f.ay, ay); gl.uniform3fv(f.base, base); gl.uniform1f(f.solidity, a); gl.uniform1f(f.fade, fade); gl.bindVertexArray(flat.vao); gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_INT, 0); };
  const span = i => { const [a, b] = env.box[i], c = i === 2 ? zc : 0; return i === 1 ? [a ?? 0, b ?? (a ?? 0) + 6] : [a ?? c - big, b ?? c + big]; }, [X, Y, Z] = [0, 1, 2].map(span), half = p => (p[1] - p[0]) / 2, mid = p => (p[0] + p[1]) / 2, sound = on => gl.uniform1i(f.kind, on ? kind : 3);
  const isOpen = i => env.box[i][0] === null && env.box[i][1] === null;
  sound(show.ground); if (show.ground || floor >= 0) face([mid(X), Y[0], mid(Z)], [half(X), 0, 0], [0, 0, half(Z)], env.things?.some(q => q.kind === 'bush') ? [.17, .145, .115] : [.13, .13, .135], env.low[2] > 0 ? 1 : .25, +(isOpen(0) || isOpen(2)));
  gl.depthMask(false); sound(show.walls);
  // walls between the camera and the inside are left out
  for (let i = 0; i < 6; i++) { const a = i >> 1, s = i & 1, w = env.box[a][s]; if (i === 2 || w === null || env.low[i] === 0 || (s ? at[a] > w : at[a] < w)) continue; const m = [mid(X), mid(Y), mid(Z)], o = [0, 1, 2].filter(k => k !== a), ax = [0, 0, 0], ay = [0, 0, 0]; m[a] = w; ax[o[0]] = half([X, Y, Z][o[0]]); ay[o[1]] = half([X, Y, Z][o[1]]); face(m, ax, ay, [.20, .19, .18], .72); }
  if (show.upright) { sound(true); gl.uniform1f(f.fade, 0); if (g.bullet) face([mid(X), mid(Y), zc], [half(X), 0, 0], [0, half(Y), 0], [.1, .1, .1], .05); else face([mid(X), mid(Y), g.from[2]], [half(X), 0, 0], [0, half(Y), 0], [.1, .1, .1], .05); }
  use(solid);
  if (kind === 1) { const b = g.bullet, r = Math.min(9, b.x - X[0], X[1] - b.x), l = r * b.lag * b.speed; put(cone, M.move([b.x, b.y, zc + b.speed * t], [r, r, l]), [.95, .80, .60], .05, .30); }
  if (show.rays) {
    const d = [], keep = Math.max(.004, speed * .5), add = (a, b, c, k) => d.push(...a, ...c, k, ...b, ...c, k * .55);
    for (const [when, db, x, y, z, n] of g.marks) { const s = t - when; if (s < -keep * .1 || s > keep * 1.6 || d.length > 7 * 3900) continue; add([x, y, z], E, RGB[tint(n)], clamp((1 - Math.max(0, s) / keep / 1.6) * (1 + db / 55), .06, 1)); }
    if (g.bullet) add([g.bullet.x, g.bullet.y, zc - big], [g.bullet.x, g.bullet.y, zc + big], [.6, .55, .45], .35);
    use(line); gl.bindBuffer(gl.ARRAY_BUFFER, rays.vb); gl.bufferSubData(gl.ARRAY_BUFFER, 0, new Float32Array(d)); gl.bindVertexArray(rays.vao); gl.drawArrays(gl.LINES, 0, d.length / 7);
  }
  gl.depthMask(true); gl.bindVertexArray(null);
}
const onPage = p => { const q = M.mul(pv, [...p, 1, ...Array(12).fill(0)]); return q[3] <= 0 ? null : [(q[0] / q[3] + 1) / 2 * canvas.clientWidth, (1 - q[1] / q[3]) / 2 * canvas.clientHeight]; };
let tags = [];
function names() {
  const g = got, L = g && env ? [['ear', V.add(g.ear, [0, .22 * Math.min(1, eye.far / 6), 0])]] : [];
  if (g && !g.bullet) L.push([g.blow || (g.shot && eye.far < 2) ? '' : g.shot ? 'muzzle' : 'pulse', V.add(g.from, [0, .15, 0])]); if (g?.bullet) L.push([g.bullet.mach > 1 ? 'bullet, its shock behind it' : 'bullet', [g.bullet.x, g.bullet.y + .2, clamp(g.ear[2] + g.bullet.speed * t, g.ear[2] - 30, g.ear[2] + 30)]]);
  while (tags.length < L.length) { const s = document.createElement('span'); $('tags').append(s); tags.push(s); }
  tags.forEach((s, i) => { const p = L[i]?.[0] && pv && onPage(L[i][1]); s.hidden = !p; if (p) { s.textContent = L[i][0]; s.style.transform = `translate(${p[0].toFixed(1)}px, ${p[1].toFixed(1)}px) translate(-50%, -50%)`; } });
}

// ---- time: from a little before the sound to where it has died away; the start is drawn wider than the end
const start = () => got.bullet ? got.zero - .035 : got.blow ? -.12 : 0, place = x => Math.sqrt(clamp((x - start()) / (got.end - start()), 0, 1)), when = u => start() + clamp(u, 0, 1) ** 2 * (got.end - start());
function strip() {
  const c = $('time'), d = Math.min(devicePixelRatio || 1, 2), W = c.clientWidth * d, H = c.clientHeight * d; if (c.width !== Math.round(W) || c.height !== Math.round(H)) { c.width = W; c.height = H; got && (got.strip = null); } const x = c.getContext('2d'); x.clearRect(0, 0, W, H); if (!got) return; const g = got, foot = H - 16 * d;
  if (!g.strip) {
    const s = g.strip = document.createElement('canvas'); s.width = c.width; s.height = c.height; const y = s.getContext('2d'), n = Math.floor(W / d / 1.5), level = a => { const o = []; for (let i = 0; i < n; i++) { const p = Math.floor((when(i / n) - g.zero) * RATE), q = Math.max(p + 1, Math.floor((when((i + 1) / n) - g.zero) * RATE)); let m = 0; for (let k = Math.max(0, p); k < q && k < a.length; k++) m = Math.max(m, Math.abs(a[k])); o.push(clamp(1 + 20 * Math.log10(m / g.top + 1e-9) / 72, 0, 1)); } return o; };
    for (const [a, f] of [[level(g.all), '#5a4030'], [level(g.dry), '#8d8c88']]) { y.fillStyle = f; a.forEach((v, i) => y.fillRect(i / n * W, foot - v * (foot - 4 * d), W / n + 1, v * (foot - 4 * d))); }
    for (const [w, db, , , , n] of [...g.marks].reverse()) { const u = place(w) * W, h = clamp(1 + db / 60, .04, 1) * (foot - 6 * d); y.fillStyle = TINT[tint(n)]; y.globalAlpha = n === 9 ? .45 : .95; y.fillRect(u, foot - h, (n === 9 ? 1 : 1.6) * d, h); } y.globalAlpha = 1;
    y.fillStyle = '#a2a5a4'; y.font = `${11 * d}px "Segoe UI", system-ui, sans-serif`; let last = -99; for (const ms of [0, 5, 10, 20, 50, 100, 200, 300, 500, 700, 1000, 1500, 2000]) { if (ms / 1000 > g.end) break; const u = place(ms / 1000) * W; if (u - last < 38 * d || u > W - 30 * d) continue; last = u; y.fillRect(u, foot, d, 4 * d); y.fillText(ms ? `${ms} ms` : '0', u + 3 * d, H - 3 * d); }
  }
  x.drawImage(g.strip, 0, 0); x.fillStyle = '#72cc9e'; x.fillRect(place(t) * W - d, 0, 2 * d, foot);
}
{ const c = $('time'), go = e => { const r = c.getBoundingClientRect(); if (got) t = when((e.clientX - r.left) / r.width); }; let held = false; c.addEventListener('pointerdown', e => { held = true; c.setPointerCapture(e.pointerId); stopSound(); setRun(false); go(e); }); c.addEventListener('pointermove', e => held && go(e)); c.addEventListener('pointerup', () => { held = false; }); }
const setRun = v => { run = v; $('run').textContent = v ? 'Pause' : 'Run'; };

// ---- finished sound
let ctx, gain, playing = null;
const OVER = 16, CUT = Float32Array.from({ length: 16385 }, (_, i) => { const v = (i / 8192 - 1) * OVER, a = Math.abs(v); return .9 * Math.sign(v) * (a < .8 ? a : 1 - .2 * Math.exp(-(a - .8) / .2)); });
// level at which the recorder is full (dB), as somebody would set it for such a sound
const FULL = { pulse: 110, rifle: 122, pistol: 124, revolver: 106, drum: 124, pot: 110, grenade: 104 };
function level(v) { if (v) $('clip').value = v; $('clipped').textContent = `${$('clip').value} dB`; }
function stopSound() { if (playing) { playing.node.onended = null; playing.node.stop(); playing = null; } }
// like a recorder: a fixed level, and what is louder is cut off
function recorder(c, x) {
  const b = c.createBuffer(1, x.length + 4800, RATE), o = b.getChannelData(0), full = $('norm').checked ? x.reduce((a, v) => Math.max(a, Math.abs(v)), 1e-12) / .8 : 2e-5 * 10 ** (+$('clip').value / 20), k = 1 / (full * OVER); for (let i = 0; i < x.length; i++) o[i] = x[i] * k;
  const node = c.createBufferSource(), cut = c.createWaveShaper(); cut.curve = CUT; cut.oversample = '4x'; node.buffer = b; node.connect(cut); return { node, cut };
}
// the same as a file: 24 bit, one channel
async function save() {
  if (!got) return; const x = got.playAll, c = new OfflineAudioContext(1, x.length + 4800, RATE), { node, cut } = recorder(c, x); cut.connect(c.destination); node.start(); let y = (await c.startRendering()).getChannelData(0), top = y.reduce((a, v) => Math.max(a, Math.abs(v)), 1e-9), n = y.length; while (n > 480 && Math.abs(y[n - 1]) < top * 3e-4) n--;
  const v = new DataView(new ArrayBuffer(44 + 3 * n)), word = (p, t) => [...t].forEach((q, i) => v.setUint8(p + i, q.charCodeAt(0))); word(0, 'RIFF'); v.setUint32(4, 36 + 3 * n, true); word(8, 'WAVEfmt '); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true); v.setUint32(24, RATE, true); v.setUint32(28, 3 * RATE, true); v.setUint16(32, 3, true); v.setUint16(34, 24, true); word(36, 'data'); v.setUint32(40, 3 * n, true);
  for (let i = 0; i < n; i++) { const q = Math.round(clamp(y[i], -1, 1) * 8388607); v.setUint16(44 + 3 * i, q & 65535, true); v.setInt8(46 + 3 * i, q >> 16); }
  const a = document.createElement('a'), u = URL.createObjectURL(new Blob([v], { type: 'audio/wav' })); a.href = u; a.download = `${source.replace('gun:', '')}_${$('env').value}.wav`; a.click(); setTimeout(() => URL.revokeObjectURL(u), 5000);
}
async function listen(which) {
  if (!got) return; ctx ??= new AudioContext({ sampleRate: RATE }); if (!gain) { gain = ctx.createGain(); gain.connect(ctx.destination); } gain.gain.value = +$('vol').value; await ctx.resume(); stopSound();
  const { node, cut } = recorder(ctx, got[which]); cut.connect(gain); const at = ctx.currentTime + .05; node.start(at); playing = { node, at, back: t, run }; node.onended = () => { playing = null; };
}

// ---- question and answer
let busy = false, again = false, timer = 0;
const ask = (now = false) => { clearTimeout(timer); timer = setTimeout(question, now ? 0 : 160); };
async function question() {
  if (busy) { again = true; return; } busy = true; if (!got) note('Calculating ...'); const slow = setTimeout(() => note('Calculating ...'), 400), e = env;
  try {
    const b = await link.place({ environment: env, source, ear, from, true_ear: +$('true').value, ...knob, ...(isGun() && { source: 'gun', gun }) }); if (e === env) take(b); note('');
  } catch (x) { note(x.message); }
  clearTimeout(slow); if ($('note').textContent === 'Calculating ...') note(''); busy = false; if (again) { again = false; question(); }
}
function take(b) {
  const n = new DataView(b).getUint32(0, true), g = JSON.parse(new TextDecoder().decode(new Uint8Array(b, 4, n))), fresh = !got || got.source !== source || got.env !== env; g.source = source; g.env = env;
  [g.all, g.dry, g.playAll, g.playDry] = [0, 1, 2, 3].map(i => new Float32Array(b, 4 + n + 4 * g.n * i, g.n)); g.top = g.all.reduce((a, v) => Math.max(a, Math.abs(v)), 1e-12);
  let last = g.n - 1; while (last > 960 && Math.abs(g.all[last]) < g.top * (g.shot ? 1.2e-4 : 6e-4)) last--; g.end = g.zero + Math.min(g.n, last + 960) / RATE;
  g.count = g.images.length; g.way = new Float32Array(IMG).fill(1); if (g.shot) g.images.forEach((q, i) => { g.way[i] = Math.abs(q[2] - g.from[2]) < 1e-3 || env.box[2][0] === null || Math.abs(((q[2] - g.from[2]) / (2 * (env.box[2][1] - env.box[2][0])) + 1e3) % 1 - .5) > .499 ? 1 : -1; }); g.img = new Float32Array(4 * IMG); g.images.forEach((q, i) => g.img.set(q.slice(0, 4), 4 * i)); if (g.bullet) g.img[0] = g.img[0] || g.bullet.x; if (g.bullet && g.bullet.mach <= 1) g.img.set([g.bullet.x, g.bullet.y, 0, 1]);
  // the small things that matter most for the picture
  const src = g.bullet ? [g.bullet.x, g.bullet.y] : g.from, near = q => g.bullet ? Math.hypot(q[0] - src[0], q[1] - src[1]) : V.len(V.sub(q, src)), pick = g.things.map(q => [q, q[3] / near(q) ** .8 / (3 + Math.abs(q[2] - g.ear[2]))]).sort((a, c) => c[1] - a[1]).slice(0, SMALL).map(q => q[0]);
  g.smalls = pick.length; g.small = new Float32Array(4 * SMALL); g.hit = new Float32Array(SMALL); pick.forEach((q, i) => { const d = Math.max(near(q), .4); g.small.set([q[0], q[1], q[2], q[3] / 2 * q[4] * (g.bullet ? d ** -.75 : 1 / d) * (g.aimed ? aim((q[2] - g.from[2]) / d) : 1)], 4 * i); g.hit[i] = g.bullet ? (q[2] - g.ear[2]) / g.bullet.speed + d * g.bullet.lag : d / C; });
  if (g.wave) { const w = Float32Array.from({ length: LONG }, (_, i) => g.wave[i] ?? 0), soft = (x, k) => { const o = new Float32Array(LONG); let a = 0; for (let i = 0; i < LONG; i++) { a += k * (x[i] - a); o[i] = a; } a = 0; for (let i = LONG - 1; i >= 0; i--) { a += k * (o[i] - a); o[i] = a; } return o; }; g.loud = w.reduce((a, v) => Math.max(a, Math.abs(v)), 1e-9); gl.bindTexture(gl.TEXTURE_2D, wave); [w, soft(w, .4), soft(w, .12)].forEach((r, i) => gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, i, LONG, 1, gl.RED, gl.FLOAT, r)); }
  got = g; shape(g); $('looks').querySelector('[data-v=gun]').hidden = !g.shot; if (g.shot) g.shot.top = Math.max(g.shot.top, 1); if (fresh) t = start(); t = clamp(t, start(), g.end); numbers();
}
const aim = c => (.78 * c + Math.sqrt(1 - .6084 * (1 - c * c))) / .626;
function numbers() {
  const g = got, rows = [['Loudest moment at the ear', `${g.peak.toFixed(0)} dB`], ['Direct sound against echoes', g.direct > 60 ? 'no echoes' : `${g.direct > 0 ? '+' : ''}${g.direct.toFixed(1)} dB`], ['First echo after', g.first < 0 ? '-' : `${g.first.toFixed(1)} ms`], ['Echo of the place', g.dies < 0 ? 'none worth measuring' : `${g.dies < .1 ? (g.dies * 1000).toFixed(0) + ' ms' : g.dies.toFixed(2) + ' s'}`]];
  if (g.bullet) { const b = g.bullet; rows.push(['Speed', `${b.speed.toFixed(0)} m/s, ${b.mach.toFixed(2)} x sound`], ['Passes the ear at', `${b.near.toFixed(2)} m`]); if (b.mach > 1) rows.push(['Shock at the ear', `${b.peak < 1000 ? b.peak.toFixed(0) + ' Pa' : (b.peak / 1000).toFixed(1) + ' kPa'}, ${b.long.toFixed(0)} millionths s`], ['Angle of the cone', `${(Math.asin(1 / b.mach) * 180 / Math.PI).toFixed(0)}°`]); }
  if (g.blow) { const b = g.blow; rows.push(['Weight', `${b.mass.toFixed(b.mass < 1 ? 2 : 1)} kg`], ['Largest force', b.force > 2000 ? `${(b.force / 1000).toFixed(1)} kN` : `${b.force.toFixed(0)} N`], ['Touches the ground', `${b.touch.toFixed(1)} ms`], ['Vibration drawn', `x ${Number(thing.grow.toPrecision(2)).toLocaleString('en')}`]); }
  if (g.shot) {
    const s = g.shot, db = v => v > 0 ? `${v.toFixed(0)} dB` : '-'; rows.push(['Metal alone, at the ear', db(s.metal)]);
    if (s.fired) rows.push(['Outflowing gas alone', db(s.roar)], ...(s.stuck ? [['Charge', 'stuck in the barrel, too little powder']] : [['Charge leaves with', `${s.speed.toFixed(0)} m/s`], ['after the primer', `${((s.out - s.lock) * 1000).toFixed(2)} ms`]]), ['Greatest pressure', `${(s.top * 10).toFixed(0)} bar`], ...(s.stuck ? [] : [['Pressure as it leaves', `${(s.last * 10).toFixed(0)} bar`]]), ['Powder burnt inside', `${(s.burnt * 100).toFixed(0)} %`], ['Recoil of the free gun', `${s.recoil.toFixed(1)} m/s`]);
    if (s.fired && s.side > 0) rows.push([gun.gap ? 'Gas from the cylinder gap' : 'Gas from the bolt', db(s.side)]); if (s.home > 0) rows.push(['Bolt flies back with', `${s.bolt_speed.toFixed(1)} m/s`], ['Bolt is home after', `${(s.home * 1000).toFixed(0)} ms`]);
    rows.push(['Hammer falls for', `${(s.lock * 1000).toFixed(1)} ms`], ['The gun bends at', `${s.tones.slice(0, 4).map(f => f.toFixed(0)).join(', ')} Hz`]); if (s.grow === undefined) { let m = 0; for (const v of s.bent) m = Math.max(m, Math.abs(v)); s.grow = m ? .007 / (m * 1e-8) : 0; } rows.push(['Bending drawn', `x ${Number(s.grow.toPrecision(2)).toLocaleString('en')}`]);
  }
  $('now').tBodies[0].replaceChildren(...rows.map(r => { const o = document.createElement('tr'); r.forEach(v => { const d = document.createElement('td'); d.textContent = v; o.append(d); }); return o; }));
}

// ---- controls
function slider(into, name, unit, [a, b, step], value, set) {
  const l = document.createElement('label'), s = document.createElement('span'), o = document.createElement('output'), i = document.createElement('input'), txt = v => `${Number(v).toFixed(step < .1 ? 2 : step < 1 ? 1 : 0)} ${unit}`;
  l.className = 's'; s.textContent = name; i.type = 'range'; i.min = a; i.max = b; i.step = step; i.value = value; o.textContent = txt(i.value); i.oninput = () => { o.textContent = txt(i.value); set(+i.value); ask(); }; l.append(s, o, i); $(into).append(l); return i;
}
const reach = i => { const [a, b] = env.box[i], h = i === 1 ? 3 : Math.min(25, (env.view?.size ?? 20) / 2); return [a !== null ? a + .05 : -h, b !== null ? b - .05 : h, env.view?.size < 3 ? .01 : .05]; };
function knobs() {
  $('knobs').replaceChildren(); const old = knob; knob = {};
  if (isGun()) {
    const own = guns.find(g => 'gun:' + g.name === source).data, about = (v, a, b, st) => [Math.round(v * a / st) * st, Math.round(v * b / st) * st, st];
    slider('knobs', 'Barrel', 'mm', about(own.barrel * 1000, .5, own.barrels === 2 ? 3 : 1.6, 1), gun.barrel * 1000, v => { gun.barrel = v / 1000; }); slider('knobs', 'Powder', 'g', about(own.powder * 1000, .5, 1.25, .01), gun.powder * 1000, v => { gun.powder = v / 1000; }); slider('knobs', gun.charge_name ?? 'Shot and wad', 'g', about(own.load * 1000, .6, 1.5, .1), gun.load * 1000, v => { gun.load = v / 1000; }); slider('knobs', 'Gas that burns on outside', '%', [0, 100, 1], gun.flash * 100, v => { gun.flash = v / 100; });
    if (own.gap) slider('knobs', 'Gap at the cylinder', '1/100 mm', [0, 40, 1], gun.gap_width * 1e5, v => { gun.gap_width = v / 1e5; });
    slider('knobs', 'Barrels bent by', 'mm', [0, 2, .05], gun.crooked * 1000, v => { gun.crooked = v / 1000; }); slider('knobs', 'Bore rough by', '1/1000 mm', [0, 60, 1], gun.rough * 1e6, v => { gun.rough = v / 1e6; }); slider('knobs', 'Loose parts', 'g', [0, 150, 5], gun.loose * 1000, v => { gun.loose = v / 1000; });
    knob.fired = old.fired ?? 1; knob.part = old.part ?? 'all'; for (const [name, key, list] of [['Shell', 'fired', [[1, 'full'], [0, 'already fired: only the hammer']]], ['Hear', 'part', [['all', 'everything'], ['blast', 'blast and pellets'], ['gas', 'outflowing gas'], ['metal', 'hammer and metal']]]]) { const p = document.createElement('label'), o = document.createElement('select'); p.className = 'pick'; p.append(name, o); for (const [v, n] of list) o.append(new Option(n, v, false, v === knob[key])); o.onchange = () => { knob[key] = key === 'fired' ? +o.value : o.value; if (key === 'fired') level(knob.fired ? 103 : 118); ask(); }; $('knobs').append(p); }
    const b = document.createElement('button'); b.textContent = "Ear to the shooter's head"; b.onclick = () => { shoulder(); places(); ask(true); }; ['right', 'up', 'back'].forEach((n, i) => slider('knobs', `Muzzle: ${n}`, 'm', reach(i), from[i], v => { from[i] = v; })); $('knobs').append(b); return;
  }
  if (isBullet()) {
    knob.speed = { rifle: 970, pistol: 375, revolver: 240 }[source]; slider('knobs', 'Speed', 'm/s', [150, 1200, 5], knob.speed, v => { knob.speed = v; });
    slider('knobs', 'Its path: right', 'm', reach(0), from[0], v => { from[0] = v; }); slider('knobs', 'Its path: up', 'm', [.1, 5, .05], from[1], v => { from[1] = v; });
  } else {
    if (isThing()) {
      knob.speed = old.ground ? old.speed : 3.4; knob.tilt = old.tilt ?? 38; knob.ground = old.ground ?? 'asphalt'; slider('knobs', 'Hits the ground at', 'm/s', [.5, 8, .1], knob.speed, v => { knob.speed = v; }); slider('knobs', 'Tilted by', '°', [0, 180, 1], knob.tilt, v => { knob.tilt = v; });
      const p = document.createElement('label'), s = document.createElement('select'); p.className = 'pick'; p.append('Ground', s); for (const [v, n] of [['concrete', 'Concrete'], ['asphalt', 'Asphalt'], ['earth', 'Earth']]) s.append(new Option(n, v, false, v === knob.ground)); s.onchange = () => { knob.ground = s.value; ask(); }; $('knobs').append(p);
    }
    ['right', 'up', 'back'].forEach((n, i) => (i !== 1 || !isThing()) && slider('knobs', `Place: ${n}`, 'm', reach(i), from[i], v => { from[i] = v; }));
  }
}
function places() { $('places').replaceChildren(); ['Right', 'Up', 'Back'].forEach((n, i) => slider('places', n, 'm', reach(i), ear[i], v => { ear[i] = v; })); }
function walls() { $('walls').replaceChildren(); SIDES.forEach((n, i) => { if (env.box[i >> 1][i & 1] === null) return; const l = env.low[i], h = env.high[i]; slider('walls', n, '', [0, .95, .01], Math.abs(l), v => { env.low[i] = Math.sign(l || 1) * v; env.high[i] = l ? Math.min(.95, h * v / Math.abs(l)) : v * .9; fits(); }); }); }
const shoulder = () => { ear = from.map((v, i) => clamp(v + gun.head[i], ...reach(i))); };
// another source: a gun comes with the shooter's ear and its own way of playing
function pick(v) { const was = isGun(); source = v; if (isGun()) { gun = structuredClone(guns.find(g => 'gun:' + g.name === v).data); from[1] = clamp(1.5, ...reach(1)); if (env.view?.size < 3) from[2] = clamp(env.source[2], ...reach(2)); shoulder(); } else if (was) { ear = [...env.ear]; from = [...env.source]; } $('true').value = isGun() ? 0 : 1; level(isGun() ? (knob.fired === 0 ? 118 : 103) : FULL[v] ?? 118); }
const through = () => env.low[4] === 0 && env.low[5] === 0;
function fits() { for (const o of $('source').options) o.disabled = ['rifle', 'pistol', 'revolver'].includes(o.value) && !through(); }
function enter(name) {
  env = structuredClone(envs.find(e => e.name === name).data); $('about').textContent = env.note ?? ''; ear = [...env.ear]; from = [...env.source]; fits(); if (isBullet() && !through()) { source = 'pulse'; $('source').value = source; }
  pick(source); knobs(); places(); walls(); got = null; stopSound(); setRun(true); look('place'); Object.assign(eye, structuredClone(goal)); location.hash = `${name}/${source}`; ask(true);
}
$('env').onchange = () => enter($('env').value);
$('source').onchange = () => { pick($('source').value); if (isThing()) from[1] = env.source[1]; knobs(); places(); setRun(true); location.hash = `${$('env').value}/${source}`; ask(true); };
$('looks').onclick = e => e.target.dataset.v && look(e.target.dataset.v);
document.querySelectorAll('[data-s]').forEach(i => { i.onchange = () => { show[i.dataset.s] = i.checked; }; });
$('run').onclick = () => { stopSound(); setRun(!run); }; $('listen').onclick = () => listen('playAll'); $('save').onclick = save; $('dry').onclick = () => listen('playDry'); $('vol').oninput = () => { if (gain) gain.gain.value = +$('vol').value; }; $('true').onchange = () => ask(true); $('norm').onchange = () => { $('clip').disabled = $('norm').checked; listen('playAll'); }; $('clip').oninput = () => level(); $('clip').onchange = () => listen('playAll');
$('speeds').append(...SPEEDS.map(([v, n]) => { const b = document.createElement('button'); b.textContent = n; b.dataset.v = v; b.onclick = () => { speed = v; press('speeds', v); setRun(true); }; return b; })); press('speeds', speed);
// double click on the ground: the ear goes there
canvas.addEventListener('dblclick', e => {
  if (!pv || !got) return; const r = canvas.getBoundingClientRect(), x = ((e.clientX - r.left) / r.width * 2 - 1) * Math.tan(.375) * r.width / r.height, y = (1 - (e.clientY - r.top) / r.height * 2) * Math.tan(.375), at = V.add(eye.to, V.mul([Math.sin(eye.yaw) * Math.cos(eye.tilt), Math.sin(eye.tilt), Math.cos(eye.yaw) * Math.cos(eye.tilt)], eye.far)), z = V.norm(V.sub(at, eye.to)), X = V.norm(V.cross([0, 1, 0], z)), d = V.sub(V.add(V.mul(X, x), V.mul(V.cross(z, X), y)), z), k = ((env.box[1][0] ?? 0) - at[1]) / d[1];
  if (k > 0) { const p = V.add(at, V.mul(d, k)); for (const i of [0, 2]) { const [a, b] = reach(i); ear[i] = clamp(p[i], a, b); } places(); ask(true); }
});

addEventListener('hashchange', () => { const [a, b] = location.hash.slice(1).split('/'); if (!envs.some(e => e.name === a) || (a === $('env').value && b === source)) return; if (SOURCES.some(s => s[0] === b)) { source = b; $('source').value = b; } $('env').value = a; enter(a); });
let before = performance.now();
function tick(now) {
  requestAnimationFrame(tick); const dt = Math.min(.1, (now - before) / 1000); before = now;
  if (got) { if (playing) { t = clamp(got.zero + ctx.currentTime - playing.at, start(), got.end); } else if (run) { t += dt * speed; if (t > got.end) t = start(); } $('clock').textContent = `${(t * 1000).toFixed(speed < .02 ? 2 : 1)} ms`; }
  draw(dt); names(); strip(); bore();
}
(async () => {
  if (inBrowser) document.querySelectorAll('[data-program]').forEach(e => { e.hidden = true; });
  try { envs = await link.environments(); guns = await link.guns(); } catch { return note('No connection to the simulator.'); }
  SOURCES.push(...guns.map(g => ['gun:' + g.name, g.data.title]));
  $('env').append(...envs.map(e => new Option(e.data.title, e.name))); $('source').append(...SOURCES.map(([v, n]) => new Option(n, v)));
  const [a, b] = location.hash.slice(1).split('/'); if (SOURCES.some(s => s[0] === b)) source = b; $('source').value = source; const first = envs.some(e => e.name === a) ? a : envs[0].name; $('env').value = first; enter(first); requestAnimationFrame(tick);
})();
