//! Structure-borne sound: a modal model of block, heads, covers and pan, driven by simulated forces.
use crate::noise::Rng;
use crate::gas::{C0, RHO0};
use std::f64::consts::{PI, TAU};

/// One set of modes; every force input has its own participation factors, all inputs of a bank sum into one output.
pub struct Bank {
    a1: Vec<f64>,
    a2: Vec<f64>,
    b: Vec<f64>,
    c: Vec<f64>, // b * exp(-..) cos
    gain: Vec<f64>,
    x1: Vec<f64>,
    y1: Vec<f64>,
    y2: Vec<f64>,
    pub part: Vec<Vec<f64>>, // [input][mode]
    f: Vec<f64>,
}

pub struct ModeSet {
    pub modes: Vec<(f64, f64, f64, f64)>, // Hz, damping ratio, modal mass kg, radiating area m2
}

impl ModeSet {
    /// Modes spread over a band with the density of plates (constant in Hz), slightly irregular.
    pub fn plate(n: usize, f0: f64, f1: f64, zeta: (f64, f64), mass: f64, area: f64, rng: &mut Rng) -> Vec<(f64, f64, f64, f64)> {
        (0..n)
            .map(|i| {
                let f = f0 * (f1 / f0).powf((i as f64 + 0.8 * rng.uni()) / n as f64);
                (f, zeta.0 + (zeta.1 - zeta.0) * rng.uni(), mass * (0.7 + 0.6 * rng.uni()), area * (0.5 + rng.uni()))
            })
            .collect()
    }
}

impl Bank {
    pub fn new(set: &ModeSet, inputs: usize, dt: f64, rng: &mut Rng) -> Bank {
        let n = set.modes.len();
        let mut k = Bank { a1: vec![], a2: vec![], b: vec![], c: vec![], gain: vec![], x1: vec![0.0; n], y1: vec![0.0; n], y2: vec![0.0; n], part: vec![], f: vec![0.0; n] };
        for &(f, z, m, s) in &set.modes {
            let w = TAU * f;
            let e = (-z * w * dt).exp();
            let co = (w * (1.0 - z * z).sqrt() * dt).cos();
            k.a1.push(2.0 * e * co);
            k.a2.push(-e * e);
            k.b.push(dt / m);
            k.c.push(-dt / m * e * co);
            // pressure at 1 m of a panel of area s moving at unit speed, inefficient below ka = 1
            let r = (s / (4.0 * PI)).sqrt();
            let ka = w / C0 * r;
            k.gain.push(RHO0 * C0 * r * ka / (1.0 + ka * ka).sqrt());
        }
        for _ in 0..inputs {
            k.part.push((0..n).map(|_| rng.gauss().clamp(-2.0, 2.0) * 0.7).collect());
        }
        k
    }
    #[inline]
    pub fn push(&mut self, input: usize, force: f64) {
        let p = &self.part[input];
        for (f, q) in self.f.iter_mut().zip(p) {
            *f += force * q;
        }
    }
    /// Advance one step; pressure at 1 m.
    #[inline]
    pub fn step(&mut self) -> f64 {
        let n = self.f.len();
        let (a1, a2, b, c, g) = (&self.a1[..n], &self.a2[..n], &self.b[..n], &self.c[..n], &self.gain[..n]);
        let (x1, y1, y2, f) = (&mut self.x1[..n], &mut self.y1[..n], &mut self.y2[..n], &mut self.f[..n]);
        let mut o = [0.0f64; 4];
        for i in 0..n {
            let y = b[i] * f[i] + c[i] * x1[i] + a1[i] * y1[i] + a2[i] * y2[i];
            y2[i] = y1[i];
            y1[i] = y;
            x1[i] = f[i];
            f[i] = 0.0;
        }
        let m = n / 4 * 4;
        for q in (0..m).step_by(4) {
            for k in 0..4 {
                o[k] += y1[q + k] * g[q + k];
            }
        }
        for q in m..n {
            o[0] += y1[q] * g[q];
        }
        o[0] + o[1] + o[2] + o[3]
    }
}

/// Short half-sine force pulses (valve seating and similar impacts).
#[derive(Clone, Copy, Default)]
pub struct Impact {
    amp: f64,
    t: f64,
    len: f64,
}
impl Impact {
    pub fn hit(&mut self, impulse: f64, len: f64) {
        *self = Impact { amp: impulse * PI / (2.0 * len), t: 0.0, len };
    }
    #[inline]
    pub fn step(&mut self, dt: f64) -> f64 {
        if self.t >= self.len {
            return 0.0;
        }
        self.t += dt;
        self.amp * (PI * (self.t / self.len).min(1.0)).sin()
    }
}
