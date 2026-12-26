//! The running engine for the 3D page: calculated as fast as it is played, controlled while it runs, sent as one endless
//! binary answer. Two parts, `Motor` (gas, cylinders, crank) and `Metal` (metal parts, output filter, packing): two threads
//! in the program, one after the other in the browser version.
use crate::body::Body;
use crate::dsp::Decimator;
use crate::engine::{Ctl, Engine, Structure, CYL, SCALARS};
use crate::json::Json;
use crate::listen::{ears, group_of, place_of, responses, stem_of, Listener};
use crate::sim::RATE;

/// Fine: twice the cell and time step of the renders, a quarter of the work, torque and speeds within 1 %.
/// Light: a third of that again, for the browser and slow computers; 3 to 5 dB less treble above 1.5 kHz.
/// The page asks for one by `grid` in the engine data: {"over": .., "dx": ..}.
pub const FINE: (usize, f64) = (2, 0.022);
pub const LIGHT: (usize, f64) = (1, 0.035);
const USUAL: (usize, f64) = if cfg!(target_arch = "wasm32") { LIGHT } else { FINE };
fn grid(eng: &Json) -> (usize, f64) {
    ((eng.f_or("grid.over", USUAL.0 as f64) as usize).clamp(1, 4), eng.f_or("grid.dx", USUAL.1).clamp(0.008, 0.06))
}
/// overall ratios of gears 1.. (as in scenarios/pull.json)
pub const GEARS: [f64; 4] = [9.73, 6.76, 4.76, 3.5];
/// values the metal thread and the clock add after SCALARS
const EXTRA: [&str; 4] = ["throttle", "spark_on", "cost", "torque_mean"];

/// What the page asks for.
#[derive(Clone, Debug)]
pub struct Wish {
    pub throttle: f64,
    pub ignition: bool,
    pub gear: usize,
    pub brake: f64,
    pub dyno: Option<f64>,
    /// playing speed against life, 0 = standing still
    pub speed: f64,
    /// what the page has played, in samples
    pub played: f64,
}
impl Default for Wish {
    fn default() -> Self {
        Wish { throttle: 0.0, ignition: false, gear: 0, brake: 0.0, dyno: None, speed: 1.0, played: 0.0 }
    }
}

impl Wish {
    /// Takes over what the page sends: any of the fields.
    pub fn take(&mut self, j: &Json) {
        let num = |k: &str, lo: f64, hi: f64| j.at(k).and_then(|v| v.num()).filter(|v| v.is_finite()).map(|v| v.clamp(lo, hi));
        if let Some(v) = num("throttle", 0.0, 1.0) { self.throttle = v; }
        if let Some(v) = num("ignition", 0.0, 1.0) { self.ignition = v > 0.5; }
        if let Some(v) = num("gear", 0.0, GEARS.len() as f64) { self.gear = v as usize; }
        if let Some(v) = num("brake", 0.0, 1.0) { self.brake = v; }
        if let Some(v) = num("dyno", 0.0, 9000.0) { self.dyno = (v > 0.0).then_some(v); }
        if let Some(v) = num("speed", 0.0, 1.0) { self.speed = v; }
        if let Some(v) = num("played", 0.0, 1e15) { self.played = v; }
    }
}

/// Groups of channels as the page receives them.
pub fn groups(names: &[String]) -> Vec<String> {
    let mut g: Vec<String> = vec![];
    for n in names {
        let k = group_of(n);
        if !g.iter().any(|x| x == k) {
            g.push(k.into());
        }
    }
    g
}
fn channel_names(eng: &Json) -> Result<Vec<String>, String> {
    Ok(Engine::new(eng, RATE as f64, 0.2, 1)?.ch_names)
}
/// Impulse responses for the page: group count, length, then left and right of every group.
pub fn responses_for(eng: &Json, l: Listener) -> Result<Vec<u8>, String> {
    let g = groups(&channel_names(eng)?);
    let h = responses(eng, &g, &l, ears(&l));
    let n = h.iter().flatten().map(|x| x.len()).max().unwrap_or(0);
    let mut out = vec![];
    out.extend((g.len() as u32).to_le_bytes());
    out.extend((n as u32).to_le_bytes());
    for x in h.iter().flatten() {
        for i in 0..n {
            out.extend(x.get(i).copied().unwrap_or(0.0).to_le_bytes());
        }
    }
    Ok(out)
}

/// What the motor hands over: every step's forces and channels, and pictures of the state in between.
pub enum Part {
    Engine { meta: String, over: usize, metal: Structure, names: Vec<String>, first: usize },
    Block { start: u64, steps: usize, forces: Vec<f64>, ch: Vec<f64>, frames: Vec<(usize, Vec<f32>)> },
    Failed(String),
}

fn meta(eng: &Json, e: &Engine, at: u64) -> String {
    let names = |v: &[&str]| Json::Arr(v.iter().map(|&x| x.into()).collect());
    let nums = |v: Vec<f64>| Json::Arr(v.into_iter().map(Json::Num).collect());
    let g = groups(&e.ch_names);
    let mut sc = SCALARS.to_vec();
    sc.extend(EXTRA);
    sc.extend(Body::VIEW);
    Json::obj(vec![
        ("at", (at as f64).into()), ("rate", (RATE as f64).into()), ("over", (grid(eng).0 as f64).into()), ("dx", grid(eng).1.into()),
        ("scalars", names(&sc)), ("cyl", names(&CYL)), ("nodes", Json::Arr(e.node_names().iter().map(|x| x.as_str().into()).collect())),
        ("offsets", nums(e.cyl.iter().map(|c| c.off).collect())),
        ("cells", nums(e.intake.pipes.iter().chain(&e.exhaust.pipes).map(|p| p.n as f64).collect())),
        ("intake_pipes", (e.intake.pipes.len() as f64).into()),
        ("groups", Json::Arr(g.iter().map(|n| Json::obj(vec![("name", n.as_str().into()), ("stem", if n == "mech" { "mech" } else { stem_of(n) }.into()), ("pos", nums(place_of(eng, n).to_vec()))])).collect())),
        ("gears", nums(GEARS.to_vec())), ("displacement", e.vd.into()), ("engine", eng.clone()),
    ]).text()
}

/// Sizes that cannot be built, said in words.
fn check(eng: &Json) -> Result<(), String> {
    let inside = |name: &str, v: f64, lo: f64, hi: f64| if (lo..=hi).contains(&v) { Ok(()) } else { Err(format!("{name} must lie between {lo} and {hi} (is {v}, in the units of the file)")) };
    for (k, lo, hi) in [
        ("cylinders", 1.0, 16.0), ("bore", 0.02, 0.3), ("stroke", 0.02, 0.3), ("rod", 0.04, 0.6), ("compression", 2.0, 25.0), ("inertia", 0.01, 20.0), ("afr", 5.0, 30.0), ("idle_rpm", 200.0, 3000.0),
        ("limiter_rpm", 1000.0, 12000.0), ("valve.in_d", 0.005, 0.2), ("valve.in_port", 0.005, 0.2), ("valve.ex_d", 0.005, 0.2), ("valve.ex_port", 0.005, 0.2), ("cam.in_lift", 0.0, 0.03), ("cam.ex_lift", 0.0, 0.03),
        ("spark.burn_deg", 5.0, 200.0), ("intake.mouth_len", 0.03, 3.0), ("intake.mouth_d", 0.01, 0.4), ("intake.throat_d", 0.01, 0.4), ("intake.runner_d", 0.01, 0.2), ("intake.upper_volume", 5e-5, 0.1), ("intake.plenum_volume", 5e-5, 0.1),
    ] {
        inside(k, eng.f(k), lo, hi)?;
    }
    if eng.f("rod") < 0.6 * eng.f("stroke") {
        return Err("the connecting rod is too short for the stroke".into());
    }
    if let Some(Json::Obj(b)) = eng.at("intake.blower") {
        for (k, v) in b { inside(&format!("blower {k}"), v.num().unwrap_or(f64::NAN), 1e-9, 1000.0)?; }
        inside("blower ratio", eng.f("intake.blower.ratio"), 0.05, 5.0)?;
        inside("blower pockets", eng.f("intake.blower.pockets"), 2.0, 12.0)?;
    }
    for v in eng.nums("intake.runner_len") { inside("runner length", v, 0.03, 3.0)?; }
    if let Some(Json::Obj(n)) = eng.at("exhaust.nodes") {
        for (k, v) in n { inside(&format!("joint {k}"), v.num().unwrap_or(f64::NAN), 2e-5, 0.1)?; }
    }
    let mut all = 0.0;
    for p in eng.at("exhaust.pipes").map(|p| p.arr()).unwrap_or(&[]) {
        inside("pipe length", p.f("len"), 0.05, 12.0)?;
        all += p.f("len");
        let d = p.at("d").ok_or("pipe without width")?;
        let widths: Vec<f64> = match d { Json::Num(x) => vec![*x], _ => d.arr().iter().map(|q| q.num().or_else(|| q.arr().get(1)?.num()).unwrap_or(f64::NAN)).collect() };
        for w in widths { inside("pipe width", w, 0.01, 0.4)?; }
    }
    inside("all exhaust pipes together", all, 0.05, 30.0)
}

/// Builds the engine and lets it settle at the speed the last one had.
fn build(eng: &Json, old: Option<&Engine>, pedal: f64) -> Result<Engine, String> {
    check(eng)?;
    let (over, dx) = grid(eng);
    let fs = (RATE * over) as f64;
    let mut e = Engine::new(eng, fs, dx, 1)?;
    e.idle_trim = eng.f_or("idle_trim", 1.0);
    e.governor = eng.f_or("idle_governor", 0.05);
    match old.filter(|o| o.rpm() > 300.0) {
        None => e.cool(330.0),
        Some(o) => {
            let rpm = o.rpm().max(eng.f("idle_rpm"));
            let gov = e.governor;
            e.governor = 3.0 * gov;
            e.set_rpm(rpm);
            e.car.speed = o.car.speed;
            // held for the first part, then on its own
            let n = (0.7 * fs) as usize;
            for i in 0..n {
                e.step(&Ctl { throttle: pedal, dyno: (i < n * 6 / 10).then_some(rpm), ..Default::default() });
                if i % 256 == 255 { e.warm(256.0 / fs, 20.0); }
            }
            e.governor = gov;
            if !e.map().is_finite() || !e.omega.is_finite() {
                return Err("with these numbers the calculation does not hold together".into());
            }
        }
    }
    Ok(e)
}

/// Gas, cylinders, crank, and the driver's hand and foot.
#[derive(Default)]
pub struct Motor {
    e: Option<Engine>,
    /// the engine that runs, as data
    pub eng: Option<Json>,
    over: usize,
    /// samples made so far, and where the next picture is due
    n: u64,
    next_frame: u64,
    /// s since the key was turned, s since the engine caught
    key: f64,
    caught: f64,
    was_on: bool,
    pedal: f64,
    torque: f64,
    tick: u64,
    /// computing time against life, measured by the caller
    pub cost: f64,
}
impl Motor {
    /// Puts another engine in place of the running one, or says why not.
    pub fn change(&mut self, eng: Json) -> Part {
        let mut x = match build(&eng, self.e.as_ref(), self.pedal) {
            Ok(x) => x,
            Err(m) => return Part::Failed(m),
        };
        self.over = grid(&eng).0;
        let part = Part::Engine { meta: meta(&eng, &x, self.n), over: self.over, metal: x.structure.take().unwrap(), names: x.ch_names.clone(), first: x.first_metal() };
        self.eng = Some(eng);
        self.e = Some(x);
        // should it stall now, the starter helps again
        if self.was_on { (self.key, self.caught) = (0.3, 0.01); }
        part
    }

    /// The next short piece, if it is due. `quiet`: s since the page last said what it has played.
    pub fn block(&mut self, w: &Wish, quiet: f64) -> Option<Part> {
        let over = self.over;
        let fs = (RATE * over) as f64;
        // a little ahead of what is played, so that the throttle answers quickly
        let ahead = self.n as f64 - (w.played + quiet.min(0.3) * w.speed * RATE as f64);
        if w.speed <= 0.0 || ahead >= 0.14 * w.speed * RATE as f64 + 24.0 {
            return None;
        }
        let e = self.e.as_mut()?;
        let size = (480.0 * w.speed).round().clamp(4.0, 480.0) as usize;
        let secs = size as f64 / RATE as f64;
        if w.ignition != self.was_on {
            (self.was_on, self.key, self.caught) = (w.ignition, 0.0, 0.0);
        }
        if w.ignition { self.key += secs; }
        if e.rpm() > 500.0 { self.caught += secs; } else if self.caught < 0.3 { self.caught = 0.0; }
        let starting = w.ignition && self.key < 6.0 && self.caught < 1.2;
        // a touch of throttle helps the cold engine
        let foot = if starting { w.throttle.max(0.035) } else { w.throttle };
        let mut c = Ctl {
            throttle: 0.0,
            spark: w.ignition,
            fuel: w.ignition && self.key > 0.2,
            // turns until the engine runs by itself
            starter: w.ignition && self.key < 6.0 && self.caught == 0.0,
            dyno: w.dyno,
            brake: 0.0,
            gear: if w.gear == 0 { 0.0 } else { GEARS[w.gear - 1] },
        };
        e.car.speed = (e.car.speed - 8.0 * w.brake * secs).max(0.0);
        let steps = size * over;
        let (mut forces, mut ch, mut frames) = (Vec::with_capacity(steps * e.forces.len()), Vec::with_capacity(steps * e.ch.len()), vec![]);
        for i in 0..steps {
            // a throttle plate has weight and a cable: opened within one step it would bang like a shot
            self.pedal += (foot - self.pedal) / (0.03 * fs);
            c.throttle = self.pedal;
            e.step_forces(&c, &mut forces);
            ch.extend_from_slice(&e.ch);
            self.torque += (e.torque - self.torque) / (0.05 * fs);
            self.tick += 1;
            if self.tick % 256 == 0 {
                // the pipes reach driving temperature in a few seconds instead of a minute
                e.warm(256.0 / fs, if e.rpm() > 500.0 { 8.0 } else { 1.0 });
            }
            let at = self.n + (i / over) as u64;
            if i % over == 0 && at >= self.next_frame {
                let mut f = Vec::with_capacity(4096);
                e.snapshot(&mut f);
                let tail = f.split_off(SCALARS.len());
                f.extend([c.throttle, f64::from(w.ignition), self.cost, self.torque].map(|x| x as f32));
                f.extend([0.0; Body::VIEW.len()]);
                f.extend(tail);
                frames.push((i, f));
                self.next_frame = at + ((RATE as f64 / 60.0 * w.speed).round() as u64).max(1);
            }
        }
        if !e.omega.is_finite() || !e.map().is_finite() || !e.ch.iter().sum::<f64>().is_finite() {
            // the next call puts the same engine together again, standing
            self.e = None;
            self.torque = 0.0;
            return Some(Part::Failed("the calculation blew up; the engine is put together again".into()));
        }
        let start = self.n;
        self.n += size as u64;
        Some(Part::Block { start, steps, forces, ch, frames })
    }
    /// No engine in place although there is data for one.
    pub fn broken(&self) -> bool {
        self.e.is_none() && self.eng.is_some()
    }
}

/// One message: kind (0 engine data as JSON, 1 picture, 2 sound, 3 error text), length, content.
fn message(out: &mut Vec<u8>, kind: u32, fill: impl FnOnce(&mut Vec<u8>)) {
    out.extend(kind.to_le_bytes());
    let at = out.len();
    out.extend([0; 4]);
    fill(out);
    let n = (out.len() - at - 4) as u32;
    out[at..at + 4].copy_from_slice(&n.to_le_bytes());
}

struct Now {
    metal: Structure,
    first: usize,
    to: Vec<usize>,
    groups: usize,
    over: usize,
    dec: Decimator,
    chans: usize,
}
/// Metal parts, output filter and messages.
#[derive(Default)]
pub struct Metal(Option<Now>);
impl Metal {
    /// Turns what the motor made into messages for the page.
    pub fn pack(&mut self, part: Part) -> Vec<u8> {
        let mut out = vec![];
        match part {
            Part::Failed(m) => message(&mut out, 3, |o| o.extend(m.as_bytes())),
            Part::Engine { meta, over, metal, names, first } => {
                message(&mut out, 0, |o| o.extend(meta.as_bytes()));
                let g = groups(&names);
                let to = names.iter().map(|n| g.iter().position(|x| x == group_of(n)).unwrap()).collect();
                self.0 = Some(Now { metal, first, to, over, dec: Decimator::new(over, g.len()), groups: g.len(), chans: names.len() });
            }
            Part::Block { start, steps, forces, mut ch, mut frames } => {
                let Some(q) = &mut self.0 else { return out };
                let nf = forces.len() / steps;
                let mut sound = vec![vec![]; q.groups];
                let (mut x, mut y) = (vec![0.0f64; q.groups], vec![0.0f32; q.groups]);
                let mut fr = frames.iter_mut().peekable();
                for i in 0..steps {
                    let c = &mut ch[i * q.chans..(i + 1) * q.chans];
                    q.metal.step(&forces[i * nf..(i + 1) * nf], &mut c[q.first..]);
                    x.fill(0.0);
                    c.iter().zip(&q.to).for_each(|(v, &g)| x[g] += v);
                    if q.dec.push(&x, &mut y) {
                        sound.iter_mut().zip(&y).for_each(|(s, &v)| s.push(v));
                    }
                    if let Some((_, f)) = fr.next_if(|f| f.0 == i) {
                        let a = SCALARS.len() + EXTRA.len();
                        f[a..a + 5].iter_mut().zip(q.metal.body.view()).for_each(|(o, v)| *o = v as f32);
                    }
                }
                for (i, f) in &frames {
                    message(&mut out, 1, |o| {
                        o.extend(((start + (i / q.over) as u64) as f64).to_le_bytes());
                        f.iter().for_each(|v| o.extend(v.to_le_bytes()));
                    });
                }
                message(&mut out, 2, |o| {
                    o.extend((start as f64).to_le_bytes());
                    sound.iter().flatten().for_each(|v| o.extend(v.to_le_bytes()));
                });
            }
        }
        out
    }
}
