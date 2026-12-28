//! A shot: powder burns behind the charge, pushes it and the air before it through the barrel, and the hot gas bursts out behind
//! it. One gas flow from the breech to the open air: cells that move with the gas (Lagrange) in a tube that widens into a sphere
//! at the muzzle, shocks by artificial viscosity (von Neumann, Richtmyer). Then what the steel and the outflowing jet add.
use crate::json::Json;
use crate::noise::{Rng, Turb};
use std::f64::consts::{PI, TAU};

const P0: f64 = 101_325.0;
const RHO: f64 = 1.18;
const C: f64 = 343.0;
/// Linear part of the artificial viscosity: less leaves false ringing behind a shock, more softens it.
const VIS: f64 = 0.3;
/// Distance from the muzzle (m) at which the blast is taken from the flow, and the rate of that record.
pub const NEAR: f64 = 0.6;
pub const RATE: f64 = 192e3;

pub struct Gun { pub bore: f64, pub barrel: f64, pub powder: f64, pub load: f64, pub pellets: f64, pub pellet_d: f64, pub flash: f64, pub burn: f64, pub force: f64, pub room: f64, pub start: f64, pub mass: f64, pub steel: Vec<[f64; 3]> }
impl Gun {
    pub fn new(j: &Json) -> Result<Gun, String> {
        let g = Gun {
            bore: j.f_or("bore", 0.0185), barrel: j.f_or("barrel", 0.305), powder: j.f_or("powder", 0.0019), load: j.f_or("load", 0.0345), pellets: j.f_or("pellets", 9.0), pellet_d: j.f_or("pellet_d", 0.0084),
            flash: j.f_or("flash", 0.3), burn: j.f_or("burn", 0.9), force: j.f_or("force", 1.0e6), room: j.f_or("room", 5e-6), start: j.f_or("start", 3e6), mass: j.f_or("mass", 2.3),
            steel: j.at("steel").map_or(vec![], |s| s.arr().iter().filter_map(|m| <[f64; 3]>::try_from(m.arr().iter().filter_map(|v| v.num()).collect::<Vec<_>>()).ok()).collect()),
        };
        let ok = (0.004..0.03).contains(&g.bore) && (0.04..1.2).contains(&g.barrel) && (1e-4..0.01).contains(&g.powder) && (1e-3..0.1).contains(&g.load) && g.room > g.powder / 1600.0 * 1.15 && (0.0..=1.0).contains(&g.flash);
        if ok { Ok(g) } else { Err("this gun cannot be calculated".into()) }
    }
}

pub struct Shot {
    /// overpressure (Pa) at `NEAR` m from the muzzle, as if it went out equally in all directions
    pub blast: Vec<f64>,
    /// everything else, at 48 kHz, as Pa at 1 m: jet, steel, recoil of the gun
    pub rest: Vec<f32>,
    pub speed: f64,
    /// greatest pressure at the breech (Pa), pressure behind the charge as it leaves
    pub top: f64,
    pub last: f64,
    /// when the charge leaves the muzzle (s after the primer); every sound counts from the primer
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
    let covol = 1.0e-3;      // room the molecules take up, m3 / kg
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
    let mut s = Shot { blast: vec![], rest: vec![], speed: 0.0, top: 0.0, last: 0.0, out: 0.0, burnt: 0.0, breech: vec![], charge: vec![], map: vec![], edge: vec![] };
    let mut jet: Vec<(f64, f64, f64)> = vec![];      // time, power (W), speed of the outflow
    let mut push = 0.0;      // outer edge: what a spherical wave adds to u = p / rho c
    let mut live = front + 6;      // nothing has moved beyond
    let probe = l + NEAR;
    let mut at = n - 1;
    let end = secs;
    while t < end {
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
        if live > front && p[live.min(n) - 1] > P0 * 1.0002 { live = (live + 3).min(n); }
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
                u[i] = (u[i] + dt * (f - a0 * 1.5e6) / w).max(0.0);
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
                    let dz = (dt * g.burn * 1050.0 * (p[i] / 5e7).powf(0.85) * ((1.0 - z[i]) * 8.0).min(1.0)).min(1.0 - z[i]);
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
        // outside the layers spread over ever larger spheres and get thin as paper: too thin ones join a neighbour
        let least = if gone { (4e-4 + 0.5 * (t - s.out - 1e-3)).clamp(4e-4, 2.2e-3) } else { 2.5e-4 };
        let mut i = 1;
        while i < live.min(n) - 1 && n > 60 {
            if x[i + 1] - x[i] > least || (i < front && x[i] < l) { i += 1; continue; }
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
    s.rest = rest(g, &s, &jet, secs);
    s
}

/// The jet roars while the barrel empties; the gun is thrown back; its barrels ring.
fn rest(g: &Gun, s: &Shot, jet: &[(f64, f64, f64)], secs: f64) -> Vec<f32> {
    const UP: usize = 4;
    let fs = 48e3 * UP as f64;
    let n = (secs.max(0.6) * fs) as usize;
    let (mut noise, mut rng) = (Turb::new(21), Rng::new(22));
    let a0 = PI * g.bore * g.bore / 4.0;
    let mut modes: Vec<[f64; 4]> = g.steel.iter().map(|m| [m[0] * (1.0 + 0.01 * rng.gauss()), m[1], m[2], 0.0]).collect();
    let mut state = vec![[0.0f64; 2]; modes.len()];
    for (k, m) in modes.iter_mut().enumerate() { m[3] = if k % 2 == 0 { 1.0 } else { -1.0 }; }
    let volume = g.mass / 5200.0;
    let (mut a1, mut low, mut j) = (0.0, 0.0, 0);
    let mut out = vec![0.0f64; n];
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f64 / fs;
        // jet: about 1 in 300 of its power, less when it is slow, at a Strouhal number of 0.2
        while j + 1 < jet.len() && jet[j + 1].0 < t { j += 1; }
        if let Some(&(t0, w, u)) = jet.get(j).filter(|q| t >= q.0 && t < q.0 + 2.0 * STEP) {
            let _ = t0;
            let loss = 3e-3 * (u / 700.0).min(1.0).powi(3);
            *o += (w * loss * RHO * C / (4.0 * PI)).sqrt() * noise.get((0.2 * u / g.bore).clamp(300.0, 20e3), 1.0 / fs);
        }
        // recoil: the force on the breech; the whole gun is a dipole of its volume
        let k = t / STEP;
        let force = s.breech.get(k as usize).map_or(0.0, |p| { let q = s.breech.get(k as usize + 1).unwrap_or(p); (p + (q - p) * k.fract() - P0).max(0.0) * a0 });
        let acc = force / g.mass;
        let whole = RHO / (4.0 * PI * C) * 1.5 * volume * (acc - a1) * fs;
        a1 = acc;
        low += (1.0 - (-TAU * 2500.0 / fs).exp()) * (whole - low);
        *o += low;
        // barrels: struck by the hammer before the primer goes off is left out; the recoil bends them, and lets go at the end
        for (m, q) in modes.iter().zip(state.iter_mut()) {
            let w = TAU * m[0];
            let c = force * 0.02 * m[3] - 2.0 * m[1] * w * q[1] - w * w * q[0];
            q[1] += c / fs;
            q[0] += q[1] / fs;
            *o += m[2] * c;
        }
    }
    // to 48 kHz
    let h: Vec<f64> = (-32i32..=32).map(|i| { let (t, f) = (i as f64, 0.11); (if i == 0 { 2.0 * f } else { (TAU * f * t).sin() / (PI * t) }) * (0.5 + 0.5 * (PI * t / 33.0).cos()) }).collect();
    (0..n / UP).map(|k| h.iter().enumerate().map(|(i, g)| (UP * k + i).checked_sub(32).and_then(|j| out.get(j)).map_or(0.0, |v| g * v)).sum::<f64>() as f32).collect()
}

/// How the blast goes out at an angle to the barrel (cosine): Fansler's measured law for guns, against the mean over the sphere.
/// Pressure and length both follow this factor.
pub fn aim(cos: f64) -> f64 {
    const MU: f64 = 0.78;
    // the mean of its cube over the sphere is 1: the energy stays
    MU * cos + (1.0 - MU * MU * (1.0 - cos * cos)).sqrt()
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
    let mut sum = 0.0;
    let area: Vec<f64> = near.iter().map(|p| { sum += p; sum }).collect();
    let most = near.iter().fold(0.0f64, |a, p| a.max(p.abs()));
    let w = (far * most).ceil() as usize + 1;
    let moved: Vec<f64> = if far * most < 0.3 { area } else {
        (0..area.len()).map(|i| {
            (i.saturating_sub(w)..(i + w + 1).min(area.len())).map(|j| { let d = i as f64 - j as f64; area[j] - d * d / (2.0 * far) }).fold(f64::MIN, f64::max)
        }).collect()
    };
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
