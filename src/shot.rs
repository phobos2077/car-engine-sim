//! A shot: powder burns behind the charge, pushes it and the air before it through the barrel, and the hot gas bursts out behind
//! it. One gas flow from the breech to the open air: cells that move with the gas (Lagrange) in a tube that widens into a sphere
//! at the muzzle, shocks by artificial viscosity (von Neumann, Richtmyer). Then the noise of the outflowing jet. The metal is in `steel.rs`.
use crate::json::Json;
use crate::noise::Turb;
use std::f64::consts::{PI, TAU};

const P0: f64 = 101_325.0;
const RHO: f64 = 1.18;
const C: f64 = 343.0;
/// Linear part of the artificial viscosity: less leaves false ringing behind a shock, more softens it.
const VIS: f64 = 0.3;
/// Distance from the muzzle (m) at which the blast is taken from the flow, and the rate of that record.
pub const NEAR: f64 = 0.6;
pub const RATE: f64 = 192e3;

pub struct Gun { pub bore: f64, pub barrel: f64, pub powder: f64, pub load: f64, pub pellets: f64, pub pellet_d: f64, pub flash: f64, pub burn: f64, pub force: f64, pub room: f64, pub start: f64, pub mass: f64, pub lock: f64, pub friction: f64, pub covolume: f64, pub gap: f64, pub gap_width: f64, pub coated: f64 }
impl Gun {
    pub fn new(j: &Json) -> Result<Gun, String> {
        let g = Gun {
            bore: j.f_or("bore", 0.0185), barrel: j.f_or("barrel", 0.305), powder: j.f_or("powder", 0.0019), load: j.f_or("load", 0.0345), pellets: j.f_or("pellets", 9.0), pellet_d: j.f_or("pellet_d", 0.0084),
            flash: j.f_or("flash", 0.3), burn: j.f_or("burn", 0.9), force: j.f_or("force", 1.0e6), room: j.f_or("room", 5e-6), start: j.f_or("start", 3e6), mass: j.f_or("mass", 2.3),
            lock: j.f_or("lock", 0.0032).clamp(0.0, 0.02),
            friction: j.f_or("friction", 1.5e6), covolume: j.f_or("covolume", 1e-3), gap: j.f_or("gap", 0.0), gap_width: j.f_or("gap_width", 0.0), coated: j.f_or("coated", 0.0),
        };
        let ok = (0.004..0.03).contains(&g.bore) && (0.04..1.2).contains(&g.barrel) && (1e-4..0.01).contains(&g.powder) && (1e-3..0.1).contains(&g.load) && g.room > g.powder / 1600.0 * 1.15 && (0.0..=1.0).contains(&g.flash);
        if ok { Ok(g) } else { Err("this gun cannot be calculated".into()) }
    }
}

pub struct Shot {
    /// overpressure (Pa) at `NEAR` m from the muzzle, as if it went out equally in all directions
    pub blast: Vec<f64>,
    /// the outflowing gas, at 48 kHz, Pa at 1 m
    pub jet: Vec<f32>,
    /// gas that escapes at the gap of a revolver, at 48 kHz, Pa at 1 m
    pub leak: Vec<f32>,
    /// when the hammer reaches the primer (s)
    pub lock: f64,
    pub speed: f64,
    /// it never left the barrel
    pub stuck: bool,
    /// greatest pressure at the breech (Pa), pressure behind the charge as it leaves
    pub top: f64,
    pub last: f64,
    /// when the charge leaves the muzzle (s); every time counts from the moment the sear lets the hammer go
    pub out: f64,
    /// share of the powder burnt inside
    pub burnt: f64,
    /// breech pressure (Pa), place of the charge (m), each `STEP` s
    pub breech: Vec<f64>,
    pub charge: Vec<f64>,
    /// pressure (Pa) by time and place: `PLACES` places from the breech to `VIEW` m past the muzzle; edge of the powder gas
    pub map: Vec<f32>,
    pub edge: Vec<f64>,
}
pub const STEP: f64 = 2.5e-5;
pub const PLACES: usize = 96;
pub const VIEW: f64 = 0.35;

pub fn fire(g: &Gun, secs: f64) -> Shot {
    let (a, l) = (g.bore / 2.0, g.barrel);
    let a0 = PI * a * a;
    // unflanged mouth: the way out has the inertia of 0.61 radii of tube, far away it is a whole sphere
    const K: f64 = 0.92;
    let area = |x: f64| { let s = (x - l).max(0.0) / a; a0 * (1.0 + K * s + 4.0 * s * s) };
    let vol = |x: f64| { let s = (x - l).max(0.0) / a; a0 * (x.min(l) + a * (s + K * s * s / 2.0 + 4.0 * s * s * s / 3.0)) };
    let solid = 1600.0;      // powder grains, kg / m3
    let covol = g.covolume;      // room the molecules take up, m3 / kg
    let (gp, ga) = (1.24, 1.4);
    let cold = g.force / (gp - 1.0);      // energy a kg of powder leaves in its gas

    // powder: fine cells at the breech, they stay in the barrel
    const NP: usize = 60;
    let base = g.room / a0;
    let mut x = vec![0.0];
    let q: f64 = 1.03;
    let first = (q - 1.0) / (q.powi(NP as i32) - 1.0);
    for i in 0..NP { x.push(x[i] + base * first * q.powi(i as i32)); }
    let mut front = NP;      // the edge between powder gas and air; the charge sits here
    // the charge is `thick` long; for the flow it is one heavy wall
    let mut dx = 9e-4;
    let reach = l + NEAR + 0.5;
    while *x.last().unwrap() < reach {
        let at = *x.last().unwrap();
        if at > l + 0.02 { dx = (dx * 1.01f64).min(1.3e-3); }
        x.push(at + dx);
    }
    let mut n = x.len() - 1;
    let mut gam: Vec<f64> = (0..n).map(|i| if i < NP { gp } else { ga }).collect();
    let mut v: Vec<f64> = (0..n).map(|i| vol(x[i + 1]) - vol(x[i])).collect();
    let mut m: Vec<f64> = (0..n).map(|i| if i < NP { g.powder * v[i] / g.room } else { RHO * v[i] }).collect();
    let (mut z, mut lit) = (vec![0.0f64; n], vec![0.0f64; n]);
    // the primer: a little hot gas
    let free = |powder: bool, m: f64, v: f64, z: f64| if powder { v - m * ((1.0 - z) / solid + z * covol) } else { v };
    let mut e: Vec<f64> = (0..n).map(|i| { let p = if i < NP { 1.2e6 } else { P0 }; p * free(i < NP, m[i], v[i], 0.0) / (gam[i] - 1.0) }).collect();
    let mut p: Vec<f64> = (0..n).map(|i| if i < NP { 1.2e6 } else { P0 }).collect();
    let mut qv = vec![0.0f64; n];
    let mut u = vec![0.0f64; n + 1];
    let (mut heavy, mut gone) = (g.load, false);
    let (mut sx, mut su) = (x[front], 0.0);      // the charge by itself once it is out
    let (mut t, mut next, mut look) = (0.0f64, 0.0f64, 0.0f64);
    let mut s = Shot { blast: vec![], jet: vec![], leak: vec![], lock: g.lock, stuck: false, speed: 0.0, top: 0.0, last: 0.0, out: 0.0, burnt: 0.0, breech: vec![], charge: vec![], map: vec![], edge: vec![] };
    let mut jet: Vec<(f64, f64, f64)> = vec![];      // time, power (W), speed of the outflow
    let mut leak: Vec<(f64, f64, f64)> = vec![];
    let slot = TAU * a * g.gap_width;
    let mut push = 0.0;      // outer edge: what a spherical wave adds to u = p / rho c
    let mut live = front + 6;      // nothing has moved beyond
    let probe = l + NEAR;
    let mut at = n - 1;
    let end = secs;
    let mut steps = 0;
    while t < end {
        // never hang: a flow that cannot go on ends here
        steps += 1;
        if steps > 600_000 || !t.is_finite() { break; }
        // time step
        let mut dt: f64 = 2e-6;
        for i in 0..live.min(n) {
            let d = x[i + 1] - x[i];
            let r = m[i] / v[i];
            let c2 = gam[i] * (p[i] + 2.0 * qv[i]) / r * if i < front { v[i] / free(true, m[i], v[i], z[i]) } else { 1.0 };
            let w = d / (c2.sqrt() + 4.0 * (u[i + 1] - u[i]).abs() + 1.0);
            if w < dt { dt = w; }
        }
        dt *= 0.45;
        if live > front && (p[live.min(n) - 1] - P0).abs() > P0 * 2e-4 { live = (live + 3).min(n); }
        // nodes
        for i in 1..=live.min(n) {
            if i == n {
                let d = p[n - 1] - P0;
                push += d / (RHO * (x[n] - l)) * dt;
                u[n] = d / (RHO * C) + push;
                break;
            }
            let f = area(x[i]) * (p[i - 1] + qv[i - 1] - p[i] - qv[i]);
            let mut w = (m[i - 1] + m[i]) / 2.0;
            if i == front && !gone {
                // crimp and forcing cone hold the charge back, then it rubs
                if u[i] == 0.0 && p[i - 1] < g.start { continue; }
                w += heavy;
                u[i] = (u[i] + dt * (f - a0 * g.friction) / w).max(0.0);
                continue;
            }
            u[i] += dt * f / w;
        }
        for i in 1..=live.min(n) { x[i] += dt * u[i]; }
        t += dt;
        if gone { sx += su * dt; } else {
            (sx, su) = (x[front], u[front]);
            if sx > l {
                // the pellets fly on by themselves, the gas streams past them
                s.speed = su;
                s.out = t;
                s.last = p[front - 1];
                s.burnt = z.iter().zip(&m).map(|(z, m)| z * m).sum::<f64>() / g.powder;
                gone = true;
                heavy = 0.0;
            }
        }
        // cells
        for i in 0..live.min(n) {
            let v1 = vol(x[i + 1]) - vol(x[i]);
            let dv = v1 - v[i];
            let r = m[i] / v1;
            let du = u[i + 1] - u[i];
            let c = (gam[i] * p[i] / r).sqrt();
            qv[i] = if dv < 0.0 && du < 0.0 { r * (1.6 * du * du + VIS * c * -du) } else { 0.0 };
            let mut heat = 0.0;
            if i < front {
                let mid = (x[i] + x[i + 1]) / 2.0;
                if z[i] < 1.0 {
                    // rifle powder is coated: it starts slowly
                    let dz = (dt * g.burn * (1.0 - g.coated * (1.0 - z[i])) * 1050.0 * (p[i] / 5e7).powf(0.85) * ((1.0 - z[i]) * 8.0).min(1.0)).min(1.0 - z[i]);
                    z[i] += dz;
                    heat += dz * m[i] * cold;
                }
                let temp = e[i] * (gp - 1.0) / (m[i] * z[i].max(0.02) * 345.0);
                if mid < l {
                    // into the steel, by the Reynolds analogy
                    heat -= dt * 0.004 * r * z[i] * ((u[i] + u[i + 1]) / 2.0).abs() * 1780.0 * (temp - 350.0).max(0.0) * TAU * a * (x[i + 1] - x[i]);
                } else if temp > 800.0 || lit[i] > 0.0 {
                    // powder gas is short of oxygen: outside a part of it burns on as it mixes with air
                    let dy = (g.flash - lit[i]).max(0.0) * dt / 9e-4;
                    lit[i] += dy;
                    heat += dy * m[i] * z[i] * 4.2e6;
                }
            }
            let f1 = free(i < front, m[i], v1, z[i]).max(1e-3 * v1);
            e[i] = ((e[i] - (p[i] / 2.0 + qv[i]) * dv + heat) / (1.0 + (gam[i] - 1.0) * dv / (2.0 * f1))).max(1.0 * v1);
            v[i] = v1;
            p[i] = (gam[i] - 1.0) * e[i] / f1;
        }
        s.top = s.top.max(p[0]);
        // the bullet has passed the gap: gas shoots out sideways as fast as sound goes in it
        if slot > 0.0 && x[front] > g.gap {
            let i = x.partition_point(|&x| x < g.gap).clamp(1, front) - 1;
            let warm = (p[i] * free(true, m[i], v[i], z[i]) / m[i]).max(1e4);
            let flow = if p[i] > P0 { 0.8 * slot * 0.66 * p[i] / warm.sqrt() * (1.0 - (P0 / p[i]).powi(2)).sqrt() } else { 0.0 };
            let part = (flow * dt / m[i]).min(0.2);
            m[i] *= 1.0 - part;
            e[i] *= 1.0 - part;
            if leak.last().map_or(true, |l| t - l.0 > 1.0 / RATE) { leak.push((t, flow * gp / (gp - 1.0) * warm, (2.0 * gp / (gp - 1.0) * warm).sqrt())); }
        }
        // outside the layers spread over ever larger spheres and get thin as paper: too thin ones join a neighbour
        let least = if gone { (4e-4 + 0.5 * (t - s.out - 1e-3)).clamp(4e-4, 2.2e-3) } else { 2.5e-4 };
        let mut i = 1;
        while i < live.min(n) - 1 && n > 60 {
            // (in the barrel only what a leak has all but emptied)
            if x[i + 1] - x[i] > if i < front && x[i] < l { 2e-5 } else { least } { i += 1; continue; }
            // on the same side of the edge, the thinner one
            let (left, right) = (i > 1 && i != front, i + 1 != front && i + 2 < n);
            let k = if left && (!right || x[i] - x[i - 1] < x[i + 2] - x[i + 1]) { i - 1 } else if right { i } else { i += 1; continue; };
            // k and k + 1 become one: mass, energy and momentum stay
            for (j, near) in [(k, k.wrapping_sub(1)), (k + 2, k + 2)] {
                let old = (m.get(near).copied().unwrap_or(0.0) + m[if j == k { k } else { k + 1 }]) / 2.0;
                let more = if j == k { m[k + 1] } else { m[k] } / 2.0;
                if j > 0 && !(j == front && !gone) { u[j] = (u[j] * old + u[k + 1] * more) / (old + more); }
            }
            let share = m[k] / (m[k] + m[k + 1]);
            for q in [&mut z, &mut lit] { q[k] = q[k] * share + q[k + 1] * (1.0 - share); }
            m[k] += m[k + 1];
            v[k] += v[k + 1];
            e[k] += e[k + 1];
            qv[k] = qv[k].max(qv[k + 1]);
            for q in [&mut z, &mut lit, &mut m, &mut v, &mut e, &mut qv, &mut gam, &mut p] { q.remove(k + 1); }
            x.remove(k + 1);
            u.remove(k + 1);
            p[k] = (gam[k] - 1.0) * e[k] / free(k + 1 < front, m[k], v[k], z[k]).max(1e-3 * v[k]);
            if k + 1 < front { front -= 1; }
            n -= 1;
            live = live.saturating_sub(1).max(front + 2).min(n);
            at = at.min(n.saturating_sub(2));
        }
        // records
        while next <= t {
            while at > 0 && (x[at] + x[at + 1]) / 2.0 > probe { at -= 1; }
            while at + 2 < n && (x[at + 1] + x[at + 2]) / 2.0 < probe { at += 1; }
            let (b, c) = ((x[at] + x[at + 1]) / 2.0, (x[at + 1] + x[at + 2]) / 2.0);
            let k = ((probe - b) / (c - b)).clamp(0.0, 1.0);
            s.blast.push(p[at] * (1.0 - k) + p[at + 1] * k - P0);
            next += 1.0 / RATE;
        }
        while look <= t {
            s.breech.push(p[0]);
            s.charge.push(sx);
            s.edge.push(x[front]);
            let mut j = 0;
            for k in 0..PLACES {
                let y = (k as f64 + 0.5) / PLACES as f64 * (l + VIEW);
                while j + 1 < n && x[j + 1] < y { j += 1; }
                s.map.push(p[j] as f32);
            }
            if gone {
                // what flows through the muzzle
                let i = x.partition_point(|&x| x < l).clamp(1, n - 1);
                let r = m[i - 1] / v[i - 1];
                jet.push((t, 0.5 * r * a0 * u[i].abs().powi(3), u[i].abs()));
            }
            look += STEP;
        }
    }
    // too little powder: the charge stays in the barrel
    if !gone {
        s.stuck = true;
        s.out = end;
        s.last = p[front - 1];
        s.burnt = z.iter().zip(&m).map(|(z, m)| z * m).sum::<f64>() / g.powder;
    }
    // before that the hammer falls and nothing flows
    let (a, b) = ((g.lock * RATE).round() as usize, (g.lock / STEP).round() as usize);
    s.blast.splice(0..0, vec![0.0; a]);
    s.breech.splice(0..0, vec![P0; b]);
    s.charge.splice(0..0, vec![base; b]);
    s.edge.splice(0..0, vec![base; b]);
    s.map.splice(0..0, vec![P0 as f32; b * PLACES]);
    s.out += g.lock;
    jet.iter_mut().for_each(|q| q.0 += g.lock);
    s.jet = roar(g.bore, &jet, secs + g.lock);
    if !leak.is_empty() {
        leak.iter_mut().for_each(|q| q.0 += g.lock);
        let puff = monopole(&leak.iter().map(|l| (l.0, l.1)).collect::<Vec<_>>(), secs + g.lock);
        // from 5 cm to 1 m it loses strength as every strong wave does
        let puff = weaken(&puff);
        s.leak = roar(g.gap_width * 4.0, &leak, secs + g.lock).iter().zip(crate::steel::down(&puff)).map(|(a, b)| a + b).collect();
    }
    s
}

/// The hammer falls on an empty shell: nothing flows.
pub fn dry(g: &Gun) -> Shot {
    let n = ((g.lock + 0.004) / STEP) as usize;
    Shot { blast: vec![0.0; 64], jet: vec![], leak: vec![], lock: g.lock, stuck: false, speed: 0.0, top: P0, last: P0, out: g.lock, burnt: 0.0, breech: vec![P0; n], charge: vec![0.0; n], map: vec![P0 as f32; n * PLACES], edge: vec![0.0; n] }
}

/// Hot gas let into the air (time, W): it needs room, and every change of that is a wave. Pa at 1 m, at `RATE`. The room is not
/// taken at once: the gas mixes within about 0.03 ms.
pub fn monopole(w: &[(f64, f64)], secs: f64) -> Vec<f64> {
    let (mut j, mut a, mut b, mut last) = (0, 0.0, 0.0, 0.0);
    let k = 1.0 - (-1.0 / (3e-5 * RATE)).exp();
    (0..(secs * RATE) as usize).map(|i| {
        let t = i as f64 / RATE;
        while j + 1 < w.len() && w[j + 1].0 < t { j += 1; }
        let x = if w.is_empty() || t < w[0].0 || j + 1 >= w.len() { 0.0 } else { w[j].1 };
        a += k * (x - a);
        b += k * (a - b);
        let p = 0.4 / (4.0 * PI * C * C) * (b - last) * RATE;
        last = b;
        p
    }).collect()
}

/// The jet roars while the barrel empties: Pa at 1 m, 48 kHz.
fn roar(wide: f64, jet: &[(f64, f64, f64)], secs: f64) -> Vec<f32> {
    let fs = RATE;
    let mut noise = Turb::new(21);
    let mut j = 0;
    let out: Vec<f64> = (0..(secs * fs) as usize).map(|i| {
        let t = i as f64 / fs;
        while j + 1 < jet.len() && jet[j + 1].0 < t { j += 1; }
        // about 1 in 300 of its power, less when it is slow, at a Strouhal number of 0.2
        jet.get(j).filter(|q| t >= q.0 && t < q.0 + 2.0 * STEP).map_or(0.0, |&(_, w, u)| {
            (w * 3e-3 * (u / 700.0).min(1.0).powi(3) * RHO * C / (4.0 * PI)).sqrt() * noise.get((0.2 * u / wide).clamp(300.0, 20e3), 1.0 / fs)
        })
    }).collect();
    crate::steel::down(&out)
}

/// How the blast goes out at an angle to the barrel (cosine): Fansler's measured law for guns, against the mean over the sphere.
/// Pressure and length both follow this factor.
pub fn aim(cos: f64) -> f64 {
    const MU: f64 = 0.78;
    // the mean of its cube over the sphere is 1: the energy stays
    MU * cos + (1.0 - MU * MU * (1.0 - cos * cos)).sqrt()
}

/// Area under a wave after a way on which every point ran ahead by its own pressure (`far` samples per Pa); where the wave would
/// break, the larger area wins (Lax, Oleinik): a shock that loses strength.
fn steepen(x: &[f64], far: f64) -> Vec<f64> {
    let mut sum = 0.0;
    let area: Vec<f64> = x.iter().map(|p| { sum += p; sum }).collect();
    let most = x.iter().fold(0.0f64, |a, p| a.max(p.abs()));
    if far * most < 0.3 { return area; }
    let w = (far * most).ceil() as usize + 1;
    (0..area.len()).map(|i| {
        (i.saturating_sub(w)..(i + w + 1).min(area.len())).map(|j| { let d = i as f64 - j as f64; area[j] - d * d / (2.0 * far) }).fold(f64::MIN, f64::max)
    }).collect()
}

/// A small blast (Pa at 1 m, at `RATE`) after its way from 5 cm to 1 m.
pub fn weaken(x: &[f64]) -> Vec<f64> {
    let area = steepen(x, 1.2 / (RHO * C * C * C) * 20f64.ln() * RATE);
    (0..area.len()).map(|i| area[i] - if i > 0 { area[i - 1] } else { 0.0 }).collect()
}

/// The blast at distance `r` in one direction, times r (Pa m), at `rate`; the time still counts from the primer and the way
/// at the speed of sound is taken out. Strong pressure travels faster: fronts steepen, the wave grows longer (weak shocks).
pub fn blast_at(s: &Shot, cos: f64, r: f64, rate: f64) -> Vec<f64> {
    let k = aim(cos);
    // long waves go round the gun and are the same all around
    let start = s.blast.iter().position(|p| p.abs() > 30.0).unwrap_or(0) as f64;
    let soft = 1.0 - (-TAU * 220.0 / RATE).exp();
    let (mut a, mut b) = (0.0, 0.0);
    let low: Vec<f64> = s.blast.iter().map(|&p| { a += soft * (p - a); b += soft * (a - b); b }).collect();
    let stretch = k.clamp(0.55, 1.5);
    let near: Vec<f64> = (0..s.blast.len()).map(|i| {
        let j = start + (i as f64 - start) / stretch;
        if j < 0.0 { return 0.0; }
        let (q, f) = (j as usize, j.fract());
        let high = |q: usize| s.blast.get(q).map_or(0.0, |p| p - low[q]);
        (high(q) * (1.0 - f) + high(q + 1) * f) * k + low[i]
    }).collect();
    // nonlinear way from NEAR to r: every point shifts by its pressure, at a front the larger area wins
    let far = if r > NEAR { 1.2 / (RHO * C * C * C) * NEAR * (r / NEAR).ln() * RATE } else { 0.0 };      // samples per Pa
    let moved = steepen(&near, far);
    let step = RATE / rate;
    let n = (moved.len() as f64 / step) as usize;
    // mean over every sample: differences of the area
    let at = |x: f64| { let (i, f) = (x as usize, x.fract()); let g = |i: usize| moved[i.min(moved.len() - 1)]; g(i) * (1.0 - f) + g(i + 1) * f };
    let lead = NEAR / C * RATE;
    (0..n).map(|i| { let y = i as f64 * step + lead; if y + step >= moved.len() as f64 { 0.0 } else { (at(y + step) - at(y)) / step * NEAR } }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn energy_of_all_directions_is_kept() {
        let n = 2000;
        let m = (0..n).map(|i| aim(-1.0 + (i as f64 + 0.5) * 2.0 / n as f64).powi(3)).sum::<f64>() / n as f64;
        assert!((m - 1.0).abs() < 0.03, "{m}");
    }
}
