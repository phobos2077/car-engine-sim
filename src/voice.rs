//! A human voice: lungs push air through the branching airways, the vocal folds chop it (`folds.rs`), throat, mouth and nose with
//! their soft walls shape it (`tract.rs`), lips, nostrils and skin let it out. Vowels are shapes of the throat and mouth. The body
//! gets orders (`Wish`); muscles follow them with their own delay and unrest. Data: voices/*.json.
use crate::dsp::Decimator;
use crate::folds::{Folds, Larynx};
use crate::json::Json;
use crate::noise::{Rng, Turb};
use crate::speech::{self, Order, Sound};
use crate::tract::{Branch, Mouth, Tube, Wall, MU, RHO};
use std::collections::{BTreeMap, VecDeque};
use std::f64::consts::{PI, TAU};
use std::sync::Mutex;

pub const FS: f64 = 48e3;
/// Steps between two looks at the muscles.
const TICK: u32 = 32;
/// Distance (m) of the sound this gives.
pub const NEAR: f64 = 1.0;
pub const OUT: [&str; 3] = ["mouth", "nose", "skin"];

/// Orders to the body.
#[derive(Clone, Debug)]
pub struct Wish {
    /// folds together and breath on
    pub on: bool,
    /// how much of each vowel, by name
    pub shape: Vec<(String, f64)>,
    /// the consonant that lips, tongue and palate form now
    pub close: Option<String>,
    pub pitch: f64,
    /// pressure in the lungs (Pa)
    pub push: f64,
    /// half gap at the back end of the folds (m)
    pub gap: f64,
    /// thyroarytenoid 0..1: thick, short folds
    pub body: f64,
    /// opening of the soft palate to the nose, 0..1
    pub nose: f64,
    /// depth of the vibrato (share of the pitch), and unrest of the muscles (1 = natural)
    pub vibrato: f64,
    pub unrest: f64,
    /// fetch air by itself between the words
    pub breathe: bool,
}
impl Wish {
    pub fn of(j: &Json) -> Wish {
        Wish { on: false, shape: vec![], close: None, pitch: j.f_or("pitch", 115.0), push: j.f_or("push", 800.0), gap: j.f_or("gap", 0.0), body: j.f_or("body", 0.25), nose: 0.0, vibrato: 0.0, unrest: 1.0, breathe: false }
    }
    /// {"on", "shape": {"A": 1, ..}, "pitch", "push", "gap" (mm), "body", "nose", "vibrato", "unrest"}; what is missing stays.
    pub fn take(&mut self, j: &Json) {
        if let Some(Json::Bool(b)) = j.at("on") { self.on = *b; }
        if let Some(Json::Bool(b)) = j.at("breathe") { self.breathe = *b; }
        if let Some(Json::Obj(m)) = j.at("shape") { self.shape = m.iter().filter_map(|(k, v)| v.num().filter(|v| *v > 0.0).map(|v| (k.clone(), v))).collect(); }
        match j.at("close") { Some(Json::Str(c)) => self.close = Some(c.clone()), Some(Json::Null) => self.close = None, _ => {} }
        for (k, x, scale, lo, hi) in [("pitch", &mut self.pitch, 1.0, 50.0, 700.0), ("push", &mut self.push, 1.0, 0.0, 3000.0), ("gap", &mut self.gap, 1e-3, -0.6e-3, 4e-3), ("body", &mut self.body, 1.0, 0.0, 0.8),
            ("nose", &mut self.nose, 1.0, 0.0, 1.0), ("vibrato", &mut self.vibrato, 1.0, 0.0, 0.1), ("unrest", &mut self.unrest, 1.0, 0.0, 4.0)] {
            if let Some(v) = j.at(k).and_then(|v| v.num()).filter(|v| v.is_finite()) { *x = (v * scale).clamp(lo, hi); }
        }
    }
}

/// A muscle's way to its goal: twice first order, no overshoot.
#[derive(Clone, Copy, Default)]
struct Slow { a: f64, x: f64 }
impl Slow {
    fn at(x: f64) -> Slow { Slow { a: x, x } }
    #[inline]
    fn go(&mut self, goal: f64, tau: f64, dt: f64) -> f64 {
        let k = 1.0 - (-dt / tau).exp();
        self.a += k * (goal - self.a);
        self.x += k * (self.a - self.x);
        self.x
    }
}

/// Air that leaves the narrow place of a consonant: cell, area (m2), how much of the loss counts; face where it hits teeth or lips,
/// strength and corner (Hz) of the hiss.
#[derive(Clone, Copy)]
struct Jet { band: (f64, f64), cell: usize, a: f64, k: f64, hits: usize, hiss: f64, tone: f64 }

/// `Sound` of a consonant and how far it is formed.
struct Close { s: Sound, x: Slow, wide: Slow, part: Slow, place: Slow, home: f64, since: f64 }

/// Keeps a band of a hiss: 12 dB per octave below, 24 dB above.
#[derive(Default)]
struct Band { of: (f64, f64), k: f64, c: [f64; 3], a: [f64; 2], z: [[f64; 2]; 2] }
impl Band {
    #[inline]
    fn go(&mut self, mut x: f64, of: (f64, f64), dt: f64) -> f64 {
        if of != self.of {
            self.of = of;
            self.k = 1.0 - (-TAU * of.0 * dt).exp();
            // (two equal low passes, together 3 dB down at the edge)
            let g = (PI * (1.25 * of.1).max(1.0) * dt).min(1.4).tan();
            let n = 1.0 / (1.0 + g * 2f64.sqrt() + g * g);
            self.c = [g * g * n, 2.0 * (g * g - 1.0) * n, (1.0 - g * 2f64.sqrt() + g * g) * n];
        }
        if of.0 > 0.0 { for a in &mut self.a { *a += self.k * (x - *a); x -= *a; } }
        if of.1 > 0.0 {
            let [b, p, q] = self.c;
            for z in &mut self.z { let y = b * x + z[0]; z[0] = 2.0 * b * x - p * y + z[1]; z[1] = b * x - q * y; x = y; }
        }
        x
    }
}

/// Points of a vowel's shape from the glottis to the lips: diameter in mm, and its length (m). `push`: share of the usual breath; the
/// mouth lets less out of a narrow vowel, and speakers make up for a part of it.
struct Shape { name: String, len: f64, d: Vec<f64>, push: f64 }

pub struct Voice {
    pub wish: Wish,
    over: usize,
    dt: f64,
    shapes: Vec<Shape>,
    closes: Vec<Close>,
    /// written words on their way: when, what
    script: VecDeque<(f64, Order)>,
    /// what is being said, and the melody of the words
    pub saying: String,
    tune: f64,
    apart: f64,
    /// speaking: share of the usual breath, how far the folds stay apart
    force: Slow,
    soft: Slow,
    softly: (f64, f64),
    /// formed while the mouth is still shut before it
    under: Option<String>,
    /// singing: vibrato of the held note, a deep breath between two lines, and that it is a song
    sway: f64,
    /// the folds are together and wait for the breath
    ready: bool,
    practised: Vec<(f64, f64)>,
    low: f64,
    deep: bool,
    song: bool,
    pub airway: Tube,
    pub tract: Tube,
    /// dead ends beside the throat; the last one is the nose
    pub sides: Vec<Branch>,
    into: Vec<(usize, f64, f64)>,
    lips: Mouth,
    pub folds: Folds,
    dec: Decimator,
    // muscles
    d: Vec<Slow>,
    len: Slow,
    lung: Slow,
    gap: Slow,
    ct: Slow,
    ta: Slow,
    palate: Slow,
    effort: Slow,
    rest_gap: f64,
    port: f64,
    lung_r: f64,
    /// air left in the lungs (m3) above empty
    pub air: f64,
    full: f64,
    rested: f64,
    gasp: bool,
    /// the words wait for the breath, how much later they have become (s), and what the voice takes from the lungs (m3/s)
    wait: bool,
    late: f64,
    spent: f64,
    pub press: f64,
    swell: f64,
    // hearing oneself
    pub pitch: f64,
    pub learnt: f64,
    usual: f64,
    at_first: f64,
    period: f64,
    crossed: bool,
    odd: u32,
    heard: f64,
    mean: f64,
    top: f64,
    rng: Rng,
    shake: [Slow; 3],
    noise: [Turb; 5],
    band: Band,
    hiss: f64,
    rub: f64,
    kicks: [(usize, f64, f64); 4],
    jets: Vec<Jet>,
    /// how far the mouth is shut
    shut: f64,
    skin: f64,
    last: [f64; 3],
    shelf: [f64; 3],
    ticks: u32,
    pub time: f64,
    pub flow: f64,
    pub film: Vec<f32>,
    /// a picture every so many samples, 0 = none
    pub filming: u32,
}

fn wall(j: Option<&Json>, d: [f64; 3]) -> Wall {
    let g = |k: &str, d: f64| j.map_or(d, |j| j.f_or(k, d));
    Wall { m: g("mass", d[0]).max(0.1), b: g("damping", d[1]), k: g("stiffness", d[2]) }
}
fn along(d: &[f64], x: f64) -> f64 {
    let s = (x * d.len() as f64 - 0.5).clamp(0.0, d.len() as f64 - 1.0);
    let i = (s as usize).min(d.len().max(2) - 2);
    d[i] + (d[i + 1] - d[i]) * (s - i as f64)
}

impl Voice {
    /// `over`: steps per sample at 48 kHz (4 = fine, 2 = light).
    pub fn new(j: &Json, over: usize, seed: u64) -> Result<Voice, String> {
        let over = over.clamp(2, 8);
        let dt = 1.0 / (FS * over as f64);
        let Some(Json::Obj(v)) = j.at("vowels") else { return Err("a voice needs vowels".into()) };
        let mut shapes = vec![];
        for (n, s) in v {
            let (len, d) = (s.f_or("length", 0.0), s.nums("d"));
            if !(0.06..0.3).contains(&len) || d.len() < 4 || d.iter().any(|d| !(0.3..60.0).contains(d)) { return Err(format!("vowel {n}: length in m and at least four diameters in mm expected")); }
            shapes.push(Shape { name: n.clone(), len, d, push: j.f_or(&format!("effort.{n}"), 1.0) });
        }
        let closes = speech::sounds(j)?.into_iter().map(|s| Close { home: s.at, place: Slow::at(s.at), since: 0.0, s, x: Slow::default(), wide: Slow::default(), part: Slow::default() }).collect();
        let points = shapes[0].d.len();
        if shapes.iter().any(|s| s.d.len() != points) { return Err("all vowels need the same number of diameters".into()); }
        let first = shapes.iter().position(|s| s.name == "neutral").unwrap_or(0);
        let shortest = shapes.iter().map(|s| s.len).fold(j.f_or("tract.shortest", 1.0), f64::min);
        let loss = j.f_or("tract.loss", 5.0);
        let soft = wall(j.at("tract.wall"), [15.4, 6.0e3, 3.8e5]);
        let mut tract = Tube::new(shortest, dt, soft, loss);
        let s = &shapes[first];
        tract.shape(s.len, |x| PI / 4.0 * (along(&s.d, x) * 1e-3).powi(2), 0.0);
        // airways: from the glottis down [length m, diameter m, how many side by side]
        let gen: Vec<[f64; 3]> = j.at("airways.tubes").map_or(vec![], |t| t.arr().iter().filter_map(|g| <[f64; 3]>::try_from(g.arr().iter().filter_map(|v| v.num()).collect::<Vec<_>>()).ok()).collect());
        if gen.is_empty() { return Err("a voice needs airways.tubes".into()); }
        let long: f64 = gen.iter().map(|g| g[0]).sum();
        let mut airway = Tube::new(long, dt, wall(j.at("airways.wall"), [15.4, 6.0e3, 3.8e5]), j.f_or("airways.loss", 5.0));
        airway.many(long, |x| {
            let mut z = (1.0 - x) * long;
            for g in &gen { if z <= g[0] { return (PI / 4.0 * g[1] * g[1] * g[2], g[2]); } z -= g[0]; }
            let g = gen[gen.len() - 1];
            (PI / 4.0 * g[1] * g[1] * g[2], g[2])
        }, 0.0);
        let mut sides = vec![];
        for b in j.at("tract.sides").map_or(&[][..], |t| t.arr()) {
            let (l, a) = (b.f_or("length", 0.0), b.f_or("area", 0.0));
            if !(0.004..0.2).contains(&l) || a <= 0.0 { return Err("tract.sides: length and area expected".into()); }
            let mut t = Tube::new(l, dt, soft, loss);
            // pockets narrow towards their end
            t.shape(l, |x| a * (1.3 - 0.6 * x), 0.0);
            sides.push(Branch::new(t, b.f_or("at", 0.02), false));
        }
        let (nl, nd) = (j.f_or("nose.length", 0.11), j.nums("nose.d"));
        let nd = if nd.len() < 2 { vec![8.0, 20.0, 24.0, 18.0, 14.0, 12.0] } else { nd };
        let mut t = Tube::new(nl, dt, soft, j.f_or("nose.loss", 12.0));
        t.shape(nl, |x| PI / 4.0 * (along(&nd, x) * 1e-3).powi(2), 0.0);
        let mut nose = Branch::new(t, j.f_or("nose.at", 0.085), true);
        if let Some(Json::Arr(s)) = j.at("nose.sinuses") { for s in s {
            let (at, area, length, volume) = (s.f_or("at", 0.05), s.f_or("area", 0.0), s.f_or("length", 0.005), s.f_or("volume", 0.0));
            if !(0.0..nl).contains(&at) || !(1e-7..2e-4).contains(&area) || !(5e-4..0.03).contains(&length) || !(5e-7..1e-4).contains(&volume) { return Err("nose.sinuses: at, area, length and volume expected".into()); }
            nose.sinus(at, area, length, volume, s.f_or("damp", 500.0).clamp(0.0, 2e4), dt);
        } }
        sides.push(nose);
        let wish = Wish::of(j);
        let folds = Folds::new(j.at("folds").ok_or("a voice needs folds")?, seed);
        let ct = folds.ct_for(wish.pitch, wish.body);
        let rest_gap = j.f_or("rest_gap", 0.0025);
        let mut v = Voice {
            over, dt, d: s.d.iter().map(|&d| Slow::at(d)).collect(), len: Slow::at(s.len), lung: Slow::default(), gap: Slow::at(rest_gap), ct: Slow::at(ct), ta: Slow::at(wish.body), palate: Slow::default(), effort: Slow::at(1.0),
            into: vec![(0, 0.0, 0.0); sides.len()], shapes, closes, script: VecDeque::new(), saying: String::new(), tune: 1.0, apart: 0.0, practised: j.nums("practised").chunks_exact(2).map(|x| (x[0], x[1])).collect(), low: j.f_or("sings", 1.0).clamp(0.3, 3.0), force: Slow::at(1.0), soft: Slow::default(), softly: (1.0, 0.0), under: None, sway: 0.0, ready: false, deep: false, song: false, airway, tract, sides, lips: Mouth::default(), folds, dec: Decimator::new(over, 3), rest_gap, port: j.f_or("nose.port", 1.0e-4),
            lung_r: j.f_or("airways.resistance", 5e4), air: j.f_or("airways.air", 0.0045), full: j.f_or("airways.air", 0.0045), rested: 0.0, gasp: false, wait: false, late: 0.0, spent: 0.07 * j.f_or("airways.air", 0.0045), press: 0.0, swell: 0.0, pitch: 0.0, learnt: j.f_or("learnt", 0.0), usual: wish.pitch, at_first: j.f_or("learnt", 0.0), period: 0.0, crossed: false, odd: 0, heard: 0.0, mean: 0.0, top: 0.0, rng: Rng::new(seed ^ 77), shake: Default::default(),
            noise: std::array::from_fn(|i| Turb::new(seed * 10 + i as u64)), band: Band::default(), hiss: j.f_or("noise.glottis", 0.1), rub: j.f_or("noise.mouth", 0.05), kicks: Default::default(), jets: vec![], shut: 0.0, skin: j.f_or("skin", 0.3),
            last: [0.0; 3], shelf: [0.0; 3], ticks: 0, time: 0.0, flow: 0.0, film: vec![], filming: 0, wish,
        };
        v.muscles();
        v.mouth(TICK);
        Ok(v)
    }
    pub fn vowels(&self) -> Vec<&str> { self.shapes.iter().map(|s| s.name.as_str()).collect() }

    /// Says words written in letters (see `speech.rs`), `each` = seconds per vowel, 0 = as spoken; the sound comes with the next blocks.
    pub fn say(&mut self, text: &str, each: f64) -> Result<(), String> {
        let names = (self.vowels().iter().map(|s| s.to_string()).collect::<Vec<_>>(), self.closes.iter().map(|c| c.s.clone()).collect::<Vec<_>>());
        let t = self.time;
        self.script = speech::orders(text, &names.0, &names.1, each)?.into_iter().map(|(dt, o)| (t + dt, o)).collect();
        (self.late, self.wait) = (0.0, false);
        Ok(())
    }
    /// Sings a song (see `speech::sing`) with these words, or its own if there are none.
    pub fn sing(&mut self, song: &Json, words: &str) -> Result<(), String> {
        let names = (self.vowels().iter().map(|s| s.to_string()).collect::<Vec<_>>(), self.closes.iter().map(|c| c.s.clone()).collect::<Vec<_>>());
        let t = self.time;
        self.script = speech::sing(song, words, self.low, &names.0, &names.1)?.into_iter().map(|(dt, o)| (t + dt, o)).collect();
        (self.late, self.wait, self.song) = (0.0, false, true);
        Ok(())
    }
    /// A phrase of the folder `phrases`: sung if it has notes, else said. `words` instead of its own.
    pub fn phrase(&mut self, p: &Json, words: &str) -> Result<(), String> {
        if p.at("notes").is_some() { return self.sing(p, words); }
        self.say(if words.trim().is_empty() { p.at("say").and_then(|s| s.str()).ok_or("a phrase needs notes or something to say")? } else { words }, 0.0)
    }
    /// Correction of the string at a pitch as learnt by practice (`practised`: Hz, correction).
    fn known(&self, pitch: f64) -> f64 {
        let k = &self.practised;
        let i = k.iter().position(|x| x.0 >= pitch).unwrap_or(k.len());
        if k.is_empty() { 0.0 } else if i == 0 { k[0].1 } else if i == k.len() { k[i - 1].1 } else { k[i - 1].1 + (k[i].1 - k[i - 1].1) * (pitch / k[i - 1].0).ln() / (k[i].0 / k[i - 1].0).ln() }
    }
    /// Seconds until everything is said.
    pub fn left(&self) -> f64 { self.script.back().map_or(0.0, |x| x.0 + self.late - self.time) }
    /// Air (m3) to go on without a breath from the order `from` until the voice stops or, `word`, until the next word.
    fn needs(&self, from: usize, word: bool) -> f64 {
        let to = self.script.iter().skip(from + 1).find(|x| match &x.1 { Order::On(false) => true, Order::Show(w) => word && !w.is_empty(), _ => false }).or(self.script.back());
        (1.1 * self.spent * to.map_or(0.0, |x| x.0 - self.script[from].0) + 3e-4).min(0.9 * self.full)
    }
    /// Nobody speaks while breathing in: with too little air for what comes, the words wait until there is enough. Looked at before the
    /// voice starts, between two words, and when the lungs are empty.
    fn waits(&mut self) -> bool {
        if self.script.is_empty() { return false; }
        let start = if self.wish.on { Some(0) } else { self.script.iter().position(|x| matches!(x.1, Order::On(true))) };
        let Some(start) = start else { return false };
        // (in the middle of a line only a short one is fetched)
        let most = if self.wish.on { 0.5 } else { 0.9 } * self.full;
        if self.wait { return self.air < self.needs(start, false).min(most) + 1e-4; }
        let next = &self.script[start];
        if self.wish.on { self.air < 2.5e-4 || next.0 + self.late <= self.time && matches!(&next.1, Order::Show(w) if !w.is_empty()) && self.air < self.needs(0, true).min(most) }
        // (just before the folds close and the mouth takes the first sound)
        else { next.0 + self.late <= self.time + 0.135 && self.air < self.needs(start, false) }
    }
    pub fn hush(&mut self) { if !self.script.is_empty() { self.script.clear(); self.wish.on = false; } self.wish.close = None; self.saying.clear(); self.softly = (1.0, 0.0); self.under = None; (self.tune, self.apart, self.sway, self.deep, self.song) = (1.0, 0.0, 0.0, false, false); }

    /// Every `TICK` steps: where the muscles have got to.
    fn muscles(&mut self) {
        let over = self.dt * TICK as f64;
        loop {
            self.wait = self.waits();
            if self.wait { self.late += over; break; }
            if !self.script.front().is_some_and(|x| x.0 + self.late <= self.time) { break; }
            match self.script.pop_front().unwrap().1 {
                Order::On(b) => self.wish.on = b,
                // Ы lies between I and the mouth at rest
                // (a written Е after a soft consonant is closer than Э)
                Order::Vowel(v) => self.wish.shape = match v.as_str() { "Ы" => vec![("I".into(), 0.55), ("neutral".into(), 0.45)], "ə" => vec![("neutral".into(), 0.6), ("A".into(), 0.4)], "Je" => vec![("E".into(), 0.75), ("I".into(), 0.25)], "ɪ" => vec![("I".into(), 0.5), ("E".into(), 0.5)], _ => vec![(v, 1.0)] },
                Order::Close(c) => self.wish.close = c,
                Order::Apart(x) => self.apart = x,
                Order::Tune(x) => {
                    // a singer knows how the own folds answer at every pitch and need not listen first
                    let p = self.wish.pitch;
                    self.learnt += self.known(p * x) - self.known(p * self.tune);
                    // what is heard while the pitch slides is no mistake
                    if self.song && x != self.tune { self.heard = 0.0; }
                    self.tune = x;
                }
                Order::Show(t) => self.saying = t,
                Order::Breathe => self.deep = true,
                Order::Sway(x) => self.sway = x,
                Order::Force(x) => self.softly.0 = x,
                Order::Soft(x) => self.softly.1 = x,
                Order::Under(c) => self.under = c,
                Order::Ready => (self.ready, self.deep) = (true, false),
            }
        }
        if self.script.is_empty() { (self.sway, self.song, self.softly, self.under) = (0.0, false, (1.0, 0.0), None); }
        let (force, soft) = (self.force.go(self.softly.0, 0.025, over), self.soft.go(self.softly.1, 0.025, over));
        if self.wish.on || self.air >= self.full { self.deep = false; }
        if self.wish.on || self.script.is_empty() { self.ready = false; }
        // who holds a tone and has run out of air stops for a breath
        if self.wish.breathe && self.air < 2.5e-4 { self.gasp = true; }
        if self.air > 0.7 * self.full || !self.script.is_empty() { self.gasp = false; }
        let w = &self.wish;
        let on = w.on && !self.gasp && !self.wait;
        let now = w.close.as_ref().filter(|_| !self.wait).and_then(|n| self.closes.iter().find(|c| c.s.name == *n)).map(|c| c.s.clone());
        // unrest: every muscle is many small twitches, and the heart beats on the lungs
        for (s, f) in self.shake.iter_mut().zip([5.0, 2.5, 9.0]) {
            let tau = 1.0 / (TAU * f);
            // variance of white noise after both stages is k / 4 for small k
            let k = over / tau;
            s.go(self.rng.white() * 2.0 / k.sqrt(), tau, over);
        }
        let [a, b, c] = self.shake.map(|s| s.x * w.unrest);
        let beat = w.unrest * 0.006 * (TAU * 1.15 * self.time).sin();
        // a tight string needs more breath
        let high = (w.pitch * if self.song { self.tune } else { 1.0 } / self.usual).max(1.0);
        self.rested = if on { 0.0 } else { self.rested + over };
        let deep = (self.deep || self.wait) && !on;
        if on { self.spent += over / 3.0 * (self.airway.q[0] - self.spent); }
        let fetch = deep || w.breathe && self.rested > 0.25 && self.air < self.full;
        // empty lungs give no pressure
        let left = (self.air / 2e-4).clamp(0.0, 1.0);
        let push = high * self.effort.x * self.lung.go(// (between two phrases one breathes quietly, between two lines of a song in haste)
            if on { w.push * force * left } else if deep { if self.song || self.wait { -2500.0 } else { -700.0 } } else if fetch { -120.0 } else { 0.0 }, if on { 0.03 } else if deep { 0.05 } else if fetch { 0.08 } else { 0.035 }, over) * (1.0 + 0.012 * b + beat);
        // gliding, or every step of the breath would be heard as a tone
        self.swell = (push - self.press) / TICK as f64;
        let ta = self.ta.go(w.body, 0.04, over);
        let vib = 1.0 + w.vibrato.max(self.sway) * (TAU * 5.4 * self.time).sin();
        let goal = w.pitch * self.tune * vib * (1.0 + 0.0055 * a + 0.004 * c);
        // what the ear has taught: the string is not all there is to the pitch
        // (nobody corrects a pitch before a tenth of a second)
        if self.pitch > 0.0 && on && self.heard > 0.1 { self.learnt = (self.learnt + over / 0.18 * (goal / self.pitch).ln()).clamp(-0.8, 0.8); }
        else if self.pitch == 0.0 && now.is_none() { self.learnt += over / 0.3 * (self.at_first - self.learnt); }
        let ct = self.ct.go(self.folds.ct_for(goal * self.learnt.exp(), ta), 0.012, over);
        // voiceless ones part the folds
        let apart = if self.script.is_empty() { now.as_ref().map_or(0.0, |s| s.gap) } else { self.apart };
        let gap = self.gap.go(if on || self.ready || self.rested < 0.06 { (w.gap + soft).max(apart) } else { self.rest_gap }, if on { 0.014 } else if self.ready { 0.025 } else if deep { 0.03 } else { 0.09 }, over);
        self.folds.set(&Larynx { ct, ta, gap: gap + 1e-5 * c }, TICK);
        // turbulence: the jet out of the folds, met by the false folds and the lid of the larynx; and the narrowest place of the mouth
        let h = self.folds.area / self.folds.len;
        let v = self.folds.jet.abs();
        let f = (0.2 * v / h.max(2e-4)).clamp(500.0, 9000.0);
        for (k, at) in [0.002, 0.010, 0.022].into_iter().enumerate() { self.kicks[k] = (self.tract.cell(at) + 1, [0.4, 1.0, 0.6][k], f * [1.0, 0.6, 0.35][k]); }
    }

    /// Lips, tongue and palate, often enough that nothing is heard of the single looks (24 kHz).
    fn mouth(&mut self, steps: u32) {
        let over = self.dt * steps as f64;
        let w = &self.wish;
        let now = w.close.as_ref().filter(|_| !self.wait).and_then(|n| self.closes.iter().position(|c| c.s.name == *n));
        // throat and mouth
        let mut moved = 0.0f64;
        for (k, c) in self.closes.iter_mut().enumerate() {
            let formed = now == Some(k) || now.is_some() && self.under.as_ref().is_some_and(|u| c.s.name == *u);
            c.since = if formed { c.since + over } else { 0.0 };
            // a rolled sound beats: shut a little more than half of the time
            let shut = c.s.beat == 0.0 || (c.since * c.s.beat).fract() < 0.55;
            let (goal, tau) = if formed && shut { (c.s.much, c.s.tau) } else { (0.0, c.s.tau) };
            let was = c.x.x;
            moved = moved.max(100.0 * (c.x.go(goal, tau, over) - was).abs());
            // behind a shut mouth the throat gives way, so that the voice can go on for a while
            let was = c.wide.x;
            moved = moved.max(100.0 * (c.wide.go(if goal > 0.0 && w.on { c.s.swell } else { 0.0 }, 0.045, over) - was).abs());
            // rounded lips part for a hiss from behind them, and are round again after it
            let was = c.part.x;
            moved = moved.max(10.0 * (c.part.go(if formed && c.s.lips > 0.0 { 1.0 } else { 0.0 }, 0.018, over) - was).abs());
            if goal == 0.0 && c.x.x < 1e-7 && c.wide.x < 1e-7 && c.part.x < 1e-7 { (c.x, c.wide, c.part) = Default::default(); }
            // the back of the tongue shuts further forward before I than before U
            if goal > 0.0 && c.s.follow > 0.0 {
                let front: f64 = w.shape.iter().map(|s| s.1 * match s.0.as_str() { "I" => 1.0, "E" => 0.6, "U" | "O" => -0.4, _ => 0.0 }).sum();
                let was = c.s.at;
                c.s.at = c.place.go(c.home + c.s.follow * front, 0.02, over);
                moved = moved.max((c.s.at - was).abs());
            }
        }
        let all: f64 = w.shape.iter().filter(|s| self.shapes.iter().any(|x| x.name == s.0)).map(|s| s.1).sum();
        if all > 0.0 {
            let on: Vec<(&Shape, f64)> = w.shape.iter().filter_map(|s| self.shapes.iter().find(|x| x.name == s.0).map(|x| (x, s.1 / all))).collect();
            for (i, d) in self.d.iter_mut().enumerate() {
                let goal: f64 = on.iter().map(|(s, w)| s.d[i] * w).sum();
                let was = d.x;
                moved = moved.max((d.go(goal, 0.04, over) - was).abs());
            }
            let goal: f64 = on.iter().map(|(s, w)| s.len * w).sum();
            self.len.go(goal, 0.05, over);
            self.effort.go(on.iter().map(|(s, w)| s.push * w).sum(), 0.025, over);
        }
        if moved <= 1e-7 { self.tract.settle(over); } else {
            let (d, len) = (&self.d, self.len.x);
            let vowel = |x: f64| { let s = (x * d.len() as f64 - 0.5).clamp(0.0, d.len() as f64 - 1.0); let i = (s as usize).min(d.len() - 2); PI / 4.0 * (1e-3 * (d[i].x + (d[i + 1].x - d[i].x) * (s - i as f64))).powi(2) };
            let parted: Vec<(&Sound, f64)> = self.closes.iter().filter(|c| c.part.x > 0.0).map(|c| (&c.s, c.part.x)).collect();
            let vowel = |x: f64| { let a = vowel(x); parted.iter().fold(a, |b, (s, k)| b.max(a + k * (s.lips - a).max(0.0) * (8.0 * (x - s.at)).clamp(0.0, 1.0)).max(a + k * (s.room - a).max(0.0) * (10.0 * (x - s.at) + 3.0).clamp(0.0, 1.0))) };
            let on: Vec<(&Sound, f64, f64, f64)> = self.closes.iter().filter(|c| c.x.x > 0.0 || c.wide.x > 0.0).map(|c| (&c.s, c.x.x, vowel(c.s.at), c.wide.x)).collect();
            self.tract.shape(len, |x| on.iter().fold(vowel(x), |a, (s, much, there, wide)| a * s.narrow(x, *much, *there) * if x < s.at { 1.0 + wide * (10.0 * (s.at - x)).min(1.0) * (10.0 * x - 1.0).clamp(0.0, 1.0) } else { 1.0 }), over);
        }
        // the palate is pressed on, so that it really shuts
        let open = w.nose.max(now.map_or(0.0, |k| self.closes[k].s.nose));
        let open = self.palate.go(if open > 0.0 { open } else { -0.2 }, 0.02, over).max(0.0);
        let last = self.sides.len() - 1;
        for (k, (s, i)) in self.sides.iter_mut().zip(&mut self.into).enumerate() {
            (i.0, i.1) = self.tract.between(s.at);
            s.door(if k == last { (self.port * open).max(1e-9) } else { 1.0 }, self.tract.a[i.0].min(self.tract.a[i.0 + 1]));
        }
        let n = self.tract.n;
        let least = (n / 4..n).min_by(|&a, &b| self.tract.a[a].total_cmp(&self.tract.a[b])).unwrap_or(n - 1);
        let v = self.tract.q[least].abs() / self.tract.a[least];
        let d = (4.0 * self.tract.a[least] / PI).sqrt();
        // the jets of consonants, each at its own place, and the teeth or lips they hit
        self.jets.clear();
        self.shut = 0.0;
        for (i, c) in self.closes.iter().enumerate().filter(|c| c.1.x.x > 0.0) {
            let s = &c.s;
            // a stop hisses when it bursts open; on its way shut the flow dies before the slit is narrow
            let hiss = if now == Some(i) && s.much > 1.0 { 0.0 } else { s.hiss };
            let k = ((c.x.x / s.much - 0.3) * 2.5).clamp(0.0, 1.0);
            // the true width, down to nothing; the cells keep a last film of air
            let there = PI / 4.0 * (1e-3 * { let x = (s.at * self.d.len() as f64 - 0.5).clamp(0.0, self.d.len() as f64 - 1.0); let i = (x as usize).min(self.d.len() - 2); self.d[i].x + (self.d[i + 1].x - self.d[i].x) * (x - i as f64) }).powi(2);
            let there = there + c.part.x * (s.room - there).max(0.0);
            let a = (there * s.narrow(s.at, c.x.x, there)).max(1e-10);
            // (where the vowel is as narrow itself, the consonant adds nothing)
            let k = k * (4.0 * (1.0 - a / there)).clamp(0.0, 1.0);
            if k <= 0.0 { continue; }
            // (a place that moves goes over from cell to cell, a jump would click)
            let x = (s.at * n as f64 - 0.5).clamp(0.0, n as f64 - 1.0);
            let (cell, on) = (x as usize, x.fract());
            let v = self.tract.q[cell + 1].abs() / a;
            self.jets.push(Jet { band: (s.low, s.edge), cell, a, k: k * if cell + 2 < n { 1.0 - on } else { 1.0 }, hits: ((s.hits * n as f64) as usize).max(cell + 2), hiss: hiss * k, tone: (0.2 * v / (a / 0.008).max(3e-4)).clamp(500.0, s.tone) });
            if on > 0.0 && cell + 2 < n { self.jets.push(Jet { band: (0.0, 0.0), cell: cell + 1, a, k: k * on, hits: n - 1, hiss: 0.0, tone: 600.0 }); }
            self.shut = f64::max(self.shut, 1.0 - (a / 1e-5).min(1.0));
        }
        self.kicks[3] = ((least + 2).min(n - 1), 0.0, (0.2 * v / d).clamp(300.0, 9000.0));
    }

    /// One step of all; gives the pressures (Pa) 1 m away: from mouth, nose and skin.
    #[inline]
    fn step(&mut self) -> [f64; 3] {
        let dt = self.dt;
        if self.ticks % TICK == 0 { self.muscles(); }
        let beat = 2 * self.over as u32;
        if self.ticks % beat == 0 { self.mouth(beat); }
        self.ticks = self.ticks.wrapping_add(1);
        self.time += dt;
        self.press += self.swell;
        self.airway.press(&[]);
        self.tract.press(&self.into);
        for (s, i) in self.sides.iter_mut().zip(&mut self.into) {
            s.step(self.tract.p[i.0] * (1.0 - i.1) + self.tract.p[i.0 + 1] * i.1, dt);
            i.2 = s.tube.q[0];
        }
        let (na, nt) = (self.airway.n, self.tract.n);
        self.folds.step(self.airway.p[na - 1], self.tract.p[0], self.tract.a[0], dt);
        self.airway.push();
        self.tract.push();
        for j in &self.jets { if j.cell + 1 < nt { self.tract.jet(j.cell, j.a, j.k); } }
        // the lungs give way with a resistance of their own
        let k = dt * self.airway.a[0] / (RHO * 0.5 * self.airway.dx);
        self.airway.q[0] = (self.airway.q[0] + k * (self.press - self.airway.p[0])) / (1.0 + k * self.lung_r);
        self.air -= self.airway.q[0] * dt;
        let u = self.folds.flow;
        self.airway.q[na] = u + self.folds.pump[0];
        self.tract.q[0] = u - self.folds.pump[1];
        self.tract.q[nt] = self.lips.flow(self.tract.q[nt], self.tract.p[nt - 1], self.tract.a[nt - 1], 0.5 * self.tract.dx, dt);
        for j in &self.jets { if j.cell + 1 == nt { self.tract.jet(j.cell, j.a, j.k); } }
        // hissing: force of the jet on what it meets, once it is turbulent
        let (v, a) = (self.folds.jet, self.folds.area);
        let re = v.abs() * (a / self.folds.len) * RHO / MU;
        let wild = ((re - 700.0) / 900.0).clamp(0.0, 1.0);
        if wild > 0.0 {
            let dp = self.hiss * wild * RHO * v * v * (a / self.tract.a[0]).min(1.0);
            for k in 0..3 { let (i, g, f) = self.kicks[k]; let x = self.noise[k].get(f, dt); self.tract.kick(i, g * dp * x); }
        }
        let (i, _, f) = self.kicks[3];
        let (v, d) = (self.tract.q[i - 1] / self.tract.a[i - 1], (4.0 * self.tract.a[i - 1] / PI).sqrt());
        let wild = ((v.abs() * d * RHO / MU - 1500.0) / 1500.0).clamp(0.0, 1.0);
        if wild > 0.0 { let x = self.noise[3].get(f, dt); self.tract.kick(i, self.rub * wild * RHO * v * v * x); }
        for j in self.jets.iter().filter(|j| j.hiss > 0.0) {
            // (lips: what they hit is outside; no jet is faster than the breath can drive it)
            let v = (self.tract.q[j.cell + 1] / j.a).clamp(-60.0, 60.0);
            let wild = ((v.abs() * (4.0 * j.a / PI).sqrt() * RHO / MU - 1200.0) / 1500.0).clamp(0.0, 1.0);
            if wild > 0.0 { let x = self.band.go(self.noise[4].get(j.tone, dt), j.band, dt); self.tract.kick(j.hits.min(nt - 1), j.hiss * wild * (j.a / 7e-6).min(1.0) * RHO * v * v * x); }
        }
        // the ear follows the pulses
        self.flow = u;
        self.hear(a);
        if self.filming > 0 && self.ticks % (self.over as u32 * self.filming) == 0 { self.shoot(); }
        // out: what the flow does per time, thrown forward by the head above about 600 Hz
        let nose = &self.sides[self.sides.len() - 1].tube;
        let q = [self.tract.q[nt], nose.q[nose.n], self.skin * (1.0 + 2.0 * self.shut) * (self.tract.skin() + 0.5 * self.airway.skin())];
        let mut out = [0.0; 3];
        for k in 0..3 {
            let x = RHO / (4.0 * PI * NEAR) * (q[k] - self.last[k]) / dt;
            self.last[k] = q[k];
            self.shelf[k] += TAU * 620.0 * dt * (x - self.shelf[k]);
            out[k] = if k < 2 { 2.0 * x - self.shelf[k] } else { x };
        }
        out
    }
    /// Pitch from the moments the glottis opens past its middle.
    #[inline]
    fn hear(&mut self, a: f64) {
        let dt = self.dt;
        self.mean += dt / 0.02 * (a - self.mean);
        self.top += dt / 0.03 * ((a - self.mean).abs() - self.top);
        self.period += dt;
        if self.crossed { if a < self.mean - 0.3 * self.top { self.crossed = false; } }
        else if a > self.mean + 0.3 * self.top && self.top > 2e-7 && self.period > 0.0012 {
            let f = 1.0 / self.period;
            // one swing left out or doubled is no new pitch, three are
            // the silence before the first swing is none either
            if self.period > 0.025 { self.pitch = 0.0; self.heard = 0.0; }
            else {
            let near = self.pitch > 0.0 && (f / self.pitch).ln().abs() < 0.5;
            self.odd = if near { 0 } else { self.odd + 1 };
            if near { self.pitch += 0.3 * (f - self.pitch) } else if self.pitch == 0.0 || self.odd > 2 { self.pitch = f; self.odd = 0; }
            }
            self.period = 0.0;
            self.crossed = true;
        }
        self.heard = if self.period > 0.03 { self.pitch = 0.0; 0.0 } else { self.heard + dt };
    }
    /// One picture for the page: 40 pressures of the airways (lungs first), all of the tract, 12 of the nose, the edges of the folds,
    /// then flow through the folds, their area, flow out of lips and nostrils (ml/s, mm2).
    fn shoot(&mut self) {
        let f = &mut self.film;
        let n = self.airway.n;
        f.extend((0..40).map(|i| self.airway.p[(i * n + n / 2) / 40] as f32));
        f.extend(self.tract.p[..self.tract.n].iter().map(|&p| p as f32));
        let t = &self.sides[self.sides.len() - 1].tube;
        f.extend((0..12).map(|i| t.p[(i * t.n + t.n / 2) / 12] as f32));
        self.folds.show(f);
        f.extend([self.flow, self.folds.area, self.tract.q[self.tract.n], t.q[t.n]].map(|x| (x * 1e6) as f32));
    }
    pub fn picture(&self) -> usize { 40 + self.tract.n + 12 + 4 * self.folds.slices() + 4 }

    /// `n` samples at 48 kHz from mouth, nose and skin (Pa at 1 m).
    pub fn block(&mut self, n: usize) -> [Vec<f32>; 3] {
        let mut out: [Vec<f32>; 3] = std::array::from_fn(|_| Vec::with_capacity(n));
        let mut o = [0.0f32; 3];
        while out[0].len() < n {
            let x = self.step();
            if self.dec.push(&x, &mut o) { for k in 0..3 { out[k].push(o[k]); } }
        }
        out
    }
    /// Everything until all is said, however often the words wait for a breath.
    fn rest(&mut self) -> [Vec<f32>; 3] {
        let mut out = [vec![], vec![], vec![]];
        loop {
            let n = (self.left() * FS) as usize;
            if n == 0 { return out; }
            for (o, x) in out.iter_mut().zip(self.block(n)) { o.extend(x); }
        }
    }
    /// Throat and mouth take this shape at once and are silent (for tuning and checks).
    pub fn hold(&mut self, len: f64, d: &[f64]) {
        self.tract.shape(len, |x| PI / 4.0 * (along(d, x) * 1e-3).powi(2), 0.0);
        self.tract.still();
        self.lips = Mouth::default();
        let last = self.sides.len() - 1;
        for (k, (s, i)) in self.sides.iter_mut().zip(&mut self.into).enumerate() {
            s.tube.still();
            let (c, w) = self.tract.between(s.at);
            *i = (c, w, 0.0);
            s.door(if k == last { 1e-9 } else { 1.0 }, self.tract.a[c].min(self.tract.a[c + 1]));
        }
    }
    /// A sharp puff at the glottis with the folds shut and stiff: what throat and mouth make of it at the lips (flow), 192 / `over` kHz... for tuning and checks.
    pub fn answer_of_tract(&mut self, n: usize) -> Vec<f64> {
        let nt = self.tract.n;
        (0..n).map(|k| {
            self.tract.press(&self.into);
            for (s, i) in self.sides.iter_mut().zip(&mut self.into) { s.step(self.tract.p[i.0] * (1.0 - i.1) + self.tract.p[i.0 + 1] * i.1, self.dt); i.2 = s.tube.q[0]; }
            self.tract.push();
            self.tract.q[0] = if k == 0 { 1e-3 } else { 0.0 };
            self.tract.q[nt] = self.lips.flow(self.tract.q[nt], self.tract.p[nt - 1], self.tract.a[nt - 1], 0.5 * self.tract.dx, self.dt);
            self.tract.q[nt]
        }).collect()
    }
    pub fn rate(&self) -> f64 { 1.0 / self.dt }
}

/// Resonances (Hz, width Hz) of an impulse response, from the peaks of its spectrum.
pub fn peaks(h: &[f64], rate: f64, most: f64) -> Vec<(f64, f64)> {
    let n = (h.len() * 4).next_power_of_two();
    // sound is the change of the flow; the end fades out
    let mut re: Vec<f64> = (0..h.len()).map(|i| (h[i] - if i > 0 { h[i - 1] } else { 0.0 }) * (0.5 + 0.5 * (PI * i as f64 / h.len() as f64).cos())).collect();
    re.resize(n, 0.0);
    let mut im = vec![0.0; n];
    crate::dsp::fft(&mut re, &mut im);
    let m: Vec<f64> = (0..(most / rate * n as f64) as usize).map(|k| re[k] * re[k] + im[k] * im[k]).collect();
    let df = rate / n as f64;
    let mut v = vec![];
    for k in 2..m.len() - 1 {
        if m[k] > m[k - 1] && m[k] >= m[k + 1] {
            let (a, b, c) = (m[k - 1].ln(), m[k].ln(), m[k + 1].ln());
            let f = (k as f64 + 0.5 * (a - c) / (a - 2.0 * b + c)) * df;
            let side = |d: isize| { let mut i = k as isize; while i > 0 && (i as usize) < m.len() - 1 && m[i as usize] > 0.5 * m[k] { i += d; } (i - k as isize).unsigned_abs() as f64 * df };
            v.push((f, side(1) + side(-1)));
        }
    }
    v
}

/// Words in letters as sound: from mouth, nose and skin (Pa at 1 m), 48 kHz.
pub fn say(j: &Json, text: &str, set: &Json, each: f64, over: usize, seed: u64) -> Result<[Vec<f32>; 3], String> {
    let mut v = Voice::new(j, over, seed)?;
    v.wish.take(set);
    v.say(text, each)?;
    Ok(v.rest())
}

/// A phrase or song as sound, like `say`.
pub fn phrase(j: &Json, p: &Json, words: &str, set: &Json, over: usize, seed: u64) -> Result<[Vec<f32>; 3], String> {
    let mut v = Voice::new(j, over, seed)?;
    v.wish.take(set);
    v.phrase(p, words)?;
    Ok(v.rest())
}

/// Voices that are speaking now, by number.
static LIVE: Mutex<(u64, BTreeMap<u64, Voice>)> = Mutex::new((0, BTreeMap::new()));

/// Question: {"voice": data, "over"} starts one; {"id", "wish": {..}, "n": samples, "film": k, "say": words, "each": s, "phrase": phrase, "words": .., "hush": 1} goes on with it, with a picture every k samples. Answer: length of
/// a JSON head (u32), the head, then f32: n samples from mouth, nose, skin (Pa at 1 m), then the pictures. {"echo": environment, "far": m}: only the answer of a place to a voice, 48 kHz.
pub fn answer(q: &Json) -> Result<Vec<u8>, String> {
    if let Some(e) = q.at("echo") {
        let x = crate::places::echo(e, q.f_or("far", 1.0))?;
        let mut b = 0u32.to_le_bytes().to_vec();
        for s in x { b.extend(s.to_le_bytes()); }
        return Ok(b);
    }
    let mut all = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let id = if let Some(j) = q.at("voice") {
        let v = Voice::new(j, q.f_or("over", 4.0) as usize, q.f_or("seed", 1.0) as u64)?;
        all.0 += 1;
        let id = all.0;
        all.1.insert(id, v);
        while all.1.len() > 4 { all.1.pop_first(); }
        id
    } else { q.f_or("id", 0.0) as u64 };
    let v = all.1.get_mut(&id).ok_or("this voice has gone")?;
    if let Some(w) = q.at("wish") { v.wish.take(w); }
    if q.at("hush").is_some() { v.hush(); }
    if let Some(t) = q.at("say").and_then(|t| t.str()) { v.say(t, q.f_or("each", 0.0))?; }
    if let Some(s) = q.at("phrase") { v.phrase(s, q.at("words").and_then(|w| w.str()).unwrap_or(""))?; }
    let n = q.f_or("n", 0.0).clamp(0.0, 48e3) as usize;
    v.filming = q.f_or("film", 0.0).clamp(0.0, 4800.0) as u32;
    v.film.clear();
    let x = v.block(n);
    if x[0].iter().any(|s| !s.is_finite()) { all.1.remove(&id); return Err("this voice has broken; choose milder values".into()); }
    let nums = |x: &[f64]| Json::Arr(x.iter().map(|&v| Json::Num(v)).collect());
    let area: Vec<f64> = v.tract.a.iter().map(|a| (a * 1e8).round() / 1e4).collect();
    let head = Json::obj(vec![
        ("id", (id as f64).into()), ("n", (n as f64).into()), ("pitch", v.pitch.into()), ("push", v.press.into()), ("air", (v.air * 1e3).into()), ("flow", (v.flow * 1e6).into()), ("dx", v.tract.dx.into()), ("area", nums(&area)),
        ("picture", (v.picture() as f64).into()), ("slices", (v.folds.slices() as f64).into()), ("folds", v.folds.len.into()), ("nose", v.palate.x.max(0.0).into()), ("gap", (v.gap.x * 1e3).into()), ("length", (v.tract.dx * v.tract.n as f64).into()), ("on", Json::Bool(v.wish.on && !v.gasp && !v.wait)), ("left", v.left().into()), ("saying", v.saying.as_str().into()),
    ]).text();
    let mut b = (head.len() as u32).to_le_bytes().to_vec();
    b.extend(head.as_bytes());
    while b.len() % 4 != 0 { b.push(b' '); }
    for s in x.iter().flatten().chain(&v.film) { b.extend(s.to_le_bytes()); }
    Ok(b)
}
