//! Vocal folds: soft tissue that the breath sets swinging. Each fold is a row of slices from back to front, each with a muscle
//! body and a cover of two parts, lower and upper edge (Story, Titze 1995); tension runs through the slices like through a
//! string, so the folds close like a zip and not like a door. Sizes and tensions follow from the muscles (Titze, Story 2002).
use crate::json::Json;
use crate::noise::Rng;
use crate::tract::{MU, RHO};
use std::f64::consts::PI;

const TISSUE: f64 = 1040.0;
/// Shear stiffness of cover and body (Pa); stress of mucosa, ligament and muscle over their stretch (Alzamendi et al. 2021):
/// stress at rest and scale of the steep part (Pa), its exponent, where stress and the steep part begin.
const SHEAR: [f64; 2] = [300.0, 600.0];
const MUCOSA: [f64; 5] = [1.0e3, 20.0e3, 4.4, -0.5, -0.3];
const LIGAMENT: [f64; 5] = [2.0e3, 1.4e3, 13.0, -0.5, -0.3];
const MUSCLE: [f64; 5] = [2.0e3, 1.5e3, 6.5, -0.5, -0.05];
const PULL: [f64; 2] = [150.0e3, 0.2];

fn passive(t: &[f64; 5], e: f64) -> f64 {
    let low = (t[0] * (1.0 - e / t[3])).max(0.0);
    if e <= t[4] { low } else { let x = t[2] * (e - t[4]); low + t[1] * (x.exp() - 1.0 - x) }
}

/// What the larynx is told: cricothyroid (stretches) and thyroarytenoid (shortens, stiffens the body) 0..1, half the gap at the
/// back end (m, below 0 = pressed together).
#[derive(Clone, Copy, Debug)]
pub struct Larynx { pub ct: f64, pub ta: f64, pub gap: f64 }

/// Values of one slice of one fold, the same along the fold.
#[derive(Clone, Copy, Default, Debug)]
struct Part { m: [f64; 3], k: [f64; 3], c: [f64; 3], pull: [f64; 3], tight: [f64; 3], both: f64 }

pub struct Folds {
    n: usize,
    len0: f64, thick0: f64, mucosa: f64, ligament: f64, muscle: f64,
    uneven: f64, chink: f64, damp: [f64; 3], hard: f64, round: f64, lean: f64,
    pub len: f64,
    pub thick: f64,
    node: f64,
    part: [Part; 2],
    /// half gap at rest, lower and upper edge
    rest: [Vec<f64>; 2],
    /// what they still move per step on their way to a new place
    slide: [Vec<f64>; 2],
    calm: f64,
    slime: f64,
    /// way and speed: fold (left, right), mass (lower, upper, body), slice
    pub x: [[Vec<f64>; 3]; 2],
    v: [[Vec<f64>; 3]; 2],
    mucus: Vec<f64>,
    /// gap between the cartilages at the back (m2), always open
    pub back: f64,
    pub flow: f64,
    /// narrowest area of the whole glottis (m2) and speed of the jet
    pub area: f64,
    pub jet: f64,
    /// air the moving edges push down and up (m3 / s)
    pub pump: [f64; 2],
    pub touch: f64,
    rng: Rng,
    ticks: u32,
}

impl Folds {
    pub fn new(j: &Json, seed: u64) -> Folds {
        let n = j.f_or("slices", 12.0).clamp(2.0, 40.0) as usize;
        let z = || vec![0.0; n];
        let set = || std::array::from_fn(|_| std::array::from_fn(|_| z()));
        let mut f = Folds {
            n, len0: j.f_or("length", 0.016), thick0: j.f_or("thick", 0.003), mucosa: j.f_or("mucosa", 0.002), ligament: j.f_or("ligament", 0.002), muscle: j.f_or("muscle", 0.004),
            uneven: j.f_or("uneven", 0.02), chink: j.f_or("chink", 0.0), damp: <[f64; 3]>::try_from(j.nums("damping")).unwrap_or([0.1, 0.1, 0.2]), hard: j.f_or("contact", 4.0), round: j.f_or("soft_edge", 2e-5), lean: j.f_or("lean", 2e-4),
            len: 0.016, thick: 0.003, node: 0.0015, part: Default::default(), rest: [z(), z()], slide: [z(), z()], calm: j.f_or("swing", 4e-4), slime: j.f_or("slime", 6e-6), x: set(), v: set(), mucus: z(), back: 0.0, flow: 0.0, area: 0.0, jet: 0.0, pump: [0.0; 2], touch: 0.0, rng: Rng::new(seed), ticks: 0,
        };
        f.set(&Larynx { ct: 0.1, ta: 0.25, gap: 0.002 }, 1);
        for m in 0..2 { for i in 0..n { f.rest[m][i] += f.slide[m][i]; } }
        f
    }
    /// Stretch of the folds by the muscles; the closing muscles shorten them a little.
    fn stretch(ct: f64, ta: f64) -> f64 { 0.2 * (3.0 * ct - ta) - 0.1 }

    /// Pitch (Hz) of the cover as a string that also shears against the body.
    pub fn pitch(&self, ct: f64, ta: f64) -> f64 {
        let e = Self::stretch(ct, ta);
        let l = self.len0 * (1.0 + e);
        let d = (self.mucosa + 0.5 * self.ligament) / (1.0 + 0.2 * e);
        let s = (passive(&MUCOSA, e) * self.mucosa + 0.5 * passive(&LIGAMENT, e) * self.ligament) / (self.mucosa + 0.5 * self.ligament);
        ((s * (PI / l).powi(2) + 2.0 * SHEAR[0] / (d * d)) / TISSUE).sqrt() / (2.0 * PI)
    }
    /// How much the stretching muscle has to do for a pitch.
    pub fn ct_for(&self, f: f64, ta: f64) -> f64 {
        let (mut a, mut b) = (-0.6, 1.2);
        for _ in 0..30 { let m = 0.5 * (a + b); if self.pitch(m, ta) < f { a = m } else { b = m } }
        0.5 * (a + b)
    }
    /// Takes effect over the next `steps` steps.
    pub fn set(&mut self, w: &Larynx, steps: u32) {
        let e = Self::stretch(w.ct, w.ta).max(-0.4);
        let ta = w.ta.clamp(0.0, 1.0);
        self.len = self.len0 * (1.0 + e);
        self.thick = self.thick0 / (1.0 + 0.8 * e);
        self.node = (1.0 + ta) * self.thick / 3.0;
        let (l, t, zn) = (self.len, self.thick, self.node);
        let db = (ta * self.muscle + 0.5 * self.ligament) / (1.0 + 0.2 * e);
        let dc = (self.mucosa + 0.5 * self.ligament) / (1.0 + 0.2 * e);
        let lig = passive(&LIGAMENT, e);
        let mus = ta * PULL[0] * (1.0 - 1.07 * (e - PULL[1]).powi(2)).max(0.0) + passive(&MUSCLE, e);
        let sb = (0.5 * lig * self.ligament + mus * ta * self.muscle) / (0.5 * self.ligament + ta * self.muscle);
        let sc = (passive(&MUCOSA, e) * self.mucosa + 0.5 * lig * self.ligament) / (self.mucosa + 0.5 * self.ligament);
        // how much tighter they get when the swing itself stretches them (Pa per stretch)
        let rise = |t: &[f64; 5]| (passive(t, e + 0.01) - passive(t, e)) / 0.01;
        let tc = (rise(&MUCOSA) * self.mucosa + 0.5 * rise(&LIGAMENT) * self.ligament) / (self.mucosa + 0.5 * self.ligament);
        let tb = (0.5 * rise(&LIGAMENT) * self.ligament + rise(&MUSCLE) * ta * self.muscle) / (0.5 * self.ligament + ta * self.muscle);
        let d = l / self.n as f64;
        let share = [zn, t - zn, t];
        for (s, q) in self.part.iter_mut().enumerate() {
            let odd = 1.0 + self.uneven * (0.5 - s as f64);
            for i in 0..3 {
                let (depth, mu, sg, steep) = if i < 2 { (dc, SHEAR[0], sc, tc) } else { (db, SHEAR[1], sb, tb) };
                q.m[i] = TISSUE * d * share[i] * depth;
                q.k[i] = 2.0 * mu * d * share[i] / depth * odd;
                q.pull[i] = sg * depth * share[i] / d * odd;
                q.tight[i] = steep * depth * share[i] / d;
                q.c[i] = 2.0 * self.damp[i] * (q.m[i] * (q.k[i] + q.pull[i] * (PI * d / l).powi(2))).sqrt();
            }
            // both edges are one skin: it bends and shears between them
            let z = zn / t;
            q.both = ((0.5 * SHEAR[0] * d * dc / t) / (1.0 / 3.0 - z * (1.0 - z)) - 2.0 * SHEAR[0] * d * t / dc).max(0.0) * z * (1.0 - z);
        }
        for i in 0..self.n {
            // open to the back like a wedge, pressed together over the whole length; the lower edge stands further apart
            let s = (i as f64 + 0.5) / self.n as f64;
            let edge = if w.gap > 0.0 { w.gap * s } else { w.gap };
            for (m, to) in [(1, edge), (0, edge + self.lean * (PI * s).sin())] { self.slide[m][i] = (to - self.rest[m][i]) / steps as f64; }
        }
        self.back = self.chink + 2.0 * w.gap.max(0.0) * 0.004;
    }

    /// One time step between the pressures below and above. `slim`: area above the folds, for what the jet wins back.
    #[inline]
    pub fn step(&mut self, below: f64, above: f64, slim: f64, dt: f64) {
        let (n, d, t, zn) = (self.n, self.len / self.n as f64, self.thick, self.node);
        // slime between the folds is never spread the same way twice
        if self.ticks % 64 == 0 {
            let r = (dt * 64.0 / 0.004).min(1.0);
            for m in &mut self.mucus { *m += r * (0.0 - *m) + (2.0 * r).sqrt() * self.rng.white(); }
        }
        self.ticks = self.ticks.wrapping_add(1);
        const Z: usize = 8;
        let (z1, z2) = (0.5 * zn, 0.5 * (zn + t));
        let soft = |h: f64| 0.5 * (h + (h * h + self.round * self.round).sqrt());
        for (r, s) in self.rest.iter_mut().flatten().zip(self.slide.iter().flatten()) { *r += s; }
        let mut area = self.back;
        let mut force = [[0.0f64; 2]; 40];
        let mut cut = [(0usize, 0.0f64); 40];
        let mut gaps = [[0.0f64; Z]; 40];
        let mut touch = 0.0;
        for i in 0..n {
            let wet = self.slime * self.mucus[i];
            let lo = 2.0 * self.rest[0][i] + self.x[0][0][i] + self.x[1][0][i] + wet;
            let up = 2.0 * self.rest[1][i] + self.x[0][1][i] + self.x[1][1][i] + wet;
            if lo.min(up) < 0.0 { touch += 1.0; }
            let g = &mut gaps[i];
            let mut least = (0, f64::MAX);
            for (k, g) in g.iter_mut().enumerate() {
                let z = (k as f64 + 0.5) / Z as f64 * t;
                *g = soft(lo + (up - lo) * ((z - z1) / (z2 - z1)).clamp(-0.5, 1.5));
                if *g < least.1 { least = (k, *g); }
            }
            // the jet leaves the wall behind the narrowest place, where the gap has grown by a fifth
            let mut k = least.0;
            while k + 1 < Z && g[k + 1] < 1.2 * least.1 { k += 1; }
            cut[i] = (k, g[k]);
            area += g[k] * d;
        }
        self.touch = touch / n as f64;
        // flow: inertia of the air in the gap, loss of the jet, friction between close walls
        let push = below - above;
        let won = 2.0 * area / slim * (1.0 - (area / slim).min(1.0));
        let h = area / self.len;
        let inert = RHO * (t + 0.6 * area.sqrt()) / area / dt;
        let visc = 12.0 * MU * t / (h * h * area);
        let jet = 0.5 * RHO * (1.1 - won) / (area * area);
        let rhs = push + inert * self.flow;
        let b = inert + visc;
        self.flow = rhs.signum() * 2.0 * rhs.abs() / (b + (b * b + 4.0 * jet * rhs.abs()).sqrt());
        self.jet = self.flow / area;
        self.area = area;
        // pressure along the walls, slice by slice
        for i in 0..n {
            let (k0, hs) = cut[i];
            let mut f = [0.0; 2];
            for k in 0..Z {
                let z = (k as f64 + 0.5) / Z as f64 * t;
                let p = if self.flow < 0.0 || k > k0 { above } else { above + push * (1.0 - (hs / gaps[i][k]).powi(2)) };
                f[(z > zn) as usize] += p;
            }
            force[i] = f.map(|p| p * d * t / Z as f64);
        }
        self.pump = [0.0; 2];
        let mut f = [[[0.0f64; 3]; 40]; 2];
        for (s, f) in f.iter_mut().enumerate() {
            let q = self.part[s];
            let (x, v, other) = (&self.x[s], &self.v[s], &self.x[1 - s]);
            let pull: [f64; 3] = std::array::from_fn(|m| {
                let way: f64 = 2.0 * (x[m][0].powi(2) + x[m][n - 1].powi(2)) + (1..n).map(|i| (x[m][i] - x[m][i - 1]).powi(2)).sum::<f64>();
                q.pull[m] + q.tight[m] * way / (2.0 * d * self.len)
            });
            for i in 0..n {
                let body = x[2][i];
                for m in 0..3 {
                    let (a, b) = (if i == 0 { -x[m][0] } else { x[m][i - 1] }, if i == n - 1 { -x[m][n - 1] } else { x[m][i + 1] });
                    let (y, w) = if m < 2 { (x[m][i] - body, v[m][i] - v[2][i]) } else { (body, v[2][i]) };
                    // wide swings lose more: the skin drags its slime and the muscle below it along
                    let hold = q.k[m] * y * (1.0 + 1e6 * y * y) + q.c[m] * w * (0.35 + (x[m][i] / self.calm).powi(2));
                    f[i][m] += pull[m] * (a - 2.0 * x[m][i] + b) - hold;
                    if m < 2 { f[i][2] += hold; }
                }
                let both = q.both * (x[0][i] - x[1][i]);
                f[i][0] += force[i][0] - both;
                f[i][1] += force[i][1] + both;
                for m in 0..2 {
                    // where the folds meet they press each other flat, slowly given back
                    let over = -(self.rest[m][i] + 0.5 * (x[m][i] + other[m][i]));
                    if over > 0.0 {
                        let k = self.hard * (q.k[m] + q.pull[m] * (PI / n as f64).powi(2));
                        f[i][m] += k * over * (1.0 + 5e6 * over * over) - 6.0 * q.c[m] * v[m][i] * (over / (over + 2e-5));
                    }
                }
            }
        }
        for s in 0..2 {
            let q = self.part[s];
            for m in 0..3 {
                let g = dt / q.m[m];
                for i in 0..n {
                    self.v[s][m][i] += g * f[s][i][m];
                    self.x[s][m][i] += dt * self.v[s][m][i];
                }
            }
            for i in 0..n {
                self.pump[0] += self.v[s][0][i] * d * zn;
                self.pump[1] += self.v[s][1][i] * d * (t - zn);
            }
        }
    }
    /// For the picture: slices from front to back, gap of the lower and the upper edge (m) of the left and the right fold.
    pub fn show(&self, out: &mut Vec<f32>) {
        for s in 0..2 { for m in 0..2 { for i in 0..self.n { out.push((self.rest[m][i] + self.x[s][m][i]) as f32); } } }
    }
    pub fn slices(&self) -> usize { self.n }
}
