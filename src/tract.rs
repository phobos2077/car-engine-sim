//! Airways of a body: sound in tubes of changing width whose walls are soft. Pressure in the cells, flow through the faces between
//! them, half a step apart (leapfrog). Speeds stay below a tenth of sound here, so unlike the pipes of the engine (`gas.rs`) the
//! waves are linear and what the flow does in the glottis is calculated there (`folds.rs`).

/// Moist air at body temperature: density, speed of sound, viscosity.
pub const RHO: f64 = 1.14;
pub const C: f64 = 350.0;
pub const MU: f64 = 1.9e-5;
/// Corner frequencies (Hz) of the boundary-layer memories, as in `gas.rs`.
const LAYER: [f64; 4] = [30.0, 170.0, 950.0, 5400.0];

/// Soft tissue per area of wall: mass (kg / m2), damping (Pa s / m), stiffness (Pa / m).
#[derive(Clone, Copy, Debug)]
pub struct Wall { pub m: f64, pub b: f64, pub k: f64 }

/// The open end of a tube: air that moves along and sound that leaves (resistance and inertance in parallel).
#[derive(Clone, Copy, Default, Debug)]
pub struct Mouth { inert: f64 }
impl Mouth {
    /// New flow through an opening of area `a` behind a last half cell of `half` metres at pressure `p`.
    #[inline]
    pub fn flow(&mut self, q: f64, p: f64, a: f64, half: f64, dt: f64) -> f64 {
        let r = 128.0 * RHO * C / (9.0 * std::f64::consts::PI.powi(2) * a);
        let l = 8.0 * RHO / (3.0 * std::f64::consts::PI * (std::f64::consts::PI * a).sqrt());
        let k = dt * a / (RHO * half);
        // both at the end of the step: the air that moves along follows within three steps
        let x = dt * r / l;
        let r = r / (1.0 + x);
        let new = (q + k * (p + r * self.inert)) / (1.0 + k * r);
        self.inert += x / (1.0 + x) * (new - self.inert);
        new
    }
}

pub struct Tube {
    pub n: usize,
    pub dx: f64,
    /// area of the cells and of the faces (m2), perimeter (m)
    pub a: Vec<f64>,
    pub af: Vec<f64>,
    round: Vec<f64>,
    /// number of equal tubes side by side (branching airways)
    count: Vec<f64>,
    pub p: Vec<f64>,
    pub q: Vec<f64>,
    /// speed and way of the wall outwards
    pub v: Vec<f64>,
    pub y: Vec<f64>,
    mem: [Vec<f64>; 4],
    cp: Vec<f64>,
    cq: Vec<f64>,
    visc: Vec<f64>,
    /// pressure the change of shape makes in one step, and how much more in the next
    squeeze: Vec<f64>,
    more: Vec<f64>,
    pub wall: Wall,
    pub loss: f64,
    dt: f64,
}

impl Tube {
    /// As many cells as the time step allows for a tube that is never shorter than `shortest`.
    pub fn new(shortest: f64, dt: f64, wall: Wall, loss: f64) -> Tube {
        let n = ((shortest / (C * dt * 1.10)) as usize).max(2);
        let z = || vec![0.0; n + 1];
        Tube { n, dx: shortest / n as f64, a: vec![1e-4; n], af: vec![1e-4; n + 1], round: z(), count: vec![1.0; n], p: z(), q: z(), v: z(), y: z(), mem: std::array::from_fn(|_| z()), cp: z(), cq: z(), visc: z(), squeeze: z(), more: z(), wall, loss, dt }
    }
    /// Length and area over the way (0 to 1). `over`: time (s) the change takes, 0 = it has always been so.
    pub fn shape(&mut self, len: f64, area: impl Fn(f64) -> f64, over: f64) {
        self.many(len, |x| (area(x), 1.0), over)
    }
    /// The same for airways that branch: whole area and number of tubes.
    pub fn many(&mut self, len: f64, area: impl Fn(f64) -> (f64, f64), over: f64) {
        let n = self.n;
        self.dx = len / n as f64;
        for i in 0..n {
            let (a, c) = area((i as f64 + 0.5) / n as f64);
            let a = a.max(2e-7);
            // (the last film of air between lips or tongue and palate is too little to push anything)
            let out = RHO * C * C * (self.a[i] - a) / a * self.dt / over * (a / (a + 3e-6)).powi(2);
            if over > 0.0 { self.more[i] = (out - self.squeeze[i]) * self.dt / over; } else { (self.squeeze[i], self.more[i]) = (0.0, 0.0); }
            self.a[i] = a;
            self.count[i] = c;
            self.round[i] = (4.0 * std::f64::consts::PI * a * c).sqrt();
            self.cp[i] = self.dt * RHO * C * C / (a * self.dx);
        }
        // losses of the oscillating boundary layer: friction and heat, Kirchhoff
        let layer = self.loss * (1.0 + 0.4 / 0.84) * (MU / RHO / 2.0).sqrt() * 0.89 * self.dt;
        for i in 0..=n {
            let (l, r) = (i.max(1) - 1, i.min(n - 1));
            // two half cells one behind the other; next to a much wider cell a little less, else the waves in the narrow one outrun the step
            self.af[i] = (2.0 / (1.0 / self.a[l] + 1.0 / self.a[r])).min(1.08 * self.a[l].min(self.a[r]));
            self.cq[i] = self.dt * self.af[i] / (RHO * self.dx);
            // (in the last film before all is shut the friction is all there is; more than this a step cannot take)
            self.visc[i] = (layer * 0.5 * (self.round[l] / self.a[l] + self.round[r] / self.a[r])).min(0.25 / LAYER.iter().map(|f| (std::f64::consts::TAU * f).sqrt()).sum::<f64>());
        }
    }
    /// Pressure from the flow, and what the pressure does to the walls. `side`: cell, share of the next cell, flow out of them into a branch.
    #[inline]
    pub fn press(&mut self, side: &[(usize, f64, f64)]) {
        let n = self.n;
        let (p, q, v, y) = (&mut self.p[..n], &self.q[..n + 1], &mut self.v[..n], &mut self.y[..n]);
        let (cp, round, sq, more) = (&self.cp[..n], &self.round[..n], &mut self.squeeze[..n], &self.more[..n]);
        let Wall { m, b, k } = self.wall;
        let (dt, dx) = (self.dt, self.dx);
        let (km, kb) = (dt / m, 1.0 / (1.0 + dt * b / m));
        for &(i, w, f) in side { p[i] -= cp[i] * f * (1.0 - w); if w > 0.0 { p[i + 1] -= cp[i + 1] * f * w; } }
        for i in 0..n {
            sq[i] += more[i];
            p[i] += cp[i] * (q[i] - q[i + 1] - round[i] * dx * v[i]) + sq[i];
            v[i] = (v[i] + km * (p[i] - k * y[i])) * kb;
            y[i] += dt * v[i];
        }
    }
    /// Flow through the inner faces from the pressure; the two ends belong to the owner.
    #[inline]
    pub fn push(&mut self) {
        let n = self.n;
        let [z0, z1, z2, z3] = &mut self.mem;
        let (z0, z1, z2, z3) = (&mut z0[..n], &mut z1[..n], &mut z2[..n], &mut z3[..n]);
        let (p, q, cq, visc) = (&self.p[..n], &mut self.q[..n], &self.cq[..n], &self.visc[..n]);
        let om: [f64; 4] = LAYER.map(|f| std::f64::consts::TAU * f);
        let (w, o) = (om.map(f64::sqrt), om.map(|x| x * self.dt));
        for i in 1..n {
            let u = q[i];
            let (d0, d1, d2, d3) = (u - z0[i], u - z1[i], u - z2[i], u - z3[i]);
            q[i] = u + cq[i] * (p[i - 1] - p[i]) - visc[i] * (w[0] * d0 + w[1] * d1 + w[2] * d2 + w[3] * d3);
            z0[i] += o[0] * d0;
            z1[i] += o[1] * d1;
            z2[i] += o[2] * d2;
            z3[i] += o[3] * d3;
        }
    }
    /// A jet leaves cell `i` of area `a`: it loses its speed behind it, and rubs along narrow walls. `k` = share of this loss.
    #[inline]
    pub fn jet(&mut self, i: usize, a: f64, k: f64) {
        // (the more it narrows, the less passes; at nothing, nothing)
        let q = self.q[i + 1];
        let g = self.dt * self.af[i + 1] / (RHO * self.dx) * k;
        // a slit about 8 mm wide, 1 cm long
        let h = (a / 0.008).clamp(1e-7, 0.004);
        let b = 1.0 + g * 12.0 * MU * 0.01 / (h * h * a);
        self.q[i + 1] = 2.0 * q / (b + (b * b + 4.0 * g * 0.5 * RHO / (a * a) * q.abs()).sqrt());
    }
    /// The shape no longer changes; `over` as above.
    pub fn settle(&mut self, over: f64) { for (m, s) in self.more.iter_mut().zip(&self.squeeze) { *m = -s * self.dt / over; } }
    /// No sound, walls at rest.
    pub fn still(&mut self) {
        for v in [&mut self.p, &mut self.q, &mut self.v, &mut self.y].into_iter().chain(&mut self.mem) { v.fill(0.0); }
    }
    /// Pressure step `dp` across face `i` for one time step (turbulence).
    #[inline]
    pub fn kick(&mut self, i: usize, dp: f64) { self.q[i] += self.cq[i] * dp; }
    /// Volume the walls push outwards per second, a share of which is heard through the skin.
    pub fn skin(&self) -> f64 { (0..self.n).map(|i| self.round[i] * self.dx * self.v[i]).sum() }
    pub fn volume(&self) -> f64 { self.a.iter().sum::<f64>() * self.dx }
    pub fn cell(&self, at: f64) -> usize { ((at / self.dx) as usize).min(self.n - 1) }
    /// The two cells around a place and the share of the second, so that a small change of length changes the sound a little too.
    pub fn between(&self, at: f64) -> (usize, f64) {
        let x = (at / self.dx - 0.5).clamp(0.0, self.n as f64 - 1.001);
        (x as usize, x.fract())
    }
}

/// A dead end or a second way out beside a tube, joined to one of its cells.
pub struct Branch { pub tube: Tube, pub at: f64, pub mouth: Option<Mouth>, neck: f64, sinuses: Vec<Sinus>, out: Vec<(usize, f64, f64)> }
/// A hollow in the bone beside the nose behind a narrow hole: swallows the tones around its own.
struct Sinus { gain: f64, damp: f64, soft: f64, p: f64 }
impl Branch {
    pub fn new(tube: Tube, at: f64, open: bool) -> Branch { Branch { tube, at, mouth: open.then(Mouth::default), neck: 0.0, sinuses: vec![], out: vec![] } }
    /// Hole at `at` (m from the door) of this area and length into a hollow of this volume; `damp`: how fast its ringing dies (1/s).
    pub fn sinus(&mut self, at: f64, area: f64, length: f64, volume: f64, damp: f64, dt: f64) {
        // the air just outside both ends moves along
        let l = length + 1.6 * (area / std::f64::consts::PI).sqrt();
        self.sinuses.push(Sinus { gain: dt * area / (RHO * l), damp: 1.0 / (1.0 + dt * damp), soft: dt * RHO * C * C / volume, p: 0.0 });
        self.out.push((self.tube.cell(at), 0.0, 0.0));
    }
    /// Area of the way in from the main tube (m2), never wider than what it leads into on both sides.
    pub fn door(&mut self, area: f64, main: f64) { self.neck = area.min(self.tube.a[0]).min(0.6 * main); }
    /// Flow into the branch for the main tube's pressure at its cell.
    #[inline]
    pub fn step(&mut self, main: f64, dt: f64) {
        let t = &mut self.tube;
        t.press(&self.out);
        for (s, o) in self.sinuses.iter_mut().zip(&mut self.out) {
            o.2 = (o.2 + s.gain * (t.p[o.0] - s.p)) * s.damp;
            s.p += s.soft * o.2;
        }
        t.push();
        let n = t.n;
        // half a cell and the air that moves along on both sides of the door
        let l = 0.5 * t.dx + 1.0 * (self.neck / std::f64::consts::PI).sqrt();
        let k = dt * self.neck / (RHO * l);
        // slits and folds of mucosa at the door damp the flow
        t.q[0] = (t.q[0] + k * (main - t.p[0])) / (1.0 + 60.0 * dt);
        t.q[n] = match &mut self.mouth { Some(m) => m.flow(t.q[n], t.p[n - 1], t.a[n - 1], 0.5 * t.dx, dt), None => 0.0 };
    }
}
