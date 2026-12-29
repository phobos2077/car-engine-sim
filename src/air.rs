//! Wind around a car and through its open windows: the car's model is cut into cells, and the air (src/air.cl) flows on the
//! graphics card. Microphones hear pressure as it is, sound and passing eddies together. `air <recipe.json>`, docs/model.md "Wind".
use crate::cl::Gpu;
use crate::json::Json;
use std::path::Path;

type V = [f64; 3];
pub const C: f64 = 343.0;
pub const RHO: f64 = 1.204;
const NU: f64 = 1.5e-5;
const CS: f64 = 0.577_350_269;
const SPONGE: usize = 20;
const EDDY: f64 = 0.12;       // Smagorinsky constant
const CALM: f64 = 0.0001;     // least viscosity in cells and steps: ripples two to four cells long would run on for ever

pub const FLUID: u8 = 0;
const NEAR: u8 = 1;
pub const SOLID: u8 = 2;
const ROAD: u8 = 3;
const FAR: u8 = 4;
const STILL: u8 = 8;

/// Triangles of a glTF model in the car's space, without the nodes whose names start with one of `without`.
pub fn model(path: &Path, without: &[&str]) -> Result<Vec<[V; 3]>, String> {
    let g = Json::parse(&std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?)?;
    let list = |k: &str| g.at(k).map_or(&[][..], |v| v.arr());
    let bins: Vec<Vec<u8>> = list("buffers").iter().map(|b| std::fs::read(path.with_file_name(b.s("uri"))).map_err(|e| e.to_string())).collect::<Result<_, _>>()?;
    let (nodes, acc, views, meshes) = (list("nodes"), list("accessors"), list("bufferViews"), list("meshes"));
    let place = |a: &Json| {
        let v = &views[a.f("bufferView") as usize];
        (v.f("buffer") as usize, (v.f_or("byteOffset", 0.0) + a.f_or("byteOffset", 0.0)) as usize, v.f_or("byteStride", 0.0) as usize, a.f("count") as usize)
    };
    // rows of a 3 x 4 matrix
    type M = [[f64; 4]; 3];
    let turn = |m: &M, p: V| -> V { std::array::from_fn(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3]) };
    let mul = |a: &M, b: &M| -> M { std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum::<f64>() + if c == 3 { a[r][3] } else { 0.0 })) };
    let mut out = vec![];
    let one: M = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
    let mut todo: Vec<(usize, M)> = list("scenes")[0].at("nodes").map_or(&[][..], |v| v.arr()).iter().map(|n| (n.num().unwrap_or(0.0) as usize, one)).collect();
    while let Some((i, up)) = todo.pop() {
        let n = &nodes[i];
        if without.iter().any(|w| n.at("name").and_then(|s| s.str()).is_some_and(|s| s.starts_with(w))) { continue; }
        let or = |k: &str, d: &[f64]| if n.at(k).is_some() { n.nums(k) } else { d.to_vec() };
        let (t, q, s) = (or("translation", &[0.0; 3]), or("rotation", &[0.0, 0.0, 0.0, 1.0]), or("scale", &[1.0; 3]));
        let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
        let m = mul(&up, &[
            [(1.0 - 2.0 * (y * y + z * z)) * s[0], 2.0 * (x * y - z * w) * s[1], 2.0 * (x * z + y * w) * s[2], t[0]],
            [2.0 * (x * y + z * w) * s[0], (1.0 - 2.0 * (x * x + z * z)) * s[1], 2.0 * (y * z - x * w) * s[2], t[1]],
            [2.0 * (x * z - y * w) * s[0], 2.0 * (y * z + x * w) * s[1], (1.0 - 2.0 * (x * x + y * y)) * s[2], t[2]],
        ]);
        for c in n.at("children").map_or(&[][..], |v| v.arr()) { todo.push((c.num().unwrap_or(0.0) as usize, m)); }
        let Some(mesh) = n.at("mesh").and_then(|v| v.num()) else { continue };
        for p in meshes[mesh as usize].at("primitives").map_or(&[][..], |v| v.arr()) {
            let (b, from, stride, count) = place(&acc[p.f("attributes.POSITION") as usize]);
            let stride = if stride == 0 { 12 } else { stride };
            let f = |o: usize| f32::from_le_bytes(bins[b][o..o + 4].try_into().unwrap()) as f64;
            let pos: Vec<V> = (0..count).map(|i| turn(&m, [f(from + i * stride), f(from + i * stride + 4), f(from + i * stride + 8)])).collect();
            let a = &acc[p.f("indices") as usize];
            let (b, from, _, count) = place(a);
            let wide = a.f("componentType") as usize == 5125;
            let at = |i: usize| if wide { u32::from_le_bytes(bins[b][from + 4 * i..][..4].try_into().unwrap()) as usize } else { u16::from_le_bytes(bins[b][from + 2 * i..][..2].try_into().unwrap()) as usize };
            for t in 0..count / 3 { out.push([pos[at(3 * t)], pos[at(3 * t + 1)], pos[at(3 * t + 2)]]); }
        }
    }
    Ok(out)
}

pub struct Grid { pub n: [usize; 3], pub from: V, pub cell: f64, pub kind: Vec<u8> }
impl Grid {
    pub fn new(from: V, to: V, cell: f64) -> Grid {
        let n: [usize; 3] = std::array::from_fn(|k| ((to[k] - from[k]) / cell).round() as usize);
        Grid { n, from, cell, kind: vec![FLUID; n[0] * n[1] * n[2]] }
    }
    pub fn at(&self, i: [usize; 3]) -> usize { i[0] + self.n[0] * (i[1] + self.n[1] * i[2]) }
    pub fn middle(&self, i: [usize; 3]) -> V { std::array::from_fn(|k| self.from[k] + (i[k] as f64 + 0.5) * self.cell) }
    fn index(&self, p: V) -> [usize; 3] { std::array::from_fn(|k| (((p[k] - self.from[k]) / self.cell).floor().max(0.0) as usize).min(self.n[k] - 1)) }
    fn each(&mut self, lo: V, hi: V, mut f: impl FnMut(V, &mut u8)) {
        let (a, b) = (self.index(lo), self.index(hi));
        for z in a[2]..=b[2] { for y in a[1]..=b[1] { for x in a[0]..=b[0] {
            let (i, p) = (self.at([x, y, z]), self.middle([x, y, z]));
            f(p, &mut self.kind[i]);
        } } }
    }
    /// Every cell a triangle touches becomes solid (separating axes), so sheets have no holes.
    pub fn sheet(&mut self, t: &[V; 3]) {
        let h = 0.5 * self.cell;
        let lo: V = std::array::from_fn(|k| t.iter().map(|p| p[k]).fold(f64::MAX, f64::min));
        let hi: V = std::array::from_fn(|k| t.iter().map(|p| p[k]).fold(f64::MIN, f64::max));
        let sub = |a: V, b: V| -> V { std::array::from_fn(|k| a[k] - b[k]) };
        let cross = |a: V, b: V| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let dot = |a: V, b: V| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let e = [sub(t[1], t[0]), sub(t[2], t[1]), sub(t[0], t[2])];
        let mut axes = vec![cross(e[0], e[1])];
        for s in e { for k in 0..3 { let mut u = [0.0; 3]; u[k] = 1.0; axes.push(cross(u, s)); } }
        self.each(lo, hi, |m, kind| {
            let v = t.map(|p| sub(p, m));
            let apart = axes.iter().any(|&a| {
                let r = h * (a[0].abs() + a[1].abs() + a[2].abs());
                let d = v.map(|p| dot(p, a));
                d[0].min(d[1]).min(d[2]) > r || d[0].max(d[1]).max(d[2]) < -r
            });
            if !apart { *kind = SOLID; }
        });
    }
    pub fn ellipsoid(&mut self, c: V, r: V) {
        self.each(std::array::from_fn(|k| c[k] - r[k]), std::array::from_fn(|k| c[k] + r[k]), |p, kind| {
            if (0..3).map(|k| ((p[k] - c[k]) / r[k]).powi(2)).sum::<f64>() < 1.0 { *kind = SOLID; }
        });
    }
    /// What the outer air does not reach is filled; then edges, road and the cells beside walls are marked.
    pub fn finish(&mut self, still: Option<(V, V)>) {
        let n = self.n;
        let mut wet = vec![false; self.kind.len()];
        let first = self.at([1, n[1] - 2, 1]);
        let mut todo = vec![first];
        wet[first] = true;
        while let Some(i) = todo.pop() {
            let (x, y, z) = (i % n[0], i / n[0] % n[1], i / (n[0] * n[1]));
            let mut go = |on: bool, j: usize| if on && !wet[j] && self.kind[j] == FLUID { wet[j] = true; todo.push(j); };
            go(x > 0, i.wrapping_sub(1)); go(x + 1 < n[0], i + 1);
            go(y > 0, i.wrapping_sub(n[0])); go(y + 1 < n[1], i + n[0]);
            go(z > 0, i.wrapping_sub(n[0] * n[1])); go(z + 1 < n[2], i + n[0] * n[1]);
        }
        for (k, w) in self.kind.iter_mut().zip(&wet) { if !w { *k = SOLID; } }
        for z in 0..n[2] { for y in 0..n[1] { for x in 0..n[0] {
            let i = self.at([x, y, z]);
            if y == 0 { self.kind[i] = ROAD } else if x == 0 || z == 0 || x + 1 == n[0] || y + 1 == n[1] || z + 1 == n[2] { self.kind[i] = FAR }
        } } }
        for z in 1..n[2] - 1 { for y in 1..n[1] - 1 { for x in 1..n[0] - 1 {
            let i = self.at([x, y, z]);
            if self.kind[i] != FLUID { continue; }
            let wall = (0..27).any(|k| { let k = self.at([x + k % 3 - 1, y + k / 3 % 3 - 1, z + k / 9 - 1]); matches!(self.kind[k] & 7, SOLID | ROAD) });
            if wall { self.kind[i] = NEAR; }
        } } }
        if let Some((lo, hi)) = still { self.each(lo, hi, |_, k| if *k < SOLID { *k |= STILL }); }
    }
    /// The nearest cell with air.
    pub fn free(&self, p: V) -> usize {
        let c = self.index(p);
        for r in 0..12isize {
            let mut best = (f64::MAX, 0);
            for dz in -r..=r { for dy in -r..=r { for dx in -r..=r {
                let i: [isize; 3] = [c[0] as isize + dx, c[1] as isize + dy, c[2] as isize + dz];
                if (0..3).any(|k| i[k] < 0 || i[k] >= self.n[k] as isize) { continue; }
                let i = i.map(|v| v as usize);
                let (m, j) = (self.middle(i), self.at(i));
                let d = (0..3).map(|k| (m[k] - p[k]).powi(2)).sum::<f64>();
                if self.kind[j] & 7 <= NEAR && d < best.0 { best = (d, j); }
            } } }
            if best.0 < f64::MAX { return best.1; }
        }
        0
    }
}

pub struct Flow<'a> {
    gpu: &'a Gpu, state: crate::cl::Buf, steps: [crate::cl::Kernel; 2], ears: crate::cl::Kernel, out: crate::cl::Buf, points: usize, hold: usize, cells: usize,
    /// seconds a step takes in life, and m/s of one unit of speed
    pub dt: f64,
    pub unit: f64,
}
impl<'a> Flow<'a> {
    /// `wind`: m/s across (x) and along (z).
    pub fn new(gpu: &'a Gpu, g: &Grid, wind: [f64; 2], points: &[usize]) -> Result<Flow<'a>, String> {
        let dt = g.cell * CS / C;
        let unit = g.cell / dt;
        let tau = 0.5 + 3.0 * (NU * dt / (g.cell * g.cell)).max(CALM);
        let n = g.kind.len();
        let src = format!("#define NX {}\n#define NY {}\n#define NZ {}\n#define N {n}\n#define TAU {tau:.9}f\n#define CS2 {:.6}f\n#define SPONGE {SPONGE}\n{}", g.n[0], g.n[1], g.n[2], EDDY * EDDY, include_str!("air.cl"));
        let p = gpu.program(&src)?;
        let (state, kind) = (gpu.buffer(n * 19 * 4)?, gpu.buffer(n)?);
        gpu.write(kind, &g.kind)?;
        let w = wind.map(|v| (v / unit) as f32);
        let mut ks = vec![];
        for name in ["start", "even", "odd"] {
            let k = gpu.kernel(&p, name)?;
            gpu.arg(&k, 0, state)?; gpu.arg(&k, 1, kind)?; gpu.arg(&k, 2, w[0])?; gpu.arg(&k, 3, w[1])?;
            ks.push(k);
        }
        gpu.run(&ks[0], n)?;
        let hold = if points.len() > 1000 { 1 } else { 64 };
        let (list, out) = (gpu.buffer(points.len() * 4)?, gpu.buffer(points.len() * 16 * hold)?);
        gpu.write(list, &points.iter().map(|&p| p as u32).collect::<Vec<_>>())?;
        let ears = gpu.kernel(&p, "listen")?;
        gpu.arg(&ears, 0, state)?; gpu.arg(&ears, 1, list)?; gpu.arg(&ears, 2, out)?;
        let odd = ks.pop().unwrap();
        let even = ks.pop().unwrap();
        gpu.finish()?;
        Ok(Flow { gpu, state, steps: [even, odd], ears, out, points: points.len(), hold, cells: n, dt, unit })
    }
    /// `pairs` times two steps. Calls `hear` with (pressure in Pa, velocity in m/s) of all points every two steps, or not at all.
    pub fn run(&self, pairs: usize, mut hear: Option<&mut dyn FnMut(&[[f32; 4]])>) -> Result<(), String> {
        let mut buf = vec![0.0f32; self.points * 4 * self.hold];
        let (pa, ms) = ((RHO * C * C) as f32, self.unit as f32);
        let mut held = 0;
        for i in 0..pairs {
            if hear.is_some() {
                self.gpu.arg(&self.ears, 3, (held * self.points) as u32)?;
                self.gpu.run(&self.ears, self.points)?;
                held += 1;
            }
            for s in &self.steps { self.gpu.run(s, self.cells)?; }
            if held == self.hold || i + 1 == pairs {
                if let (Some(f), true) = (&mut hear, held > 0) {
                    self.gpu.read(self.out, &mut buf)?;
                    for r in buf[..held * self.points * 4].chunks(self.points * 4) {
                        let v: Vec<[f32; 4]> = r.chunks(4).map(|c| [c[0] * pa, c[1] * ms, c[2] * ms, c[3] * ms]).collect();
                        f(&v);
                    }
                }
                held = 0;
            } else if i % 16 == 15 { self.gpu.finish()?; } // short pieces: the screen stays usable
        }
        self.gpu.finish()
    }
    pub fn state(&self) -> crate::cl::Buf { self.state }
}

/// The car of a recipe in its box of air.
pub fn grid(r: &Json, base: &Path) -> Result<Grid, String> {
    let corner = |k: &str| -> Result<V, String> { <V>::try_from(r.nums(k)).map_err(|_| format!("three numbers expected in {k}")) };
    let mut g = Grid::new(corner("from")?, corner("to")?, r.f("cell"));
    let without: Vec<&str> = r.at("without").map_or(vec![], |v| v.arr().iter().filter_map(|s| s.str()).collect());
    if let Some(m) = r.at("model").and_then(|m| m.str()) { for t in model(&base.join(m), &without)? { g.sheet(&t); } }
    for b in r.at("bodies").map_or(&[][..], |v| v.arr()) {
        let v = |k: &str| <V>::try_from(b.nums(k)).map_err(|_| format!("three numbers expected in {k}"));
        g.ellipsoid(v("at")?, v("size")?);
    }
    let still = if r.at("cabin").is_some() { let c = r.nums("cabin"); Some(([c[0], c[1], c[2]], [c[3], c[4], c[5]])) } else { None };
    g.finish(still);
    Ok(g)
}

/// Runs a recipe for one speed; writes what the microphones heard: <name>.f32 (all points, four numbers each, every two steps) and <name>.json.
pub fn take(r: &Json, base: &Path, speed: f64, yaw: f64, name: &Path) -> Result<(), String> {
    let g = grid(r, base)?;
    let gpu = Gpu::new()?;
    let mics = r.at("ears").map_or(&[][..], |v| v.arr());
    let points: Vec<usize> = mics.iter().map(|m| { let v = m.nums("at"); g.free([v[0], v[1], v[2]]) }).collect();
    let a = yaw.to_radians();
    let f = Flow::new(&gpu, &g, [speed * a.sin(), speed * a.cos()], &points)?;
    let count = g.kind.iter().filter(|k| **k & 7 < SOLID).count();
    eprintln!("{}: {:?} = {:.1} M cells, {:.1} M with air, step {:.1} us", gpu.name, g.n, g.kind.len() as f64 / 1e6, count as f64 / 1e6, f.dt * 1e6);
    let pairs = |s: f64| (s / f.dt / 2.0) as usize;
    let t = std::time::Instant::now();
    f.run(pairs(r.f_or("settle", 0.3)), None)?;
    let mut out: Vec<u8> = vec![];
    f.run(pairs(r.f_or("secs", 1.0)), Some(&mut |v: &[[f32; 4]]| for p in v { for x in p { out.extend(x.to_le_bytes()); } }))?;
    eprintln!("{:.0} s for {:.2} s of air", t.elapsed().as_secs_f64(), r.f_or("settle", 0.3) + r.f_or("secs", 1.0));
    std::fs::write(name.with_extension("f32"), &out).map_err(|e| e.to_string())?;
    // a look at it: speed in two planes
    let cut = |axis: usize, at: f64| -> Result<(), String> {
        let k = ((at - g.from[axis]) / g.cell) as usize;
        let (u, v) = if axis == 0 { (2, 1) } else { (2, 0) };
        let mut cells = vec![];
        for b in 0..g.n[v] { for a in 0..g.n[u] { let mut i = [0; 3]; i[axis] = k; i[u] = a; i[v] = b; cells.push(g.at(i)); } }
        let f2 = f.look(&cells)?;
        let mut o: Vec<u8> = vec![];
        for (c, p) in cells.iter().zip(&f2) { for x in if g.kind[*c] & 7 >= SOLID && g.kind[*c] & 7 != FAR { [f32::NAN; 4] } else { *p } { o.extend(x.to_le_bytes()); } }
        std::fs::write(name.with_extension(format!("cut{axis}_{}x{}", g.n[u], g.n[v])), &o).map_err(|e| e.to_string())
    };
    for c in r.at("cuts").map_or(&[][..], |v| v.arr()) { let c = c.arr(); cut(c[0].num().unwrap() as usize, c[1].num().unwrap())?; }
    let info = Json::obj(vec![("rate", Json::Num(0.5 / f.dt)), ("points", Json::Num(points.len() as f64)), ("speed", Json::Num(speed)), ("yaw", Json::Num(yaw))]);
    std::fs::write(name.with_extension("json"), info.text()).map_err(|e| e.to_string())
}

impl Flow<'_> {
    /// Pressure and velocity of any cells right now (after a whole pair of steps).
    pub fn look(&self, cells: &[usize]) -> Result<Vec<[f32; 4]>, String> {
        let g = self.gpu;
        let (list, out) = (g.buffer(cells.len() * 4)?, g.buffer(cells.len() * 16)?);
        g.write(list, &cells.iter().map(|&p| p as u32).collect::<Vec<_>>())?;
        g.arg(&self.ears, 1, list)?; g.arg(&self.ears, 2, out)?; g.arg(&self.ears, 3, 0u32)?;
        g.run(&self.ears, cells.len())?;
        let mut b = vec![0.0f32; cells.len() * 4];
        g.read(out, &mut b)?;
        Ok(b.chunks(4).map(|c| [c[0] * (RHO * C * C) as f32, c[1] * self.unit as f32, c[2] * self.unit as f32, c[3] * self.unit as f32]).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_box_is_solid_and_an_open_one_is_not() {
        for open in [false, true] {
            let mut g = Grid::new([0.0; 3], [1.0; 3], 0.05);
            for axis in 0..3 { for side in [0.3, 0.7] {
                if open && axis == 0 && side > 0.5 { continue; }
                let p = |a: f64, b: f64| { let mut v = [0.0; 3]; v[axis] = side; v[(axis + 1) % 3] = a; v[(axis + 2) % 3] = b; v };
                g.sheet(&[p(0.3, 0.3), p(0.7, 0.3), p(0.3, 0.7)]);
                g.sheet(&[p(0.7, 0.7), p(0.7, 0.3), p(0.3, 0.7)]);
            } }
            g.finish(None);
            assert_eq!(g.kind[g.at([10, 10, 10])] & 7 >= SOLID, !open);
        }
    }

    /// A round bar across the wind sheds vortices at 0.2 x speed / diameter (0.18 to 0.23 measured, a little more in a channel).
    #[test]
    #[ignore = "needs a graphics card, half a minute"]
    fn bar_hums_as_measured() {
        let mut g = Grid::new([0.0; 3], [1.4, 2.0, 2.6], 0.0125);
        let d = 0.15;
        g.ellipsoid([0.7, 1.0, 0.8], [1000.0, d / 2.0, d / 2.0]);
        g.finish(None);
        let gpu = Gpu::new().unwrap();
        let ears = [g.free([0.7, 1.0, 1.1])];
        let u = 30.0;
        let f = Flow::new(&gpu, &g, [0.0, u], &ears).unwrap();
        f.run((0.12 / f.dt / 2.0) as usize, None).unwrap();
        let mut x = vec![];
        f.run((0.4 / f.dt / 2.0) as usize, Some(&mut |v: &[[f32; 4]]| x.push(v[0][2] as f64))).unwrap();
        let p = crate::wind::Psd::of(&x, 0.5 / f.dt, x.len() / 2);
        let best = (20..400).max_by(|a, b| (p.at(*a as f64) * *a as f64).total_cmp(&(p.at(*b as f64) * *b as f64))).unwrap() as f64;
        let st = best * d / u;
        assert!((0.16..0.27).contains(&st), "{best} Hz, Strouhal {st:.3}");
    }

    /// A drop of pressure runs through resting air at the speed of sound.
    #[test]
    #[ignore = "needs a graphics card"]
    fn sound_is_as_fast_as_sound() {
        // a duct full of air at rest; the wind at its open end pushes a wave into it
        let mut g = Grid::new([0.0; 3], [0.5, 0.5, 4.0], 0.02);
        let n = g.n;
        for i in 0..g.kind.len() { let (x, y) = (i % n[0], i / n[0] % n[1]); if (x < 4 || x + 4 >= n[0] || y < 4 || (y + 4 >= n[1])) && (3..n[2] - 3).contains(&(i / (n[0] * n[1]))) { g.kind[i] = SOLID; } }
        g.finish(Some(([0.0; 3], [0.5, 0.5, 4.0])));
        let gpu = Gpu::new().unwrap();
        let ears = [g.free([0.25, 0.25, 1.0]), g.free([0.25, 0.25, 1.6])];
        let f = Flow::new(&gpu, &g, [0.0, 3.0], &ears).unwrap();
        let mut x: Vec<[f64; 2]> = vec![];
        f.run((0.006 / f.dt / 2.0) as usize, Some(&mut |v: &[[f32; 4]]| x.push([v[0][0] as f64, v[1][0] as f64]))).unwrap();
        // half of the front's height
        let at = |k: usize| { let top = x.iter().map(|v| v[k].abs()).fold(0.0, f64::max); x.iter().position(|v| v[k].abs() > 0.5 * top).unwrap() as f64 * 2.0 * f.dt };
        let c = 0.6 / (at(1) - at(0));
        assert!((c / C - 1.0).abs() < 0.08, "{c} m/s");
    }
}
