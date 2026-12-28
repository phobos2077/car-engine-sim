//! The metal of a gun: the hammer falls, the breech is thrown back, the charge drags along a bore that is neither straight nor
//! round nor smooth, and stock, action and barrels bend, stretch and go oval until it has died away. Loose parts chatter.
use crate::action::{force, Knock};
use crate::json::Json;
use crate::noise::Rng;
use crate::shot::{Gun, Shot, STEP};
use std::f64::consts::{PI, TAU};

const RHO: f64 = 1.18;
const C: f64 = 343.0;
const E: f64 = 2.05e11;
const STEEL: f64 = 7850.0;
const FS: f64 = 192e3;
/// Pieces of the beam, and time between two pictures of its bending (s).
const N: usize = 30;
pub const LOOK: f64 = 5e-5;

pub struct Metal {
    /// Pa at 1 m, 48 kHz
    pub sound: Vec<f32>,
    /// places along the gun (m from the muzzle, backwards negative), and how far each is bent up and sideways, picture by picture (m)
    pub places: Vec<f64>,
    pub bent: Vec<f32>,
    /// tones of the bending, lowest first (Hz)
    pub tones: Vec<f64>,
    /// speed at which the free gun would fly back (m/s)
    pub recoil: f64,
}

/// Eigenvalues and vectors of K x = w2 M x (both symmetric, M positive), by Cholesky and Jacobi. Vectors have unit modal mass.
fn eigen(mut k: Vec<Vec<f64>>, m: Vec<Vec<f64>>) -> Vec<(f64, Vec<f64>)> {
    let n = k.len();
    let mut l = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let s: f64 = m[i][j] - (0..j).map(|q| l[i][q] * l[j][q]).sum::<f64>();
            l[i][j] = if i == j { s.max(1e-30).sqrt() } else { s / l[j][j] };
        }
    }
    // L^-1 K L^-T
    for c in 0..n { for i in 0..n { let s: f64 = (0..i).map(|q| l[i][q] * k[q][c]).sum(); k[i][c] = (k[i][c] - s) / l[i][i]; } }
    for r in 0..n { for i in 0..n { let s: f64 = (0..i).map(|q| l[i][q] * k[r][q]).sum(); k[r][i] = (k[r][i] - s) / l[i][i]; } }
    let mut v: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| (i == j) as u8 as f64).collect()).collect();
    for _ in 0..30 {
        let (mut off, mut all) = (0.0, 0.0);
        for i in 0..n { for j in 0..n { if i != j { off += k[i][j].powi(2); } all += k[i][j].powi(2); } }
        if off < 1e-22 * all { break; }
        for p in 0..n { for q in p + 1..n {
            if k[p][q].abs() < 1e-300 { continue; }
            let t = (k[q][q] - k[p][p]) / (2.0 * k[p][q]);
            let t = t.signum() / (t.abs() + (t * t + 1.0).sqrt());
            let t = if t == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for i in 0..n { let (a, b) = (k[i][p], k[i][q]); k[i][p] = c * a - s * b; k[i][q] = s * a + c * b; }
            for i in 0..n { let (a, b) = (k[p][i], k[q][i]); k[p][i] = c * a - s * b; k[q][i] = s * a + c * b; }
            for r in v.iter_mut() { let (a, b) = (r[p], r[q]); r[p] = c * a - s * b; r[q] = s * a + c * b; }
        } }
    }
    let mut out: Vec<(f64, Vec<f64>)> = (0..n).map(|j| {
        // back: x = L^-T y
        let mut x: Vec<f64> = (0..n).map(|i| v[i][j]).collect();
        for i in (0..n).rev() { let s: f64 = (i + 1..n).map(|q| l[q][i] * x[q]).sum(); x[i] = (x[i] - s) / l[i][i]; }
        (k[j][j], x)
    }).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// One piece of the gun: length, mass per metre, stiffness against bending up and sideways (N m2), against shear and stretching (N),
/// cross-section of the air it pushes (m2).
#[derive(Clone, Copy)]
struct Piece { l: f64, m: f64, up: f64, side: f64, shear: f64, pull: f64, air: f64 }
fn pieces(g: &Gun, j: &Json) -> (Vec<Piece>, f64) {
    let (stock, action) = (j.f_or("stock", 0.13), j.f_or("action", 0.075));
    let all = stock + action + g.barrel;
    let l = all / N as f64;
    let (w0, w1) = (j.f_or("wall", 0.0032), j.f_or("wall_muzzle", 0.0016));
    let two = j.f_or("barrels", 2.0);
    let apart = j.f_or("apart", 0.0265);
    let list = |n: &str| if j.at(n).is_some() { j.nums(n) } else { vec![] };
    let size = |n: &str, d: [f64; 3]| { let v = list(n); [0, 1, 2].map(|i| v.get(i).copied().unwrap_or(d[i])) };
    let (stock_size, action_size) = (size("stock_size", [0.034, 0.042, 0.8]), size("action_size", [0.052, 0.052, 0.55]));
    let (se, sr) = (j.f_or("stock_e", 1.1e10), j.f_or("stock_rho", 700.0));
    let (ae, ar) = (j.f_or("action_e", E), j.f_or("action_rho", STEEL));
    let fore = list("fore");
    let list = (0..N).map(|i| {
        let z = (i as f64 + 0.5) * l;
        if z < stock {
            let [b, h, full] = stock_size;
            let a: f64 = b * h * full;
            return Piece { l, m: sr * a + 0.35, up: se * b * h * h * h / 12.0, side: se * h * b * b * b / 12.0, shear: se / 15.0 * a, pull: se * a, air: h * h };
        }
        if z < stock + action {
            let [b, h, full] = action_size;
            let a: f64 = b * h * full;
            return Piece { l, m: ar * a, up: ae * b * h * h * h / 12.0 * full * 0.95, side: ae * h * b * b * b / 12.0 * full * 0.95, shear: ae * 0.385 * a * 0.6, pull: ae * a, air: b * h };
        }
        let k = (z - stock - action) / g.barrel;
        let (ri, ro) = (g.bore / 2.0, g.bore / 2.0 + w0 + (w1 - w0) * k);
        let (a, i1) = (PI * (ro * ro - ri * ri), PI / 4.0 * (ro.powi(4) - ri.powi(4)));
        // ribs solder the two tubes together, not quite like one piece; the wooden fore-end sits under the first part
        let wood = match fore[..] { [long, m] => if z - stock - action < long { m } else { 0.0 }, _ => if two > 1.0 && z - stock - action < 0.15 { 0.6 } else { 0.0 } };
        Piece { l, m: two * STEEL * a * 1.12 + wood, up: E * two * i1 * 1.15, side: E * two * (i1 + if two > 1.0 { 0.45 * a * apart * apart / 4.0 } else { 0.0 }), shear: 7.9e10 * two * a * 0.5, pull: E * two * a, air: two * PI * ro * ro }
    }).collect();
    (list, stock + action)
}

struct Tone { w: f64, z: f64, g: f64, at: Vec<f64>, slope: Vec<f64>, q: f64, v: f64 }

fn bending(p: &[Piece], side: bool) -> Vec<Tone> {
    let n = 2 * (p.len() + 1);
    let (mut k, mut m) = (vec![vec![0.0; n]; n], vec![vec![0.0; n]; n]);
    for (i, e) in p.iter().enumerate() {
        let (l, s) = (e.l, if side { e.side } else { e.up });
        let f = 12.0 * s / (e.shear * l * l);
        let c = s / (l * l * l * (1.0 + f));
        let a = [[12.0, 6.0 * l, -12.0, 6.0 * l], [6.0 * l, (4.0 + f) * l * l, -6.0 * l, (2.0 - f) * l * l], [-12.0, -6.0 * l, 12.0, -6.0 * l], [6.0 * l, (2.0 - f) * l * l, -6.0 * l, (4.0 + f) * l * l]];
        let b = [[156.0, 22.0 * l, 54.0, -13.0 * l], [22.0 * l, 4.0 * l * l, 13.0 * l, -3.0 * l * l], [54.0, 13.0 * l, 156.0, -22.0 * l], [-13.0 * l, -3.0 * l * l, -22.0 * l, 4.0 * l * l]];
        for r in 0..4 { for q in 0..4 { k[2 * i + r][2 * i + q] += c * a[r][q]; m[2 * i + r][2 * i + q] += e.m * l / 420.0 * b[r][q]; } }
    }
    eigen(k, m).into_iter().filter(|e| e.0 > (TAU * 40.0).powi(2) && e.0 < (TAU * 16e3).powi(2)).map(|(w2, x)| {
        let w = w2.sqrt();
        let at: Vec<f64> = x.iter().step_by(2).copied().collect();
        // a rod that swings in air is a row of dipoles; mean over directions of what does not cancel
        let mut sum = 0.0;
        for d in 0..6 {
            let c = (d as f64 + 0.5) / 6.0;
            let (mut a, mut b, mut z) = (0.0, 0.0, 0.0);
            for (i, e) in p.iter().enumerate() {
                let s = 2.0 * e.air * e.l * (at[i] + at[i + 1]) / 2.0;
                let h = w / C * (z + e.l / 2.0) * c;
                a += s * h.cos();
                b += s * h.sin();
                z += e.l;
            }
            sum += (a * a + b * b) / 6.0 * (1.0 - c * c) / 2.0 * 1.5;
        }
        let ka = w / C * 0.02;
        Tone { w, z: 0.0, g: RHO * w / (4.0 * PI * C) * sum.sqrt() / (1.0 + ka * ka).sqrt(), slope: x.iter().skip(1).step_by(2).copied().collect(), at, q: 0.0, v: 0.0 }
    }).collect()
}
fn stretching(p: &[Piece]) -> Vec<Tone> {
    let n = p.len() + 1;
    let (mut k, mut m) = (vec![vec![0.0; n]; n], vec![vec![0.0; n]; n]);
    for (i, e) in p.iter().enumerate() {
        for (r, q, s, t) in [(0, 0, 1.0, 2.0), (0, 1, -1.0, 1.0), (1, 0, -1.0, 1.0), (1, 1, 1.0, 2.0)] { k[i + r][i + q] += s * e.pull / e.l; m[i + r][i + q] += t * e.m * e.l / 6.0; }
    }
    eigen(k, m).into_iter().filter(|e| e.0 > (TAU * 40.0).powi(2) && e.0 < (TAU * 9e3).powi(2)).map(|(w2, at)| {
        // (above that the gun is no rod any more: the blow stays in the solid parts, see `tin`)
        // the end faces push air, and the sides swell a little (Poisson)
        let w = w2.sqrt();
        let face = p[n - 2].air * at[n - 1].abs() + p[0].air * at[0].abs();
        let mut swell = 0.0;
        for d in 0..6 {
            let (mut a, mut b) = (0.0, 0.0);
            for (i, e) in p.iter().enumerate() {
                let (s, h) = (0.3 * 2.0 * e.air * (at[i + 1] - at[i]), w / C * i as f64 * e.l * (d as f64 + 0.5) / 6.0);
                a += s * h.cos();
                b += s * h.sin();
            }
            swell += (a * a + b * b) / 6.0;
        }
        let swell = swell.sqrt();
        Tone { w, z: 0.0, g: RHO / (4.0 * PI) * (face * (w / C * 0.02).min(1.0) + swell), slope: vec![], at, q: 0.0, v: 0.0 }
    }).collect()
}

/// `fired` = false: the hammer falls on an empty shell.
/// `knocks`: blows of the parts that load the gun.
pub fn ring(g: &Gun, j: &Json, s: &Shot, knocks: &[Knock], secs: f64, fired: bool) -> Metal {
    let (mut p, breech) = pieces(g, j);
    // locks, springs, screws and pins: what is missing to the weight of the gun sits in the action and before it
    let want = g.mass - p.iter().map(|e| e.m * e.l).sum::<f64>();
    let stock = breech - j.f_or("action", 0.075);
    let near: Vec<usize> = (0..N).filter(|i| { let z = (*i as f64 + 0.5) * p[0].l; z > stock * 0.5 && z < breech }).collect();
    if want > 0.0 { let more = want / near.len() as f64 / p[0].l; for i in near { p[i].m += more; } }
    let mut r = Rng::new(41);
    let total: f64 = p.iter().map(|e| e.m * e.l).sum();
    let all = p.iter().map(|e| e.l).sum::<f64>();
    let l = p[0].l;
    let hold = j.f_or("damping", 0.012);
    let mut sets = [bending(&p, false), bending(&p, true), stretching(&p)];
    // hands, screws and joints swallow the slow swings: a gun that is held does not ring like a rod that hangs on a string
    let hand = j.f_or("hand", 0.09);
    for t in sets.iter_mut().flatten() { t.z = (hold * (0.7 + 0.6 * r.uni()) + 6.0 / t.w + hand / (1.0 + (t.w / TAU / 3500.0).powi(2))).min(0.3); }
    let tones: Vec<f64> = { let mut v: Vec<f64> = sets[0].iter().chain(&sets[1]).map(|t| t.w / TAU).collect(); v.sort_by(f64::total_cmp); v };
    // place on the beam -> node and share
    let find = |z: f64| { let q = (z / l).clamp(0.0, N as f64 - 1e-6); (q as usize, q.fract()) };
    let shape = |t: &Tone, z: f64| { let (i, f) = find(z); t.at[i] * (1.0 - f) + t.at[i + 1] * f };

    // a bore as it is made: bent by `crooked` m, out of round by `oval` m, rough by `rough` m (rms), coarse waves the strongest
    let (crooked, oval, rough) = (j.f_or("crooked", 2e-4), j.f_or("oval", 1.5e-5), j.f_or("rough", 6e-6));
    let cells = 6000;
    let mut skin: Vec<f64> = vec![0.0; cells + 1];
    let (mut a, mut b) = (0.0, 0.0);
    for v in skin.iter_mut() { a += 0.02 * (r.gauss() - a); b += 0.4 * (a - b); *v = b + 0.05 * r.gauss(); }
    let rms = (skin.iter().map(|v| v * v).sum::<f64>() / cells as f64).sqrt();
    skin.iter_mut().for_each(|v| *v *= rough / rms);
    let bow: Vec<[f64; 2]> = (1..5).map(|k| [r.gauss() / (k * k) as f64, r.gauss() / (k * k) as f64]).collect();
    // curvature (1 / m) at a place in the bore, up and sideways
    let curve = |x: f64, d: usize| bow.iter().enumerate().map(|(k, b)| { let q = (k + 1) as f64 * PI / g.barrel; -crooked * b[d] * q * q * (q * x).sin() }).sum::<f64>();

    // walls going oval: two waves around, m half waves along each barrel
    let wall = (j.f_or("wall", 0.0032) + j.f_or("wall_muzzle", 0.0016)) / 2.0;
    let rr = (g.bore + wall) / 2.0;
    let c = (E / STEEL).sqrt();
    let ring2 = 2.683 * wall / (12f64.sqrt() * rr * rr) * c;
    let mass2 = STEEL * TAU * rr * wall * g.barrel / 4.0 * 1.25;
    let mut walls: Vec<Tone> = (1..9).map(|m| {
        let la = m as f64 * PI * rr / g.barrel;
        let w = (ring2 * ring2 + (c / rr).powi(2) * la.powi(4) / 20.0).sqrt();
        let ka = w / C * rr;
        Tone { w, z: hold * 0.6 + 0.002 * r.uni(), g: RHO / (4.0 * PI) * 2.0 * rr * g.barrel * 2.0 / PI / m as f64 * (ka * ka / 3.0).min(1.0) / mass2.sqrt(), at: vec![], slope: vec![], q: 0.0, v: 0.0 }
    }).filter(|t| t.w < TAU * 24e3).collect();

    // loose parts: top lever, triggers, the second lock, the fore-end latch
    // (`loose` in kg, 0 = everything tight)
    let (tight, lm, lf) = (j.f_or("loose", 0.05) < 1e-3, j.f_or("loose", 0.05).max(1e-3), 1900.0);
    // for a look at one source at a time
    let only = j.at("only").and_then(|v| v.str()).unwrap_or("").to_string();
    let k_of = |n: &str| if only.is_empty() || only == n { 1.0 } else { 0.0 };
    let (k_bend, k_pull, k_wall, k_back, k_loose) = (k_of("bend"), k_of("pull"), k_of("wall"), k_of("back"), if tight { 0.0 } else { k_of("loose") });
    // Hammer, frame, bolt, cylinder: small solid pieces with many tones close together from about 2 to 20 kHz. Pressed against each
    // other they die within a millisecond or two; a few pins and springs ring on softly.
    const TONES: usize = 120;
    let mut tin: Vec<Tone> = (0..TONES).map(|i| {
        let f = lf + (20e3 - lf) * ((i as f64 + r.uni()) / TONES as f64).powf(0.8);
        let sz = 0.007;
        let free = i % 3 == 1;
        let last = if free { 0.016 * (0.5 + r.uni()) } else { 0.0011 * (0.6 + r.uni()) };
        let k = if free { 0.035 } else { 1.0 } * (0.5 + r.uni()) * (22.0 / TONES as f64).sqrt() * 1.5;
        Tone { w: TAU * f, z: (1.0 / (last * TAU * f)).min(0.3), g: RHO * sz * sz * k / (1.0 + (TAU * f / C * sz).powi(2)).sqrt() / (2.0 * lm).sqrt(), at: vec![r.gauss() / (2.0 * lm).sqrt(), r.gauss() / (2.0 * lm).sqrt()], slope: vec![], q: 0.0, v: 0.0 }
    }).collect();
    let mut lo = [[0.0f64; 2]; 3];

    // The hammer. Steel on steel touches for about 0.04 ms (Hertz), a soft fresh primer gives way for longer. The faces never meet flat:
    // corners touch one after the other, then it bounces, ever lower and faster.
    let (hm, he) = (j.f_or("hammer", 0.038), j.f_or("hammer_energy", 0.4));
    let hv = (2.0 * he / hm).sqrt();
    let long = if fired { 1.8e-4 } else { 4e-5 };
    let mut blows = vec![(s.lock, if fired { 1.35 } else { 0.7 }, long)];
    if !fired {
        for (dt, k) in [(6e-5, 0.35), (1.5e-4, 0.25)] { blows.push((s.lock + dt * (0.8 + 0.4 * r.uni()), k, 3.5e-5)); }
    }
    let (mut at, mut gap, mut k) = (s.lock, 1.3e-3, 0.42);
    while k > 0.03 {
        at += gap * (0.8 + 0.4 * r.uni());
        blows.push((at, k, 4.5e-5));
        blows.push((at + 7e-5, k * 0.5, 3.5e-5));
        gap *= 0.62;
        k *= 0.6;
    }
    let hit = |t: f64| -> f64 { blows.iter().map(|&(a, k, long)| { let q = t - a; if q > 0.0 && q < long { k * hm * hv * PI / (2.0 * long) * (PI * q / long).sin() } else { 0.0 } }).sum() };
    // sear and trigger let go
    let snap = |t: f64| if t < 5e-5 { 14.0 * (PI * t / 5e-5).sin() } else { 0.0 };

    let a0 = PI * g.bore * g.bore / 4.0;
    let (up, off) = (j.f_or("above", 0.016), if j.f_or("barrels", 2.0) > 1.0 { j.f_or("apart", 0.0265) / 2.0 } else { 0.0 });
    let n = (secs * FS) as usize;
    let (mut out, mut bent) = (Vec::with_capacity(n), vec![]);
    let (mut look, mut push) = (0.0, 0.0);
    let read = |v: &Vec<f64>, t: f64| { let k = t / STEP; let i = k as usize; v.get(i).map_or(0.0, |a| a + (v.get(i + 1).unwrap_or(a) - a) * k.fract()) };
    // the bends shape of the barrel under pressure: load of each piece per Pa and per kg m2 / s2
    let kap: Vec<[f64; 2]> = (0..=N).map(|i| { let x = i as f64 * l - breech; if x < 0.0 || x > g.barrel { [0.0; 2] } else { [curve(x, 0), curve(x, 1)] } }).collect();
    let (mut before, mut soft) = (0.0, 0.0);
    let dt = 1.0 / FS;
    for i in 0..n {
        let t = i as f64 * dt;
        let press = if fired { (read(&s.breech, t) - 101_325.0).max(0.0) } else { 0.0 };
        let x = if fired { read(&s.charge, t) } else { 0.0 };
        let v = (read(&s.charge, t + STEP) - x) / STEP;
        let inside = fired && press > 0.0 && x > 0.0 && x < g.barrel && v > 1.0;
        let back = press * a0;
        push += back * dt;
        let [fore, rear, along] = force(knocks, t);
        let (h, k) = (hit(t), snap(t));
        // the wad scrapes over the skin of the bore
        let scrape = if inside { let q = x / g.barrel * cells as f64; let f = q.fract(); (skin[q as usize] * (1.0 - f) + skin[(q as usize + 1).min(cells)] * f) * 9e6 } else { 0.0 };
        let (at, moving) = (breech + x, g.load * v * v);
        let mut p = 0.0;
        for d in 0..2 {
            let arm = if d == 0 { up } else { off };
            let (blow, bend) = (if d == 0 { 0.35 * h + k } else { 0.12 * h }, curve(x, d));
            for m in sets[d].iter_mut() {
                let (bi, bf) = find(breech);
                let turn = m.slope[bi] * (1.0 - bf) + m.slope[bi + 1] * bf;
                let mut f = back * arm * turn + (blow + 0.3 * fore) * shape(m, breech - 0.02) + 0.3 * rear * shape(m, 0.1 * breech);
                if inside { f += (moving * bend + scrape * if d == 0 { 1.0 } else { 0.7 }) * shape(m, at); }
                if press > 0.0 {
                    // gas in a bent pipe wants to straighten it
                    let end = at.min(all);
                    f += press * a0 * (0..=N).map(|q| if (q as f64) * l < end { kap[q][d] * m.at[q] * l } else { 0.0 }).sum::<f64>();
                }
                let c = f - 2.0 * m.z * m.w * m.v - m.w * m.w * m.q;
                m.v += c * dt;
                m.q += m.v * dt;
                p += k_bend * m.g * c * if d == 0 { 1.0 } else { 0.6 };
            }
        }
        for m in sets[2].iter_mut() {
            let mut f = (h - back + if rear == 0.0 { along } else { 0.0 }) * shape(m, breech) + if rear != 0.0 { along * shape(m, 0.0) } else { 0.0 };
            if inside { f += (a0 * g.friction + scrape) * shape(m, at); }
            let c = f - 2.0 * m.z * m.w * m.v - m.w * m.w * m.q;
            m.v += c * dt;
            m.q += m.v * dt;
            p += k_pull * m.g * c;
        }
        for (k, m) in walls.iter_mut().enumerate() {
            let q = (k + 1) as f64 * PI / g.barrel;
            let mut f = 0.0;
            if inside || press > 0.0 { let y = x.min(g.barrel); f += press * 3.0 * oval * (1.0 - (q * y).cos()) / q; }
            if inside { f += scrape * (q * x).sin(); }
            f += 0.02 * h;
            let c = f / mass2.sqrt() - 2.0 * m.z * m.w * m.v - m.w * m.w * m.q;
            m.v += c * dt;
            m.q += m.v * dt;
            p += k_wall * m.g * c;
        }
        // the gun is thrown back as a whole
        let acc = (back - h - along) / total;
        let jerk = RHO / (4.0 * PI * C) * 1.5 * g.mass / 5200.0 * (acc - before) * FS;
        before = acc;
        soft += (1.0 - (-TAU * 2500.0 * dt).exp()) * (jerk - soft);
        p += k_back * soft;
        for (k, o) in lo.iter_mut().enumerate() {
            let gap = [1.2e-4, 2.5e-4, 0.8e-4][k];
            let mut c = -acc - (TAU * 140.0f64).powi(2) * o[0] - 70.0 * o[1];
            if o[0].abs() > gap {
                let q = (2.5e7 * (o[0].abs() - gap) / lm + o[1] * o[0].signum() * 3000.0).max(0.0);
                c -= q * o[0].signum();
                let f = q * lm * o[0].signum();
                for m in tin.iter_mut() { m.v += f * m.at[k % 2] * dt; }
            }
            o[1] += c * dt;
            o[0] += o[1] * dt;
        }
        for m in tin.iter_mut() {
            m.v += (if fired { 0.06 } else { 0.25 } * h + 0.3 * k + 0.05 * fore + 0.02 * rear) * m.at[0] * dt;
            let c = -2.0 * m.z * m.w * m.v - m.w * m.w * m.q;
            m.v += c * dt;
            m.q += m.v * dt;
            p += k_loose * m.g * c;
        }
        out.push(p);
        if t >= look && t < 0.03 {
            for q in 0..=N { for set in &sets[..2] { bent.push(set.iter().map(|m| m.q * m.at[q]).sum::<f64>() as f32); } }
            look += LOOK;
        }
    }
    Metal { sound: down(&out), places: (0..=N).map(|i| i as f64 * l - all).collect(), bent, tones, recoil: push / total }
}

/// 192 -> 48 kHz
pub fn down(x: &[f64]) -> Vec<f32> {
    let h: Vec<f64> = (-40i32..=40).map(|i| { let (t, f) = (i as f64, 0.113); (if i == 0 { 2.0 * f } else { (TAU * f * t).sin() / (PI * t) }) * (0.5 + 0.5 * (PI * t / 41.0).cos()) }).collect();
    (0..x.len() / 4).map(|k| h.iter().enumerate().map(|(i, g)| (4 * k + i).checked_sub(40).and_then(|j| x.get(j)).map_or(0.0, |v| g * v)).sum::<f64>() as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A free steel bar against the textbook: 3.561 / L2 sqrt(EI / m), and the next two; stretching c / 2 L.
    #[test]
    fn free_bar() {
        let (d, l): (f64, f64) = (0.01, 0.6);
        let a = PI * d * d / 4.0;
        let i = PI * d.powi(4) / 64.0;
        let p = vec![Piece { l: l / N as f64, m: STEEL * a, up: E * i, side: E * i, shear: 7.9e10 * a * 0.9, pull: E * a, air: a }; N];
        let b = bending(&p, false);
        for (k, f) in [3.561, 9.817, 19.24].into_iter().enumerate() {
            let paper = f / (l * l) * (E * i / (STEEL * a)).sqrt();
            assert!((b[k].w / TAU / paper - 1.0).abs() < 0.01, "{} against {paper}", b[k].w / TAU);
        }
        let paper = (E / STEEL).sqrt() / 2.0 / l;
        assert!((stretching(&p)[0].w / TAU / paper - 1.0).abs() < 0.01);
    }
}
