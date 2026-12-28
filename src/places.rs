//! Any place as data (environments/*.json): a box with some or no walls, and small things that throw sound back. A source in it
//! (a short pulse, a bullet flying past, a falling thing) is heard at a point: mirror images behind the walls, a dense wash from
//! rough ones, every bush and ledge by itself. Answers with the sound and with what the 3D page draws.
use crate::blow::{blow, Blow, NEAR};
use crate::dsp::fft;
use crate::ear::heard_after;
use crate::json::Json;
use crate::noise::Rng;
use crate::action;
use crate::shot::{self, Gun, Shot};
use crate::steel;
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

const C: f64 = 343.0;
const FS: f64 = 48e3;
type V = [f64; 3];
fn dist(a: V, b: V) -> f64 { ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() }

pub struct Place { a: [Option<f64>; 3], b: [Option<f64>; 3], low: [f64; 6], high: [f64; 6], rough: f64, mirror: f64, windows: f64, things: Vec<Small> }
/// A bush, stone, ledge or post: place, size, share it throws back.
#[derive(Clone, Copy)]
struct Small { pos: V, size: f64, back: f64, kind: usize }
const KINDS: [&str; 3] = ["bush", "ledge", "post"];
const ALONG: [f64; 2] = [-60.0, 300.0];

impl Place {
    pub fn new(e: &Json) -> Result<Place, String> {
        let side = |i: usize, k: usize| e.at("box").and_then(|b| b.arr().get(i)).and_then(|p| p.arr().get(k)).and_then(|v| v.num());
        let six = |n: &str| <[f64; 6]>::try_from(e.nums(n)).map_err(|_| format!("six numbers expected in {n}"));
        let mut p = Place { a: [0, 1, 2].map(|i| side(i, 0)), b: [0, 1, 2].map(|i| side(i, 1)), low: six("low")?, high: six("high")?, rough: e.f_or("rough", 0.0), mirror: e.f_or("mirror", 1.0), windows: e.f_or("windows", 0.0), things: vec![] };
        for i in 0..3 {
            if let (Some(a), Some(b)) = (p.a[i], p.b[i]) { if b - a < 0.2 { return Err("a place must be at least 0.2 m wide".into()); } }
        }
        if p.low.iter().chain(&p.high).any(|v| !(v.abs() <= 0.97)) { return Err("walls throw back at most 0.97".into()); }
        let mut r = Rng::new(9);
        for t in e.at("things").map_or(&[][..], |t| t.arr()) {
            let kind = KINDS.iter().position(|k| *k == t.s("kind")).unwrap_or(0);
            let (s, h, reach) = (t.nums("size"), t.nums("height"), t.f_or("reach", 60.0));
            if s.len() != 2 || h.len() != 2 { return Err("things need size and height, two numbers each".into()); }
            let (x0, x1) = (p.a[0].unwrap_or(-reach), p.b[0].unwrap_or(reach));
            let len = ALONG[1] - ALONG[0];
            let n = (t.f_or("per_m", 0.0) * len + t.f_or("per_m2", 0.0) * len * (x1 - x0)).min(20_000.0) as usize;
            let mut mix = |v: &[f64]| v[0] + (v[1] - v[0]) * r.uni();
            for _ in 0..n {
                let (size, y, z, u) = (mix(&s), mix(&h), mix(&ALONG), mix(&[0.0, 1.0]));
                let x = if t.at("per_m").is_some() { if u < 0.5 { x0 + 0.6 * u } else { x1 - 0.6 * (u - 0.5) } } else { x0 + (x1 - x0) * u };
                p.things.push(Small { pos: [x, y, z], size, back: t.f_or("back", 0.5), kind });
            }
        }
        Ok(p)
    }
    /// Mirror images along one axis: place, how often each of the two walls was met.
    fn axis(&self, i: usize, s: f64, most: usize) -> Vec<(f64, usize, usize)> {
        let mut v = vec![(s, 0, 0)];
        match (self.a[i].filter(|_| self.low[2 * i] != 0.0), self.b[i].filter(|_| self.low[2 * i + 1] != 0.0)) {
            (None, None) => {}
            (Some(a), None) => v.push((2.0 * a - s, 1, 0)),
            (None, Some(b)) => v.push((2.0 * b - s, 0, 1)),
            (Some(a), Some(b)) => for k in 0..=most / 2 {
                let l = 2.0 * k as f64 * (b - a);
                v.extend([(2.0 * a - s - l, k + 1, k), (2.0 * b - s + l, k, k + 1)]);
                if k > 0 { v.extend([(s + l, k, k), (s - l, k, k)]); }
            },
        }
        v
    }
    fn gain(&self, i: usize, q: (f64, usize, usize)) -> [f64; 2] {
        [&self.low, &self.high].map(|w| w[2 * i].powi(q.1 as i32) * w[2 * i + 1].powi(q.2 as i32))
    }
    /// how soon echoes blur into each other (s): walls and many things do it fast
    fn blend(&self) -> f64 { if self.closed() > 0 { 0.07 } else { 0.12 } }
    fn closed(&self) -> usize { (0..6).filter(|&i| i != 2 && self.low[i] != 0.0).count() }
    /// Where the straight line from `ear` to an image behind the walls leaves the place: the last wall that was met.
    fn wall(&self, ear: V, to: V) -> V {
        let mut t = 1.0f64;
        for i in 0..3 {
            for w in [self.a[i], self.b[i]].into_iter().flatten() {
                let k = (w - ear[i]) / (to[i] - ear[i]);
                if k > 1e-6 && k < t { t = k; }
            }
        }
        [0, 1, 2].map(|i| ear[i] + (to[i] - ear[i]) * t)
    }
}

/// One arrival: time (s), strength below and above 500 Hz, length of the shock (s, 0 = a pulse), way through the air (m), direction
/// it left a gun (0 = all the same, else 1 to `TURNS` from straight back to straight ahead).
struct Hit { t: f64, g: [f64; 2], long: f64, way: f64, turn: u8 }
const TURNS: u8 = 9;
fn turn(cos: f64) -> u8 { 1 + ((cos.clamp(-1.0, 1.0) + 1.0) / 2.0 * (TURNS - 1) as f64).round() as u8 }
/// What the page lights up: time, strength, last place it came from, bounces (0 = direct, 9 = a small thing).
struct Mark { t: f64, g: f64, via: V, n: usize }

/// Length of a hit that is a pulse.
const NONE: i32 = -999;

/// All arrivals as sound: sorted by length of the shock and way through the air, every kind folded with its wave at once.
/// `with`: spectrum the pulses are folded with. `gun`: they are its blast, another one in every direction and distance.
fn render(hits: &[Hit], up: usize, n: usize, with: Option<&(Vec<f64>, Vec<f64>)>, gun: Option<&Shot>) -> Vec<f64> {
    let (fs, m) = (FS * up as f64, n.next_power_of_two());
    let mut kinds: BTreeMap<(i32, i32, u8), Vec<(&Hit, f64)>> = BTreeMap::new();
    for h in hits.iter().filter(|h| h.t >= 0.0 && ((h.t * fs) as usize) + 1 < n) {
        let a = if h.long > 0.0 { (3.0 * (h.long / 1e-4).log2()).round() as i32 } else { NONE };
        // shared between the two nearest ways, so that nothing changes in steps while the echo grows older
        let w = h.way.max(1.0).log2() / 1.5;
        for (b, k) in [(w.floor(), 1.0 - w.fract()), (w.floor() + 1.0, w.fract())] {
            if k > 1e-3 { kinds.entry((a, b as i32, if gun.is_some() { h.turn } else { 0 })).or_default().push((h, k)); }
        }
    }
    let (mut re, mut im) = (vec![0.0; m], vec![0.0; m]);
    for ((a, b, turned), v) in kinds {
        let (mut lo, mut hi) = (vec![0.0; m], vec![0.0; m]);
        for (h, k) in v {
            let (i, f) = ((h.t * fs) as usize, (h.t * fs).fract());
            for (x, g) in [(&mut lo, h.g[0] * k), (&mut hi, h.g[1] * k)] { x[i] += g * (1.0 - f); x[i + 1] += g * f; }
        }
        // both bands in one transform, then taken apart by symmetry
        fft(&mut lo, &mut hi);
        let blast = gun.filter(|_| turned > 0).map(|s| {
            let mut x = shot::blast_at(s, (turned - 1) as f64 / (TURNS - 1) as f64 * 2.0 - 1.0, 2f64.powf(1.5 * b as f64), fs);
            let mut y = vec![0.0; m];
            x.resize(m, 0.0);
            fft(&mut x, &mut y);
            (x, y)
        });
        let wave = if blast.is_some() { blast } else { (a > NONE).then(|| {
            let long = 1e-4 * 2f64.powf(a as f64 / 3.0);
            let (mut x, mut y) = (vec![0.0; m], vec![0.0; m]);
            // mean of 1 - 2 t / T over every sample
            let p = |t: f64| { let t = t.clamp(0.0, long); t - t * t / long };
            for (i, x) in x.iter_mut().take((long * fs) as usize + 2).enumerate() { *x = (p((i + 1) as f64 / fs) - p(i as f64 / fs)) * fs; }
            fft(&mut x, &mut y);
            (x, y)
        }) };
        let way = 2f64.powf(1.5 * b as f64);
        for k in 0..=m / 2 {
            let j = (m - k) % m;
            let (l, h) = ([(lo[k] + lo[j]) / 2.0, (hi[k] - hi[j]) / 2.0], [(hi[k] + hi[j]) / 2.0, (lo[j] - lo[k]) / 2.0]);
            let f = k as f64 * fs / m as f64;
            // low + high split at 500 Hz, dry air
            let (q, air) = (f / 500.0, 10f64.powf(-f * f * 1.6e-9 * way / 20.0) / (1.0 + (f / 60e3).powi(2)));
            let (c, s) = (1.0 / (1.0 + q * q), -q / (1.0 + q * q));
            let d = [l[0] - h[0], l[1] - h[1]];
            let mut z = [(h[0] + d[0] * c - d[1] * s) * air, (h[1] + d[0] * s + d[1] * c) * air];
            if let Some((x, y)) = &wave { z = [z[0] * x[k] - z[1] * y[k], z[0] * y[k] + z[1] * x[k]]; }
            re[k] += z[0];
            im[k] += z[1];
        }
    }
    if let Some((x, y)) = with { for k in 0..=m / 2 { (re[k], im[k]) = (re[k] * x[k] - im[k] * y[k], re[k] * y[k] + im[k] * x[k]); } }
    // back, and down to 48 kHz by leaving out what is above
    let small = m / up;
    let (mut a, mut b) = (vec![0.0; small], vec![0.0; small]);
    for k in 0..small / 2 {
        (a[k], b[k]) = (re[k], -im[k]);
        if k > 0 { (a[small - k], b[small - k]) = (re[k], im[k]); }
    }
    fft(&mut a, &mut b);
    a.truncate(n / up);
    a.iter().map(|v| v / m as f64).collect()
}
fn spectrum(x: &[f32], n: usize) -> (Vec<f64>, Vec<f64>) {
    let m = n.next_power_of_two();
    let mut a: Vec<f64> = (0..m).map(|i| if i < n { x.get(i).map_or(0.0, |&v| v as f64) } else { 0.0 }).collect();
    let mut b = vec![0.0; m];
    fft(&mut a, &mut b);
    (a, b)
}

/// What a place makes of a voice: response at 48 kHz from the mouth to an ear `far` metres before it, the way of 1 m through open
/// air = 1. Starts with the direct sound.
pub fn echo(env: &Json, far: f64) -> Result<Vec<f32>, String> {
    let p = Place::new(env)?;
    let far = far.clamp(0.15, 30.0);
    // somewhere off the middle of a closed place, speaking along its longer way
    let mid = |i: usize, d: f64, s: f64| match (p.a[i], p.b[i]) { (Some(a), Some(b)) => a + s * (b - a), _ => d };
    let mouth = [mid(0, 0.0, 0.42), p.b[1].map_or(1.6, |b| 1.6f64.min(b - 0.1)).max(p.a[1].map_or(0.0, |a| a + 0.1)), mid(2, 0.0, 0.35)];
    let mut ear = [mouth[0], mouth[1], mouth[2] + far];
    if let Some(b) = p.b[2] { ear[2] = ear[2].min(b - 0.05); }
    let far = dist(mouth, ear).max(0.1);
    let secs = env.f_or("secs", 1.0).clamp(0.1, 3.0);
    let n = (secs * FS) as usize;
    let (hits, _) = from_point(&p, mouth, ear, false, secs, 90.0, &mut vec![]);
    let x = render(&hits, 1, n, Some(&spectrum(&[1.0], n)), None);
    let skip = (((far / C) * FS) as usize).saturating_sub(24);
    Ok(x[skip..].iter().map(|&v| v as f32).collect())
}

/// Ways from a point to the ear. `grounded`: the ground is already in the source's own sound.
/// Directions count from +z, where a gun points.
fn from_point(p: &Place, src: V, ear: V, grounded: bool, secs: f64, reach: f64, marks: &mut Vec<Mark>) -> (Vec<Hit>, Vec<(V, f64, usize)>) {
    let (mut hits, mut images, mut r) = (vec![], vec![], Rng::new(5));
    let most = if p.closed() > 2 { 24 } else { 12 };
    let ax: Vec<_> = (0..3).map(|i| p.axis(i, src[i], most)).collect();
    for x in &ax[0] { for y in &ax[1] { for z in &ax[2] {
        if grounded && y.2 == 0 && y.1 == 1 { continue; }
        let at = [x.0, y.0, z.0];
        let (d, n) = (dist(at, ear).max(0.15), x.1 + x.2 + y.1 + y.2 + z.1 + z.2);
        let (gx, gy, gz) = (p.gain(0, *x), p.gain(1, *y), p.gain(2, *z));
        let g = [0, 1].map(|k| gx[k] * gy[k] * gz[k] / d);
        if d / C > secs || g[0].abs().max(g[1].abs()) * d < 2e-3 { continue; }
        // the ground is smooth: only the other walls blur
        let blur = if p.rough > 0.0 { n - y.1 } else { 0 };
        let s = if blur > 0 { p.mirror } else { 1.0 };
        let to = turn((ear[2] - at[2]) / d * if (z.1 + z.2) % 2 == 1 { -1.0 } else { 1.0 });
        hits.push(Hit { turn: to, t: d / C, g: g.map(|v| v * s), long: 0.0, way: d + 30.0 * blur as f64 * (p.rough > 0.002) as u8 as f64 });
        if blur > 0 {
            let m = if n < 4 { 240 } else { 24 };
            for _ in 0..m {
                let k = (1.0 - s * s).sqrt() * r.gauss() / (m as f64).sqrt();
                hits.push(Hit { turn: to, t: d / C - p.rough * blur as f64 * r.uni().max(1e-9).ln(), g: g.map(|v| v * k), long: 0.0, way: d + 60.0 });
            }
        }
        marks.push(Mark { t: d / C, g: g[0].abs(), via: if n == 0 { src } else { p.wall(ear, at) }, n: n.min(8) });
        images.push((at, g[0] * d, n));
    } } }
    let parts = if p.closed() > 0 { 24 } else { 6 };
    for s in p.things.iter().filter(|s| dist(s.pos, src) < reach) {
        let (a, b) = (dist(s.pos, src).max(0.6), dist(s.pos, ear).max(if p.closed() > 0 { 3.0 } else { 0.8 }));
        let (t, g) = ((a + b) / C, s.size / 2.0 / a / b * s.back);
        if t > secs { continue; }
        marks.push(Mark { t, g, via: s.pos, n: 9 });
        let one = Hit { turn: turn((s.pos[2] - src[2]) / a), t, g: [g * 0.5, g], long: 0.0, way: a + b };
        scatter(&mut hits, one, s.size, parts, if reach > 100.0 { p.blend() } else { 0.0 }, &mut r);
    }
    images.sort_by(|a, b| (b.1.abs() / dist(b.0, ear)).total_cmp(&(a.1.abs() / dist(a.0, ear))));
    images.truncate(48);
    (hits, images)
}

/// Speed (m/s), calibre and length (m), mass (kg).
struct Bullet { v: f64, d: f64, long: f64, mass: f64 }
impl Bullet {
    /// Peak (Pa) and length (s) of the shock at distance `b` (Whitham).
    fn shock(&self, b: f64) -> (f64, f64) {
        let (m, l) = (self.v / C, self.long);
        let q = (m * m - 1.0).max(1e-3);
        (0.53 * 101_325.0 * q.powf(0.125) * self.d / (b.powf(0.75) * l.powf(0.25)), 1.82 * m * b.powf(0.25) * self.d / (C * q.powf(0.375) * l.powf(0.25)))
    }
    /// Noise of the stirred air: from every point of the way, ahead and behind at once, with Doppler. Sample 0 = first moment.
    /// Also when that is, against the moment the bullet is nearest.
    fn wake(&self, b: f64, secs: f64, r: &mut Rng) -> (Vec<f64>, f64) {
        const N: usize = 512;
        let (m, hop) = (self.v / C, N / 4);
        let t = [(0.7, 0.20), (0.95, 0.30), (1.1, 0.42), (1.5, 0.38), (2.8, 0.29)];
        let i = t.partition_point(|p| p.0 < m).clamp(1, 4);
        let cd = t[i - 1].1 + (t[i].1 - t[i - 1].1) * ((m - t[i - 1].0) / (t[i].0 - t[i - 1].0)).clamp(0.0, 1.0);
        let area = PI / 4.0 * self.d * self.d;
        // mean square pressure at 1 m. Slower than sound: the force of the air trembles by about 1 % of its greatest value and
        // radiates as a dipole (Curle), 6th power of the speed. Faster: about 1 in 1000 of the power lost to drag, or more
        let slow = (0.01 * 0.5 * 1.2 * self.v.powi(2) * area * TAU * 0.1 * self.v / self.d / (4.0 * PI * C)).powi(2);
        let fast = 0.5 * 1.2 * self.v.powi(3) * area * cd * (1e-3 * m.powi(3)).min(5e-3) * 1.2 * C / (4.0 * PI);
        let mix = ((m - 0.8) / 0.25).clamp(0.0, 1.0);
        let p2 = slow.powf(1.0 - mix) * fast.powf(mix);
        let step = (150f64 / 0.01).ln() / 1500.0;
        let xs: Vec<f64> = (0..3000).map(|i| { let k = i as f64 - 1499.5; k.signum() * 0.01 * ((k.abs() - 0.5) * step).exp() }).collect();
        let first = xs.iter().map(|x| x / self.v + x.hypot(b) / C).fold(1e9, f64::min).max(if m < 1.0 { b / C - 0.25 } else { -1e9 });
        let frames = (secs * FS) as usize / hop + 5;
        let mut p = vec![0.0; frames * (N / 2 + 1)];
        for (i, &x) in xs.iter().enumerate() {
            let d = x.hypot(b);
            let k = ((x / self.v + d / C - first) * FS / hop as f64).round() + 2.0;
            if k < 0.0 || k as usize >= frames { continue; }
            let dop = 1.0 / (1.0 + m * x / d).abs().max(0.08);
            let dx = if i > 0 && i < 2999 { (xs[i + 1] - xs[i - 1]) / 2.0 } else { 0.0 };
            // drag slows it, and the noise falls with the 6th power of its speed
            let slow = (-6.0 * x.max(0.0) * 1.2 * cd * area / 2.0 / self.mass).exp() * ((150.0 - x) / 90.0).clamp(0.0, 1.0).powi(2);
            let (f0, g) = (0.1 * self.v / self.d * dop, p2 / (d * d) * dop * dop * dx / self.v * FS / hop as f64 * slow);
            for (j, p) in p[k as usize * (N / 2 + 1)..][..N / 2 + 1].iter_mut().enumerate() {
                let f = j as f64 * FS / N as f64;
                let u = f / f0;
                *p += u * u / (1.0 + u * u).powi(2) / f0 * 4.0 / PI * g * 10f64.powf(-f * f * 1.6e-10 * d);
            }
        }
        let mut y = vec![0.0; (frames + 4) * hop + N];
        for (j, p) in p.chunks(N / 2 + 1).enumerate() {
            let (mut a, mut c) = (vec![0.0; N], vec![0.0; N]);
            for k in 1..N / 2 { let s = p[k].sqrt(); (a[k], c[k]) = (s * r.gauss(), s * r.gauss()); (a[N - k], c[N - k]) = (a[k], -c[k]); }
            fft(&mut a, &mut c);
            for i in 0..N { y[j * hop + i] += a[i] * (0.5 - 0.5 * (TAU * i as f64 / N as f64).cos()); }
        }
        let want = p[2 * (N / 2 + 1)..].iter().sum::<f64>() * FS / N as f64 * hop as f64;
        let mut y = y[N / 2 + hop..][..(secs * FS) as usize].to_vec();
        let g = (want / y.iter().map(|v| v * v).sum::<f64>().max(1e-30)).sqrt();
        let (n, end) = (y.len(), 3840.min(y.len() / 2));
        for (i, v) in y.iter_mut().enumerate() { *v *= g * if m < 1.0 { (i as f64 / 1920.0).min(1.0).powi(2) } else { 1.0 } * ((n - i) as f64 / end as f64).min(1.0).powi(2); }
        (y, first)
    }
}
fn from_bullet(p: &Place, u: &Bullet, x0: f64, h: f64, ear: V, zero: f64, marks: &mut Vec<Mark>) -> (Vec<Hit>, Vec<(V, f64, usize)>) {
    // the bullet passes the ear's z at time 0; its shock comes `lag` s per metre of distance later
    let (m, mut hits, mut images, mut r) = (u.v / C, vec![], vec![], Rng::new(5));
    if m <= 1.01 { return (hits, images); }
    let lag = (m * m - 1.0).sqrt() / m / C;
    let ahead = -1.0 / m; // the front reaches the ear from this far up the path, per metre of slant way
    for x in p.axis(0, x0, 14) { for y in p.axis(1, h, 8) {
        let b = (x.0 - ear[0]).hypot(y.0 - ear[1]).max(0.1);
        let (n, blur) = (x.1 + x.2 + y.1 + y.2, if p.rough > 0.0 { x.1 + x.2 + y.2 } else { 0 });
        let (gx, gy, (pk, long)) = (p.gain(0, x), p.gain(1, y), u.shock(b));
        let g = [gx[0] * gy[0] * pk, gx[1] * gy[1] * pk];
        if g[0].abs() < 1e-3 * pk { continue; }
        let (t, s, way) = (b * lag - zero, if blur > 0 { p.mirror } else { 1.0 }, if blur > 0 { 2.0 * b + 30.0 * blur as f64 } else { 0.5 });
        hits.push(Hit { turn: 0, t, g: g.map(|v| v * s), long: if blur > 0 { (long * 1.5).max(1.2e-4 * (blur as f64).sqrt()) } else { long }, way });
        for _ in 0..if blur > 0 { 400 * blur.min(6) } else { 0 } {
            let k = (1.0 - s * s).sqrt() * r.gauss() / (400.0 * blur.min(6) as f64).sqrt();
            hits.push(Hit { turn: 0, t: t - p.rough * blur as f64 * r.uni().max(1e-9).ln(), g: g.map(|v| v * k), long: (long * (1.0 + 2.0 * r.uni())).max(0.8e-4 + 5.2e-4 * r.uni()), way });
        }
        // where on its path it was when it sent what is heard now
        let from = [x.0, y.0, ear[2] + b * ahead / (1.0 - ahead * ahead).sqrt()];
        marks.push(Mark { t: t + zero, g: g[0].abs(), via: if n == 0 { from } else { p.wall(ear, from) }, n: n.min(8) });
        images.push(([x.0, y.0, 0.0], gx[0] * gy[0], n));
    } }
    let far = if u.v < 450.0 { 60.0 } else { ALONG[1] };
    let (parts, near) = if p.closed() > 0 { (40, 3.0) } else { (6, 0.8) };
    for s in &p.things {
        let z = s.pos[2] - ear[2];
        // it slows and its shock weakens: no hard end
        let fade = ((far - z) / (far - 8.0)).clamp(0.0, 1.0).powf(1.5) * ((z + 60.0) / 40.0).clamp(0.0, 1.0);
        if fade <= 0.0 { continue; }
        let b = (s.pos[0] - x0).hypot(s.pos[1] - h).max(0.3);
        let (d, (pk, long)) = (dist(s.pos, ear).max(near), u.shock(b));
        let (t, g) = (z / u.v + b * lag + d / C, pk * fade * s.size / 2.0 / d * s.back);
        marks.push(Mark { t, g, via: s.pos, n: 9 });
        for _ in 0..parts {
            let late = if parts > 6 { -1.5 * r.uni().max(1e-9).ln() } else { r.uni() } * 2.0 * s.size / C;
            hits.push(Hit { turn: 0, t: t - zero + late, g: [g * r.gauss() / (parts as f64).sqrt(); 2], long: long.max(0.15 * s.size / C), way: d + b });
        }
    }
    images.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
    images.truncate(24);
    (hits, images)
}

/// What a rough thing throws back: `parts` pieces over its own depth. The longer an echo has been under way, the more of it has met
/// other things in between and arrives late, blurred and duller, for each of them keeps a part: after `blend` s that is two thirds
/// (0 = never).
fn scatter(hits: &mut Vec<Hit>, h: Hit, size: f64, parts: usize, blend: f64, r: &mut Rng) {
    let late = if blend > 0.0 { 1.0 - (-h.t / blend).exp() } else { 0.0 };
    let mut add = |n: usize, share: f64, after: &mut dyn FnMut(&mut Rng) -> f64, far: f64| for _ in 0..n {
        let k = (share / n as f64).sqrt() * r.gauss();
        let wait = after(r);
        hits.push(Hit { t: h.t + wait, g: [h.g[0] * k * (-far * wait / 0.25).exp(), h.g[1] * k * (-far * wait / 0.12).exp()], way: h.way + far * wait * C, ..h });
    };
    add(parts, 1.0 - late, &mut |r| r.uni() * 2.0 * size / C, 0.0);
    if late > 0.0 { add(if h.long > 0.0 { 200 } else { 36 }, late, &mut |r| -(0.012 + 0.16 * h.t.min(0.6)) * r.uni().max(1e-9).ln(), 1.0); }
}

/// Response from a point in the street to an ear without the direct sound and the ground's first reflection, 48 kHz.
pub fn street(src: V, ear: V, secs: f64) -> Vec<f32> {
    let p = Place::new(&Json::parse(include_str!("../environments/street.json")).expect("street")).expect("street");
    let (mut hits, _) = from_point(&p, src, ear, false, secs, 400.0, &mut vec![]);
    let own = [1.0, -1.0].map(|up| dist([src[0], src[1] * up, src[2]], ear).max(0.15) / C);
    hits.retain(|h| own.iter().all(|t| (h.t - t).abs() > 1e-9));
    let n = (secs * FS) as usize;
    render(&hits, 1, n, None, None).iter().enumerate().map(|(i, v)| (v * ((n - i) as f64 / (0.1 * n as f64)).min(1.0)) as f32).collect()
}

/// Shocks of the pellets while they are faster than sound: at an ear before the gun, and thrown back by what stands along their way.
fn from_pellets(p: &Place, g: &Gun, j: &Json, s: &Shot, src: V, ear: V, marks: &mut Vec<Mark>) -> Vec<Hit> {
    let (mut hits, mut r) = (vec![], Rng::new(31));
    let (drag, spread) = (j.f_or("pellet_drag", 0.0), j.f_or("spread_deg", 0.0).to_radians());
    let u = Bullet { v: s.speed, d: g.pellet_d, long: j.f_or("pellet_long", g.pellet_d), mass: j.f_or("pellet_mass", 0.0035) };
    let m = u.v / C;
    if m < 1.02 { return hits; }
    // so far they keep ahead of their sound
    let far = if drag > 0.0 { (u.v / (1.01 * C)).ln() / drag } else { 300.0 };
    let way = |to: V, a: [f64; 2]| -> Option<(f64, f64, f64)> {
        let z = to[2] - src[2];
        let b = (to[0] - src[0] - a[0] * z).hypot(to[1] - src[1] - a[1] * z).max(0.05);
        let from = z - b / (m * m - 1.0).sqrt();
        (from > 0.0 && from < far).then(|| (s.out + from / u.v + b.hypot(z - from) / C, b, (1.0 - from / far).sqrt()))
    };
    for k in 0..(g.pellets as usize).clamp(1, 40) {
        let a = [r.gauss() * spread / 2.0, r.gauss() * spread / 2.0];
        if let Some((t, b, w)) = way(ear, a) {
            let (pk, long) = u.shock(b);
            hits.push(Hit { turn: 0, t, g: [pk * w; 2], long, way: 0.5 });
            if k == 0 { marks.push(Mark { t, g: pk * w / 3.0, via: [src[0], src[1], src[2] + 0.5 * (ear[2] - src[2])], n: 0 }); }
        }
        for q in &p.things {
            let Some((t, b, w)) = way(q.pos, a) else { continue };
            let ((pk, long), d) = (u.shock(b), dist(q.pos, ear).max(0.8));
            let one = Hit { turn: 0, t: t + d / C, g: [pk * w * q.size / 2.0 / d * q.back; 2], long: long.max(0.15 * q.size / C), way: b + d };
            scatter(&mut hits, one, q.size, 6, p.blend(), &mut r);
        }
    }
    hits
}

fn num(v: f64) -> Json { if v.is_finite() { ((v * 1e5).round() / 1e5).into() } else { 0.0.into() } }
fn nums(v: &[f64]) -> Json { Json::Arr(v.iter().map(|&v| num(v)).collect()) }

/// Question: {environment, source, ear: [x, y, z], from: [x, y, z], speed, tilt, ground, true_ear}. `true_ear`: 1 = as the ear hears it. Both kinds come in Pa; clipping is left to the player. `source`: pulse, rifle, pistol,
/// revolver, drum, pot, grenade, or gun with its data in `gun` (muzzle at `from`, points along +z; `fired` 0 = the hammer falls on an empty shell; `part`: all, blast, gas or metal). Bullets fly along +z at the x and y of `from`. Answer: length of a JSON head (u32), the head,
/// then f32 at 48 kHz: `n` samples of the whole sound (Pa), `n` without echoes, and both again as they are to be played.
pub fn answer(q: &Json) -> Result<Vec<u8>, String> {
    let env = q.at("environment").ok_or("environment expected")?;
    let p = Place::new(env)?;
    let three = |n: &str| <[f64; 3]>::try_from(q.nums(n)).map_err(|_| format!("x, y, z expected in {n}"));
    let (mut ear, mut src) = (three("ear")?, three("from")?);
    for v in [&mut ear, &mut src] {
        for i in 0..3 { v[i] = v[i].clamp(p.a[i].map_or(-80.0, |a| a + 0.05), p.b[i].map_or(80.0, |b| b - 0.05)); }
    }
    let peak = |x: &[f64]| 20.0 * (x.iter().fold(1e-9f64, |a, v| a.max(v.abs())) / 2e-5).log10();
    let secs = env.f_or("secs", 1.0).clamp(0.1, 3.0);
    let (kind, n) = (q.s("source"), (secs * FS) as usize);
    let (mut marks, mut head) = (vec![], vec![("ear", nums(&ear)), ("from", nums(&src))]);
    let (all, dry, images, zero, release);
    let bullet = match kind {
        "rifle" => Some(Bullet { v: 970.0, d: 0.0057, long: 0.019, mass: 0.004 }),
        "pistol" => Some(Bullet { v: 375.0, d: 0.0090, long: 0.015, mass: 0.008 }),
        "revolver" => Some(Bullet { v: 240.0, d: 0.0091, long: 0.018, mass: 0.0102 }),
        _ => None,
    };
    if let Some(mut u) = bullet {
        if p.low[4] != 0.0 || p.low[5] != 0.0 { return Err("A bullet needs a place that is open at both ends.".into()); }
        u.v = q.f_or("speed", u.v).clamp(100.0, 1500.0);
        let (m, b) = (u.v / C, (src[0] - ear[0]).hypot(src[1] - ear[1]).max(0.15));
        if (0.99..=1.02).contains(&m) { u.v = 1.02 * C; }
        let m = m.max(u.v / C * (m > 0.99) as u8 as f64);
        let lag = (m * m - 1.0).max(0.0).sqrt() / m / C;
        let (w, first) = u.wake(b, secs, &mut Rng::new(3));
        zero = if m > 1.0 { b * lag - 0.004 } else { first };
        let (hits, im) = from_bullet(&p, &u, src[0], src[1], ear, zero, &mut marks);
        let mut a = render(&hits, 2, 2 * n, None, None);
        let direct: Vec<Hit> = hits.into_iter().filter(|h| h.way == 0.5).collect();
        let mut c = render(&direct, 2, 2 * n, None, None);
        // echoes of the wake: as from the point where it passed
        let mut other = vec![];
        let (ways, im2) = from_point(&p, [src[0], src[1], ear[2]], ear, false, secs, 90.0, &mut other);
        let lead = b / C;
        let ways: Vec<Hit> = ways.into_iter().map(|h| Hit { t: h.t - lead, g: h.g.map(|g| g * b), ..h }).collect();
        let w: Vec<f32> = w.iter().map(|&v| v as f32).collect();
        let e = render(&ways, 1, n, Some(&spectrum(&w, n)), None);
        let shift = if m > 1.0 { (0.004 * FS) as usize } else { 0 };
        for i in shift..n { a[i] += e[i - shift]; c[i] += w[i - shift] as f64; }
        if m <= 1.0 { marks = other; }
        let (pk, long) = u.shock(b);
        head.push(("bullet", Json::obj(vec![("speed", num(u.v)), ("mach", num(m)), ("lag", num(lag)), ("x", num(src[0])), ("y", num(src[1])), ("near", num(b)), ("peak", num(if m > 1.0 { pk } else { 0.0 })), ("long", num(if m > 1.0 { long * 1e6 } else { 0.0 }))])));
        (all, dry, images, release) = (a, c, if m > 1.0 { im } else { im2 }, 0.012);
    } else if kind == "gun" {
        let j = q.at("gun").ok_or("gun expected")?;
        let g = Gun::new(j)?;
        let (fired, part) = (q.f_or("fired", 1.0) > 0.0, q.at("part").and_then(|v| v.str()).unwrap_or("all"));
        let on = |n: &str| part == "all" || part == n;
        let s = if fired { shot::fire(&g, 0.04) } else { shot::dry(&g) };
        let moves = if fired { action::cycle(&g, j, &s) } else { Default::default() };
        let metal = steel::ring(&g, j, &s, &moves.knocks, secs.min(0.8), fired);
        zero = 0.0;
        let (hits, im) = from_point(&p, src, ear, false, secs, 400.0, &mut marks);
        marks.iter_mut().for_each(|m| m.t += if s.stuck { s.lock } else { s.out });
        let near = dist(src, ear).max(0.15);
        let first = [Hit { turn: turn((ear[2] - src[2]) / near), t: near / C, g: [1.0 / near; 2], long: 0.0, way: near }];
        let shocks = if fired && on("blast") { from_pellets(&p, &g, j, &s, src, ear, &mut marks) } else { vec![] };
        // the metal sounds from the middle of the gun, the gas from the muzzle
        let mid = [src[0], src[1], src[2] - 0.6 * g.barrel];
        let (body, _) = from_point(&p, mid, ear, false, secs, 90.0, &mut vec![]);
        let close = dist(mid, ear).max(0.15);
        let body1 = [Hit { turn: 0, t: close / C, g: [1.0 / close; 2], long: 0.0, way: close }];
        let (gas, iron) = (if on("gas") { &s.jet[..] } else { &[] }, if on("metal") { &metal.sound[..] } else { &[] });
        let (gas, iron) = (spectrum(gas, n), spectrum(iron, n));
        // gas that gets out near the shooter: at the gap of a revolver, at the bolt of a rifle
        let side: Vec<f32> = (0..s.leak.len().max(moves.vent.len())).map(|i| s.leak.get(i).unwrap_or(&0.0) + moves.vent.get(i).unwrap_or(&0.0)).collect();
        let slot = [src[0], src[1], src[2] - g.barrel + g.gap];
        let slit = dist(slot, ear).max(0.15);
        let (puff, _) = if side.is_empty() { (vec![], vec![]) } else { from_point(&p, slot, ear, false, secs, 200.0, &mut vec![]) };
        let puff1 = [Hit { turn: 0, t: slit / C, g: [1.0 / slit; 2], long: 0.0, way: slit }];
        let sides = spectrum(&side, n);
        let sum = |hits: &[Hit], body: &[Hit], puff: &[Hit], shocks: &[Hit]| -> Vec<f64> {
            let mut a = render(shocks, 2, 2 * n, None, None);
            let mut more = |b: Vec<f64>| a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
            if fired && on("blast") { more(render(hits, 2, 2 * n, None, Some(&s))); }
            if fired && on("gas") { more(render(hits, 1, n, Some(&gas), None)); }
            if fired && on("gas") && !side.is_empty() { more(render(puff, 1, n, Some(&sides), None)); }
            if on("metal") { more(render(body, 1, n, Some(&iron), None)); }
            a
        };
        let straight: Vec<Hit> = shocks.iter().filter(|h| h.way == 0.5).map(|h| Hit { ..*h }).collect();
        all = sum(&hits, &body, &puff, &shocks);
        dry = sum(&first, &body1, &puff1, &straight);
        images = im;
        release = 0.02;
        let steps = ((s.out + 4e-3) / shot::STEP) as usize;
        let ints = |x: &[f32]| Json::Arr(x.iter().map(|&v| ((v as f64 / 1e3).round()).into()).collect());
        head.push(("shot", Json::obj(vec![("speed", num(s.speed)), ("top", num(s.top / 1e6)), ("last", num(s.last / 1e6)), ("out", num(s.out)), ("burnt", num(s.burnt)), ("step", shot::STEP.into()), ("places", (shot::PLACES as f64).into()), ("view", shot::VIEW.into()), ("barrel", num(g.barrel)), ("bore", num(g.bore)),
            ("breech", nums(&s.breech.iter().take(steps).map(|p| p / 1e6).collect::<Vec<_>>())), ("charge", nums(&s.charge[..steps.min(s.charge.len())])), ("edge", nums(&s.edge[..steps.min(s.edge.len())])), ("map", ints(&s.map[..(steps * shot::PLACES).min(s.map.len())])),
            ("drag", num(j.f_or("pellet_drag", 0.0))), ("pellets", num(g.pellets)), ("spread", num(j.f_or("spread_deg", 0.0))), ("fired", (fired as u8 as f64).into()), ("stuck", (s.stuck as u8 as f64).into()), ("lock", num(s.lock)), ("recoil", num(metal.recoil)), ("tones", nums(&metal.tones.iter().take(6).map(|f| f.round()).collect::<Vec<_>>())),
            ("metal", num(peak(&metal.sound.iter().map(|&v| v as f64 / close).collect::<Vec<_>>()))), ("roar", num(peak(&s.jet.iter().map(|&v| v as f64 / near).collect::<Vec<_>>()))), ("look", steel::LOOK.into()), ("bolt", nums(&moves.path)), ("bolt_look", action::LOOK.into()), ("bolt_speed", num(moves.speed)), ("home", num(moves.home)), ("side", num(peak(&side.iter().map(|&v| v as f64 / slit).collect::<Vec<_>>()))), ("beam", nums(&metal.places)),
            ("bent", Json::Arr(metal.bent.iter().map(|&v| ((v as f64 * 1e8).round()).into()).collect()))])));
        // what the page draws as waves: the blast, or the metal when that is all there is
        let steel_only = !fired || part == "metal";
        head.push(("wave", nums(&if steel_only { metal.sound.chunks(4).take(3000).map(|c| c.iter().map(|&v| v as f64).sum::<f64>() / c.len() as f64).collect::<Vec<_>>() } else { shot::blast_at(&s, 0.0, 2.0, FS / 4.0).into_iter().take(1200).collect() })));
        head.push(("aimed", (!steel_only as u8 as f64).into()));
    } else {
        let thing: Option<Blow> = if kind == "pulse" { None } else {
            Some(blow(kind, q.s("ground"), q.f_or("tilt", 20.0), if kind == "grenade" { [150.0, 60.0, 260.0] } else { [0.0, 0.0, 12.0] }, q.f_or("speed", 3.4).clamp(0.2, 12.0), secs.min(1.5), 11).ok_or("unknown source")?)
        };
        // the thing's own sound was weighed beside it with the ground under it; a pulse of 1 / 1000 s: 20 Pa at 1 m
        let own: Vec<f32> = match &thing {
            Some(b) => { src[1] = p.a[1].unwrap_or(0.0) + 0.1; b.sound.iter().map(|&v| v * NEAR as f32).collect() }
            None => (0..200).map(|i| { let t = (i as f64 / FS - 1e-3) / 2.5e-4; (20.0 * 1.65 * -t * (-t * t).exp() * 1.4142 * 0.8) as f32 }).collect(),
        };
        let (hits, im) = from_point(&p, src, ear, thing.is_some(), secs, 90.0, &mut marks);
        let sp = spectrum(&own, n);
        let near = dist(src, ear).max(0.15);
        zero = 0.0;
        dry = render(&[Hit { turn: 0, t: near / C, g: [1.0 / near; 2], long: 0.0, way: near }], 1, n, Some(&sp), None);
        (all, images, release) = (render(&hits, 1, n, Some(&sp), None), im, 0.03);
        head[1].1 = nums(&src);
        if let Some(b) = thing {
            head.push(("blow", Json::obj(vec![("thing", kind.into()), ("force", num(b.force)), ("touch", num(b.touch * 1e3)), ("mass", num(b.mass)), ("free", num(b.free)), ("up", num(b.up)), ("up0", num(b.up0)), ("vel", nums(&b.vel)), ("turn", nums(&b.turn)), ("pose", nums(&b.pose)), ("pose0", nums(&b.pose0)),
                ("rings", Json::Arr(b.rings.iter().map(|r| nums(r)).collect())), ("modes", Json::Arr(b.modes.iter().map(|m| Json::Arr(m.iter().map(|&v| if v.is_finite() { v.into() } else { 0.0.into() }).collect())).collect()))])));
            // its wave as drawn: 4 kHz is enough
        }
        head.push(("wave", nums(&own.chunks(4).take(3000).map(|c| c.iter().map(|&v| v as f64).sum::<f64>() / c.len() as f64).collect::<Vec<_>>())));
    }
    // the place by itself: how fast its echo dies away
    let mut none = vec![];
    let (ways, _) = from_point(&p, src, ear, false, secs, 90.0, &mut none);
    let alone = render(&ways, 1, n, None, None);
    let mut left: Vec<f64> = alone.iter().rev().scan(0.0, |s, v| { *s += v * v; Some(*s) }).collect();
    left.reverse();
    let db = |v: f64| 10.0 * (v / left[0].max(1e-30)).max(1e-12).log10();
    let time = |to: f64| left.iter().position(|&v| db(v) < to).unwrap_or(n) as f64 / FS;
    let (t5, t25) = (time(-5.0), time(-25.0));
    let sum = |x: &[f64]| x.iter().map(|v| v * v).sum::<f64>().max(1e-30);
    let echo = sum(&all.iter().zip(&dry).map(|(a, d)| a - d).collect::<Vec<_>>());
    marks.sort_by(|a, b| a.t.total_cmp(&b.t));
    let firsts = marks.iter().filter(|m| m.n > 0).map(|m| m.t).fold(1e9, f64::min) - marks.iter().filter(|m| m.n == 0).map(|m| m.t).fold(1e9, f64::min);
    marks.sort_by(|a, b| b.g.total_cmp(&a.g));
    marks.truncate(260);
    let top = marks.first().map_or(1.0, |m| m.g);
    let mut small: Vec<&Small> = p.things.iter().collect();
    small.sort_by(|a, b| dist(a.pos, ear).total_cmp(&dist(b.pos, ear)));
    head.extend([
        ("n", (n as f64).into()), ("zero", num(zero)), ("peak", num(peak(&all))), ("direct", num(10.0 * (sum(&dry) / echo).log10())), ("first", num(if firsts < 1e8 { firsts * 1e3 } else { -1.0 })),
        ("dies", num(if t25 < secs * 0.98 && t25 > t5 { (t25 - t5) * 3.0 } else { -1.0 })),
        ("walls", (p.closed() as f64).into()), ("windows", num(p.windows)),
        ("images", Json::Arr(images.iter().map(|i| nums(&[i.0[0], i.0[1], i.0[2], i.1, i.2 as f64])).collect())),
        ("marks", Json::Arr(marks.iter().map(|m| nums(&[m.t, 20.0 * (m.g / top).log10(), m.via[0], m.via[1], m.via[2], m.n as f64])).collect())),
        ("things", Json::Arr(small.iter().take(900).map(|s| nums(&[s.pos[0], s.pos[1], s.pos[2], s.size, s.back, s.kind as f64])).collect())),
    ]);
    let f = |x: &[f64]| x.iter().map(|&v| v as f32).collect::<Vec<f32>>();
    let (mut x, mut d) = (f(&all), f(&dry));
    if q.f_or("true_ear", 0.0) > 0.0 {
        // the balance the ear hears at the true loudness, for playing at about 82 phon. Given back at the level of life (120 phon stay
        // where they are), without the lowest bass: no speaker plays it, and it would only fill the room below the clipping
        let ear = |x: Vec<f32>| -> Vec<f32> {
            let mut x = heard_after(&[x], 82.0, 0.62, release, true).remove(0);
            let k = 10f64.powf(38.0 / 20.0);
            let c = (std::f64::consts::PI * 50.0 / FS).tan();
            let a = 1.0 / (1.0 + std::f64::consts::SQRT_2 * c + c * c);
            let (mut s, mut t) = (0.0, 0.0);
            for v in x.iter_mut() {
                let u = *v as f64 * k;
                let o = a * u + s;
                s = -2.0 * a * u - 2.0 * a * (c * c - 1.0) * o + t;
                t = a * u - a * (1.0 - std::f64::consts::SQRT_2 * c + c * c) * o;
                *v = o as f32;
            }
            x
        };
        (x, d) = (ear(x), ear(d));
    }
    let mut text = Json::obj(head).text().into_bytes();
    while text.len() % 4 != 0 { text.push(b' '); }
    let mut o = (text.len() as u32).to_le_bytes().to_vec();
    o.extend(text);
    for v in f(&all).iter().chain(&f(&dry)).chain(&x).chain(&d) { o.extend(v.to_le_bytes()); }
    Ok(o)
}
