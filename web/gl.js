// Small WebGL2 helpers: matrices (column by column), shapes, programs. No library.
export const V = {
  add: (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]], sub: (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]],
  mul: (a, k) => [a[0] * k, a[1] * k, a[2] * k], dot: (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2],
  cross: (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]],
  len: a => Math.hypot(a[0], a[1], a[2]), norm: a => V.mul(a, 1 / (V.len(a) || 1)), mix: (a, b, t) => V.add(V.mul(a, 1 - t), V.mul(b, t)),
};
export const M = {
  // axes x, y, z (their lengths are the scale) and origin
  frame: (x, y, z, o) => [...x, 0, ...y, 0, ...z, 0, ...o, 1],
  move: (o, s = [1, 1, 1]) => M.frame([s[0], 0, 0], [0, s[1], 0], [0, 0, s[2]], o),
  turnZ: a => M.frame([Math.cos(a), Math.sin(a), 0], [-Math.sin(a), Math.cos(a), 0], [0, 0, 1], [0, 0, 0]),
  turnX: a => M.frame([1, 0, 0], [0, Math.cos(a), Math.sin(a)], [0, -Math.sin(a), Math.cos(a)], [0, 0, 0]),
  mul(a, b) { const o = new Array(16); for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) o[c * 4 + r] = a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3]; return o; },
  at: (m, p) => [0, 1, 2].map(r => m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]),
  view(eye, to) { const z = V.norm(V.sub(eye, to)), x = V.norm(V.cross([0, 1, 0], z)), y = V.cross(z, x); return [x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0, -V.dot(x, eye), -V.dot(y, eye), -V.dot(z, eye), 1]; },
  lens(fov, aspect, n, f) { const k = 1 / Math.tan(fov / 2); return [k / aspect, 0, 0, 0, 0, k, 0, 0, 0, 0, (f + n) / (n - f), -1, 0, 0, 2 * f * n / (n - f), 0]; },
  // unit shape along y stretched from a to b
  span(a, b, w, d = w) { const y = V.sub(b, a), n = V.norm(y), h = Math.abs(n[2]) < .9 ? [0, 0, 1] : [1, 0, 0], x = V.norm(V.cross(n, h)), z = V.cross(x, n); return M.frame(V.mul(x, w), y, V.mul(z, d), a); },
};

export function program(gl, vs, fs) {
  const p = gl.createProgram();
  for (const [t, s] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]]) {
    const o = gl.createShader(t); gl.shaderSource(o, '#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler2D;\n' + s); gl.compileShader(o);
    if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(o)); gl.attachShader(p, o);
  }
  gl.linkProgram(p); if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(p));
  const u = {}; for (let i = 0; i < gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i++) { const n = gl.getActiveUniform(p, i).name; u[n.replace('[0]', '')] = gl.getUniformLocation(p, n); }
  return { p, u };
}
// `parts`: attribute sizes in order, interleaved
export function mesh(gl, data, parts, index) {
  const vao = gl.createVertexArray(), vb = gl.createBuffer(), ib = index && gl.createBuffer(), step = parts.reduce((a, b) => a + b, 0) * 4;
  gl.bindVertexArray(vao); gl.bindBuffer(gl.ARRAY_BUFFER, vb); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(data), gl.DYNAMIC_DRAW);
  let o = 0; parts.forEach((n, i) => { gl.enableVertexAttribArray(i); gl.vertexAttribPointer(i, n, gl.FLOAT, false, step, o); o += n * 4; });
  if (index) { gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib); gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint32Array(index), gl.STATIC_DRAW); }
  gl.bindVertexArray(null);
  return { vao, vb, ib, n: index ? index.length : data.length * 4 / step, free() { gl.deleteVertexArray(vao); gl.deleteBuffer(vb); if (ib) gl.deleteBuffer(ib); } };
}

// ---- shapes: position, normal; round ones have radius 1 around y from 0 to 1
export function box() {
  const d = [], ix = [];
  for (let a = 0; a < 3; a++) for (const s of [-1, 1]) {
    const n = [0, 0, 0], k = d.length / 6; n[a] = s;
    for (const [u, v] of [[-.5, -.5], [.5, -.5], [.5, .5], [-.5, .5]]) { const p = [0, 0, 0]; p[a] = s * .5; p[(a + 1) % 3] = u; p[(a + 2) % 3] = v; d.push(...p, ...n); }
    ix.push(...(s > 0 ? [0, 1, 2, 0, 2, 3] : [0, 2, 1, 0, 3, 2]).map(i => i + k));
  }
  return [d, ix];
}
// closed outline r(angle) pulled along y; caps optional
export function pulled(n, r, caps = true) {
  const d = [], ix = [], P = i => { const a = i / n * 2 * Math.PI, q = r(a); return [Math.cos(a) * q, Math.sin(a) * q]; };
  for (let i = 0; i <= n; i++) {
    const [x, z] = P(i), [x0, z0] = P(i - .5), [x1, z1] = P(i + .5), nn = V.norm([z1 - z0, 0, -(x1 - x0)]);
    d.push(x, 0, z, ...nn, x, 1, z, ...nn); if (i < n) { const k = i * 2; ix.push(k, k + 1, k + 2, k + 1, k + 3, k + 2); }
  }
  if (caps) for (const y of [0, 1]) {
    const k = d.length / 6, s = y ? 1 : -1; d.push(0, y, 0, 0, s, 0);
    for (let i = 0; i <= n; i++) { const [x, z] = P(i); d.push(x, y, z, 0, s, 0); if (i < n) ix.push(...(y ? [k, k + i + 2, k + i + 1] : [k, k + i + 1, k + i + 2])); }
  }
  return [d, ix];
}
export function ball(n = 16) {
  const d = [], ix = [];
  for (let j = 0; j <= n; j++) for (let i = 0; i <= 2 * n; i++) { const b = j / n * Math.PI, a = i / n * Math.PI, p = [Math.sin(b) * Math.cos(a), Math.cos(b), Math.sin(b) * Math.sin(a)]; d.push(...p, ...p); if (j < n && i < 2 * n) { const k = j * (2 * n + 1) + i, l = k + 2 * n + 1; ix.push(k, k + 1, l, k + 1, l + 1, l); } }
  return [d, ix];
}

// ---- a smooth way through points (centripetal Catmull-Rom), evenly spaced
export function smoothPath(pts, count) {
  const P = [V.sub(V.mul(pts[0], 2), pts[1]), ...pts, V.sub(V.mul(pts.at(-1), 2), pts.at(-2))], fine = [];
  for (let i = 1; i < P.length - 2; i++) {
    const t = [0]; for (let k = 0; k < 3; k++) t.push(t[k] + Math.sqrt(Math.max(V.len(V.sub(P[i + k], P[i + k - 1])), 1e-4)));
    const mix = (a, b, ta, tb, x) => V.add(V.mul(a, (tb - x) / (tb - ta)), V.mul(b, (x - ta) / (tb - ta)));
    for (let s = 0; s < 24; s++) {
      const x = t[1] + (t[2] - t[1]) * s / 24, a1 = mix(P[i - 1], P[i], t[0], t[1], x), a2 = mix(P[i], P[i + 1], t[1], t[2], x), a3 = mix(P[i + 1], P[i + 2], t[2], t[3], x);
      fine.push(mix(mix(a1, a2, t[0], t[2], x), mix(a2, a3, t[1], t[3], x), t[1], t[2], x));
    }
  }
  fine.push(pts.at(-1));
  const s = [0]; for (let i = 1; i < fine.length; i++) s.push(s[i - 1] + V.len(V.sub(fine[i], fine[i - 1])));
  const out = []; let j = 0;
  for (let i = 0; i < count; i++) { const w = s.at(-1) * i / (count - 1); while (j < s.length - 2 && s[j + 1] < w) j++; out.push(V.mix(fine[j], fine[j + 1], Math.min(1, (w - s[j]) / (s[j + 1] - s[j] || 1)))); }
  return { pts: out, len: s.at(-1) };
}

// turning, moving and zooming of the camera `e` = { yaw, tilt, far, to }; `touched`: somebody took hold of it
export function orbit(c, e, [near, far], touched = () => {}) {
  const on = new Map(), zoom = k => { e.far = Math.max(near, Math.min(far, e.far * k)); }, tip = d => { e.tilt = Math.max(-.2, Math.min(1.5, e.tilt + d)); }; let gap = 0;
  c.addEventListener('contextmenu', x => x.preventDefault());
  c.addEventListener('pointerdown', x => { c.setPointerCapture(x.pointerId); on.set(x.pointerId, [x.clientX, x.clientY, x.button || x.shiftKey]); touched(); gap = 0; });
  for (const k of ['pointerup', 'pointercancel']) c.addEventListener(k, x => on.delete(x.pointerId));
  c.addEventListener('pointermove', x => {
    const o = on.get(x.pointerId); if (!o) return; const dx = x.clientX - o[0], dy = x.clientY - o[1]; o[0] = x.clientX; o[1] = x.clientY;
    if (on.size === 2) { const [a, b] = [...on.values()], d = Math.hypot(a[0] - b[0], a[1] - b[1]); if (gap) zoom(gap / d); gap = d; return; }
    if (o[2]) { const k = e.far / c.clientHeight * .9, r = [Math.cos(e.yaw), 0, -Math.sin(e.yaw)]; e.to = V.add(e.to, V.add(V.mul(r, -dx * k), [0, dy * k, 0])); }
    else { e.yaw -= dx * .006; tip(dy * .006); }
  });
  c.addEventListener('wheel', x => { x.preventDefault(); touched(); zoom(Math.exp(x.deltaY * .001)); }, { passive: false });
  c.addEventListener('keydown', x => { const k = { ArrowLeft: [-.08, 0], ArrowRight: [.08, 0], ArrowUp: [0, .06], ArrowDown: [0, -.06] }[x.key]; if (k) { e.yaw += k[0]; tip(k[1]); touched(); x.preventDefault(); } else if (x.key === '+' || x.key === '-') zoom(x.key === '+' ? .9 : 1.1); });
}
