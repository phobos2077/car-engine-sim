//! One blow of a thing on the ground: a rigid body with its vibration modes against rough ground (Hertz contact with losses and
//! friction), loose parts that chatter, the pavement as a slab on springy soil. After the blow the ground is taken away.
use crate::noise::Rng;
use std::f64::consts::{PI, TAU};

type V = [f64; 3];
const FS: f64 = 192e3;
const DT: f64 = 1.0 / FS;
/// Distance (m) from the foot of the thing to the ear the modes were weighed for: a person right beside it.
pub const NEAR: f64 = 1.5;

fn add(a: V, b: V) -> V { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn mul(a: V, s: f64) -> V { a.map(|x| x * s) }
fn dot(a: V, b: V) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V, b: V) -> V { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn rot(q: &[f64; 4]) -> [V; 3] {
    let [w, x, y, z] = *q;
    [[1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - w * z), 2.0 * (x * z + w * y)], [2.0 * (x * y + w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - w * x)], [2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y)]]
}
fn ap(r: &[V; 3], a: V) -> V { [dot(r[0], a), dot(r[1], a), dot(r[2], a)] }
fn apt(r: &[V; 3], a: V) -> V { add(add(mul(r[0], a[0]), mul(r[1], a[1])), mul(r[2], a[2])) }

/// k: stiffness, c: losses, mu: friction, grain: height of the roughness on a grid of `cell`; slab: mass, own tone, damping, treble.
struct Ground { k: f64, c: f64, mu: f64, grain: f64, cell: f64, mass: f64, f0: f64, z0: f64, cut: f64 }
fn ground(n: &str) -> Ground {
    match n {
        "concrete" => Ground { k: 7e8, c: 0.12, mu: 0.55, grain: 1.5e-4, cell: 0.004, mass: 360.0, f0: 62.0, z0: 0.16, cut: 3000.0 },
        "asphalt" => Ground { k: 2e8, c: 0.30, mu: 0.65, grain: 7e-4, cell: 0.007, mass: 230.0, f0: 80.0, z0: 0.20, cut: 1800.0 },
        _ => Ground { k: 6e6, c: 3.5, mu: 0.7, grain: 1.5e-3, cell: 0.012, mass: 160.0, f0: 58.0, z0: 0.28, cut: 320.0 },
    }
}
fn hash(i: i64, j: i64) -> f64 {
    let mut h = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 31;
    h = h.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    h ^= h >> 32;
    (h & 0xff_ffff) as f64 / 16_777_216.0
}
fn height(g: &Ground, x: f64, z: f64) -> f64 {
    let (a, b) = (x / g.cell, z / g.cell);
    let (i, j) = (a.floor(), b.floor());
    let s = |u: f64| u * u * (3.0 - 2.0 * u);
    let (u, v, i, j) = (s(a - i), s(b - j), i as i64, j as i64);
    g.grain * ((hash(i, j) * (1.0 - u) + hash(i + 1, j) * u) * (1.0 - v) + (hash(i, j + 1) * (1.0 - u) + hash(i + 1, j + 1) * u) * v)
}

/// Data of a thing, see tools/things.py.
struct Thing { w: Vec<f64>, z: Vec<f64>, pts: Vec<V>, phi: Vec<f32>, gr: Vec<f64>, gi: Vec<f64>, m: f64, i: V, vol: f64, com: f64, n: Vec<[f64; 2]>, rings: Vec<[f64; 2]>, shown: usize, shape: Vec<f32>, stiff: f64, loose: (f64, f64, f64) }
fn thing(name: &str) -> Option<Thing> {
    // stiffness of the spot that hits; loose parts (bungs; fuze and striker): mass, lowest own tone, area
    let (b, stiff, loose): (&[u8], f64, _) = match name {
        "drum" => (include_bytes!("../things/drum.bin"), 1.0, (0.25, 700.0, 0.0015)),
        "pot" => (include_bytes!("../things/pot.bin"), 0.35, (0.02, 3000.0, 0.0)),
        "grenade" => (include_bytes!("../things/grenade.bin"), 3.5, (0.05, 900.0, 0.00005)),
        _ => return None,
    };
    let f: Vec<f32> = b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    let u = |k: usize| f[k] as usize;
    let d = |k: usize| f[k] as f64;
    let (nm, nr, nth, nd, shown) = (u(0), u(1), u(2), u(3), u(4));
    let pair = |from: usize, n: usize| -> Vec<[f64; 2]> { (0..n).map(|i| [d(from + 2 * i), d(from + 2 * i + 1)]).collect() };
    let (contact, rings) = (pair(12, nr), pair(12 + 2 * nr, nd));
    let (at, step) = (12 + 2 * nr + 2 * nd, 6 + 3 * nr);
    let col = |c: usize| -> Vec<f64> { (0..nm).map(|k| d(at + k * step + c)).collect() };
    let n: Vec<[f64; 2]> = (0..nm).map(|k| [d(at + k * step + 2), d(at + k * step + 3)]).collect();
    // room for whole groups of eight
    let wide = nm.div_ceil(8) * 8;
    let (mut pts, mut phi) = (vec![], vec![0f32; nr * nth * 3 * wide]);
    for a in 0..nth {
        let t = a as f64 / nth as f64 * TAU;
        for (r, c) in contact.iter().enumerate() {
            let i = pts.len();
            pts.push([c[0] * t.cos(), c[1], c[0] * t.sin()]);
            for k in 0..nm {
                let p = n[k][0] * t - n[k][1] * PI / 2.0;
                let q = |c: usize| d(at + k * step + 6 + 3 * r + c);
                let (o, y, v) = (q(0) * p.cos(), q(1) * p.cos(), q(2) * p.sin());
                for (c, x) in [o * t.cos() - v * t.sin(), y, o * t.sin() + v * t.cos()].into_iter().enumerate() { phi[(i * 3 + c) * wide + k] = x as f32; }
            }
        }
    }
    let pad = |mut v: Vec<f64>, x: f64| { v.resize(wide, x); v };
    Some(Thing { w: pad(col(0).iter().map(|f| f * TAU).collect(), 1000.0), z: pad(col(1), 0.5), gr: pad(col(4), 0.0), gi: pad(col(5), 0.0), pts, phi, m: d(5), i: [d(6), d(7), d(8)], vol: d(9), com: d(10), n, rings, shown, shape: f[at + nm * step..].to_vec(), stiff, loose })
}

struct Modes { a: Vec<f32>, b: Vec<f32>, gr: Vec<f32>, gi: Vec<f32>, q: Vec<f32>, v: Vec<f32>, f: Vec<f32> }
impl Modes {
    fn new(w: &[f64], z: &[f64], gr: &[f64], gi: &[f64]) -> Self {
        let n = w.len().div_ceil(8) * 8;
        let c = |g: &dyn Fn(usize) -> f64| (0..n).map(|i| if i < w.len() { g(i) as f32 } else { 0.0 }).collect::<Vec<f32>>();
        Modes { a: c(&|i| w[i] * w[i]), b: c(&|i| 2.0 * w[i] * z[i]), gr: c(&|i| gr[i]), gi: c(&|i| gi[i] * w[i]), q: vec![0.0; n], v: vec![0.0; n], f: vec![0.0; n] }
    }
    fn step(&mut self) -> f64 {
        let (dt, mut o) = (DT as f32, [0f32; 8]);
        for k in 0..self.q.len() / 8 {
            let r = k * 8..k * 8 + 8;
            let (a, b, gr, gi) = (&self.a[r.clone()], &self.b[r.clone()], &self.gr[r.clone()], &self.gi[r.clone()]);
            let (q, v, f) = (&mut self.q[r.clone()], &mut self.v[r.clone()], &mut self.f[r]);
            for i in 0..8 {
                let c = f[i] - b[i] * v[i] - a[i] * q[i];
                v[i] += dt * c;
                q[i] += dt * v[i];
                o[i] += gr[i] * c + gi[i] * v[i];
                f[i] = 0.0;
            }
        }
        o.iter().sum::<f32>() as f64
    }
}
/// 192 -> 48 kHz, samples 0..n of the result
fn down(x: &[f64], n: usize) -> Vec<f64> {
    let h: Vec<f64> = (-64i32..=64).map(|i| {
        let (t, fc) = (i as f64, 0.115);
        (if i == 0 { 2.0 * fc } else { (TAU * fc * t).sin() / (PI * t) }) * (0.5 + 0.5 * (PI * t / 65.0).cos())
    }).collect();
    (0..n).map(|k| h.iter().enumerate().map(|(i, g)| (4 * k + i).checked_sub(64).and_then(|j| x.get(j)).map_or(0.0, |v| g * v)).sum()).collect()
}

/// What a blow gives: sound (Pa, 48 kHz) at `NEAR` m, and what the picture needs.
pub struct Blow {
    pub sound: Vec<f32>,
    /// largest force (N), how long it touched the ground (s)
    pub force: f64,
    pub touch: f64,
    pub mass: f64,
    /// when it lets go of the ground (s): height of the centre, velocity, turning (rad/s, in the body), position (w, x, y, z)
    pub free: f64,
    pub up: f64,
    pub vel: V,
    pub turn: V,
    pub pose: [f64; 4],
    /// before the blow
    pub pose0: [f64; 4],
    pub up0: f64,
    /// the drawn outline (r, y), and the strongest slow modes: [w, damping, n, turned, place, speed, outward per ring ..]
    pub rings: Vec<[f64; 2]>,
    pub modes: Vec<Vec<f64>>,
}

/// `tilt` in degrees about z, `spin` in degrees / s, `speed` downwards in m/s.
pub fn blow(name: &str, on: &str, tilt: f64, spin: V, speed: f64, secs: f64, seed: u64) -> Option<Blow> {
    let (o, g) = (thing(name)?, ground(on));
    let (nm, mut r) = (o.w.len(), Rng::new(seed));
    let mut md = Modes::new(&o.w, &o.z, &o.gr, &o.gi);
    let a = tilt.to_radians() / 2.0;
    let mut q = [a.cos(), 0.0, 0.0, a.sin()];
    let pose0 = q;
    let r0 = rot(&q);
    let low = o.pts.iter().map(|&p| ap(&r0, p)[1]).fold(1e9, f64::min);
    let mut x = [r.uni() * 10.0, 0.002 - low, r.uni() * 10.0];
    let (up0, mut v, mut om) = (x[1], [0.15 * speed, -speed, 0.0], mul(spin, PI / 180.0));
    let n = (secs * FS) as usize;
    let (mut rest, mut ring) = (Vec::with_capacity(n), vec![]);
    let (mut lp, mut hp, mut a0, mut hg, mut sq, mut sv) = (0.0, 0.0, 0.0, 0.0, 0.0f64, 0.0f64);
    let (mut fmax, mut since, mut apart, mut touch) = (0f64, 0.0, 0.0, 0.0);
    // loose parts: a small plate that is hit by two masses with play
    let (lm, lf0, area) = o.loose;
    let mut lr = Rng::new(77);
    let (mut pw, mut pz, mut pg) = (vec![], vec![], vec![]);
    for i in 0..26 {
        let f = lf0 * (9500.0 / lf0).powf((i as f64 + 0.8 * lr.uni()) / 26.0);
        let s = (area / 4.0 / PI).sqrt();
        pw.push(TAU * f);
        pz.push(0.004 + 0.010 * lr.uni());
        pg.push(1.2 * s * s * (0.5 + lr.uni()) / (1.0 + (TAU * f / 343.0 * s).powi(2)).sqrt() / (1.5 * lm).sqrt());
    }
    let hit: Vec<Vec<f32>> = (0..2).map(|_| (0..26).map(|_| (lr.gauss().clamp(-2.0, 2.0) / (1.5 * lm).sqrt() * 0.9) as f32).collect()).collect();
    let mut tin = Modes::new(&pw, &pz, &pg, &[0.0; 26]);
    let mut lo = [[0.0f64; 2]; 2];
    let dir = [0.89, 0.31, 0.32];
    let (mut end, mut free): (usize, Option<(usize, f64, V, V, [f64; 4], Vec<f32>, Vec<f32>)>) = (n, None);
    for step in 0..n {
        let rm = rot(&q);
        let (mut f, mut t, mut fc) = ([0.0, -9.81 * o.m, 0.0], [0.0; 3], 0.0);
        let near = since < 0.045 && apart < 0.006;
        if near {
            for (i, &p) in o.pts.iter().enumerate() {
                let d = ap(&rm, p);
                if x[1] + d[1] > g.grain + 0.0012 { continue; }
                let (mut u, mut du) = ([0f64; 3], [0f64; 3]);
                for c in 0..3 {
                    let s = &o.phi[(i * 3 + c) * nm..(i * 3 + c + 1) * nm];
                    let (mut a, mut b) = ([0f32; 8], [0f32; 8]);
                    for ((s, q), v) in s.chunks_exact(8).zip(md.q.chunks_exact(8)).zip(md.v.chunks_exact(8)) {
                        for j in 0..8 { a[j] += s[j] * q[j]; b[j] += s[j] * v[j]; }
                    }
                    u[c] = a.iter().sum::<f32>() as f64;
                    du[c] = b.iter().sum::<f32>() as f64;
                }
                let at = add(x, ap(&rm, add(p, u)));
                let dep = height(&g, at[0], at[2]) - at[1];
                if dep <= 0.0 { continue; }
                let vw = add(v, ap(&rm, add(cross(om, p), du)));
                let push = (o.stiff * g.k * dep * dep.sqrt() * (1.0 - 1.5 * g.c * vw[1].clamp(-3.0, 3.0))).max(0.0);
                let sl = vw[0].hypot(vw[2]);
                let ff = -g.mu * push * (sl / 0.02).tanh() / sl.max(1e-9);
                let fw = [ff * vw[0], push, ff * vw[2]];
                fc += push;
                f = add(f, fw);
                let fb = apt(&rm, fw);
                t = add(t, cross(p, fb));
                for c in 0..3 {
                    let (s, w) = (&o.phi[(i * 3 + c) * nm..(i * 3 + c + 1) * nm], fb[c] as f32);
                    for (m, &e) in md.f.iter_mut().zip(s) { *m += w * e; }
                }
            }
        } else if free.is_none() && step % 4 == 0 {
            free = Some((step, x[1], v, om, q, md.q.clone(), md.v.clone()));
            end = step + 64;
        }
        fmax = fmax.max(fc);
        if fc > 0.0 { apart = 0.0; since += DT; touch += DT; } else if since > 0.0 { since += DT; apart += DT; }
        let acc = mul(f, 1.0 / o.m);
        v = add(v, mul(acc, DT));
        x = add(x, mul(v, DT));
        let tt = add(t, mul(cross(om, [o.i[0] * om[0], o.i[1] * om[1], o.i[2] * om[2]]), -1.0));
        for k in 0..3 { om[k] += tt[k] / o.i[k] * DT; }
        let ([w, a1, b1, c1], h) = (q, 0.5 * DT);
        let p = [w - h * (a1 * om[0] + b1 * om[1] + c1 * om[2]), a1 + h * (w * om[0] + b1 * om[2] - c1 * om[1]), b1 + h * (w * om[1] - a1 * om[2] + c1 * om[0]), c1 + h * (w * om[2] + a1 * om[1] - b1 * om[0])];
        let l = p.iter().map(|x| x * x).sum::<f64>().sqrt();
        q = p.map(|x| x / l);
        // the whole body pushes air as it is stopped (dipole; the ground mirrors it), the ground answers the blow
        let ac = dot(acc, dir);
        let whole = 1.2 / (4.0 * PI * 343.0) * 1.5 * o.vol * (ac - a0) / DT;
        a0 = ac;
        hp += (1.0 - (-DT * 343.0 / (o.vol.cbrt() * 0.62)).exp()) * (whole - hp);
        let wa = fc / g.mass - (TAU * g.f0).powi(2) * sq - 2.0 * g.z0 * TAU * g.f0 * sv;
        sv += wa * DT;
        sq += sv * DT;
        lp += (1.0 - (-TAU * g.cut * DT).exp()) * (1.2 / (TAU * 1.45) * wa - lp);
        let mut out = 0.0;
        if area > 0.0 {
            let ab = apt(&rm, acc);
            for k in 0..2 {
                let [z, w] = lo[k];
                let (mut c, mut e) = (-ab[k] - (TAU * 120.0).powi(2) * z - 60.0 * w, if k == 0 { 0.04 * fc } else { 0.0 });
                if z.abs() > 1.5e-4 {
                    let q = (2.0e7 * (z.abs() - 1.5e-4) / lm + w * z.signum() * 2500.0).max(0.0);
                    c -= q * z.signum();
                    e += q * lm * z.signum();
                }
                lo[k][1] += c * DT;
                lo[k][0] += lo[k][1] * DT;
                if e != 0.0 { for (m, &p) in tin.f.iter_mut().zip(&hit[k]) { *m += p * e as f32; } }
            }
            out = 1.4 * tin.step();
        }
        hg += (1.0 - (-TAU * 20.0 * DT).exp()) * (lp - hg);
        rest.push(out + hp + lp - hg);
        if step < end { ring.push(md.step()); }
    }
    // off the ground every mode rings on by itself: its known formula instead of small steps
    let (at, up, vel, turn, pose, mq, mv) = free.unwrap_or((n / 4 * 4, x[1], v, om, q, md.q.clone(), md.v.clone()));
    let mut y = down(&rest, n / 4);
    for (y, m) in y.iter_mut().zip(down(&ring, at / 4)) { *y += m; }
    let mut late = vec![0f32; n / 4 - at / 4];
    let count = o.n.len();
    let mut modes = vec![];
    for k in 0..count {
        let (w, z, q0, v0) = (o.w[k], o.z[k], mq[k] as f64, mv[k] as f64);
        let wd = w * (1.0 - z * z).sqrt();
        // q = Re(c e^(s t)), s = -z w + i wd
        let c = [q0, -(v0 + z * w * q0) / wd];
        let vc = [-z * w * c[0] - wd * c[1], wd * c[0] - z * w * c[1]];
        let ac = [-2.0 * z * w * vc[0] - w * w * c[0], -2.0 * z * w * vc[1] - w * w * c[1]];
        let mut p = [(o.gr[k] * ac[0] + o.gi[k] * w * vc[0]) as f32, (o.gr[k] * ac[1] + o.gi[k] * w * vc[1]) as f32];
        // eight samples at once
        let (e, dt) = (|i: f64| { let d = (-z * w * i / 48e3).exp(); [(d * (wd * i / 48e3).cos()) as f32, (d * (wd * i / 48e3).sin()) as f32] }, 0);
        let _: i32 = dt;
        let lane: [[f32; 2]; 8] = std::array::from_fn(|i| e(i as f64));
        let s8 = e(8.0);
        let quiet = 1e-7;
        for b in late.chunks_exact_mut(8) {
            for i in 0..8 { b[i] += p[0] * lane[i][0] - p[1] * lane[i][1]; }
            p = [p[0] * s8[0] - p[1] * s8[1], p[0] * s8[1] + p[1] * s8[0]];
            if p[0].abs() + p[1].abs() < quiet { break; }
        }
        if k < o.shown {
            let nd = o.rings.len();
            let sh = &o.shape[k * nd..(k + 1) * nd];
            modes.push((q0.hypot(c[1]) * sh.iter().fold(0f32, |a, v| a.max(v.abs())) as f64, [w, z, o.n[k][0], o.n[k][1], q0, v0].into_iter().chain(sh.iter().map(|&v| v as f64)).collect::<Vec<f64>>()));
        }
    }
    for (y, l) in y[at / 4..].iter_mut().zip(&late) { *y += *l as f64; }
    modes.sort_by(|a, b| b.0.total_cmp(&a.0));
    Some(Blow { sound: y.iter().map(|&v| v as f32).collect(), force: fmax, touch, mass: o.m, free: at as f64 * DT, up, vel, turn, pose, pose0, up0, rings: o.rings.iter().map(|r| [r[0], r[1]]).collect(), modes: modes.into_iter().take(28).map(|m| m.1).collect() }).filter(|_| o.com.is_finite())
}
