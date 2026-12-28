//! From sources to two ears: distance, delay, directivity of the openings, air absorption, and the surroundings: ground, engine
//! bay, street or cabin. Rooms are calculated with mirror images of the source behind every wall.
use crate::gas::C0;
use crate::json::Json;
use crate::noise::Rng;
use crate::sim::{Take, RATE};
use std::f64::consts::{PI, TAU};

pub type V3 = [f64; 3];
pub const STEMS: [&str; 4] = ["exhaust", "intake", "mech", "body"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// flat ground, nothing else
    Open,
    /// between two rows of houses
    Street,
    /// the street with echoes that blur into each other
    Blur,
    /// driver's seat
    Cabin,
    /// microphone over the engine with the hood open: nothing but what leaves the bay upwards
    Hood,
}
impl Place {
    pub fn parse(s: &str) -> Place {
        match s {
            "street" => Place::Street,
            "blur" => Place::Blur,
            "cabin" => Place::Cabin,
            _ => Place::Open,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Listener {
    pub pos: V3,
    /// amplitude of the ground reflection, 0 = free field
    pub ground: f64,
    pub place: Place,
}

/// Eye point of the driver.
pub const DRIVER: V3 = [-0.38, 1.17, 0.36];

/// 15 m behind the car, on the pavement.
pub const FAR: V3 = [-4.0, 1.6, 16.0];

impl Listener {
    /// The scenario's listener, else the engine's.
    pub fn read(eng: &Json, sc: &Json) -> Listener {
        let j = if sc.at("listener.pos").is_some() { sc } else { eng };
        let place = Place::parse(j.at("listener.place").and_then(|v| v.str()).unwrap_or("open"));
        Listener { pos: vec3(j, "listener.pos"), ground: j.f_or("listener.ground", 0.85), place }
    }
    pub fn driver() -> Listener {
        Listener { pos: DRIVER, ground: 0.85, place: Place::Cabin }
    }
}

/// Which stem a channel belongs to.
pub fn stem_of(name: &str) -> &'static str {
    match name {
        "intake" | "intake_jet" | "belt" | "blower_gear" => "intake",
        "combustion" | "slap" | "valves" | "timing" | "starter" | "starter_case" | "starter_body" | "spark" => "mech",
        "shell" | "floor" | "rattle" => "body",
        _ => "exhaust",
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn vec3(j: &Json, path: &str) -> V3 {
    let v = j.nums(path);
    [v[0], v[1], v[2]]
}

/// Impulse response of one path: fractional delay, 1 / r, the smear of sound around a round opening, and air absorption
/// as a short Gaussian (its bandwidth from the 1 / f^2 law). `behind` = 1 - cos(angle to the axis): the opening then acts
/// as a first-order low pass at ka = 1.2 / behind, a fit to the unflanged-pipe pattern (90 degrees: -2.3 dB at ka = 1,
/// -6 at 2, -10 at 4) without the sharp nulls of a flat piston. `dull`: extra width (samples) from soft walls.
fn path(out: &mut Vec<f32>, r: f64, gain: f64, radius: f64, behind: f64, r0: f64, dull: f64) {
    let fs = RATE as f64;
    let d = (r - r0) / C0 * fs + 16.0;
    let tau = radius * behind / (1.2 * C0) * fs; // samples
    // about 0.12 dB / m at 8 kHz -> amplitude exp(-a f^2 r)
    let a = 0.0138 * r / (8000.0f64 * 8000.0);
    let sig = ((2.0 * a).sqrt() / TAU * fs).hypot(dull);
    let steps = if tau < 0.05 { 1 } else { 48 };
    let (i0, i1) = ((d - 14.0).max(0.0) as usize, (d + 5.0 * tau + 14.0 + 4.0 * sig) as usize);
    if out.len() <= i1 {
        out.resize(i1 + 1, 0.0);
    }
    let amp = gain / r;
    // equal shares of the exponential decay
    let taps: Vec<f64> = (0..steps).map(|k| if steps == 1 { 0.0 } else { -tau * (1.0 - (k as f64 + 0.5) / steps as f64).ln() }).collect();
    for i in i0..=i1 {
        let s: f64 = taps.iter().map(|&o| kernel(i as f64 - d - o, sig)).sum();
        out[i] += (amp * s / steps as f64) as f32;
    }
}
/// Band-limited impulse (windowed sinc), widened by the absorption.
fn kernel(x: f64, sig: f64) -> f64 {
    if x.abs() >= 14.0 {
        return 0.0;
    }
    let fc = 0.92 / (1.0 + sig * sig * 2.0).sqrt();
    let s = if x.abs() < 1e-9 { fc } else { (PI * fc * x).sin() / (PI * x) };
    s * (0.5 + 0.5 * (PI * x / 14.0).cos())
}

/// Mirror images of a point along one axis between two walls: (mirrored, position, reflections at a, at b).
fn images(x: f64, a: f64, b: f64, reach: f64) -> Vec<(bool, f64, i32, i32)> {
    let l = b - a;
    let n = (reach / (2.0 * l)).ceil() as i32 + 1;
    let mut v = vec![];
    for k in -n..=n {
        for p in 0..2i32 {
            let q = if p == 1 { a - x } else { x - a } + a + 2.0 * k as f64 * l;
            v.push((p == 1, q, (k - p).abs(), k.abs()));
        }
    }
    v
}

/// Response of a closed or partly open box from a point source to an ear, dt = 1 / 48 kHz, delay as in life. `low`, `high`:
/// reflection of the six walls (x-, x+, y-, y+, z-, z+) below and above 500 Hz.
pub fn room(a: V3, b: V3, low: [f64; 6], high: [f64; 6], src: V3, ear: V3, secs: f64) -> Vec<f32> {
    let fs = RATE as f64;
    let reach = secs * C0;
    let n = (secs * fs) as usize;
    let im: Vec<_> = (0..3).map(|i| images(src[i], a[i], b[i], reach)).collect();
    let mut bands = [vec![0.0f64; n + 2], vec![0.0f64; n + 2]];
    let pw = |w: &[f64; 6], i: usize, q: (i32, i32)| w[2 * i].powi(q.0) * w[2 * i + 1].powi(q.1);
    for (band, w) in [low, high].iter().enumerate() {
        for x in &im[0] {
            let gx = pw(w, 0, (x.2, x.3));
            for y in &im[1] {
                let gy = gx * pw(w, 1, (y.2, y.3));
                if gy.abs() < 1e-4 {
                    continue;
                }
                for z in &im[2] {
                    let g = gy * pw(w, 2, (z.2, z.3));
                    let r = len(sub([x.1, y.1, z.1], ear)).max(0.15);
                    if r >= reach || g.abs() < 1e-4 {
                        continue;
                    }
                    let d = r / C0 * fs;
                    let (i, f) = (d as usize, d.fract());
                    bands[band][i] += g / r * (1.0 - f);
                    bands[band][i + 1] += g / r * f;
                }
            }
        }
    }
    let k = 1.0 - (-TAU * 500.0 / fs).exp();
    let (mut l, mut h) = (0.0, 0.0);
    (0..n).map(|i| {
        l += k * (bands[0][i] - l);
        h += k * (bands[1][i] - h);
        // the last tenth fades out
        let w = ((n - i) as f64 / (0.1 * n as f64)).min(1.0);
        (w * (l + bands[1][i] - h)) as f32
    }).collect()
}

fn low_pass(h: &mut [f32], f: f64) {
    let k = 1.0 - (-TAU * f / RATE as f64).exp();
    let mut y = 0.0f64;
    for v in h {
        y += k * (*v as f64 - y);
        *v = y as f32;
    }
}
/// Second-order high pass with damping `z`.
fn high_pass(h: &mut [f32], f: f64, z: f64) {
    let w = TAU * f / RATE as f64;
    let (c, al) = (w.cos(), w.sin() * z);
    let (b0, a0) = ((1.0 + c) / 2.0, 1.0 + al);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0, 0.0, 0.0);
    for v in h {
        let x = *v as f64;
        let y = (b0 * (x - 2.0 * x1 + x2) + 2.0 * c * y1 - (1.0 - al) * y2) / a0;
        (x2, x1, y2, y1) = (x1, x, y1, y);
        *v = y as f32;
    }
}
fn add(o: &mut Vec<f32>, h: &[f32], g: f64, delay: usize) {
    if o.len() < h.len() + delay {
        o.resize(h.len() + delay, 0.0);
    }
    for (a, &b) in o[delay..].iter_mut().zip(h) {
        *a += g as f32 * b;
    }
}

/// x * (l + i r) block by block: both ears in one complex transform.
pub fn convolve2(x: &[f32], l: &[f32], r: &[f32], out: &mut [Vec<f32>; 2]) {
    let m = l.len().max(r.len()).max(1);
    let n = (4 * m).next_power_of_two().max(4096);
    let step = n - m;
    let at = |h: &[f32], i: usize| h.get(i).map_or(0.0, |&v| v as f64);
    let (mut hr, mut hi): (Vec<f64>, Vec<f64>) = (0..n).map(|i| (at(l, i), at(r, i))).unzip();
    crate::dsp::fft(&mut hr, &mut hi);
    let mut s = 0;
    while s < x.len() {
        let mut a: Vec<f64> = (0..n).map(|i| if i < step { at(x, s + i) } else { 0.0 }).collect();
        let mut b = vec![0.0; n];
        crate::dsp::fft(&mut a, &mut b);
        for k in 0..n {
            // conjugated, so that a forward transform goes back
            let (p, q) = (a[k] * hr[k] - b[k] * hi[k], a[k] * hi[k] + b[k] * hr[k]);
            (a[k], b[k]) = (p, -q);
        }
        crate::dsp::fft(&mut a, &mut b);
        for i in 0..n.min(x.len() - s) {
            out[0][s + i] += (a[i] / n as f64) as f32;
            out[1][s + i] -= (b[i] / n as f64) as f32;
        }
        s += step;
    }
}

/// A point that radiates: place, axis and radius of its opening.
#[derive(Clone, Copy)]
struct Src {
    pos: V3,
    axis: Option<V3>,
    radius: f64,
}
impl Src {
    fn behind(&self, to: V3, flip: [f64; 3]) -> f64 {
        self.axis.map_or(0.0, |a| {
            let a = [a[0] * flip[0], a[1] * flip[1], a[2] * flip[2]];
            1.0 - dot(a, to) / (len(a) * len(to)).max(1e-9)
        })
    }
}

/// Outside: ground and, in the street, the house fronts left and right. They are rough, so every reflection is spread in time.
fn outside(h: &mut Vec<f32>, s: Src, gain: f64, l: &Listener, ear: V3) {
    const LEFT: f64 = -8.0;
    const RIGHT: f64 = 10.0;
    const FRONT: f64 = 0.75;
    let xs = if l.place == Place::Street { images(s.pos[0], LEFT, RIGHT, 170.0) } else { vec![(false, s.pos[0], 0, 0)] };
    if l.place == Place::Blur {
        // echoes as in the environments: mirror images, a wash behind them, ledges and posts, the later the more blurred
        let far = crate::places::street(s.pos, ear, 0.9);
        if h.len() < far.len() { h.resize(far.len(), 0.0); }
        // a wide mouth sends its treble ahead; most of the street lies beside and behind it
        let mut far: Vec<f32> = far.iter().map(|v| (*v as f64 * gain) as f32).collect();
        if s.axis.is_some() && s.radius > 0.0 { low_pass(&mut far, 1.2 * C0 / (TAU * s.radius)); }
        h.iter_mut().zip(&far).for_each(|(a, b)| *a += b);
    }
    for (mx, x, na, nb) in xs {
        let n = na + nb;
        for up in [1.0, -1.0] {
            let g = gain * FRONT.powi(n) * if up < 0.0 { l.ground } else { 1.0 };
            if g.abs() < 1e-4 * gain {
                continue;
            }
            let d = sub(ear, [x, s.pos[1] * up, s.pos[2]]);
            let r = len(d).max(0.3);
            let behind = s.behind(d, [if mx { -1.0 } else { 1.0 }, up, 1.0]);
            if n == 0 {
                path(h, r, g, s.radius, behind, 0.0, 0.0);
                continue;
            }
            // half as a mirror, half scattered by doors, windows, porches
            path(h, r, 0.7 * g, s.radius, behind, 0.0, 0.8 * n as f64);
            let mut rnd = Rng::new((x * 1000.0).abs() as u64 * 2 + (up > 0.0) as u64 + 7);
            for _ in 0..10 {
                let late = 1.0 + rnd.uni() * 5.0 * (n as f64).sqrt();
                path(h, r + late, 0.7 * g * rnd.gauss() / 10f64.sqrt(), s.radius, behind, 0.0, 1.5 * n as f64);
            }
        }
    }
}

const CABIN: [V3; 2] = [[-0.68, 0.36, -0.55], [0.68, 1.41, 1.25]];
const BAY: [V3; 2] = [[-0.70, 0.28, -2.10], [0.70, 1.00, -0.60]];
/// Sound level at 1 m behind an opening of area a, for pressure 1 in front of it (between a small hole and a large window).
fn opening(a: f64) -> f64 {
    0.10 * a.sqrt()
}
/// Sheet of area s and weight m (kg / m2) set in motion by pressure 1: 2 rho s / (4 pi m); above ka = 1 its parts cancel (low pass).
fn sheet(s: f64, m: f64) -> f64 {
    2.0 * crate::gas::RHO0 * s / (4.0 * PI * m)
}

/// The cabin seen from one ear: responses from the places where sound enters.
struct Cabin {
    windows: [(V3, Vec<f32>, f64); 2],
    roof: (V3, Vec<f32>),
    floor: Vec<f32>,
    firewall: Vec<f32>,
}
impl Cabin {
    fn new(eng: &Json, ear: V3) -> Cabin {
        let open = eng.f_or("cabin.window_area", 0.26); // per side; the car's side windows are down
        let [a, b] = CABIN;
        let vol = (b[0] - a[0]) * (b[1] - a[1]) * (b[2] - a[2]);
        // seats and floor swallow the highs; what leaves through the windows is lost
        let side = (1.0 - open / 1.9).max(0.2).sqrt();
        let (low, high) = ([0.93 * side, 0.93 * side, 0.88, 0.93, 0.92, 0.88], [0.85 * side, 0.85 * side, 0.5, 0.75, 0.8, 0.55]);
        // air in the windows against the air in the cabin: below this resonance the pressure escapes
        let hole = 2.0 * open + 0.01;
        let fh = C0 / TAU * (hole / (vol * (1.7 * (open.max(0.005) / PI).sqrt()))).sqrt();
        let r = |p: V3| { let mut h = room(a, b, low, high, p, ear, 0.12); high_pass(&mut h, fh.max(12.0), 0.35); h };
        let w = |x: f64| [x, 1.2, 0.1];
        Cabin { windows: [(w(-0.67), r(w(-0.67)), opening(open)), (w(0.67), r(w(0.67)), opening(open))], roof: ([0.0, 1.43, 0.5], r([0.0, 1.39, 0.5])), floor: r([0.1, 0.4, 0.1]), firewall: r([0.0, 0.7, -0.5]) }
    }
    /// A source outside the cabin: through the windows and through roof and glass.
    fn from_outside(&self, h: &mut Vec<f32>, s: Src, gain: f64) {
        let mut one = |to: V3, inner: &[f32], g: f64, lp: f64| {
            let d = sub(to, s.pos);
            let r = len(d).max(0.3);
            let mut p = inner.to_vec();
            // sound that has to bend around the opening's edge or the car loses its highs
            let ka = s.radius * s.behind(d, [1.0; 3]);
            if ka > 1e-3 { low_pass(&mut p, 1.2 * C0 / (TAU * ka)); }
            if lp > 0.0 { low_pass(&mut p, lp); }
            add(h, &p, gain * g / r, (r / C0 * RATE as f64) as usize);
        };
        for (w, inner, g) in &self.windows {
            // the window on the far side lies in the shadow of the roof
            let far = w[0] * s.pos[0] < 0.0 && s.pos[0].abs() > 0.5;
            one(*w, inner, *g, if far { 500.0 } else { 0.0 });
        }
        one(self.roof.0, &self.roof.1, sheet(3.0, 9.0), 110.0);
    }
}

/// Response from source channel `n` to one ear.
fn response(eng: &Json, n: &str, l: &Listener, ear: V3, cabin: Option<&Cabin>) -> Vec<f32> {
    let base = n.strip_suffix("_jet").unwrap_or(n);
    let key = if eng.at(&format!("place.{base}")).is_some() { base } else if n == "belt" || n == "blower_gear" { "blower" } else { "block" };
    // some ways into the cabin are set on their own: the starter's through firewall and mounts, a pipe under the floor
    let gain = eng.f_or(&format!("place.{key}.gain"), 1.0) * if cabin.is_some() { eng.f_or(&format!("place.{key}.cabin_gain"), 1.0) } else { 1.0 };
    let s = Src {
        pos: vec3(eng, &format!("place.{key}.pos")),
        axis: eng.at(&format!("place.{key}.axis")).map(|_| vec3(eng, &format!("place.{key}.axis"))),
        radius: if n.ends_with("_jet") { 0.0 } else { eng.f_or(&format!("place.{key}.radius"), 0.0) },
    };
    let at = |pos: V3| Src { pos, axis: None, radius: 0.0 };
    let mut h = vec![];
    let send = |s: Src, g: f64| -> Vec<f32> {
        let mut o = vec![];
        match cabin { None => outside(&mut o, s, g, l, ear), Some(c) => c.from_outside(&mut o, s, g) }
        o
    };
    match n {
        // sheet metal: outside hood and roof, inside the roof and door skins
        "shell" => match cabin {
            None => { h = send(at([0.0, 0.95, -0.9]), 0.7); add(&mut h, &send(at([0.0, 1.1, 1.2]), 0.7), 1.0, 0); }
            Some(c) => add(&mut h, &c.roof.1, 0.5, 0),
        },
        "floor" => match cabin {
            None => h = send(at([0.0, 0.3, 0.1]), 1.0),
            Some(c) => { add(&mut h, &c.floor, 0.7, 0); add(&mut h, &c.firewall, 0.7, 0); }
        },
        "rattle" => h = send(at([-0.9, 0.8, 0.9]), 1.0),
        "starter_body" => {
            let g = eng.f_or("place.starter.body_gain", 1.0);
            match cabin {
                None => h = send(at([0.2, 0.3, -0.6]), g),
                Some(c) => { add(&mut h, &c.floor, 0.7 * g, 0); add(&mut h, &c.firewall, 0.7 * g, 0); }
            }
        }
        _ => {
            let bay = eng.f_or(&format!("place.{key}.bay"), f64::from(key == "block" || key == "starter" || n == "belt")) > 0.0;
            if !bay {
                h = send(s, gain);
                // a pipe under the car is also heard through floor and tunnel (a jet at its mouth is not)
                let through = eng.f_or(&format!("place.{key}.floor"), 0.0);
                if let (Some(c), true) = (cabin, through > 0.0 && !n.ends_with("_jet")) {
                    let mut o = c.floor.clone();
                    low_pass(&mut o, 900.0);
                    add(&mut h, &o, through, 0);
                }
                return h;
            }
            // engine bay: sound leaves below, through the gaps of the hood and through the firewall
            let [a, b] = BAY;
            // the open underside throws low sound back with its sign reversed, high sound simply leaves
            let (low, high) = ([0.88, 0.88, -0.75, 0.85, 0.85, 0.88], [0.7, 0.7, 0.05, 0.65, 0.6, 0.7]);
            let mut leave = |to: V3, src: Src, g: f64, lp: f64| {
                let mut inner = room(a, b, low, high, s.pos, to, 0.04);
                if lp > 0.0 { low_pass(&mut inner, lp); }
                let o = send(src, 1.0);
                // the convolution ends where its first part ends: far listeners would get nothing of the bay (the running
                // engine's loops were made like that and stay as they are; the starter is calculated in full)
                if key == "starter" { inner.resize(inner.len() + o.len(), 0.0); }
                let mut c = [vec![0.0; inner.len() + o.len()], vec![0.0; inner.len() + o.len()]];
                convolve2(&inner, &o, &[], &mut c);
                add(&mut h, &c[0], g * gain, 0);
            };
            if l.place == Place::Hood {
                leave([0.0, 0.99, -1.2], at([0.0, 1.0, -1.2]), opening(1.0), 0.0);
                return h;
            }
            let under = [0.0, 0.29, -1.35];
            leave(under, Src { pos: under, axis: Some([0.0, -1.0, 0.0]), radius: 0.2 }, opening(0.8), 0.0);
            leave([0.0, 0.99, -1.3], at([0.0, 1.03, -1.3]), opening(eng.f_or("body.hood_gap", 0.05)), 0.0);
            leave([0.0, 0.99, -1.3], at([0.0, 1.03, -1.3]), sheet(1.2, 8.0), 150.0);
            if let Some(c) = cabin {
                let mut wall = room(a, b, low, high, s.pos, [0.0, 0.7, -0.61], 0.04);
                let mut thin = wall.clone();
                low_pass(&mut thin, 150.0);
                for (w, t) in wall.iter_mut().zip(&thin) {
                    *w = (*w as f64 * opening(0.008) + *t as f64 * sheet(0.8, 10.0)) as f32;
                }
                if key == "starter" { wall.resize(wall.len() + c.firewall.len(), 0.0); }
                let mut o = [vec![0.0; wall.len() + c.firewall.len()], vec![0.0; wall.len() + c.firewall.len()]];
                convolve2(&wall, &c.firewall, &[], &mut o);
                add(&mut h, &o[0], gain, 0);
            }
        }
    }
    h
}

#[derive(Clone)]
pub struct Stem {
    pub name: String,
    pub ear: [Vec<f32>; 2],
}

/// Signals at the listener's two ears per stem (Pa).
pub fn stems(take: &Take, eng: &Json, l: Listener) -> Vec<Stem> {
    stems_at(take, eng, l, ears(&l))
}

/// The listener's ears.
pub fn ears(l: &Listener) -> [V3; 2] {
    // looks forward in the car, at the car outside
    let to = if l.place == Place::Cabin { [0.0, 0.0, -1.0] } else { [-l.pos[0], 0.0, -l.pos[2]] };
    let k = 0.09 / len(to).max(1e-6);
    let side = [-to[2] * k, 0.0, to[0] * k];
    [sub(l.pos, side), [l.pos[0] + side[0], l.pos[1], l.pos[2] + side[2]]]
}

/// Channels with the same way to the listener go together under this name.
pub fn group_of(name: &str) -> &str {
    match name {
        "starter" | "starter_case" => "starter",
        "starter_body" => name,
        _ if stem_of(name) == "mech" => "mech",
        _ => name,
    }
}
/// Where a source sits in the car.
pub fn place_of(eng: &Json, n: &str) -> V3 {
    let base = n.strip_suffix("_jet").unwrap_or(n);
    match n {
        "shell" => [0.0, 1.0, 0.0],
        "floor" => [0.0, 0.3, 0.1],
        "rattle" => [-0.9, 0.8, 0.9],
        "starter_body" => [0.0, 0.3, -0.4],
        "starter" if eng.at("place.starter").is_none() => vec3(eng, "place.block.pos"),
        _ => vec3(eng, &format!("place.{}.pos", if eng.at(&format!("place.{base}")).is_some() { base } else if n == "belt" || n == "blower_gear" { "blower" } else { "block" })),
    }
}
/// Impulse responses from every group to both ears, without the common delay.
pub fn responses(eng: &Json, groups: &[String], l: &Listener, ears: [V3; 2]) -> Vec<[Vec<f32>; 2]> {
    let cabins: Vec<Option<Cabin>> = ears.iter().map(|&e| (l.place == Place::Cabin).then(|| Cabin::new(eng, e))).collect();
    let cabins = &cabins;
    #[cfg(target_arch = "wasm32")]
    let mut hs: Vec<[Vec<f32>; 2]> = groups.iter().map(|g| [0, 1].map(|e| response(eng, g, l, ears[e], cabins[e].as_ref()))).collect();
    #[cfg(not(target_arch = "wasm32"))]
    let mut hs: Vec<[Vec<f32>; 2]> = std::thread::scope(|sc| {
        let jobs: Vec<_> = groups.iter().map(|g| [0, 1].map(|e| sc.spawn(move || response(eng, g, l, ears[e], cabins[e].as_ref())))).collect();
        jobs.into_iter().map(|j| j.map(|t| t.join().expect("response"))).collect()
    });
    let first = hs.iter().flatten().map(|h| h.iter().position(|v| v.abs() > 1e-7).unwrap_or(h.len())).min().unwrap_or(0);
    hs.iter_mut().flatten().for_each(|h| { h.drain(..first.min(h.len())); });
    hs
}

/// The same for ears at any two points.
pub fn stems_at(take: &Take, eng: &Json, l: Listener, ears: [V3; 2]) -> Vec<Stem> {
    let n = take.ch[0].len();
    let mut res: Vec<Stem> = STEMS.iter().map(|s| Stem { name: s.to_string(), ear: [vec![0.0; n], vec![0.0; n]] }).collect();
    // sources with the same way to the listener go together
    let mut groups: Vec<(&str, String, Vec<f32>)> = vec![];
    for (name, x) in take.names.iter().zip(&take.ch) {
        let st = stem_of(name);
        let key = group_of(name).to_string();
        match groups.iter_mut().find(|g| g.1 == key) {
            Some(g) => g.2.iter_mut().zip(x).for_each(|(a, b)| *a += b),
            None => groups.push((st, key, x.clone())),
        }
    }
    // a starter that never ran is left out: it would move the common start of an engine that only runs
    groups.retain(|g| !(g.1.starts_with("starter") && g.2.iter().all(|&v| v == 0.0)));
    // common start: no needless silence, but the differences between the sources stay
    let names: Vec<String> = groups.iter().map(|g| g.1.clone()).collect();
    let hs = responses(eng, &names, &l, ears);
    for ((st, _, x), h) in groups.iter().zip(&hs) {
        let s = res.iter_mut().find(|s| s.name == *st).unwrap();
        convolve2(x, &h[0], &h[1], &mut s.ear);
    }
    res
}

pub fn mix(stems: &[Stem]) -> [Vec<f32>; 2] {
    [0, 1].map(|e| {
        let mut o = vec![0.0; stems[0].ear[e].len()];
        for s in stems {
            o.iter_mut().zip(&s.ear[e]).for_each(|(a, b)| *a += b);
        }
        o
    })
}
