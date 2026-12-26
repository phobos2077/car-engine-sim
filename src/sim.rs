//! Runs a scenario on an engine and returns the source signals (48 kHz, Pa at 1 m) with telemetry.
use crate::dsp::Decimator;
use crate::engine::{Ctl, Engine};
use crate::json::Json;

pub const RATE: usize = 48_000;

/// Numerical settings: sim rate = 48 kHz * over, cell size in metres.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    pub over: usize,
    pub dx: f64,
}
impl Default for Grid {
    fn default() -> Self {
        Grid { over: 4, dx: 0.011 }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Tele {
    pub t: f64,
    pub rpm: f64,
    pub revs: f64,
    pub throttle: f64,
    pub map: f64,   // bar
    pub torque: f64, // indicated minus friction, smoothed over 50 ms
    pub speed: f64,
    pub misfires: u32,
    pub gear: f64,
}

pub struct Take {
    pub names: Vec<String>,
    pub ch: Vec<Vec<f32>>,
    pub tele: Vec<Tele>, // every 48 samples
    pub cfl: f64,
    pub wall: Vec<f64>,
    pub burnt: f64,
    pub trim: f64,
    pub knocks: u32,
    pub secs: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Track(Vec<(f64, f64)>, bool);
impl Track {
    pub fn read(j: &Json, key: &str, step: bool) -> Option<Track> {
        j.at("tracks").and_then(|t| t.at(key)).map(|v| {
            Track(v.arr().iter().filter_map(|p| Some((p.arr().first()?.num()?, p.arr().get(1)?.num()?))).collect(), step)
        })
    }
    pub fn at(&self, t: f64) -> f64 {
        let v = &self.0;
        if v.is_empty() {
            return 0.0;
        }
        let i = v.partition_point(|p| p.0 <= t);
        if i == 0 {
            return v[0].1;
        }
        if i == v.len() || self.1 {
            return v[i - 1].1;
        }
        let (a, b) = (v[i - 1], v[i]);
        a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0)
    }
}

/// Scenario: `duration`, `start.rpm`, `start.warm` (s run before the recording), tracks throttle, rpm (= dynamometer),
/// gear (index into `gears`, 0 = neutral), starter, spark, fuel, brake.
pub fn run(eng: &Json, sc: &Json, grid: Grid, seed: u64, progress: &dyn Fn(f64)) -> Result<Take, String> {
    let clock = std::time::Instant::now();
    let fs = (RATE * grid.over) as f64;
    let mut e = Engine::new(eng, fs, grid.dx, seed)?;
    let dur = sc.f("duration");
    let start = sc.f_or("start.rpm", eng.f("idle_rpm"));
    let warm = sc.f_or("start.warm", 1.6);
    let thr = Track::read(sc, "throttle", false).unwrap_or_default();
    let rpm = Track::read(sc, "rpm", false);
    let gear = Track::read(sc, "gear", true);
    let starter = Track::read(sc, "starter", true);
    let spark = Track::read(sc, "spark", true);
    let fuel = Track::read(sc, "fuel", true);
    let brake = Track::read(sc, "brake", false).unwrap_or_default();
    let gears = sc.at("gears").map(|_| sc.nums("gears")).unwrap_or_default();
    let ctl = |t: f64| Ctl {
        throttle: thr.at(t),
        spark: spark.as_ref().map_or(true, |k| k.at(t) > 0.5),
        fuel: fuel.as_ref().map_or(true, |k| k.at(t) > 0.5),
        starter: starter.as_ref().map_or(false, |k| k.at(t) > 0.5),
        dyno: rpm.as_ref().map(|k| k.at(t)),
        brake: brake.at(t),
        gear: gear.as_ref().map_or(0.0, |k| { let g = k.at(t) as usize; if g == 0 { 0.0 } else { gears[g - 1] } }),
    };
    e.set_rpm(start);
    if let Some(v) = sc.at("start.speed").and_then(|v| v.num()) {
        e.car.speed = v;
    }
    e.idle_trim = eng.f_or("idle_trim", 1.0);
    let cold = start < 50.0;
    let gov = eng.f_or("idle_governor", 0.05);
    e.governor = gov * 3.0;
    // settle: pipes, manifold pressure, wall temperatures
    if cold {
        e.cool(sc.f_or("start.pipe_temp", 330.0));
    }
    let mut tick = 0u64;
    let c0 = ctl(0.0);
    let nw = if cold { (0.3 * fs) as u64 } else { (warm * fs) as u64 };
    let wall_every = 512u64;
    for _ in 0..nw {
        // a free engine is held at its start speed for the first part of the run-in
        let mut c = c0;
        if !cold && c.dyno.is_none() && tick < nw * 6 / 10 {
            c.dyno = Some(start);
        }
        e.step(&c);
        tick += 1;
        if tick % wall_every == 0 {
            e.warm(wall_every as f64 / fs, 40.0);
        }
    }
    e.revs = 0.0;
    e.governor = gov;
    let trim = e.idle_trim;
    e.max_cfl = 0.0;
    e.exhaust.burnt = 0.0;
    let nc = e.ch.len();
    let n = (dur * RATE as f64) as usize;
    let mut dec = Decimator::new(grid.over, nc);
    let mut ch = vec![Vec::with_capacity(n); nc];
    let mut out = vec![0.0f32; nc];
    let mut tele = Vec::with_capacity(n / 48 + 1);
    let mut tq = 0.0;
    let mut mp = e.map();
    let mis0: u32 = e.cyl.iter().map(|c| c.misfires).sum();
    let ks = 1.0 / (0.05 * fs);
    for i in 0..n * grid.over {
        let t = i as f64 / fs;
        let c = ctl(t);
        e.step(&c);
        tq += ks * (e.torque - tq);
        mp += ks * (e.map() - mp);
        if i as u64 % wall_every == 0 {
            e.warm(wall_every as f64 / fs, 1.0);
        }
        if dec.push(&e.ch, &mut out) {
            if ch[0].len() % 48 == 0 {
                tele.push(Tele { t, rpm: e.rpm(), revs: e.revs, throttle: c.throttle, map: mp * 1e-5, torque: tq, speed: e.car.speed, misfires: e.cyl.iter().map(|c| c.misfires).sum::<u32>() - mis0, gear: c.gear });
                if !e.omega.is_finite() || !e.map().is_finite() || !out[0].is_finite() {
                    return Err(format!("simulation diverged at {t:.3} s"));
                }
            }
            for (a, &b) in ch.iter_mut().zip(&out) {
                a.push(b);
            }
            if ch[0].len() % 4800 == 0 {
                progress(ch[0].len() as f64 / n as f64);
            }
        }
    }
    Ok(Take { names: e.ch_names.clone(), ch, tele, cfl: e.max_cfl, wall: e.exhaust.pipes.iter().map(|p| p.t_wall).collect(), burnt: e.exhaust.burnt, trim, knocks: e.structure.as_ref().map_or(0, |s| s.body.hits), secs: clock.elapsed().as_secs_f64() })
}
