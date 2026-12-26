// The 3D picture: pipes coloured cell by cell, cylinders with pistons and valves, blower, car outline, and the sound around it.
import { V, M, program, mesh, box, pulled, ball, smoothPath } from './gl.js';

const RATE = 48000, C = 346, P0 = 101325, WIDE = 2048, PAST = 8192;
const FLOATS = 4; // per cell: pressure, temperature, speed, flame
// colours shared by picture and legend; `value` as sent by the simulator
const MAPS = `
vec3 two(float x) { float a = clamp(abs(x), 0., 1.); vec3 c = x > 0. ? mix(vec3(.93,.36,.16), vec3(1.,.80,.42), smoothstep(.55,1.,a)) : mix(vec3(.16,.47,.86), vec3(.62,.90,1.), smoothstep(.55,1.,a)); return mix(vec3(.30,.31,.32), c, smoothstep(0.,.5,a)); }
vec3 heat(float x) { x = clamp(x, 0., 1.); return x < .5 ? mix(vec3(.17,.16,.19), vec3(.72,.20,.07), x * 2.) : mix(vec3(.72,.20,.07), vec3(1.,.90,.62), x * 2. - 1.); }
float bend(float x) { return sign(x) * log(1. + 30. * abs(x)) / log(31.); }
vec3 paint(vec4 s, int kind) { return kind == 0 ? two(bend(s.x / 1e5)) : kind == 1 ? heat((s.y - 290.) / 1300.) : two(bend(s.z / 350.)); }
`;
const LIGHT = `
vec3 lit(vec3 c, vec3 n, vec3 to) { float d = .42 + .38 * max(dot(n, normalize(vec3(-.4,.9,.5))), 0.) + .22 * max(dot(n, to), 0.); return c * d + .10 * pow(max(dot(n, normalize(to + vec3(-.4,.9,.5))), 0.), 24.); }
`;
const SOURCES = 8;
const WAVES = `
uniform sampler2D past; uniform vec3 src[${SOURCES}]; uniform float level[${SOURCES}], on[${SOURCES}]; uniform int count; uniform float now, loud, full, mirror;
float heard(int k, float r) { float s = now - r * ${(RATE / C).toFixed(3)}, a = floor(s), f = s - a; int i = int(mod(a, ${PAST}.)), j = int(mod(a + 1., ${PAST}.));
  return s < 0. ? 0. : mix(texelFetch(past, ivec2(i, k), 0).r, texelFetch(past, ivec2(j, k), 0).r, f); }
// the same without what is finer than the net
float smoothed(vec3 p) { float o = 0.; for (int k = 0; k < count; k++) for (float m = 1.; m > -2.; m -= 2.) { vec3 q = src[k]; q.y *= m; float r = max(distance(p, q), .25), g = on[k] * (m < 0. ? mirror : 1.) / r; for (float d = -.12; d < .13; d += .06) o += .2 * g * heard(k, max(r + d, 0.)); } return o; }
// pressure (Pa) and mean square at a point: every source and its reflection from the ground
vec2 sound(vec3 p) { vec2 o = vec2(0.); for (int k = 0; k < count; k++) for (float m = 1.; m > -2.; m -= 2.) { vec3 q = src[k]; q.y *= m; float r = max(distance(p, q), .25), g = on[k] * (m < 0. ? mirror : 1.) / r; if (loud < .5) o.x += g * heard(k, r); o.y += g * g * level[k] * level[k]; } return o; }
`;

export class Scene {
  constructor(canvas) {
    this.canvas = canvas;
    const gl = this.gl = canvas.getContext('webgl2', { antialias: true, alpha: false, powerPreference: 'high-performance' });
    if (!gl) throw Error('this browser has no WebGL 2');
    gl.getExtension('OES_texture_float_linear');
    this.show = { kind: 0, ground: true, upright: false, car: true, gas: true, labels: true };
    this.eye = { yaw: -.72, tilt: .30, far: 4.4, to: [-.15, .72, -.35] }; this.goal = null;
    this.solid = program(gl, `layout(location=0) in vec3 p; layout(location=1) in vec3 n; uniform mat4 pv, m; out vec3 w, nn; void main() { vec4 q = m * vec4(p, 1.); w = q.xyz; nn = mat3(m) * (n / vec3(dot(m[0].xyz,m[0].xyz), dot(m[1].xyz,m[1].xyz), dot(m[2].xyz,m[2].xyz))); gl_Position = pv * q; }`,
      LIGHT + `in vec3 w, nn; uniform vec3 eye; uniform vec4 color; uniform vec3 glow; uniform float rim; out vec4 o; void main() { vec3 to = normalize(eye - w), n = normalize(nn); if (dot(n, to) < 0.) n = -n; float e = pow(1. - abs(dot(n, to)), 2.); o = vec4(lit(color.rgb, n, to) + glow, min(1., color.a + rim * e)); }`);
    this.tube = program(gl, `layout(location=0) in vec3 c; layout(location=1) in vec3 n; layout(location=2) in vec4 a; uniform mat4 pv; uniform sampler2D cells; uniform float swell; out vec3 w, nn; out float at; flat out float kind;
      vec4 cell(float x) { int i = int(floor(x)); return mix(texelFetch(cells, ivec2(i, 0), 0), texelFetch(cells, ivec2(i + 1, 0), 0), fract(x)); }
      void main() { vec4 s = cell(min(a.x, a.w - .001)); float r = a.y * (1. + swell * clamp(s.x / 1e5, -.6, 1.6)); w = c + n * r; nn = n; at = min(a.x, a.w - .001); kind = a.z; gl_Position = pv * vec4(w, 1.); }`,
      MAPS + LIGHT + `in vec3 w, nn; in float at; flat in float kind; uniform sampler2D cells; uniform vec3 eye; uniform int show; uniform float front; out vec4 o;
      vec4 cell(float x) { int i = int(floor(x)); return mix(texelFetch(cells, ivec2(i, 0), 0), texelFetch(cells, ivec2(i + 1, 0), 0), fract(x)); }
      void main() { vec3 to = normalize(eye - w), n = normalize(nn); float e = 1. - abs(dot(n, to));
        if (kind > .5) { o = vec4(vec3(.5,.49,.46), (.05 + .35 * e * e) * front); return; }
        vec4 s = cell(at); vec3 c = paint(s, show); if (dot(n, to) < 0.) n = -n; c = lit(c * 1.35, n, to); c = mix(c, vec3(1.,.93,.55) * 1.4, clamp(s.w, 0., 1.) * .9);
        o = vec4(c, front > .5 ? .10 + .75 * e * e * e : 1.); }`);
    this.dots = program(gl, `layout(location=0) in vec4 p; uniform mat4 pv; uniform float size; out float a; void main() { gl_Position = pv * vec4(p.xyz, 1.); a = p.w; gl_PointSize = clamp(size / gl_Position.w, 1.5, 7.); }`,
      `in float a; out vec4 o; void main() { float d = length(gl_PointCoord - .5) * 2.; if (d > 1.) discard; o = vec4(1., 1., .96, a * (1. - d * d)); }`);
    this.line = program(gl, `layout(location=0) in vec3 p; uniform mat4 pv; void main() { gl_Position = pv * vec4(p, 1.); }`, `uniform vec4 color; out vec4 o; void main() { o = color; }`);
    // the sound field: a flat net whose points rise and fall with the pressure
    this.field = program(gl, WAVES + `layout(location=0) in vec2 p; uniform mat4 pv; uniform vec3 mid, ax, ay; uniform float lift; out vec3 w; void main() { w = mid + ax * p.x + ay * p.y; vec3 q = w; if (loud < .5 && lift > 0.) { float v = smoothed(w) / full; q += normalize(cross(ay, ax)) * lift * v / (1. + abs(v)); } gl_Position = pv * vec4(q, 1.); }`,
      WAVES + MAPS + `in vec3 w; uniform vec3 mid, eye; uniform float reach, veil; out vec4 o; void main() { vec2 s = sound(w); float edge = 1. - smoothstep(.7, 1., length(w - mid) / reach);
        if (loud > .5) { float db = 10. * log(max(s.y, 1e-12) / 4e-10) / log(10.), x = clamp((db - 60.) / 60., 0., 1.); float ring = smoothstep(.10, .0, abs(fract(db / 6.) - .5) * 2. / max(fwidth(db / 6.) * 12., .1)); o = vec4(heat(x * .9), edge * (.08 + .62 * x) + .10 * ring * edge); return; }
        float v = s.x / full, a = abs(v) / (1. + abs(v)); vec3 c = two(sign(v) * min(1., a * 1.5)); o = vec4(c, edge * veil * clamp(.10 + 1.5 * a, 0., .88)); }`);
    const S = (s, p = [3, 3]) => mesh(gl, s[0], p, s[1]);
    this.box = S(box()); this.can = S(pulled(40, () => 1)); this.open = S(pulled(40, () => 1, false)); this.ball = S(ball());
    this.rotor = S(pulled(72, a => 1 + .30 * Math.cos(3 * a))); this.pulley = S(pulled(180, a => 1 + .018 * Math.cos(36 * a)));
    const N = 380, g = [], ix = []; for (let j = 0; j <= N; j++) for (let i = 0; i <= N; i++) { g.push(i / N * 2 - 1, j / N * 2 - 1); if (i < N && j < N) { const k = j * (N + 1) + i; ix.push(k, k + 1, k + N + 1, k + 1, k + N + 2, k + N + 1); } } this.net = mesh(gl, g, [2], ix);
    this.points = mesh(gl, new Float32Array(1800 * 4), [4]);
    const tex = (w, h, f, k) => { const t = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t); gl.texStorage2D(gl.TEXTURE_2D, 1, f, w, h); for (const [a, b] of [[gl.TEXTURE_MIN_FILTER, k], [gl.TEXTURE_MAG_FILTER, k], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, a, b); return t; };
    this.cells = tex(WIDE, 1, gl.RGBA32F, gl.NEAREST); this.past = tex(PAST, SOURCES, gl.R32F, gl.NEAREST);
    this.grab();
  }

  grab() {
    const c = this.canvas, e = this.eye, on = new Map(); let gap = 0;
    c.addEventListener('contextmenu', x => x.preventDefault());
    c.addEventListener('pointerdown', x => { c.setPointerCapture(x.pointerId); on.set(x.pointerId, [x.clientX, x.clientY, x.button || x.shiftKey]); this.goal = null; gap = 0; });
    for (const k of ['pointerup', 'pointercancel']) c.addEventListener(k, x => on.delete(x.pointerId));
    c.addEventListener('pointermove', x => {
      const o = on.get(x.pointerId); if (!o) return; const dx = x.clientX - o[0], dy = x.clientY - o[1]; o[0] = x.clientX; o[1] = x.clientY;
      if (on.size === 2) { const [a, b] = [...on.values()], d = Math.hypot(a[0] - b[0], a[1] - b[1]); if (gap) this.zoom(gap / d); gap = d; return; }
      if (o[2]) { const k = e.far / c.clientHeight * .9, r = [Math.cos(e.yaw), 0, -Math.sin(e.yaw)]; e.to = V.add(e.to, V.add(V.mul(r, -dx * k), [0, dy * k, 0])); }
      else { e.yaw -= dx * .006; e.tilt = Math.max(-.2, Math.min(1.5, e.tilt + dy * .006)); }
    });
    c.addEventListener('wheel', x => { x.preventDefault(); this.goal = null; this.zoom(Math.exp(x.deltaY * .001)); }, { passive: false });
    c.addEventListener('keydown', x => { const k = { ArrowLeft: [-.08, 0], ArrowRight: [.08, 0], ArrowUp: [0, .06], ArrowDown: [0, -.06] }[x.key]; if (k) { e.yaw += k[0]; e.tilt = Math.max(-.2, Math.min(1.5, e.tilt + k[1])); this.goal = null; x.preventDefault(); } else if (x.key === '+' || x.key === '-') this.zoom(x.key === '+' ? .9 : 1.1); });
  }
  zoom(k) { this.eye.far = Math.max(.45, Math.min(30, this.eye.far * k)); }
  look(name) {
    this.only = name === 'cylinders'; // the rest steps back
    const k = this.crank ?? [0, .5, -1.3];
    this.goal = { engine: { yaw: -.62, tilt: .28, far: 2.0, to: [0, k[1] + .28, k[2]] }, cylinders: { yaw: -.55, tilt: .42, far: 1.25, to: [-.02, k[1] + .13, k[2]] }, exhaust: { yaw: -1.05, tilt: .5, far: 4.3, to: [-.3, .6, -.1] }, car: { yaw: -.72, tilt: .36, far: 7.5, to: [0, .7, 0] }, waves: { yaw: -.6, tilt: .75, far: 17, to: [0, 0, 0] } }[name];
  }

  // ---- engine data arrived
  setup(meta) {
    const gl = this.gl, E = meta.engine, v = E.view ?? {}, place = E.place; this.meta = meta; this.E = E;
    const k = this.crank = v.crank ?? V.sub(place.block.pos, [0, .15, 0]), n = E.cylinders, r = E.stroke / 2, l = E.rod, rows = Math.ceil(n / 2), gap = E.bore * 1.17;
    this.deck = r + l + .04 + E.stroke / (E.compression - 1);
    const lean = Math.PI / 4;
    this.cyl = Array.from({ length: n }, (_, i) => { const left = i % 2 === 0, a = left ? Math.PI / 2 + lean : Math.PI / 2 - lean, z = k[2] + (Math.floor(i / 2) - (rows - 1) / 2) * gap + (left ? -.012 : .012), u = [Math.cos(a), Math.sin(a), 0]; return { a, u, side: [left ? u[1] : -u[1], left ? -u[0] : u[0], 0], base: [k[0], k[1], z] }; });
    this.long = rows * gap;
    const top = d => this.cyl.map(c => V.add(V.add(c.base, V.mul(c.u, this.deck + d)), [0, 0, 0]));
    const heads = top(.045), outer = (i, d) => { const c = this.cyl[i], o = c.u[0] < 0 ? [-.707, -.707, 0] : [.707, -.707, 0]; return V.add(heads[i], V.mul(o, d)); };
    const nodes = v.nodes ?? {}, names = meta.nodes; this.nodes = names.map((x, i) => nodes[x] ?? [i % 2 ? .4 : -.4, .3, k[2] + .4 + .3 * i]);
    const thr = this.thr = v.throttle ?? V.add(place.intake.pos, [0, 0, .28]), plen = this.plen = v.plenum ?? V.add(k, [0, .37, 0]);
    // ways of the pipes: intake mouth, runners, then the exhaust
    const ways = [[place.intake.pos, thr]], dia = [[E.intake.mouth_d, E.intake.throat_d]];
    this.cyl.forEach((c, i) => { const s = Math.sign(c.u[0]), z = c.base[2]; ways.push([[plen[0] + s * .05, plen[1], plen[2] + (z - plen[2]) * .92], V.add(outer(i, -.05), [s * -.015, .035, 0]), outer(i, -.012)]); dia.push([E.intake.runner_d, E.valve.in_port]); });
    this.names = ['intake mouth', ...this.cyl.map((_, i) => 'runner ' + (i + 1))];
    const liner = [];
    E.exhaust.pipes.forEach((p, i) => {
      const end = (t, first) => { if (t.startsWith('cyl:')) return outer(+t.slice(4) - 1, .012); if (t.startsWith('open:')) return place[t.slice(5)]?.pos ?? [0, .3, 2.2]; return this.nodes[names.indexOf(t)] ?? [0, .3, 0]; };
      const a = end(p.from), b = end(p.to), way = [a];
      if (p.from.startsWith('cyl:')) { const j = +p.from.slice(4) - 1, s = Math.sign(this.cyl[j].u[0]); way.push(outer(j, .07), V.mix(V.add(outer(j, .10), [s * .02, -.05, 0]), b, .35)); } else way.push(...(v.routes?.[p.from] ?? []));
      way.push(b); ways.push(way); this.names.push(p.from.startsWith('cyl:') ? 'header ' + p.from.slice(4) : `pipe ${p.from} – ${p.to.replace('open:', '')}`);
      dia.push(typeof p.d === 'number' ? [p.d, p.d] : p.d); if (p.liner) liner.push([ways.length - 1, p.liner]);
    });
    const wide = (d, x) => { const q = Array.isArray(d[0]) ? d : d.map((y, i) => [i / (d.length - 1), y]); let o = q[0][1]; for (let i = 1; i < q.length; i++) if (x >= q[i - 1][0]) o = q[i - 1][1] + (q[i][1] - q[i - 1][1]) * Math.min(1, (x - q[i - 1][0]) / Math.max(q[i][0] - q[i - 1][0], 1e-6)); return o; };
    const D = [], I = []; this.pipes = []; let first = 0;
    const add = (way, d, kind, cells, at, x0 = 0, x1 = 1) => {
      const m = Math.max(16, Math.round(cells * 3 * (x1 - x0))), w = smoothPath(way, 400).pts, R = 18; let nx = null, k0 = D.length / 10;
      for (let i = 0; i <= m; i++) {
        const x = x0 + (x1 - x0) * i / m, f = x * 399, j = Math.min(398, Math.floor(f)), c = V.mix(w[j], w[j + 1], f - j), t = V.norm(V.sub(w[Math.min(399, j + 2)], w[Math.max(0, j - 1)]));
        nx = V.norm(nx ? V.sub(nx, V.mul(t, V.dot(nx, t))) : V.cross(t, Math.abs(t[1]) < .9 ? [0, 1, 0] : [1, 0, 0])); const ny = V.cross(t, nx);
        for (let q = 0; q <= R; q++) { const a = q / R * 2 * Math.PI, nn = V.add(V.mul(nx, Math.cos(a)), V.mul(ny, Math.sin(a))); D.push(...c, ...nn, at + Math.max(0, x * cells - .5), kind ? d / 2 : wide(d, x) / 2 + .0015, kind, at + cells - 1); if (i < m && q < R) { const s = k0 + i * (R + 1) + q; I.push(s, s + 1, s + R + 1, s + 1, s + R + 2, s + R + 1); } }
      }
      return w;
    };
    ways.forEach((way, i) => { const c = meta.cells[i], pts = add(way, dia[i], 0, c, first); this.pipes.push({ first, cells: c, pts, r: x => wide(dia[i], x) / 2, len: i === 0 ? E.intake.mouth_len : i <= n ? E.intake.runner_len[(i - 1) % E.intake.runner_len.length] : E.exhaust.pipes[i - 1 - n].len }); first += c; });
    for (const [i, q] of liner) add(ways[i], q[2], 1, meta.cells[i], this.pipes[i].first, q[0], q[1]);
    this.total = first; this.tubes?.free(); this.tubes = mesh(gl, D, [3, 3, 4], I);
    // sources of the sound field: one per place
    const at = []; this.row = meta.groups.map(g => { let i = at.findIndex(s => V.len(V.sub(s.pos, g.pos)) < .05); if (i < 0) { i = at.length; at.push({ pos: g.pos, stem: g.stem }); } return Math.min(i, SOURCES - 1); });
    this.src = at.slice(0, SOURCES); this.level = new Float32Array(SOURCES); this.stemsOn = { exhaust: 1, intake: 1, mech: 1, body: 1 }; this.metal = { shell: 0, floor: 0, rattle: 0 };
    gl.bindTexture(gl.TEXTURE_2D, this.past); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, PAST, SOURCES, gl.RED, gl.FLOAT, new Float32Array(PAST * SOURCES));
    this.gas = Array.from({ length: 1800 }, () => this.seed({})); this.lines?.free(); this.outline(); this.soft = null;
    this.speedAvg = null;
  }
  seed(g) { let x = Math.random() * this.total, i = 0; while (i < this.pipes.length - 1 && x > this.pipes[i].cells) x -= this.pipes[i++].cells; const a = Math.random() * 6.283, r = Math.sqrt(Math.random()) * .75; return Object.assign(g, { i, x: Math.random(), a: Math.cos(a) * r, b: Math.sin(a) * r }); }

  outline() {
    const L = [], seg = (...p) => { for (let i = 1; i < p.length; i++) L.push(...p[i - 1], ...p[i]); };
    // side view of the car (z, y), and rings for the wheels
    const roof = [[-2.33, .72], [-2.25, .93], [-.62, 1.02], [.12, 1.40], [.62, 1.43], [1.9, 1.02], [2.33, .98], [2.33, .55]], sill = [[-2.33, .72], [-2.33, .45], [-1.83, .42]], under = [[-.92, .36], [.92, .36]], tail = [[1.83, .42], [2.33, .55]];
    for (const s of [-1, 1]) {
      const X = (z, y) => [s * (y > 1.05 ? .93 - (y - 1.02) * .72 : .90), y, z], put = q => seg(...q.map(([z, y]) => X(z, y)));
      put(roof); put(sill); put(under); put(tail); put([[-.62, 1.02], [1.9, 1.02]]);
      for (const z of [-1.37, 1.37]) { const ring = (r, x) => seg(...Array.from({ length: 41 }, (_, i) => [s * x, .37 + Math.sin(i * Math.PI / 20) * r, z + Math.cos(i * Math.PI / 20) * r])); ring(.37, .92); ring(.205, .92); seg(...Array.from({ length: 21 }, (_, i) => [s * .9, .37 + Math.sin(i * Math.PI / 20) * .46, z + Math.cos(i * Math.PI / 20) * .46])); }
    }
    for (const [z, y] of [[-2.33, .72], [-2.25, .93], [-.62, 1.02], [.12, 1.40], [.62, 1.43], [1.9, 1.02], [2.33, .98], [2.33, .55]]) { const x = y > 1.05 ? .93 - (y - 1.02) * .72 : .90; seg([-x, y, z], [x, y, z]); }
    this.lines = mesh(this.gl, L, [3]);
  }

  // dry sound of all groups, for the waves
  hear(start, sound, groups) {
    const gl = this.gl, n = sound.length / groups, rows = new Float32Array(n * SOURCES);
    for (let g = 0; g < groups; g++) { const r = this.row[g]; for (let i = 0; i < n; i++) rows[r * n + i] += sound[g * n + i]; const m = this.meta.groups[g].name; if (m in this.metal) { let s = 0; for (let i = 0; i < n; i++) s += sound[g * n + i] ** 2; this.metal[m] += (Math.sqrt(s / n) - this.metal[m]) * Math.min(1, n / 2400); } }
    const w = Math.min(1, n / 2400);
    this.src.forEach((_, r) => { let s = 0; for (let i = 0; i < n; i++) s += rows[r * n + i] ** 2; this.level[r] = Math.sqrt(this.level[r] ** 2 + (s / n - this.level[r] ** 2) * w); });
    gl.bindTexture(gl.TEXTURE_2D, this.past); gl.pixelStorei(gl.UNPACK_ROW_LENGTH, n);
    for (let i = 0; i < n;) { const x = (start + i) % PAST, m = Math.min(n - i, PAST - x); gl.pixelStorei(gl.UNPACK_SKIP_PIXELS, i); gl.texSubImage2D(gl.TEXTURE_2D, 0, x, 0, m, SOURCES, gl.RED, gl.FLOAT, rows); i += m; }
    gl.pixelStorei(gl.UNPACK_ROW_LENGTH, 0); gl.pixelStorei(gl.UNPACK_SKIP_PIXELS, 0);
  }

  // colour of gas in a cylinder: its pressures are a hundred times those in the pipes
  gasColor(p, t, v) {
    const lerp = (a, b, x) => a.map((q, i) => q + (b[i] - q) * x), step = (a, b, x) => { x = Math.max(0, Math.min(1, (x - a) / (b - a))); return x * x * (3 - 2 * x); };
    if (this.show.kind === 1) { const x = Math.max(0, Math.min(1, (t - 290) / 2300)); return x < .5 ? lerp([.17, .16, .19], [.72, .20, .07], x * 2) : lerp([.72, .20, .07], [1, .9, .62], x * 2 - 1); }
    if (this.show.kind === 2) return [.30, .31, .32];
    const x = Math.log10(Math.max(p, 1e4) / P0) / 1.9, a = Math.min(1, Math.abs(x)), c = x > 0 ? lerp([.93, .36, .16], [1, .8, .42], step(.55, 1, a)) : lerp([.16, .47, .86], [.62, .9, 1], step(.55, 1, a));
    return lerp([.30, .31, .32], c, step(0, .5, a));
  }

  // ---- one picture. f = {now, speed, dt (s of engine time since the last picture), s: scalars by name, cyl(i, name), node, cells}
  draw(f) {
    const { gl, canvas: c, eye: e } = this, dpr = Math.min(devicePixelRatio || 1, 2), W = Math.round(c.clientWidth * dpr), H = Math.round(c.clientHeight * dpr);
    if (c.width !== W || c.height !== H) { c.width = W; c.height = H; }
    if (this.goal) { const g = this.goal; let d = 0; for (const k of ['yaw', 'tilt', 'far']) { const x = (g[k] - e[k]) * .14; e[k] += x; d += Math.abs(x); } e.to = V.mix(e.to, g.to, .14); if (d < 1e-4) this.goal = null; }
    const eye = V.add(e.to, V.mul([Math.sin(e.yaw) * Math.cos(e.tilt), Math.sin(e.tilt), Math.cos(e.yaw) * Math.cos(e.tilt)], e.far));
    const pv = this.pv = M.mul(M.lens(.75, W / H, .05, 80), M.view(eye, e.to));
    gl.viewport(0, 0, W, H); gl.clearColor(.055, .058, .062, 1); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT); gl.enable(gl.DEPTH_TEST); gl.disable(gl.BLEND); gl.depthMask(true);
    if (!f) return;
    const slow = f.speed <= .13, E = this.E, s = f.s;
    // at full speed the waves are far too quick to see: show the mean of the last pictures
    const live = f.cells; if (!this.soft || this.soft.length !== live.length) this.soft = Float32Array.from(live);
    const k = slow ? 1 : .22; for (let i = 0; i < live.length; i++) this.soft[i] += (live[i] - this.soft[i]) * k;
    gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, this.cells); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, this.total, 1, gl.RGBA, gl.FLOAT, this.soft);
    gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, this.past); gl.activeTexture(gl.TEXTURE0);

    const glass = [], use = (q) => { gl.useProgram(q.p); gl.uniformMatrix4fv(q.u.pv, false, pv); if (q.u.eye) gl.uniform3fv(q.u.eye, eye); };
    const paint = (g, m, col, a = 1, glow = [0, 0, 0], rim = 0) => { const u = this.solid.u; gl.uniformMatrix4fv(u.m, false, m); gl.uniform4f(u.color, ...col, a); gl.uniform3fv(u.glow, glow); gl.uniform1f(u.rim, rim); gl.bindVertexArray(g.vao); gl.drawElements(gl.TRIANGLES, g.n, gl.UNSIGNED_INT, 0); };
    // block, rocking on its mounts (drawn eight times as far)
    const K = this.crank, rock = M.mul(M.move([K[0], K[1] + 8 * s.engine_heave, K[2]]), M.mul(M.turnZ(8 * s.engine_roll), M.move(V.mul(K, -1))));
    const put = (g, m, ...r) => paint(g, M.mul(rock, m), ...r), later = (g, m, ...r) => glass.push([g, M.mul(rock, m), ...r]);
    const STEEL = [.56, .57, .58], DARK = [.24, .25, .26], CAST = [.36, .37, .37], ALU = [.70, .70, .68], along = (p, a, b, r) => M.span([p[0], p[1], a], [p[0], p[1], b], r);
    use(this.solid);
    const L = this.long / 2, zf = K[2] - L, zr = K[2] + L, r = E.stroke / 2, l = E.rod, B = E.bore / 2;
    put(this.can, along(K, zf - .10, zr + .06, .030), STEEL);
    for (let i = 0; i < this.cyl.length; i++) {
      const y = this.cyl[i], phi = f.cyl(i, 'phi'), p = f.cyl(i, 'p'), t = f.cyl(i, 't'), th = y.a + phi, pin = V.add(y.base, [Math.cos(th) * r, Math.sin(th) * r, 0]);
      const h = r * Math.cos(phi) + Math.sqrt(l * l - (r * Math.sin(phi)) ** 2), at = d => V.add(y.base, V.mul(y.u, d)), wrist = at(h), crown = at(h + .04), deck = at(this.deck);
      const bore = (a, b, w) => M.frame(V.mul(y.side, w), V.sub(b, a), [0, 0, w], a);
      put(this.can, along(pin, y.base[2] - .013, y.base[2] + .013, .027), STEEL);
      const web = M.frame([Math.cos(th) * (r + .075), Math.sin(th) * (r + .075), 0], [-Math.sin(th) * .075, Math.cos(th) * .075, 0], [0, 0, .012], V.add(K, [Math.cos(th) * (r - .025) / 2, Math.sin(th) * (r - .025) / 2, 0])); web[14] = y.base[2] + (i % 2 ? .021 : -.021); put(this.box, web, DARK);
      const rd = V.sub(wrist, pin), rn = V.norm(rd); put(this.box, M.frame(V.mul([-rn[1], rn[0], 0], .026), rd, [0, 0, .015], V.mix(pin, wrist, .5)), STEEL);
      put(this.can, bore(at(h - .022), crown, B * .985), ALU, 1);
      // burning gas glows; the spark is a point at the plug
      const b = f.cyl(i, 'burnt'), fire = b > 0 ? .25 + 3 * b * (1 - b) : 0, col = this.gasColor(p, t);
      later(this.can, bore(V.add(crown, V.mul(y.u, .0005)), deck, B * .98), col, .62, [fire * .75, fire * .42, fire * .10]);
      if (b > 0 && b < .12) put(this.ball, M.move(V.add(deck, V.mul(y.side, .012)), [.007, .007, .007]), [1, 1, 1], 1, [1, 1, 1]);
      later(this.open, bore(at(.075), deck, B * 1.03), [.62, .66, .70], .05, [0, 0, 0], .45);
      later(this.can, bore(deck, at(this.deck + .012), B * 1.12), CAST, .28, [0, 0, 0], .2);
      for (const [v, z, d] of [['lift_in', -1, E.valve.in_d], ['lift_ex', 1, E.valve.ex_d]]) { const q = Math.max(0, f.cyl(i, v)), o = V.add([0, 0, z * B * .48], V.mul(y.u, -q)), c = z < 0 ? [.55, .68, .80] : [.80, .60, .50], sh = V.add(o, [0, 0, 0]); put(this.can, bore(V.add(at(this.deck - .003), sh), V.add(at(this.deck + .003), sh), d / 2 * .84), c, 1); put(this.can, bore(V.add(deck, sh), V.add(at(this.deck + .105), sh), .0042), c); }
    }
    // flywheel, starter, front pulleys and belt
    (this.only ? later : put)(this.pulley, M.mul(M.move([K[0], K[1], zr + .075]), M.mul(M.turnZ(s.theta), M.mul(M.turnX(Math.PI / 2), M.move([0, 0, 0], [.175, .018, .175])))), DARK, this.only ? .12 : 1);
    put(this.box, M.mul(M.move([K[0], K[1], zr + .10]), M.mul(M.turnZ(s.theta), M.move([.09, 0, 0], [.12, .02, .006]))), ALU);
    const on = s.starter; put(this.can, along([K[0] + .205, K[1] - .03], zr - .16, zr + .055, .036), on > .1 ? [.95, .62, .20] : CAST, 1, [on * .25, on * .12, 0]);
    put(this.pulley, along([K[0] + .205, K[1] - .03], zr + .06, zr + .085, .026), STEEL);
    const blow = E.intake.blower, T = this.thr, Q = this.plen; let up = place => place;
    if (blow && !this.only) {
      const by = Math.max(Q[1] + .13, (T[1] + Q[1]) / 2), z0 = K[2] - .20, z1 = K[2] + .20, R = .052, rc = .058, a = s.blower_angle, rp = .085, rq = Math.min(.14, rp / blow.ratio), front = zf - .09;
      for (const g of [-1, 1]) put(this.rotor, M.mul(M.move([K[0] + g * rc, by, z0]), M.mul(M.turnZ(g < 0 ? a : -a), M.mul(M.turnX(Math.PI / 2), M.move([0, 0, 0], [R, z1 - z0, R])))), g < 0 ? ALU : [.58, .60, .60]);
      later(this.box, M.move([K[0], by, K[2]], [.27, .165, .44]), this.gasColor(s.map, s.plenum_t), .13, [0, 0, 0], .15);
      const crankZ = front - .012, wheel = (p, rr, an) => { put(this.pulley, M.mul(M.move([p[0], p[1], crankZ - .02]), M.mul(M.turnZ(an), M.mul(M.turnX(Math.PI / 2), M.move([0, 0, 0], [rr, .045, rr])))), DARK); put(this.box, M.mul(M.move([p[0], p[1], crankZ - .023]), M.mul(M.turnZ(an), M.move([rr * .45, 0, 0], [rr * .8, .014, .006]))), ALU); };
      wheel([K[0], K[1]], rp, s.theta); wheel([K[0], by], rq, a);
      for (const g of [-1, 1]) put(this.box, M.span([K[0] + g * rp, K[1], crankZ], [K[0] + g * rq, by, crankZ], .008, .042).map((x, i) => i >= 12 ? x + [(g * (rq - rp)) / 2, (by - K[1]) / 2, 0, 0][i - 12] : x), [.13, .13, .13]);
      later(this.box, M.move([T[0], (T[1] + by + .08) / 2, T[2]], [.17, Math.max(.05, T[1] - by - .02), .17]), this.gasColor(s.upper_p, s.upper_t), .35, [0, 0, 0], .2);
    }
    if (!this.only) later(this.box, M.move(Q, [.17, .09, this.long * .98]), this.gasColor(s.map, s.plenum_t), .42, [0, 0, 0], .2);
    // throttle plate
    if (!this.only) { const m = E.place.intake.pos, d = V.norm(V.sub(m, T)), q = V.norm(V.cross(d, Math.abs(d[1]) < .9 ? [0, 1, 0] : [1, 0, 0])), n = V.cross(q, d), an = s.throttle * 1.45, x = V.add(V.mul(d, Math.cos(an)), V.mul(n, Math.sin(an))), z = V.cross(q, x), w = E.intake.throat_d / 2 * .94; put(this.can, M.frame(V.mul(q, w), V.mul(x, .004), V.mul(z, w), V.add(T, V.mul(d, .06))), [.86, .72, .36]); }
    // joints of the exhaust
    this.nodes.forEach((p, i) => paint(this.ball, M.move(p, [.052, .052, .052]), this.jointColor(f.node(i))));
    // loose shield on the stack, its gap drawn 40 times as wide
    const op = E.exhaust.pipes.find(p => p.to.startsWith('open:')), end = E.place[op.to.slice(5)]; if (Math.abs(end.pos[0]) > .8) paint(this.box, M.move([end.pos[0] - .075 - 40 * Math.min(.002, Math.max(0, s.shield_gap)), 1.15, end.pos[2]], [.004, .55, .11]), [.50, .42, .36], 1, [.6, .4, .2].map(x => x * Math.min(1, this.metal.rattle * 6)));

    // pipes: far half solid, near half as glass, so that one looks into them
    use(this.tube); gl.uniform1i(this.tube.u.cells, 0); gl.uniform1i(this.tube.u.show, this.show.kind); gl.uniform1f(this.tube.u.swell, .28); gl.uniform1f(this.tube.u.front, 0);
    gl.bindVertexArray(this.tubes.vao); gl.enable(gl.CULL_FACE); gl.cullFace(this.inner ??= this.facing()); if (!this.only) gl.drawElements(gl.TRIANGLES, this.tubes.n, gl.UNSIGNED_INT, 0);
    gl.enable(gl.BLEND); gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA); gl.depthMask(false);
    gl.uniform1f(this.tube.u.front, 1); gl.cullFace(this.inner === gl.FRONT ? gl.BACK : gl.FRONT); gl.drawElements(gl.TRIANGLES, this.tubes.n, gl.UNSIGNED_INT, 0); gl.disable(gl.CULL_FACE);
    if (this.show.gas && f.speed <= .06) this.flow(f, pv, H);
    use(this.solid); const depth = m => -V.len(V.sub(M.at(m, [0, .5, 0]), eye)); glass.sort((a, b) => depth(a[1]) - depth(b[1])).forEach(g => paint(...g));

    if (this.show.car) {
      use(this.line); gl.bindVertexArray(this.lines.vao); gl.uniform4f(this.line.u.color, .62, .64, .66, .34); gl.drawArrays(gl.LINES, 0, this.lines.n);
      use(this.solid); const glow = (v, a) => { const x = Math.min(1, Math.log10(1 + v * a)); return [.95 * x, .55 * x, .2 * x]; }, F = this.metal.floor, G = this.metal.shell;
      for (const [p, z, v] of [[[0, .30, .10], [1.46, .006, 1.9], F], [[0, .99, -1.42], [1.6, .006, 1.5], G], [[0, 1.42, .38], [1.15, .006, .55], G]]) paint(this.box, M.move(p, z), [.40, .41, .42], .06 + .20 * Math.min(1, v * 4), glow(v, 9).map(x => x * .55));
    }
    if (f.ears) for (const p of f.ears) paint(this.ball, M.move(p, [.09, .12, .1]), [.45, .80, .62], .9);

    // the sound around the car
    if (this.show.ground || this.show.upright) {
      use(this.field); const u = this.field.u; gl.uniform1i(u.past, 1); gl.uniform1i(u.count, this.src.length); gl.uniform3fv(u.src, new Float32Array(SOURCES * 3).map((_, i) => this.src[Math.floor(i / 3)]?.pos[i % 3] ?? 0));
      gl.uniform1fv(u.level, this.level); gl.uniform1fv(u.on, new Float32Array(SOURCES).map((_, i) => this.stemsOn[this.src[i]?.stem] ?? 0)); gl.uniform1f(u.loud, slow ? 0 : 1); gl.uniform1f(u.mirror, .85);
      gl.uniform1f(u.now, f.now % (PAST * 1024));
      let sum = 0; this.src.forEach((q, i) => sum += (this.level[i] * this.stemsOn[q.stem]) ** 2); this.full = Math.max(.02, 1.1 * Math.sqrt(sum) / 1.2); gl.uniform1f(u.veil, Math.max(.30, Math.min(1, (e.far - 1.5) / 7))); gl.uniform1f(u.full, this.full);
      gl.bindVertexArray(this.net.vao); const plane = (mid, ax, ay, lift, reach) => { gl.uniform3fv(u.mid, mid); gl.uniform3fv(u.ax, ax); gl.uniform3fv(u.ay, ay); gl.uniform1f(u.lift, lift); gl.uniform1f(u.reach, reach); gl.drawElements(gl.TRIANGLES, this.net.n, gl.UNSIGNED_INT, 0); };
      if (this.show.ground) plane([0, .01, 0], [12, 0, 0], [0, 0, 12], .1 + .4 * Math.min(1, e.far / 9), 12);
      if (this.show.upright) { const x = end.pos[0]; gl.uniform1f(u.veil, .55); plane([x, 3.5, end.pos[2]], [0, 0, 9], [0, 3.5, 0], 0, 9); }
    }
    gl.depthMask(true); gl.bindVertexArray(null);
  }
  // which side of the triangles looks inwards follows from how the tubes were wound
  facing() { return this.gl.FRONT; }
  jointColor([p, t]) { return this.gasColor(P0 + p * 12, t); }

  flow(f, pv, H) {
    const { gl } = this, o = new Float32Array(this.gas.length * 4), c = f.cells;
    this.gas.forEach((g, k) => {
      const p = this.pipes[g.i], j = p.first + Math.min(p.cells - 1, Math.floor(g.x * p.cells)); g.x += c[j * FLOATS + 2] * f.dt / p.len; if (g.x < 0 || g.x > 1) this.seed(g);
      const q = this.pipes[g.i], w = g.x * 399, i = Math.min(398, Math.floor(w)), a = V.mix(q.pts[i], q.pts[i + 1], w - i), t = V.norm(V.sub(q.pts[i + 1], q.pts[i])), x = V.norm(V.cross(t, Math.abs(t[1]) < .9 ? [0, 1, 0] : [1, 0, 0])), y = V.cross(t, x), r = q.r(g.x);
      o.set(V.add(a, V.add(V.mul(x, g.a * r), V.mul(y, g.b * r))), k * 4); o[k * 4 + 3] = .85;
    });
    gl.useProgram(this.dots.p); gl.uniformMatrix4fv(this.dots.u.pv, false, pv); gl.uniform1f(this.dots.u.size, H * .0075); gl.bindBuffer(gl.ARRAY_BUFFER, this.points.vb); gl.bufferSubData(gl.ARRAY_BUFFER, 0, o); gl.bindVertexArray(this.points.vao); gl.drawArrays(gl.POINTS, 0, this.gas.length);
  }
  // place of a point on the page, or null behind the eye
  onPage(p) { const m = this.pv, w = m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15]; if (w < .05) return null; const q = M.at(m, p); return [(q[0] / w * .5 + .5) * this.canvas.clientWidth, (.5 - q[1] / w * .5) * this.canvas.clientHeight]; }
  labels() {
    if (this.eye.far > 9) return [['intake mouth', this.E.place.intake.pos], ['exhaust mouth', this.pipes.at(-1).pts[399]], ['listener', V.add(this.ears?.[0] ?? [0, 0, 0], [0, .3, 0])]];
    const K = this.crank, E = this.E, o = [['crankshaft', V.add(K, [0, -.09, 0])], ['throttle', V.add(this.thr, [.1, .05, 0])], ['starter', [K[0] + .24, K[1] - .06, K[2] + this.long / 2 - .05]]];
    if (E.intake.blower && !this.only) o.push(['blower', [K[0] + .15, (this.thr[1] + this.plen[1]) / 2 + .05, K[2]]]);
    this.cyl.forEach((c, i) => o.push([String(i + 1), V.add(c.base, V.mul(c.u, this.deck + .13))]));
    E.exhaust.pipes.forEach((p, i) => { const q = this.pipes[this.pipes.length - E.exhaust.pipes.length + i]; if (!p.from.startsWith('cyl:')) o.push([p.liner ? 'silencer' : `front pipe ${p.from}`, q.pts[p.liner ? Math.round((p.liner[0] + p.liner[1]) * 200) : 150]]); if (p.to.startsWith('open:')) o.push(['exhaust mouth', q.pts[399]]); });
    o.push(['intake mouth', E.place.intake.pos]); return o;
  }
}
