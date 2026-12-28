// The 3D picture of a voice: lungs with their branching airways, larynx with swinging folds, throat, tongue, mouth and nose, and
// the sound around the head. 1 unit = 1 m; the glottis is at 0, 0, 0; the face looks to -z.
// Calculated: pressures, widths, edges of the folds, flow. Drawn around it: skin, bones, cartilage, how the airways lie.
import { V, M, program, mesh, box, pulled, ball, smoothPath, orbit } from './gl.js';

const RATE = 48000, C = 350, PAST = 8192, SOURCES = 3, TREE = 40, NOSE = 12, WIDE = 512;
export const FULL = 1500; // Pa: full colour
const MAPS = `
vec3 two(float x) { float a = clamp(abs(x), 0., 1.); vec3 c = x > 0. ? mix(vec3(.93,.36,.16), vec3(1.,.80,.42), smoothstep(.55,1.,a)) : mix(vec3(.16,.47,.86), vec3(.62,.90,1.), smoothstep(.55,1.,a)); return mix(vec3(.30,.31,.32), c, smoothstep(0.,.5,a)); }
vec3 heat(float x) { x = clamp(x, 0., 1.); return x < .5 ? mix(vec3(.17,.16,.19), vec3(.72,.20,.07), x * 2.) : mix(vec3(.72,.20,.07), vec3(1.,.90,.62), x * 2. - 1.); }
float bend(float x) { return sign(x) * log(1. + 12. * abs(x)) / log(13.); }
`;
const LIGHT = `vec3 lit(vec3 c, vec3 n, vec3 to) { vec3 s = normalize(vec3(-.5,.8,-.45)); float d = .40 + .42 * max(dot(n, s), 0.) + .22 * max(dot(n, to), 0.); return c * d + .10 * pow(max(dot(n, normalize(to + s)), 0.), 28.); }
`;
const mixN = (a, b, t) => a + (b - a) * t, clamp = (x, a, b) => Math.max(a, Math.min(b, x)), smooth = (a, b, x) => { x = clamp((x - a) / (b - a), 0, 1); return x * x * (3 - 2 * x); };
// rows [x, ...values], straight lines in between
const table = (T, x) => { let i = 0; while (i < T.length - 2 && x > T[i + 1][0]) i++; const a = T[i], b = T[i + 1], t = clamp((x - a[0]) / (b[0] - a[0]), 0, 1), s = t * t * (3 - 2 * t) * .6 + t * .4; return a.map((v, k) => mixN(v, b[k], s)); };

// outline of a man from below the ribs to the crown: height, front, back, half width (glottis = 0)
const SKIN = [[-.56, -.100, .100, .170], [-.48, -.104, .102, .163], [-.38, -.110, .106, .172], [-.28, -.108, .106, .192], [-.20, -.088, .100, .204], [-.165, -.070, .090, .188], [-.145, -.060, .080, .148], [-.125, -.054, .070, .090], [-.10, -.048, .063, .061], [-.05, -.046, .060, .055],
  [-.008, -.050, .062, .054], [.008, -.052, .064, .054], [.022, -.052, .067, .055], [.032, -.066, .071, .058], [.041, -.084, .076, .061], [.052, -.089, .081, .064], [.066, -.085, .086, .068], [.077, -.090, .090, .070], [.0855, -.086, .092, .071], [.094, -.0915, .095, .072], [.103, -.087, .098, .073],
  [.120, -.086, .101, .075], [.140, -.083, .104, .077], [.155, -.078, .105, .078], [.172, -.086, .105, .078], [.196, -.084, .102, .077], [.220, -.067, .090, .068], [.238, -.038, .066, .047], [.246, .004, .030, .010]];
// back of the throat, palate, upper teeth, upper lip as z, y
const WALL = [[.0075, .000], [.0095, .012], [.014, .026], [.018, .042], [.020, .060], [.019, .078], [.013, .093], [.001, .103], [-.014, .108], [-.030, .1085], [-.045, .105], [-.057, .097], [-.066, .089], [-.076, .0865], [-.088, .0865]];
const HINGE = [.012, .108]; // z, y of the jaw joint

export class Body {
  constructor(canvas) {
    this.canvas = canvas;
    const gl = this.gl = canvas.getContext('webgl2', { antialias: true, alpha: false, powerPreference: 'high-performance' });
    if (!gl) throw Error('this browser has no WebGL 2');
    this.show = { skin: true, bones: true, tongue: true, waves: true, level: false, air: true, labels: true };
    this.eye = { yaw: 2.05, tilt: .06, far: .66, to: [0, .085, -.02] }; this.goal = null; this.view = 'head';
    // solid things; `w` = how much a point goes with the jaw
    this.solid = program(gl, `layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in float w; uniform mat4 pv, m; uniform float jaw; out vec3 q, nn; out float red;
      vec3 turn(vec3 v, float a) { return vec3(v.x, cos(a) * v.y + sin(a) * v.z, cos(a) * v.z - sin(a) * v.y); }
      void main() { red = max(0., -w); vec4 a = m * vec4(p, 1.); q = a.xyz; nn = mat3(m) * (n / vec3(dot(m[0].xyz,m[0].xyz), dot(m[1].xyz,m[1].xyz), dot(m[2].xyz,m[2].xyz))); vec3 h = vec3(0., ${HINGE[1].toFixed(4)}, ${HINGE[0].toFixed(4)}); if (w > 0.) { q = h + turn(q - h, jaw * w); nn = turn(nn, jaw * w); } gl_Position = pv * vec4(q, 1.); }`,
      LIGHT + `in vec3 q, nn; in float red; uniform vec3 eye; uniform vec4 color; uniform vec3 glow; uniform float rim; out vec4 o; void main() { vec3 to = normalize(eye - q), n = normalize(nn); if (dot(n, to) < 0.) n = -n; float e = pow(1. - abs(dot(n, to)), 2.2); o = vec4(lit(mix(color.rgb, vec3(.72,.30,.29), red), n, to) + glow, min(1., color.a + rim * e)); }`);
    // airways, coloured by the pressure in them
    this.tube = program(gl, `layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in float a; uniform mat4 pv; out vec3 q, nn; out float at; void main() { q = p; nn = n; at = a; gl_Position = pv * vec4(p, 1.); }`,
      MAPS + LIGHT + `in vec3 q, nn; in float at; uniform sampler2D cells; uniform vec3 eye; uniform float front, veil; out vec4 o;
      void main() { int i = int(floor(at)); float s = mix(texelFetch(cells, ivec2(i, 0), 0).r, texelFetch(cells, ivec2(i + 1, 0), 0).r, fract(at)); vec3 to = normalize(eye - q), n = normalize(nn); float e = 1. - abs(dot(n, to)); if (dot(n, to) < 0.) n = -n;
        o = vec4(lit(two(bend(s / ${FULL}.)) * 1.4, n, to), front > .5 ? veil + .75 * e * e * e : 1.); }`);
    this.dots = program(gl, `layout(location=0) in vec4 p; uniform mat4 pv; uniform float size; out float a; void main() { gl_Position = pv * vec4(p.xyz, 1.); a = p.w; gl_PointSize = clamp(size / gl_Position.w, 1.5, 9.); }`, `in float a; out vec4 o; void main() { float d = length(gl_PointCoord - .5) * 2.; if (d > 1.) discard; o = vec4(1., 1., .96, a * (1. - d * d)); }`);
    // waves outside: every opening sends the sound it has just made
    this.field = program(gl, `layout(location=0) in vec2 p; uniform mat4 pv; uniform vec3 mid, ax, ay; out vec3 w; void main() { w = mid + ax * p.x + ay * p.y; gl_Position = pv * vec4(w, 1.); }`,
      MAPS + `in vec3 w; uniform sampler2D past; uniform vec3 src[${SOURCES}], mid; uniform float level[${SOURCES}], now, loud, full, reach, veil; out vec4 o;
      float heard(int k, float r) { float s = now - r * ${(RATE / C).toFixed(3)}, a = floor(s), f = s - a; int i = int(mod(a, ${PAST}.)), j = int(mod(a + 1., ${PAST}.)); return s < 0. ? 0. : mix(texelFetch(past, ivec2(i, k), 0).r, texelFetch(past, ivec2(j, k), 0).r, f); }
      void main() { vec3 h = (w - vec3(0., .13, .012)) / vec3(.082, .125, .104), t = (w - vec3(0., -.30, 0.)) / vec3(.2, .22, .115), k = (w - vec3(0., -.04, .008)) / vec3(.056, .09, .058); if (min(min(dot(h, h), dot(t, t)), dot(k, k)) < 1.) discard; float body = veil * smoothstep(1., 1.5, min(min(dot(h, h), dot(t, t)), dot(k, k)));
        float p = 0., q = 0.; for (int k = 0; k < ${SOURCES}; k++) { float r = max(distance(w, src[k]), .012); if (loud < .5) p += heard(k, r) / r; q += level[k] * level[k] / (r * r); }
        float edge = 1. - smoothstep(.55, 1., length(w - mid) / reach);
        if (loud > .5) { float db = 10. * log(max(q, 1e-14) / 4e-10) / log(10.), x = clamp((db - 45.) / 50., 0., 1.), ring = smoothstep(.10, .0, abs(fract(db / 6.) - .5) * 2. / max(fwidth(db / 6.) * 12., .1)); o = vec4(heat(x * .9), edge * (.02 + .24 * x * x) * step(1e-9, q) + .10 * ring * edge * step(1e-9, q)); o.a *= body; return; }
        float r = distance(w, src[0]), v = p * max(r, .05) / full, a = abs(v) / (1. + abs(v)); o = vec4(two(sign(v) * min(1., a * 1.6)), body * edge * clamp(1.6 * a, 0., .85)); }`);
    const S = (s, p = [3, 3]) => mesh(gl, s[0], p, s[1]);
    this.box = S(box()); this.can = S(pulled(24, () => 1)); this.ball = S(ball(12));
    this.net = mesh(gl, [-1, -1, 1, -1, 1, 1, -1, 1], [2], [0, 1, 2, 0, 2, 3]);
    this.points = mesh(gl, new Float32Array(900 * 4), [4]);
    const tex = (w, h) => { const t = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t); gl.texStorage2D(gl.TEXTURE_2D, 1, gl.R32F, w, h); for (const [a, b] of [[gl.TEXTURE_MIN_FILTER, gl.NEAREST], [gl.TEXTURE_MAG_FILTER, gl.NEAREST], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, a, b); return t; };
    this.cells = tex(WIDE, 1); this.past = tex(PAST, SOURCES); this.level = new Float32Array(SOURCES);
    this.gas = Array.from({ length: 900 }, () => ({ s: Math.random() * 1.25 - .5, a: Math.random() * 6.283, r: Math.sqrt(Math.random()) * .8 }));
    orbit(canvas, this.eye, [.035, 6], () => { this.goal = null; });
  }

  look(name) {
    this.view = name; const k = this.size ?? 1;
    this.goal = { head: { yaw: 2.05, tilt: .06, far: .66, to: [0, .085, -.02] }, mouth: { yaw: 1.70, tilt: .06, far: .27, to: [0, .070, -.022] }, folds: { yaw: 2.85, tilt: 1.12, far: .058, to: [0, .001, -.002] }, lungs: { yaw: 2.75, tilt: .06, far: .85, to: [0, -.20, .01] }, body: { yaw: 2.45, tilt: .10, far: 1.45, to: [0, -.12, 0] }, waves: { yaw: 2.0, tilt: .30, far: 2.6, to: [0, .03, -.45] } }[name];
    if (this.goal) this.goal = { ...this.goal, far: this.goal.far * k, to: V.mul(this.goal.to, k) };
  }

  // a mesh of rings: at(i, j) = [point], i along, j around; normals from the neighbours; `extra` per point
  sheet(m, n, at, extra, closed = true) {
    const P = [], D = [], I = []; for (let i = 0; i <= m; i++) for (let j = 0; j <= n; j++) P.push(at(i, j));
    const g = (i, j) => P[i * (n + 1) + j];
    for (let i = 0; i <= m; i++) for (let j = 0; j <= n; j++) {
      const a = V.sub(g(Math.min(m, i + 1), j), g(Math.max(0, i - 1), j)), b = V.sub(g(i, closed ? (j + 1) % n : Math.min(n, j + 1)), g(i, closed ? (j - 1 + n) % n : Math.max(0, j - 1)));
      D.push(...g(i, j), ...V.norm(V.cross(a, b)), extra(i, j)); if (i < m && j < n) { const k = i * (n + 1) + j; I.push(k, k + 1, k + n + 1, k + 1, k + n + 2, k + n + 1); }
    }
    return [D, I];
  }
  // round rod along points
  rod(pts, r, round = 8, w = 0) { return this.sheet(pts.length - 1, round, (i, j) => { const t = V.norm(V.sub(pts[Math.min(pts.length - 1, i + 1)], pts[Math.max(0, i - 1)])), x = V.norm(V.cross(t, Math.abs(t[1]) < .9 ? [0, 1, 0] : [1, 0, 0])), y = V.cross(t, x), a = j / round * 2 * Math.PI, q = typeof r === 'function' ? r(i / (pts.length - 1)) : r; return V.add(pts[i], V.add(V.mul(x, Math.cos(a) * q), V.mul(y, Math.sin(a) * q))); }, () => w); }
  join(list) { const D = [], I = []; for (const [d, i] of list) { const k = D.length / 7; for (const v of d) D.push(v); for (const v of i) I.push(v + k); } return [D, I]; }
  hold(name, s) { this[name]?.free(); this[name] = mesh(this.gl, s[0], [3, 3, 1], s[1]); }
  // same shape of mesh, new points
  refresh(name, s) { if (!this[name] || this[name].n !== s[1].length) return this.hold(name, s); const { gl } = this; gl.bindBuffer(gl.ARRAY_BUFFER, this[name].vb); gl.bufferSubData(gl.ARRAY_BUFFER, 0, new Float32Array(s[0])); }

  // ---- a voice was chosen
  setup(voice) {
    const gl = this.gl; this.voice = voice; this.size = voice.wanted?.length ? voice.wanted.length / .168 : 1; this.air0 = voice.airways.air;
    const k = this.size, wide = Math.sqrt(k), K = p => [p[0] * wide, p[1] * k, p[2] * wide];
    // skin
    const rows = 150, round = 96, y0 = SKIN[0][0], y1 = SKIN.at(-1)[0];
    this.hold('skin', this.sheet(rows, round, (i, j) => {
      const u = i / rows, y = u < .42 ? mixN(y0, .0, u / .42) : mixN(.0, y1, 1 - (1 - (u - .42) / .58) ** 1.25), [, f, b, w] = table(SKIN, y), a = j / round * 2 * Math.PI, c = Math.cos(a), s = Math.sin(a), sq = v => Math.sign(v) * Math.abs(v) ** .92, top = 1;
      let x = w * sq(s) * top, z = (f + b) / 2 - (b - f) / 2 * sq(c);
      if (c > 0) { const nose = y > .100 && y < .166 ? (y < .114 ? smooth(.100, .114, y) : 1 - ((y - .114) / .052) ** .85) * .025 : 0; z -= Math.max(0, nose) * Math.exp(-((x / (.0105 + .004 * (y < .122))) ** 2)); z += .009 * Math.exp(-(((Math.abs(x) - .032) / .013) ** 2) - ((y - .152) / .010) ** 2); z += .0035 * Math.exp(-(((y - .0855) / .0022) ** 2)) * (Math.abs(x) < .026 ? 1 : 0); }
      const ear = Math.exp(-(((y - .125) / .024) ** 4) - ((z - .012) / .014) ** 4) * .011; x += Math.sign(s) * ear;
      return K([x, y, z]);
    }, (i, j) => { const u = i / rows, y = u < .42 ? mixN(y0, .0, u / .42) : mixN(.0, y1, 1 - (1 - (u - .42) / .58) ** 1.25), c = Math.cos(j / round * 2 * Math.PI); return y < .0855 ? smooth(.012, .045, y) * smooth(-.35, .35, c) : 0; }));
    // windpipe and its branches: `at` = place in the 40 pressures, which count from the lungs up
    const T = voice.airways.tubes, whole = T.reduce((a, t) => a + t[0], 0), cell = d => clamp((1 - d / whole) * TREE - .5, 0, TREE - 1.01), tubes = [], add = (a, b, ra, rb, da, db, n) => { const t = V.norm(V.sub(b, a)), x = V.norm(V.cross(t, Math.abs(t[2]) < .9 ? [0, 0, 1] : [1, 0, 0])), y = V.cross(t, x); tubes.push(this.sheet(n > 12 ? 24 : 2, n, (i, j) => { const u = i / (n > 12 ? 24 : 2), q = j / n * 2 * Math.PI, r = mixN(ra, rb, u); return V.add(V.mix(a, b, u), V.add(V.mul(x, Math.cos(q) * r), V.mul(y, Math.sin(q) * r))); }, i => cell(mixN(da, db, i / (n > 12 ? 24 : 2))))); };
    const fork = [0, -T[0][0], .018 * k], start = [0, -.012 * k, .001]; add(start, fork, T[0][1] / 2, T[0][1] / 2, .012, T[0][0], 20); this.fork = fork; this.trachea = [start, fork];
    let seed = 7; const rnd = () => (seed = seed * 16807 % 2147483647) / 2147483647;
    const lungs = [-1, 1].map(s => ({ mid: [s * .082 * wide, -.245 * k, .012], r: [.060 * wide, .125 * k, .074 * wide] }));
    const grow = (from, dir, flat, g, d, lung) => {
      if (g > 8) return; const [l, dia] = T[g], draw = l * (g === 1 ? 1 : 1.75), to = V.add(from, V.mul(dir, draw)); add(from, to, dia / 2, T[Math.min(g + 1, T.length - 1)][1] / 2 * 1.15, d, d + l, g < 3 ? 12 : g < 6 ? 7 : 5);
      const turn = V.norm(V.cross(dir, flat)), out = V.norm(V.sub(to, lung.mid));
      for (const s of [-1, 1]) { const a = (.62 + .25 * rnd()) * s; let q = V.norm(V.add(V.mul(dir, Math.cos(a)), V.mul(turn, Math.sin(a)))); const e = V.sub(V.add(to, V.mul(q, .02)), lung.mid), far = Math.hypot(e[0] / lung.r[0], e[1] / lung.r[1], e[2] / lung.r[2]); if (far > .8) q = V.norm(V.add(q, V.mul(out, -(far - .6) * 1.8))); grow(to, q, turn, g + 1, d + l, lung); }
    };
    lungs.forEach((l, i) => grow(fork, V.norm([(i ? 1 : -1) * .72, -.72, .02]), [0, 0, 1], 1, T[0][0], l)); this.lungs = lungs;
    this.hold('tree', this.join(tubes));
    this.hold('lobe', this.sheet(28, 36, (i, j) => { const b = i / 28 * Math.PI, a = j / 36 * 2 * Math.PI, y = Math.cos(b), r = Math.sin(b) ** .8 * (1 - .28 * Math.max(0, y)); let x = Math.cos(a) * r, z = Math.sin(a) * r; if (x < 0) x *= .62; return [x, y < 0 ? y * (.86 - .22 * r * r) + .04 : y, z]; }, () => 0));
    // ribs, breastbone, spine
    const bones = []; for (let i = 0; i < 9; i++) { const y = (-.165 - i * .027) * k, w = (.080 + .048 * Math.sin(Math.min(1, (i + 1.5) / 7) * Math.PI / 2)) * wide * 1.06, d = (.052 + .040 * Math.min(1, (i + 1) / 5)) * wide; for (const s of [-1, 1]) bones.push(this.rod(Array.from({ length: 25 }, (_, q) => { const a = q / 24 * (i < 7 ? 2.75 : 2.1) + .16; return [s * Math.sin(a) * w * 1.18, y - .055 * k * Math.sin(a * .5) ** 2 * (1 + i * .06), Math.cos(a) * d + .012]; }), .0036 * wide, 6)); }
    bones.push(this.rod([[0, -.165 * k, -.066 * wide], [0, -.24 * k, -.088 * wide], [0, -.315 * k, -.090 * wide]], .008 * wide, 8));
    for (let i = 0; i < 24; i++) { const y = (.085 - i * .0205) * k, z = (.040 + .030 * smooth(.05, -.25, y / k) - .012 * Math.exp(-(((y / k + .02) / .06) ** 2))) * wide; bones.push(this.rod([[0, y, z], [0, y - .0155 * k, z]], .0125 * wide, 10)); bones.push(this.rod([[0, y - .008, z + .010], [0, y - .016, z + .030 * wide]], .003, 5)); }
    this.hold('bones', this.join(bones));
    // cartilage: rings of the windpipe, cricoid, shield, lid
    const gr = []; for (let y = -.034; y > -T[0][0] + .006; y -= .0078) { const c = V.mix(start, fork, (-y - .012) / (T[0][0] - .012)), r = T[0][1] / 2 + .0016; gr.push(this.rod(Array.from({ length: 23 }, (_, i) => { const a = -Math.PI / 2 + (i / 22 - .5) * 4.9; return [c[0] + Math.cos(a) * r, y, c[2] + Math.sin(a) * r]; }), .0016, 6)); }
    gr.push(this.rod(Array.from({ length: 33 }, (_, i) => { const a = i / 32 * 2 * Math.PI; return [Math.cos(a) * .0125 * wide, (-.0205 + .0035 * Math.sin(a)) * k, Math.sin(a) * .0125 * wide + .002]; }), t => .0022 + .0012 * Math.sin(Math.PI * t) ** 2 * (Math.sin(t * 2 * Math.PI) > 0 ? 1 : 0), 8));
    for (const s of [-1, 1]) gr.push(this.sheet(8, 10, (i, j) => { const u = i / 8, v = j / 10, notch = .008 * Math.exp(-((u / .18) ** 2)); return [s * mixN(.0006, .0195, u ** .85) * wide, mixN(-.0125, .0165 - notch, v) * k, mixN(-.0195 - .003 * Math.sin(v * 3), .0135, u) * wide]; }, () => 0, false));
    this.hold('gristle', this.join(gr));
    const lid = this.sheet(14, 8, (i, j) => { const u = i / 14, v = j / 8 * 2 - 1, w = .0075 * Math.sin(Math.PI * (.12 + .82 * u)) ** .7; return [v * w * wide, (.008 + .034 * u) * k, (-.0125 + .0085 * u * u + .0035 * v * v) * wide]; }, () => 0, false); this.hold('lid', lid);
    // lower jaw and teeth, upper teeth
    const jaw = [], arc = (n, w, d) => { const p = smoothPath([[-w, 0, 0], [-w * .88, d * .55, 0], [-w * .52, d * .92, 0], [0, d * 1.02, 0], [w * .52, d * .92, 0], [w * .88, d * .55, 0], [w, 0, 0]], 2 * n + 1).pts; return Array.from({ length: n }, (_, i) => { const q = p[2 * i + 1], a = p[2 * i], b = p[2 * i + 2]; return [q[0], q[1], Math.atan2(b[1] - a[1], b[0] - a[0])]; }); };
    jaw.push(this.rod(smoothPath([[-.049, .106, .012], [-.049, .080, .014], [-.045, .058, .004], [-.030, .047, -.040], [0, .044, -.068], [.030, .047, -.040], [.045, .058, .004], [.049, .080, .014], [.049, .106, .012]].map(K), 60).pts, t => .0045 + .0025 * Math.sin(Math.PI * t), 8, 1));
    const tooth = (x, y, z, h, w, a) => { const [d, ix] = box(), o = [], c = Math.cos(a), s = -Math.sin(a); for (let i = 0; i < d.length; i += 6) { const u = d[i] * .0063, v = d[i + 2] * .0050; o.push(...K([x + u * c - v * s, y + d[i + 1] * h, z + u * s + v * c]), d[i + 3] * c - d[i + 5] * s, d[i + 4], d[i + 3] * s + d[i + 5] * c, w); } return [o, ix]; };
    this.hold('jaw', this.join([...jaw, ...arc(14, .0225, .038).map(([x, d, a]) => tooth(x, .0755, -.028 - d, .0080, 1, a))])); this.hold('teeth', this.join(arc(14, .0240, .041).map(([x, d, a]) => tooth(x, .0868, -.028 - d, .0090, 0, a))));
    const w = smoothPath(WALL.map(([z, y]) => [0, y * k, z * wide]), 401).pts; this.wall = w;
    // nose: two ways side by side
    this.noseWay = smoothPath([[0, .080, .017], [0, .102, .017], [0, .119, .004], [0, .126, -.018], [0, .126, -.046], [0, .119, -.070], [0, .110, -.087]].map(K), 80).pts;
    this.soft = null; this.wideK = wide;
    gl.bindTexture(gl.TEXTURE_2D, this.past); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, PAST, SOURCES, gl.RED, gl.FLOAT, new Float32Array(PAST * SOURCES)); this.level.fill(0);
  }

  // where the throat runs for these areas (cm2): the back wall and the palate stay, tongue and jaw make the room
  bend(area) {
    const n = area.length, w = this.wall, out = [];
    for (let i = 0; i < n; i++) {
      const t = (i + .5) / n, f = t * 399, j = Math.floor(f), p = V.mix(w[j], w[j + 1], f - j), a = V.norm(V.sub(w[Math.min(400, j + 6)], w[Math.max(0, j - 6)])), into = [0, a[2], -a[1]], A = area[i] * 1e-4;
      // into the bend: towards the tongue
      const side = V.dot(into, V.sub([0, .045 * this.size, -.03], p)) > 0 ? 1 : -1, d = Math.sqrt(4 * A / Math.PI), flat = mixN(1.05, 1.9, smooth(.12, .5, t)), wide = Math.min(.040 * this.wideK, d * flat), h = 4 * A / Math.PI / wide;
      out.push({ t, p, into: V.mul(into, side), h, wide });
    }
    // neighbours share their direction, so that the tube does not kink
    return out.map((s, i) => { let v = [0, 0, 0]; for (let q = -5; q <= 5; q++) v = V.add(v, out[clamp(i + q, 0, n - 1)].into); v = V.norm(v); return { ...s, into: v, mid: V.add(s.p, V.mul(v, s.h / 2)), in: V.add(s.p, V.mul(v, s.h)) }; });
  }
  shape(area, nose) {
    const k = this.size, S = this.way = this.bend(area), n = S.length, R = 20, first = TREE, end = S[n - 1], parts = [];
    parts.push(this.sheet(n - 1, R, (i, j) => { const s = S[i], a = j / R * 2 * Math.PI; return V.add(s.mid, V.add([Math.cos(a) * s.wide / 2, 0, 0], V.mul(s.into, Math.sin(a) * s.h / 2))); }, i => first + Math.min(i, n - 1.01)));
    // pockets beside the larynx
    const f0 = this.voice.tract.sides ?? []; f0.forEach((b, q) => { const s = q % 2 ? 1 : -1, i = clamp(Math.round(b.at / this.voice.wanted.length * n), 0, n - 1), o = S[i].mid, r = Math.sqrt(b.area / Math.PI); parts.push(this.sheet(10, 10, (u, v) => { const x = u / 10, a = v / 10 * 2 * Math.PI, rr = r * (1 - .75 * x ** 3); return V.add(o, [s * (.004 + .0085 * Math.sin(x * 1.9)) + Math.cos(a) * rr * .8, -x * b.length * .95, .002 + Math.sin(a) * rr * .8]); }, () => first + i)); });
    const N = this.voice.nose.d, way = this.noseWay, m = way.length - 1; for (const s of [-1, 1]) parts.push(this.sheet(m, 12, (i, j) => { const t = i / m, x = t * (N.length - 1), q = Math.min(N.length - 2, Math.floor(x)), d = mixN(N[q], N[q + 1], x - q) * 1e-3 / Math.SQRT2, a = j / 12 * 2 * Math.PI, u = V.norm(V.sub(way[Math.min(m, i + 1)], way[Math.max(0, i - 1)])), y = [0, -u[2], u[1]]; return V.add(V.add(way[i], [s * mixN(.001, .0075, smooth(0, .3, t)) * this.wideK, 0, 0]), V.add([Math.cos(a) * d * .38, 0, 0], V.mul(y, Math.sin(a) * d * .62))); }, i => first + n + Math.min(i / m * NOSE, NOSE - 1.01)));
    this.refresh('throat', this.join(parts));
    // tongue: between the inner side of the throat and the floor of the mouth
    const a = Math.floor(n * .24), b = Math.floor(n * .90), q = 34, floor = t => K2([mixN(-.016, -.050, smooth(.05, .9, t)), mixN(.026, .062, smooth(.15, 1, t))]), K2 = ([z, y]) => [0, y * k, z * this.wideK];
    this.refresh('tongue', this.sheet(q, 22, (i, j) => {
      const t = i / q, s = S[Math.round(mixN(a, b, t))], tip = Math.sqrt(Math.max(0, 1 - Math.max(0, (t - .82) / .18) ** 2)) * Math.sqrt(Math.min(1, .15 + t * 8)), top = V.add(s.in, V.mul(s.into, .0006)), f = floor(t), low = V.mix(f, top, .5 * (1 - tip)), up = V.mix(f, top, 1 - .12 * (1 - tip)), c = V.mix(low, up, .5), half = V.mul(V.sub(up, low), .5), e = j / 22 * 2 * Math.PI, w = mixN(.017, .021, Math.sin(Math.PI * t)) * this.wideK * (.25 + .75 * tip), x = Math.cos(e) * w * (1 - .1 * Math.sin(e));
      return V.add(c, V.add([x, 0, 0], V.mul(half, Math.sign(Math.sin(e)) * Math.abs(Math.sin(e)) ** .75)));
    }, () => 0));
    // lips
    const open = end.h / 2, across = end.wide / 2; this.refresh('lips', this.sheet(40, 10, (i, j) => { const u = i / 40 * 2 * Math.PI, e = j / 10 * 2 * Math.PI, r = .0040 * this.wideK * (.40 + .60 * Math.abs(Math.sin(u)) ** .6), o = [Math.cos(u), Math.sin(u)], x = o[0] * (across + r * .6 * Math.cos(e)) , y = o[1] * (open + r) + o[1] * r * Math.cos(e); return V.add(end.mid, [x, -y, r * 1.1 * Math.sin(e) + .003 + .006 * o[0] * o[0]]); }, () => 0));
    // soft palate: hangs down when the nose is open
    const v0 = this.wall[232], drop = nose * .010 * k; this.refresh('palate', this.sheet(16, 10, (i, j) => { const t = i / 16, p = this.wall[Math.round(mixN(330, 178, t))], w = j / 10 * 2 - 1, s = smooth(.45, 1, t); return [w * mixN(.017, .010, s) * this.wideK, p[1] + .0016 - s * drop - .004 * w * w * (1 - s), p[2] - s * drop * .9 + s * .001]; }, () => 0, false));
    this.gape = clamp((S[Math.floor(n * .93)].in[1] < 0 ? 0 : .0775 * k - S[Math.floor(n * .95)].in[1]) / (.075 * k), -.02, .30);
    this.lipsAt = V.add(end.mid, [0, 0, -.002]); this.noseAt = V.add(way[m], [0, -.002, -.002]);
  }
  // half width of the round larynx beside the folds, at z
  well(z) { const [a, b] = this.zFolds ?? [-.0095, .0045], m = (a + b) / 2, r = (b - a) / 2 + .0022; return Math.max(.0012, .0098 * this.wideK * Math.sqrt(Math.max(0, 1 - ((z - m) / r) ** 2))); }
  // both folds from the way of their edges (m); front end at the shield. Pale at the edge, red towards the wall
  folds(f, len, n) {
    const out = [], z0 = -.0095 * this.wideK, thick = this.voice.folds.thick, m = 36; this.zFolds = [z0, z0 + len];
    const edge = (k, u) => { const x = u * n - .5, i = clamp(Math.floor(x), 0, n - 2), t = clamp(x - i, 0, 1), e = mixN(f[k * n + i], f[k * n + i + 1], t); return Math.max(1.5e-5, x < 0 ? e * u * n * 2 : e); };
    const tint = [.9, .8, .55, .3, .05, 0, 0, 0, .05, .2, .55, .8, .95];
    for (let s = 0; s < 2; s++) out.push(this.sheet(m, 12, (i, j) => {
      const u = i / m, z = z0 + u * len, a = edge(s * 2, u), b = edge(s * 2 + 1, u), side = s ? 1 : -1, deep = Math.max(this.well(z), Math.max(a, b) + .0008), c = Math.min(.0013, (deep - b) * .4);
      const P = [[deep, -.0125], [mixN(a, deep, .72), -.0088], [mixN(a, deep, .30), -thick * 1.8], [a + c * .4, -thick * 1.2], [a, -thick * .9], [mixN(a, b, .33), -thick * .62], [mixN(a, b, .67), -thick * .34], [b, -thick * .1], [b + c * .3, .0003], [b + c, .0008], [mixN(b, deep, .5), .0009], [mixN(b, deep, .85), .0003], [deep, -.0006]][j];
      return [side * P[0], P[1], z];
    }, (i, j) => -tint[j], false));
    this.refresh('cords', this.join(out));
    // the wall around them and the false folds above
    if (!this.pit || Math.abs(this.pitLen - len) > 2e-4) {
      this.pitLen = len; const mid = z0 + len / 2, r = len / 2 + .0022, w = .0098 * this.wideK;
      this.hold('pit', this.sheet(16, 40, (i, j) => { const e = j / 40 * 2 * Math.PI, y = mixN(-.030, .016, i / 16), g = 1 + .10 * smooth(.002, .016, y) - .05 * smooth(-.012, -.03, y); return [Math.cos(e) * w * g, y, mid + Math.sin(e) * mixN(w * .95, r, smooth(-.024, -.008, y)) * g]; }, () => 0));
      this.hold('false', this.join([-1, 1].map(q => this.sheet(24, 10, (i, j) => { const u = i / 24, z = z0 + .0006 + u * (len - .0012), d = this.well(z), x = Math.max(.0028 + .0022 * u, d * .52), e = (j / 10 - .5) * Math.PI; return [q * (d - (d - Math.min(x, d - .0004)) * Math.cos(e) ** .8), .0058 + .0021 * Math.sin(e), z]; }, () => 0, false))));
    }
  }

  // dry sound of mouth, nose, skin (Pa at 1 m), for the waves
  hear(start, sound, n) {
    const gl = this.gl; for (let k = 0; k < SOURCES; k++) { let s = 0; for (let i = 0; i < n; i++) s += sound[k * n + i] ** 2; this.level[k] = Math.sqrt(mixN(this.level[k] ** 2, s / n, Math.min(1, n / 2400))); }
    gl.bindTexture(gl.TEXTURE_2D, this.past); gl.pixelStorei(gl.UNPACK_ROW_LENGTH, n);
    for (let i = 0; i < n;) { const x = (start + i) % PAST, m = Math.min(n - i, PAST - x); gl.pixelStorei(gl.UNPACK_SKIP_PIXELS, i); gl.texSubImage2D(gl.TEXTURE_2D, 0, x, 0, m, SOURCES, gl.RED, gl.FLOAT, sound); i += m; }
    gl.pixelStorei(gl.UNPACK_ROW_LENGTH, 0); gl.pixelStorei(gl.UNPACK_SKIP_PIXELS, 0);
  }

  // f = {now, speed, dt (s of voice time), press: Float32Array (airways, throat, nose), edges, slices, len, area, nose, gap (m), air (l), flow (ml/s)}
  draw(f) {
    const { gl, canvas: c, eye: e } = this, dpr = Math.min(devicePixelRatio || 1, 2), W = Math.round(c.clientWidth * dpr), H = Math.round(c.clientHeight * dpr);
    if (c.width !== W || c.height !== H) { c.width = W; c.height = H; }
    const t0 = performance.now(), ease = 1 - Math.exp(-(t0 - (this.seen ?? 0)) / 130); this.seen = t0;
    if (this.goal) { const g = this.goal; let d = 0; for (const k of ['yaw', 'tilt', 'far']) { const x = (g[k] - e[k]) * ease; e[k] += x; d += Math.abs(x); } e.to = V.mix(e.to, g.to, ease); if (d < 1e-4) this.goal = null; }
    const eye = V.add(e.to, V.mul([Math.sin(e.yaw) * Math.cos(e.tilt), Math.sin(e.tilt), Math.cos(e.yaw) * Math.cos(e.tilt)], e.far)), pv = this.pv = M.mul(M.lens(.70, W / H, Math.max(.004, e.far * .06), e.far * 6 + 6), M.view(eye, e.to));
    gl.viewport(0, 0, W, H); gl.clearColor(.055, .058, .062, 1); gl.depthMask(true); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT); gl.enable(gl.DEPTH_TEST); gl.disable(gl.BLEND); gl.disable(gl.CULL_FACE);
    if (!f || !this.voice) return;
    const slow = f.speed < .5, near = this.view === 'folds', k = this.size;
    this.shape(f.area, f.nose); this.folds(f.edges, f.len, f.slices);
    gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, this.past); gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, this.cells); const cells = new Float32Array(WIDE); cells.set(f.press); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, WIDE, 1, gl.RED, gl.FLOAT, cells);
    const use = q => { gl.useProgram(q.p); gl.uniformMatrix4fv(q.u.pv, false, pv); if (q.u.eye) gl.uniform3fv(q.u.eye, eye); }, one = M.move([0, 0, 0]);
    const paint = (g, col, a = 1, rim = 0, glow = [0, 0, 0], m = one) => { const u = this.solid.u; gl.uniformMatrix4fv(u.m, false, m); gl.uniform4f(u.color, ...col, a); gl.uniform3fv(u.glow, glow); gl.uniform1f(u.rim, rim); gl.bindVertexArray(g.vao); gl.drawElements(gl.TRIANGLES, g.n, gl.UNSIGNED_INT, 0); };
    const BONE = [.86, .82, .72], FLESH = [.82, .42, .40], PEARL = [.97, .88, .84], GRISTLE = [.62, .74, .80];
    const loose = V.mul([1, 1, 1], 1); // attribute 2 is 0 for the small shapes
    gl.vertexAttrib1f(2, 0);
    use(this.solid); gl.uniform1f(this.solid.u.jaw, this.gape);
    paint(this.cords, PEARL);
    if (this.show.tongue && !near) { paint(this.tongue, FLESH); paint(this.lips, [.80, .40, .38]); paint(this.palate, [.80, .50, .46]); }
    if (this.show.bones && !near) { paint(this.teeth, [.95, .94, .88]); paint(this.jaw, BONE, 1); }
    // small cartilages that carry the back ends of the folds
    const back = this.zFolds[1]; for (const s of [-1, 1]) paint(this.ball, near ? [.86, .52, .48] : GRISTLE, 1, 0, [0, 0, 0], M.frame([.0017, 0, 0], [s * .0006, .0040 * k, .0008], [0, 0, .0020], [s * (Math.max(0, f.gap) + .0024), .0026, back + .0014]));
    if (near) { paint(this.false, [.80, .42, .40]); gl.enable(gl.CULL_FACE); gl.cullFace(gl.BACK); paint(this.pit, [.70, .33, .31]); gl.disable(gl.CULL_FACE); }
    // airways: far half solid, near half as glass
    use(this.tube); const t = this.tube.u; gl.uniform1i(t.cells, 0); gl.uniform1f(t.veil, .10); gl.enable(gl.CULL_FACE); const both = (g, solid) => { gl.bindVertexArray(g.vao); gl.uniform1f(t.front, solid ? 0 : 1); gl.cullFace(solid ? this.inner ??= this.facing() : this.inner === gl.FRONT ? gl.BACK : gl.FRONT); gl.drawElements(gl.TRIANGLES, g.n, gl.UNSIGNED_INT, 0); };
    if (!near) { both(this.throat, true); both(this.tree, true); }
    gl.enable(gl.BLEND); gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA); gl.depthMask(false);
    if (!near) { both(this.throat, false); both(this.tree, false); } gl.disable(gl.CULL_FACE);
    if (this.show.air) this.blow(f, pv, H);
    use(this.solid); gl.uniform1f(this.solid.u.jaw, this.gape);
    if (this.show.bones) { if (!near) paint(this.bones, BONE, .16, .25); paint(this.gristle, GRISTLE, near ? .05 : .24, near ? .18 : .35); if (!near) paint(this.lid, [.88, .66, .56], .55, .2); }
    const full = clamp(.80 + .20 * f.air / (this.air0 * 1e3), .72, 1.06);
    if (!near) this.lungs.forEach((l, i) => paint(this.lobe, [.86, .52, .50], .09, .38, [0, 0, 0], M.frame([(i ? 1 : -1) * l.r[0] * 1.08 * full, 0, 0], [0, l.r[1] * full, 0], [0, 0, l.r[2] * full], V.add(l.mid, [0, l.r[1] * (1 - full), 0]))));
    if (this.show.skin && !near) paint(this.skin, [.80, .66, .56], e.far < .45 * k ? .045 : .09, .42);
    if (this.show.waves && !near) {
      use(this.field); const u = this.field.u, src = [this.lipsAt, this.noseAt, [0, -.005, -.05 * this.wideK]]; gl.uniform1i(u.past, 1); gl.uniform3fv(u.src, src.flat()); gl.uniform1fv(u.level, this.level); gl.uniform1f(u.now, f.now % (PAST * 1024)); gl.uniform1f(u.loud, slow ? 0 : 1);
      this.full = Math.max(4e-4, 1.3 * Math.hypot(...this.level)); gl.uniform1f(u.full, this.full); gl.bindVertexArray(this.net.vao); gl.uniform1f(u.reach, 1.6); gl.uniform1f(u.veil, clamp(e.far / 2, .22, 1));
      const plane = (ax, ay) => { gl.uniform3fv(u.mid, this.lipsAt); gl.uniform3fv(u.ax, ax); gl.uniform3fv(u.ay, ay); gl.drawElements(gl.TRIANGLES, this.net.n, gl.UNSIGNED_INT, 0); };
      if (this.show.level) plane([1.6, 0, 0], [0, 0, 1.6]); else plane([0, 0, 1.6], [0, 1.6, 0]);
    }
    gl.depthMask(true); gl.bindVertexArray(null);
  }
  facing() { return this.gl.FRONT; }

  // specks in the breath; s: -1 = fork of the windpipe, 0 = glottis, 1 = lips, on to 1.6 outside
  blow(f, pv, H) {
    const { gl } = this, o = new Float32Array(this.gas.length * 4), S = this.way, n = S.length, closed = [...f.area].findIndex((a, i) => i > n * .3 && a < .01), port = this.voice.nose.at / this.voice.wanted.length, hum = closed >= 0 && f.nose > .1, U = closed >= 0 && !hum ? 0 : f.flow * 1e-6, N = this.noseWay, wide = this.voice.nose.port * 2, [a0, b0] = this.trachea, len = this.voice.wanted.length, down = V.len(V.sub(b0, a0)), At = Math.PI / 4 * this.voice.airways.tubes[0][1] ** 2;
    this.gas.forEach((g, i) => {
      let p, x = Math.cos(g.a) * g.r, y = Math.sin(g.a) * g.r, fade = .8;
      // the mouth is shut: through the nose, or nowhere
      if (hum && !g.up && g.s <= 1 && g.s > port && (g.was <= port || Math.random() < f.dt)) { g.up = true; g.s = 0; }
      g.was = g.up ? 0 : g.s;
      if (g.up) {
        g.s += Math.max(0, U) / wide * f.dt / .11; const m = N.length - 1, e = Math.min(1, g.s), q = Math.min(m - 1, Math.floor(e * m)), d = Math.max(0, g.s - 1), side = i % 2 ? 1 : -1; p = V.add(V.mix(N[q], N[q + 1], e * m - q), [side * .006 + x * (.002 + d * .02), y * .004 - d * .05, -d * .03]); fade = .8 * (1 - d / .6);
        if (g.s > 1.6) { g.up = false; g.s = -1 + Math.random() * .1; } o.set(p, i * 4); o[i * 4 + 3] = Math.max(0, fade); return;
      }
      if (g.s < 0) { g.s += U / At * f.dt / down; p = V.add(V.mix(a0, b0, -g.s), [x * .0085 * smooth(0, .12, -g.s + .02), 0, y * .0085]); }
      else if (g.s <= 1) { const still = closed >= 0 && g.s > port, was = g.s; const q = clamp(Math.floor(g.s * n), 0, n - 1), s = S[q]; g.s += U / (s.h * s.wide * .785) * f.dt / len; if (still) g.s = was; const thin = q < 3 ? .25 + .25 * q : 1; p = V.add(s.mid, V.add([x * s.wide / 2 * thin, 0, 0], V.mul(s.into, y * s.h / 2))); }
      else { const e = S[n - 1], d = g.s - 1; g.s += (closed >= 0 ? 1.5 : Math.min(20, Math.max(0, U) / (e.h * e.wide * .785))) * f.dt / len / (1 + 10 * d); p = V.add(e.mid, [x * (e.wide / 2 + d * .05), y * (e.h / 2 + d * .05), -d * .16]); fade = .7 * (1 - d / .6); if (U < 0) g.s = 1; }
      if (g.s > 1.6) { g.s = -1 + Math.random() * .1; } if (g.s < -1) g.s = -1 + Math.random() * .3;
      o.set(p, i * 4); o[i * 4 + 3] = Math.max(0, fade);
    });
    gl.useProgram(this.dots.p); gl.uniformMatrix4fv(this.dots.u.pv, false, pv); gl.uniform1f(this.dots.u.size, H * .0011); gl.bindBuffer(gl.ARRAY_BUFFER, this.points.vb); gl.bufferSubData(gl.ARRAY_BUFFER, 0, o); gl.bindVertexArray(this.points.vao); gl.drawArrays(gl.POINTS, 0, this.gas.length);
  }
  // place of a point on the page, or null behind the eye
  onPage(p) { const m = this.pv, w = m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15]; if (w < .004) return null; const q = M.at(m, p); return [(q[0] / w * .5 + .5) * this.canvas.clientWidth, (.5 - q[1] / w * .5) * this.canvas.clientHeight]; }
  labels() {
    if (!this.way) return []; const k = this.size, S = this.way, n = S.length, at = t => S[clamp(Math.round(t * n), 0, n - 1)];
    if (this.view === 'folds') return [['vocal folds', [.0045, .002, (this.zFolds[0] + this.zFolds[1]) / 2]], ['front', [0, .002, this.zFolds[0] - .002]], ['back', [0, .002, this.zFolds[1] + .009]]];
    const o = [['vocal folds', [0, 0, -.012]], ['windpipe', V.mix(this.trachea[0], this.trachea[1], .6)]];
    if (this.eye.far < 1) o.push(['tongue', V.mix(at(.62).in, [0, .05 * k, -.03], .45)], ['throat', at(.33).mid], ['lips', V.add(this.lipsAt, [0, -.012, -.006])], ['nose', this.noseWay[45]], ['soft palate', V.add(this.wall[215], [0, .004, 0])]);
    if (this.eye.far > .6) o.push(['lungs', V.add(this.lungs[1].mid, [0, .02, -.06])]);
    return o;
  }
}
