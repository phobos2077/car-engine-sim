//! 1D compressible gas dynamics in pipes: finite volumes, MUSCL-Hancock with an HLLC Riemann solver on the
//! quasi-1D Euler equations with wall friction, wall heat, two carried species (air = oxygen carrier, fuel)
//! and an optional reacting source (after-fire). All pipes of a net share one array, so the inner loops vectorise.

use crate::noise::Rng;

/// Pipe cells are stored in single precision (eight or sixteen per vector); its rounding noise lies about 100 dB below
/// the waves in the pipes. Everything else is double.
pub type F = f32;

pub const R: f64 = 287.0;
pub const P0: f64 = 101_325.0;
pub const T0: f64 = 298.0;
pub const RHO0: f64 = P0 / (R * T0);
pub const C0: f64 = 346.0;
pub const AFR: f64 = 14.6;
pub const LHV: f64 = 43.5e6;

/// Larger and smaller of two numbers without the care for NaN of `f32::max`, which keeps browsers from calculating in vectors.
#[inline(always)]
fn top(a: F, b: F) -> F {
    if a > b { a } else { b }
}
#[inline(always)]
fn low(a: F, b: F) -> F {
    if a < b { a } else { b }
}

/// Mass flow function of an isentropic nozzle: mdot = A p0 / sqrt(R T0) * psi(p / p0), choked below the critical ratio.
pub struct Nozzle {
    sq: Vec<f64>,
}
impl Nozzle {
    const N: usize = 2048;
    pub fn new(g: f64) -> Self {
        let crit = (2.0 / (g + 1.0)).powf(g / (g - 1.0));
        let sq = (0..=Self::N + 1)
            .map(|i| {
                let r = (i as f64 / Self::N as f64).clamp(crit, 1.0);
                2.0 * g / (g - 1.0) * (r.powf(2.0 / g) - r.powf((g + 1.0) / g))
            })
            .collect();
        Self { sq }
    }
    #[inline]
    pub fn psi(&self, pr: f64) -> f64 {
        let x = pr.clamp(0.0, 1.0) * Self::N as f64;
        let i = x as usize;
        let f = x - i as f64;
        (self.sq[i] + (self.sq[i + 1] - self.sq[i]) * f).max(0.0).sqrt()
    }
    /// Mass flow from (p1, t1) to (p2, t2), positive 1 -> 2.
    #[inline]
    pub fn flow(&self, a: f64, p1: f64, t1: f64, p2: f64, t2: f64) -> f64 {
        if p1 >= p2 { a * p1 / (R * t1).sqrt() * self.psi(p2 / p1) } else { -a * p2 / (R * t2).sqrt() * self.psi(p1 / p2) }
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Flux {
    pub m: f64,
    pub mom: f64,
    pub e: f64,
    pub air: f64,
    pub fuel: f64,
}

/// State of a reservoir as seen by a pipe end.
#[derive(Clone, Copy, Debug)]
pub struct Res {
    pub p: f64,
    pub t: f64,
    pub air: f64,
    pub fuel: f64,
}

#[derive(Clone, Debug)]
pub struct PipeSpec {
    pub len: f64,
    /// (position 0..1, inner diameter in m), linear in between
    pub d: Vec<(f64, f64)>,
    pub t_wall: f64,
    pub t_gas: f64,
    /// absorbing liner (perforated tube in packing): from, to (0..1), outer diameter, flow resistance in units of rho c
    pub liner: Option<(f64, f64, f64, f64)>,
}

pub struct Pipe {
    pub s: usize, // first real cell
    pub n: usize,
    pub dx: f64,
    pub t_wall: f64,
    pub q_wall: f64, // J into the wall since the last wall update
    pub area_wall: f64,
}

/// Radiation load of an unflanged open end: parallel resistance / inertance that matches Levine & Schwinger's low-ka
/// limit (end correction 0.6133 a, resistance (ka)^2 / 4).
#[derive(Clone, Copy, Default)]
pub struct Open {
    pub q_l: f64,
    pub q: f64,
    pub u: f64,
    pub t: f64,
    pub m: f64,
    /// exhausted gas still in front of the mouth, m3 (sucked back in first)
    pub plume: f64,
}

struct Liner {
    cell: usize,
    vol: f64,
    area: f64,
    res: f64,
    m: f64,
    e: f64,
}

pub struct Net {
    pub g: f64,
    pub cp: f64,
    pub cv: f64,
    pub pipes: Vec<Pipe>,
    pub noz: Nozzle,
    // conserved per volume
    rho: Vec<F>,
    mom: Vec<F>,
    ene: Vec<F>,
    ya: Vec<F>, // rho * mass fraction
    yf: Vec<F>,
    // primitive
    w_r: Vec<F>,
    w_u: Vec<F>,
    w_p: Vec<F>,
    w_a: Vec<F>,
    w_f: Vec<F>,
    // face states
    l: [Vec<F>; 5],
    r: [Vec<F>; 5],
    fx: [Vec<F>; 5],
    speed: Vec<F>,
    // geometry
    af: Vec<F>, // face area
    ac: Vec<F>, // cell volume / dx
    idx: Vec<F>, // 1 / dx
    fric: Vec<F>, // f / (2 D) * 4
    real: Vec<F>, // 1 for real cells
    tw: Vec<F>,
    heat: Vec<F>,
    // oscillating boundary layer: loss factor per cell and velocity memories
    visc: Vec<F>,
    mem: [Vec<F>; 4],
    pub wall_loss: f64,
    liners: Vec<Liner>,
    /// Random force per area on a cell (turbulence), set by the owner before a step, cleared by it.
    pub kick: Vec<(usize, f64)>,
    pub react: bool,
    /// s, how fast a flame eats through a pocket of mixture in the pipe
    pub mix_time: f64,
    ticks: u32,
    flame: Vec<bool>,
    pub flame_speed: f64,
    pub hot_spots: f64,
    /// scale of the self-ignition rate
    pub auto: f64,
    rng: Rng,
    pub burnt: f64,
    pub first_order: bool,
}

/// Corner frequencies (Hz) of the boundary-layer memories.
const LAYER: [f64; 4] = [30.0, 170.0, 950.0, 5400.0];
/// Heat transfer augmentation of pulsating flow over the steady Reynolds analogy.
const PULSE_HT: f64 = 2.0;

impl Net {
    pub fn new(g: f64, dx: f64, specs: &[PipeSpec], friction: f64) -> Net {
        let mut pipes = vec![];
        let mut n = 0;
        for s in specs {
            let c = ((s.len / dx).round() as usize).max(4);
            pipes.push(Pipe { s: n + 1, n: c, dx: s.len / c as f64, t_wall: s.t_wall, q_wall: 0.0, area_wall: 0.0 });
            n += c + 2;
        }
        let z = || vec![0.0; n + 1];
        let cv = R / (g - 1.0);
        let mut net = Net {
            g, cp: cv + R, cv, noz: Nozzle::new(g),
            rho: vec![1.0; n + 1], mom: z(), ene: vec![1.0; n + 1], ya: z(), yf: z(),
            w_r: vec![1.0; n + 1], w_u: z(), w_p: vec![1.0; n + 1], w_a: z(), w_f: z(),
            l: std::array::from_fn(|_| vec![1.0; n + 1]), r: std::array::from_fn(|_| vec![1.0; n + 1]), fx: std::array::from_fn(|_| z()), speed: z(),
            af: z(), ac: vec![1.0; n + 1], idx: vec![0.0; n + 1], fric: z(), real: z(), tw: vec![T0 as F; n + 1], heat: z(), visc: z(), mem: std::array::from_fn(|_| z()), wall_loss: 1.0,
            liners: vec![], kick: vec![], react: false, mix_time: 3e-3, ticks: 0, flame: vec![false; n + 1], flame_speed: 25.0, hot_spots: 0.0, auto: 1.0, rng: Rng::new(99), burnt: 0.0, first_order: false, pipes,
        };
        for (k, s) in specs.iter().enumerate() {
            let (s0, c, h) = (net.pipes[k].s, net.pipes[k].n, net.pipes[k].dx);
            let dia = |x: f64| -> f64 {
                let x = x.clamp(0.0, 1.0);
                let mut d = s.d[0].1;
                for w in s.d.windows(2) {
                    if x >= w[0].0 {
                        d = if x >= w[1].0 { w[1].1 } else { w[0].1 + (w[1].1 - w[0].1) * (x - w[0].0) / (w[1].0 - w[0].0).max(1e-9) };
                    }
                }
                d
            };
            let area = |x: f64| std::f64::consts::PI / 4.0 * dia(x).powi(2);
            for i in 0..=c {
                net.af[s0 + i] = area(i as f64 / c as f64) as F;
            }
            let mut aw = 0.0;
            for i in s0 - 1..=s0 + c {
                let j = i.clamp(s0, s0 + c - 1);
                let xm = (j - s0) as f64 / c as f64 + 0.5 / c as f64;
                net.ac[i] = 0.5 * (net.af[j] + net.af[j + 1]);
                net.idx[i] = (1.0 / h) as F;
                let d = dia(xm);
                net.fric[i] = (4.0 * friction / (2.0 * d)) as F;
                net.real[i] = if i >= s0 && i < s0 + c { 1.0 } else { 0.0 };
                net.tw[i] = s.t_wall as F;
                let rho = P0 / (R * s.t_gas);
                net.rho[i] = rho as F;
                net.ene[i] = (P0 / (g - 1.0)) as F;
                if i >= s0 && i < s0 + c { aw += std::f64::consts::PI * d * h; }
                if let Some((x0, x1, od, res)) = s.liner {
                    if i == j && xm >= x0 && xm <= x1 {
                        let vol = std::f64::consts::PI / 4.0 * (od * od - d * d).max(0.0) * h;
                        net.liners.push(Liner { cell: i, vol, area: std::f64::consts::PI * d * h, res, m: rho * vol, e: P0 / (g - 1.0) * vol });
                    }
                }
            }
            net.pipes[k].area_wall = aw;
        }
        net.primitives();
        net
    }

    /// Fill a pipe with one gas state.
    pub fn fill(&mut self, k: usize, f: impl Fn(f64) -> (f64, f64, f64, f64, f64)) {
        let (s, n) = (self.pipes[k].s, self.pipes[k].n);
        for i in 0..n {
            let (rho, u, p, a, fu) = f((i as f64 + 0.5) / n as f64);
            let j = s + i;
            self.rho[j] = rho as F;
            self.mom[j] = (rho * u) as F;
            self.ene[j] = (p / (self.g - 1.0) + 0.5 * rho * u * u) as F;
            self.ya[j] = (rho * a) as F;
            self.yf[j] = (rho * fu) as F;
        }
        self.primitives();
    }

    /// Cold walls and gas (engine has been standing).
    pub fn cool(&mut self, t: f64) {
        for k in 0..self.pipes.len() {
            self.pipes[k].t_wall = t;
            for i in self.pipes[k].s..self.pipes[k].s + self.pipes[k].n {
                self.tw[i] = t as F;
            }
            self.fill(k, |_| (P0 / (R * t), 0.0, P0, 1.0, 0.0));
        }
    }

    pub fn cells(&self) -> usize {
        self.pipes.iter().map(|p| p.n).sum()
    }
    /// Pipe-wise view: (density, velocity, pressure) of cell i.
    pub fn cell(&self, k: usize, i: usize) -> (f64, f64, f64) {
        let j = self.pipes[k].s + i;
        (self.w_r[j] as f64, self.w_u[j] as f64, self.w_p[j] as f64)
    }
    /// Every cell of every pipe for the live view: pressure over the outside, temperature, speed, flame.
    pub fn show(&self, out: &mut Vec<f32>) {
        for p in &self.pipes {
            for j in p.s..p.s + p.n {
                out.extend([self.w_p[j] - P0 as F, self.w_p[j] / (self.w_r[j] * R as F), self.w_u[j], f32::from(u8::from(self.flame[j]))]);
            }
        }
    }
    pub fn fractions(&self, k: usize, i: usize) -> (f64, f64) {
        let j = self.pipes[k].s + i;
        (self.w_a[j] as f64, self.w_f[j] as f64)
    }
    /// Total mass and energy in the pipes and liners.
    pub fn totals(&self) -> (f64, f64) {
        let (mut m, mut e) = (0.0, 0.0);
        for p in &self.pipes {
            for j in p.s..p.s + p.n {
                let v = self.ac[j] as f64 * p.dx;
                m += self.rho[j] as f64 * v;
                e += self.ene[j] as f64 * v;
            }
        }
        for l in &self.liners {
            m += l.m;
            e += l.e;
        }
        (m, e)
    }

    /// Conserved -> primitive; returns the largest |u| + c over dx (1 / s).
    pub fn primitives(&mut self) -> f64 {
        let n = self.rho.len();
        let g1 = (self.g - 1.0) as F;
        let g = self.g as F;
        // ghosts copy the end cells
        for p in &self.pipes {
            for (a, b) in [(p.s - 1, p.s), (p.s + p.n, p.s + p.n - 1)] {
                self.rho[a] = self.rho[b];
                self.mom[a] = self.mom[b];
                self.ene[a] = self.ene[b];
                self.ya[a] = self.ya[b];
                self.yf[a] = self.yf[b];
            }
        }
        let (rho, mom, ene, ya, yf) = (&self.rho[..n], &self.mom[..n], &self.ene[..n], &self.ya[..n], &self.yf[..n]);
        let (wr, wu, wp, wa, wf) = (&mut self.w_r[..n], &mut self.w_u[..n], &mut self.w_p[..n], &mut self.w_a[..n], &mut self.w_f[..n]);
        for i in 0..n {
            let ir = 1.0 / rho[i];
            let u = mom[i] * ir;
            wr[i] = rho[i];
            wu[i] = u;
            wp[i] = top(g1 * (ene[i] - 0.5 * mom[i] * u), 500.0);
            wa[i] = ya[i] * ir;
            wf[i] = yf[i] * ir;
        }
        let idx = &self.idx[..n];
        let speed = &mut self.speed[..n];
        for i in 0..n {
            speed[i] = (wu[i].abs() + (g * wp[i] / wr[i]).sqrt()) * idx[i];
        }
        let mut most = [0.0 as F; 16];
        for c in speed.chunks_exact(16) {
            for k in 0..16 {
                most[k] = top(most[k], c[k]);
            }
        }
        let rest = speed.chunks_exact(16).remainder().iter().fold(0.0 as F, |a, &b| a.max(b));
        most.iter().fold(rest, |a, &b| a.max(b)) as f64
    }

    /// Loss factor of the oscillating boundary layer from the gas temperature: 2 (1 + (g - 1) / sqrt(Pr)) / a * sqrt(nu / 2).
    pub fn viscosity(&mut self) {
        let k = 2.0 * (1.0 + (self.g - 1.0) / 0.84) * self.wall_loss;
        for i in 0..self.rho.len() {
            let t = self.w_p[i] as f64 / (self.w_r[i] as f64 * R);
            let nu = 1.57e-5 * (t / 300.0).max(0.5).powf(1.7) * P0 / self.w_p[i] as f64;
            let a = (self.ac[i] as f64 / std::f64::consts::PI).sqrt();
            self.visc[i] = (k / a * (nu / 2.0).sqrt()) as F;
        }
    }

    /// One time step. `ends[k]` = total flux (already times area) at the left and right end of pipe k, positive to the right.
    pub fn step(&mut self, dt: f64, ends: &[[Flux; 2]]) {
        self.reconstruct(dt);
        self.hllc();
        for (k, e) in ends.iter().enumerate() {
            let p = &self.pipes[k];
            for (side, f) in e.iter().enumerate() {
                let i = if side == 0 { p.s } else { p.s + p.n };
                let v = [f.m, f.mom, f.e, f.air, f.fuel];
                for c in 0..5 {
                    self.fx[c][i] = v[c] as F;
                }
            }
        }
        self.update(dt);
        self.line(dt);
        self.ticks += 1;
        if self.react && self.ticks % 4 == 0 {
            self.reaction(4.0 * dt);
        }
    }

    #[inline(never)]
    pub fn reconstruct(&mut self, dt: f64) {
        let n = self.rho.len();
        let k: F = if self.first_order { 0.0 } else { 0.5 };
        let hd = (0.5 * dt) as F;
        let g = self.g as F;
        let (r, u, p, a, f) = (&self.w_r[..n], &self.w_u[..n], &self.w_p[..n], &self.w_a[..n], &self.w_f[..n]);
        let idx = &self.idx[..n];
        let [lr, lu, lp, la, lf] = &mut self.l;
        let [rr, ru, rp, ra, rf] = &mut self.r;
        // face i lies between cells i - 1 and i: cell i writes the right state of face i and the left state of face i + 1
        let (lr, lu, lp, la, lf) = (&mut lr[..n], &mut lu[..n], &mut lp[..n], &mut la[..n], &mut lf[..n]);
        let (rr, ru, rp, ra, rf) = (&mut rr[..n], &mut ru[..n], &mut rp[..n], &mut ra[..n], &mut rf[..n]);
        // van Leer limiter: 2ab / (a + b) for equal signs, else 0
        #[inline(always)]
        fn lim(a: F, b: F) -> F {
            let ab = a * b;
            let s = a + b;
            let q = 2.0 * ab / (s + if s == 0.0 { 1.0 } else { 0.0 });
            if ab > 0.0 { q } else { 0.0 }
        }
        for i in 1..n - 1 {
            let dr = lim(r[i] - r[i - 1], r[i + 1] - r[i]);
            let du = lim(u[i] - u[i - 1], u[i + 1] - u[i]);
            let dp = lim(p[i] - p[i - 1], p[i + 1] - p[i]);
            let da = lim(a[i] - a[i - 1], a[i + 1] - a[i]);
            let df = lim(f[i] - f[i - 1], f[i + 1] - f[i]);
            let h = hd * idx[i];
            let r0 = r[i] - h * (u[i] * dr + r[i] * du);
            let u0 = u[i] - h * (u[i] * du + dp / r[i]);
            let p0 = p[i] - h * (u[i] * dp + g * p[i] * du);
            let a0 = a[i] - h * u[i] * da;
            let f0 = f[i] - h * u[i] * df;
            rr[i] = top(r0 - k * dr, 1e-3);
            ru[i] = u0 - k * du;
            rp[i] = top(p0 - k * dp, 500.0);
            ra[i] = a0 - k * da;
            rf[i] = f0 - k * df;
            lr[i + 1] = top(r0 + k * dr, 1e-3);
            lu[i + 1] = u0 + k * du;
            lp[i + 1] = top(p0 + k * dp, 500.0);
            la[i + 1] = a0 + k * da;
            lf[i + 1] = f0 + k * df;
        }
    }

    #[inline(never)]
    pub fn hllc(&mut self) {
        let n = self.rho.len();
        let g = self.g as F;
        let ig1 = 1.0 / (g - 1.0);
        let [lr, lu, lp, la, lf] = &self.l;
        let [rr, ru, rp, ra, rf] = &self.r;
        let (lr, lu, lp, la, lf) = (&lr[..n], &lu[..n], &lp[..n], &la[..n], &lf[..n]);
        let (rr, ru, rp, ra, rf) = (&rr[..n], &ru[..n], &rp[..n], &ra[..n], &rf[..n]);
        let [f0, f1, f2, f3, f4] = &mut self.fx;
        let (f0, f1, f2, f3, f4) = (&mut f0[..n], &mut f1[..n], &mut f2[..n], &mut f3[..n], &mut f4[..n]);
        let af = &self.af[..n];
        for i in 0..n {
            let cl = (g * lp[i] / lr[i]).sqrt();
            let cr = (g * rp[i] / rr[i]).sqrt();
            let sl = low(lu[i] - cl, ru[i] - cr);
            let sr = top(lu[i] + cl, ru[i] + cr);
            let ml = lr[i] * (sl - lu[i]);
            let mr = rr[i] * (sr - ru[i]);
            let ss = (rp[i] - lp[i] + lu[i] * ml - ru[i] * mr) / (ml - mr);
            let left = ss >= 0.0;
            let r = if left { lr[i] } else { rr[i] };
            let u = if left { lu[i] } else { ru[i] };
            let p = if left { lp[i] } else { rp[i] };
            let mk = if left { ml } else { mr };
            let s0 = if left { sl } else { sr };
            let s = if left { low(sl, 0.0) } else { top(sr, 0.0) };
            let a = if left { la[i] } else { ra[i] };
            let f = if left { lf[i] } else { rf[i] };
            let e = p * ig1 + 0.5 * r * u * u;
            let rs = mk / (s0 - ss);
            let es = rs * (e / r + (ss - u) * (ss + p / mk));
            let m = r * u + s * (rs - r);
            f0[i] = af[i] * m;
            f1[i] = af[i] * (r * u * u + p + s * (rs * ss - r * u));
            f2[i] = af[i] * ((e + p) * u + s * (es - e));
            f3[i] = af[i] * m * a;
            f4[i] = af[i] * m * f;
        }
    }

    #[inline(never)]
    pub fn update(&mut self, dt: f64) {
        let n = self.rho.len();
        let m = n - 1;
        let dt32 = dt as F;
        let (af, ac, idx, real) = (&self.af[..n], &self.ac[..n], &self.idx[..n], &self.real[..n]);
        let wp = &self.w_p[..n];
        let [f0, f1, f2, f3, f4] = &self.fx;
        let (f0, f1, f2, f3, f4) = (&f0[..n], &f1[..n], &f2[..n], &f3[..n], &f4[..n]);
        let (rho, mom, ene, ya, yf) = (&mut self.rho[..n], &mut self.mom[..n], &mut self.ene[..n], &mut self.ya[..n], &mut self.yf[..n]);
        for i in 0..m {
            let k = dt32 * idx[i] / ac[i] * real[i];
            rho[i] = top(rho[i] + k * (f0[i] - f0[i + 1]), 1e-3);
            mom[i] += k * (f1[i] - f1[i + 1] + wp[i] * (af[i + 1] - af[i]));
            ene[i] += k * (f2[i] - f2[i + 1]);
            ya[i] = top(ya[i] + k * (f3[i] - f3[i + 1]), 0.0);
            yf[i] = top(yf[i] + k * (f4[i] - f4[i + 1]), 0.0);
        }
        // wall friction (implicit) and wall heat by the Reynolds analogy; friction work stays in the gas
        let (fr, tw, heat) = (&self.fric[..n], &self.tw[..n], &mut self.heat[..n]);
        let (cp, icv) = (self.cp as F, (1.0 / self.cv) as F);
        for i in 0..m {
            let u = mom[i] / rho[i];
            let k = fr[i] * u.abs() * dt32;
            mom[i] /= 1.0 + k;
            let t = (ene[i] / rho[i] - 0.5 * u * u) * icv;
            // h pi D dx (Tw - T) per volume = 4 h / D (Tw - T), h = f/2 rho |u| cp
            let q = PULSE_HT as F * k / (1.0 + k) * rho[i] * cp * (tw[i] - t) * real[i];
            ene[i] += q;
            heat[i] -= q;
        }
        // Oscillating boundary layer (Kirchhoff): losses grow with the square root of the frequency. The root is built from
        // four high-pass relaxations of the velocity with corners at LAYER; steady flow is left to the friction above.
        let vis = &self.visc[..n];
        let [z0, z1, z2, z3] = &mut self.mem;
        let (z0, z1, z2, z3) = (&mut z0[..n], &mut z1[..n], &mut z2[..n], &mut z3[..n]);
        let om: [F; 4] = std::array::from_fn(|k| (std::f64::consts::TAU * LAYER[k]) as F);
        let wt: [F; 4] = std::array::from_fn(|k| om[k].sqrt() * 0.89 * dt32);
        let od: [F; 4] = std::array::from_fn(|k| om[k] * dt32);
        for i in 0..m {
            let u = mom[i] / rho[i];
            let (d0, d1, d2, d3) = (u - z0[i], u - z1[i], u - z2[i], u - z3[i]);
            mom[i] -= rho[i] * vis[i] * real[i] * (wt[0] * d0 + wt[1] * d1 + wt[2] * d2 + wt[3] * d3);
            z0[i] += od[0] * d0;
            z1[i] += od[1] * d1;
            z2[i] += od[2] * d2;
            z3[i] += od[3] * d3;
        }
        let kick = std::mem::take(&mut self.kick);
        for &(i, f) in &kick {
            // force per area f on the cell's cross-section
            let dm = (f * dt) as F * self.idx[i];
            let u = self.mom[i] / self.rho[i];
            self.mom[i] += dm;
            self.ene[i] += u * dm;
        }
        self.kick = kick;
        self.kick.clear();
    }

    /// Perforated tube in packing: every cell breathes through a flow resistance into the packed volume around it.
    #[inline(never)]
    fn line(&mut self, dt: f64) {
        for l in &mut self.liners {
            let i = l.cell;
            let v = self.ac[i] as f64 / self.idx[i] as f64;
            let (rho, mom, ene) = (self.rho[i] as f64, self.mom[i] as f64, self.ene[i] as f64);
            let p = (self.g - 1.0) * (ene - 0.5 * mom * mom / rho);
            let pl = (self.g - 1.0) * l.e / l.vol;
            let z = l.res * RHO0 * C0;
            // stable through an implicit pressure relaxation
            let k = self.g * (1.0 / v + 1.0 / l.vol) * p * l.area / z * dt;
            let q = (p - pl) * l.area / z * dt / (1.0 + k); // volume
            let gg = self.g / (self.g - 1.0);
            let (dm, de) = if q > 0.0 { (q * rho, q * gg * p) } else { (q * l.m / l.vol, q * gg * pl) };
            self.rho[i] = (rho - dm / v) as F;
            self.ene[i] = (ene - de / v) as F;
            if dm > 0.0 {
                let f = (1.0 - dm / v / rho) as F;
                self.mom[i] *= f;
                self.ya[i] *= f;
                self.yf[i] *= f;
            }
            l.m += dm;
            l.e += de;
            // the packing exchanges heat with its steel shell slowly
            let tl = l.e / (l.m * self.cv);
            l.e += l.m * self.cv * (self.tw[i] as f64 - tl) * (dt * 4.0).min(1.0);
        }
    }

    /// After-fire: unburnt fuel and air in the exhaust burn where they are hot enough (one-step Arrhenius), where a flame
    /// reaches them (it travels at `flame_speed` relative to the gas), or at a glowing spot of a hot wall.
    #[inline(never)]
    fn reaction(&mut self, dt: f64) {
        let icv = 1.0 / self.cv;
        for p in &self.pipes {
            let glow = ((p.t_wall - 650.0) / 300.0).clamp(0.0, 1.0) * self.hot_spots * dt / p.n as f64;
            // most of the time no pipe holds anything that could burn: look at all cells at once first
            let (yf, ya, rho) = (&self.yf[p.s..p.s + p.n], &self.ya[p.s..p.s + p.n], &self.rho[p.s..p.s + p.n]);
            let mut some = false;
            for i in 0..p.n {
                some |= low(yf[i], ya[i] / AFR as F) >= 3e-4 * rho[i];
            }
            if !some {
                self.flame[p.s..p.s + p.n].fill(false);
                continue;
            }
            let (pf, mut carried) = (dt / p.dx, false);
            for i in p.s..p.s + p.n {
                let lit = self.flame[i];
                let burn = self.yf[i].min(self.ya[i] / AFR as F);
                if burn < 3e-4 * self.rho[i] {
                    self.flame[i] = false;
                    carried = false;
                    continue;
                }
                let rho = self.rho[i] as f64;
                let u = self.mom[i] as f64 / rho;
                let t = (self.ene[i] as f64 / rho - 0.5 * u * u) * icv;
                // a flame needs a mixture within the limits
                let rich = burn as f64 / rho;
                let can = rich > 0.012;
                let mut on = lit && rich > 0.008;
                if carried && can {
                    on = true;
                }
                carried = false;
                if can && !on && self.rng.uni() < glow {
                    on = true;
                }
                if lit {
                    // to the right with the gas, to the left against it
                    carried = self.rng.uni() < (self.flame_speed + u).max(0.0) * pf;
                    if i > p.s && self.rng.uni() < (self.flame_speed - u).max(0.0) * pf {
                        self.flame[i - 1] = true;
                    }
                }
                let hot = if t > 750.0 { 4.0e9 * (-20_000.0 / t).exp() * self.auto } else { 0.0 };
                self.flame[i] = on;
                if !on && hot == 0.0 {
                    continue;
                }
                let rate = if on { 1.0 / self.mix_time } else { 1.0 / (1.0 / hot + self.mix_time) };
                let df = burn as f64 * (rate * dt).min(0.5);
                self.yf[i] -= df as F;
                self.ya[i] -= (df * AFR) as F;
                self.ene[i] += (df * LHV * 0.9) as F;
                self.burnt += df * self.ac[i] as f64 * p.dx;
            }
        }
    }
    /// A flame enters the pipe at one end (cylinder still burning as its valve opens).
    pub fn ignite(&mut self, k: usize, right: bool) {
        let i = self.end_cell(k, right);
        self.flame[i] = true;
    }

    /// Wall temperature of each pipe from the heat it took (thin steel), `speed` > 1 to warm up faster than life.
    pub fn walls(&mut self, dt: f64, speed: f64) {
        for p in &mut self.pipes {
            let mut q = 0.0;
            for i in p.s..p.s + p.n {
                q += self.heat[i] as f64 * self.ac[i] as f64 * p.dx;
                self.heat[i] = 0.0;
            }
            p.q_wall = q / dt; // W
            let out = p.area_wall * (25.0 * (p.t_wall - T0) + 1.5 * 5.67e-8 * (p.t_wall.powi(4) - T0.powi(4)));
            let cap = p.area_wall * 0.0016 * 7800.0 * 500.0;
            p.t_wall = (p.t_wall + (q - out * dt) / cap * speed).clamp(T0, 1250.0);
            for i in p.s..p.s + p.n {
                self.tw[i] = p.t_wall as F;
            }
        }
    }

    pub fn end_area(&self, k: usize, right: bool) -> f64 {
        let p = &self.pipes[k];
        self.af[if right { p.s + p.n } else { p.s }] as f64
    }
    pub fn end_cell(&self, k: usize, right: bool) -> usize {
        let p = &self.pipes[k];
        if right { p.s + p.n - 1 } else { p.s }
    }

    #[inline]
    fn end_state(&self, i: usize) -> (f64, f64, f64) {
        (self.w_r[i] as f64, self.w_u[i] as f64, self.w_p[i] as f64)
    }
    /// x^(1 / gamma); second-order series close to 1, where an open end nearly always is.
    #[inline]
    fn expand(&self, x: f64) -> f64 {
        let (d, a) = (x - 1.0, 1.0 / self.g);
        if d.abs() < 0.03 { 1.0 + a * d * (1.0 + 0.5 * (a - 1.0) * d) } else { x.powf(a) }
    }

    /// Rigid wall.
    pub fn bc_closed(&self, k: usize, right: bool) -> Flux {
        let i = self.end_cell(k, right);
        let s = if right { 1.0 } else { -1.0 };
        let (r, u, pc) = self.end_state(i);
        let z = (self.g * pc * r).sqrt();
        let p = (pc + z * s * u).max(500.0);
        Flux { mom: p * self.end_area(k, right), ..Default::default() }
    }

    /// Pipe end joined to a volume through a restriction of effective area `a` (<= pipe area): quasi-steady nozzle flow
    /// matched to the outgoing characteristic of the pipe. Returned flux is positive to the right; `jet` = speed in the throat.
    pub fn bc_orifice(&self, k: usize, right: bool, a: f64, res: Res) -> (Flux, f64) {
        if a <= 1e-9 {
            return (self.bc_closed(k, right), 0.0);
        }
        let i = self.end_cell(k, right);
        let s = if right { 1.0 } else { -1.0 };
        let area = self.end_area(k, right);
        let (r, u, p) = self.end_state(i);
        let uo = s * u;
        let c = (self.g * p / r).sqrt();
        let z = r * c;
        let pw = (p + z * uo).max(500.0); // pressure if the end were closed
        let t = p / (R * r);
        let out = pw > res.p;
        let wmax = (pw - res.p) / z; // signed face velocity at which the face pressure equals the volume's
        // mass flow through the restriction for a face velocity w (outward positive)
        let mdot = |w: f64| -> (f64, f64) {
            let pf = (pw - z * w).max(500.0);
            if out {
                let tt = t + 0.5 * w * w / self.cp;
                let pt = pf + 0.5 * r * w * w;
                (a * pt / (R * tt).sqrt() * self.noz.psi(res.p / pt), pf)
            } else {
                (-a * res.p / (R * res.t).sqrt() * self.noz.psi(pf / res.p), pf)
            }
        };
        let rho_f = |w: f64, pf: f64| if out { r } else { pf / (R * (res.t - 0.5 * w * w / self.cp).max(100.0)) };
        // residual changes sign between w = 0 and w = wmax: Illinois iteration
        let (mut a0, mut b0) = (0.0, wmax);
        let mut fa = -mdot(0.0).0;
        let (mb, pb) = mdot(wmax);
        let mut fb = rho_f(wmax, pb) * wmax * area - mb;
        let mut w = wmax;
        if fa != 0.0 && fa * fb < 0.0 {
            for _ in 0..12 {
                w = b0 - fb * (b0 - a0) / (fb - fa);
                let (m, pf) = mdot(w);
                let f = rho_f(w, pf) * w * area - m;
                if f.abs() < 1e-6 * z * area * 1e-2 + 1e-7 * m.abs() {
                    break;
                }
                if f * fb < 0.0 {
                    a0 = b0;
                    fa = fb;
                } else {
                    fa *= 0.5;
                }
                b0 = w;
                fb = f;
            }
        }
        let (m, pf) = mdot(w);
        // Mach limit at the face for strong inflow
        let w = w.clamp(-900.0, c);
        let (tt, air, fuel) = if out { (t + 0.5 * uo * uo / self.cp, self.w_a[i] as f64, self.w_f[i] as f64) } else { (res.t, res.air, res.fuel) };
        let up = if out { pf } else { res.p };
        let dn = if out { res.p } else { pf };
        let jet = {
            // speed scale of the jet from the tabulated mass flow (exact for small drops, sonic-like when choked)
            let pr = (dn / up).clamp(0.2, 1.0);
            self.noz.psi(pr) * (R * tt).sqrt() / pr.sqrt()
        };
        let m = s * m;
        (Flux { m, mom: pf * area + m * w * s, e: m * self.cp * tt, air: m * air, fuel: m * fuel }, jet)
    }

    /// Full-bore joint with a small volume (pipe junction): Riemann problem against gas at rest.
    pub fn bc_junction(&self, k: usize, right: bool, res: Res) -> Flux {
        let i = self.end_cell(k, right);
        let s = if right { 1.0 } else { -1.0 };
        let (rl, u, pl) = self.end_state(i);
        let ul = s * u;
        let (rr, pr) = (res.p / (R * res.t), res.p);
        let g = self.g;
        let (cl, cr) = ((g * pl / rl).sqrt(), (g * pr / rr).sqrt());
        let (sl, sr) = ((ul - cl).min(-cr), (ul + cl).max(cr));
        let (ml, mr) = (rl * (sl - ul), rr * sr);
        let ss = (pr - pl + ul * ml) / (ml - mr);
        let (r, u, p, mk, s0, sk, a, f) = if ss >= 0.0 { (rl, ul, pl, ml, sl, sl.min(0.0), self.w_a[i] as f64, self.w_f[i] as f64) } else { (rr, 0.0, pr, mr, sr, sr.max(0.0), res.air, res.fuel) };
        let e = p / (g - 1.0) + 0.5 * r * u * u;
        let rs = mk / (s0 - ss);
        let es = rs * (e / r + (ss - u) * (ss + p / mk));
        let area = self.end_area(k, right);
        let m = s * area * (r * u + sk * (rs - r));
        Flux { m, mom: area * (r * u * u + p + sk * (rs * ss - r * u)), e: s * area * ((e + p) * u + sk * (es - e)), air: m * a, fuel: m * f }
    }

    /// Open end into the atmosphere with its radiation load.
    pub fn bc_open(&self, k: usize, right: bool, o: &mut Open, dt: f64, amb: Res) -> Flux {
        let i = self.end_cell(k, right);
        let s = if right { 1.0 } else { -1.0 };
        let area = self.end_area(k, right);
        let rad = (area / std::f64::consts::PI).sqrt();
        let (r, u, p) = self.end_state(i);
        let uo = s * u;
        let c = (self.g * p / r).sqrt();
        let z = r * c;
        let r_rad = 1.504 * RHO0 * C0 / area;
        let l_rad = 0.6133 * RHO0 * rad / area;
        // p_f = p + z (uo - w), p_f = p0 + R (S w - q_l)
        let mut w = (p + z * uo - amb.p + r_rad * o.q_l) / (z + r_rad * area);
        let mut pf = amb.p + r_rad * (area * w - o.q_l);
        let t = p / (R * r);
        let f;
        if w >= 0.0 {
            if w > c {
                // sonic exit: the outside no longer reaches the pipe
                w = uo.max(c);
                pf = p;
            }
            let rf = r * self.expand((pf / p).max(0.05));
            let m = rf * w * area;
            let tt = pf / (R * rf) + 0.5 * w * w / self.cp;
            f = Flux { m: s * m, mom: pf * area + m * w, e: s * m * self.cp * tt, air: s * m * self.w_a[i] as f64, fuel: s * m * self.w_f[i] as f64 };
            o.t = t;
            o.plume = (o.plume + w * area * dt).min(2.0 * area * rad);
        } else {
            // inflow: Bernoulli drop with the entry loss of a sharp edge
            // its own puff comes back first, more and more thinned with fresh air: an edge between hot and cold gas would click
            // each time it passes the mouth
            let own = { let x = (o.plume / (2.0 * area * rad)).clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
            let mix = |hot: f64, cold: f64| cold + (hot - cold) * own;
            let (tin, air, fuel) = (mix(o.t, amb.t), mix(self.w_a[i] as f64, amb.air), mix(self.w_f[i] as f64, amb.fuel));
            let rin = pf / (R * tin);
            for _ in 0..2 {
                let drop = 0.5 * rin * w * w * 1.5;
                w = ((p + z * uo - amb.p + r_rad * o.q_l + drop) / (z + r_rad * area)).min(0.0);
                pf = amb.p + r_rad * (area * w - o.q_l) - drop;
            }
            let m = rin * w * area;
            f = Flux { m: s * m, mom: pf * area + m * w, e: s * m * self.cp * tin, air: s * m * air, fuel: s * m * fuel };
            o.plume = (o.plume + w * area * dt).max(0.0);
        }
        let q = area * w;
        o.q_l += r_rad * (q - o.q_l) / l_rad * dt;
        o.q = q;
        o.u = w;
        o.m = f.m * s;
        f
    }
}
