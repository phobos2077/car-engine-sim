//! The start for games, in pieces that can be put together for any length of cranking, per listening place:
//! `*_crank`      solenoid and spin-up, then a loop over whole engine cycles (starter and cranking engine)
//! `*_crank_out`  the key let go without the engine firing
//! `*_catch`      the engine from just before its first firing to the settled idle, without the starter
//! `*_release`    the starter at the same moment: overrun, pinion drawn back, motor running down
//! `catch` and `release` begin at the same instant and are played together. The three starter files of a place share one
//! scale, so that they keep their levels against each other.
use crate::dsp;
use crate::json::Json;
use crate::listen::{mix, stems, stems_at, Listener, Place, FAR};
use crate::loops::{file_level, for_the_ear, spl, SETS};
use crate::sim::{run, Grid, Take, Tele};
use std::path::Path;

/// Engine cycles in the cranking loop.
const CYCLES: f64 = 5.0;
/// s of each run at which the key reaches START
const KEY: f64 = 0.05;

pub struct Table {
    /// per set: (A-weighted dB SPL at the listening place, A-weighted dBFS of the file) of the cranking loop
    pub crank: Vec<(f64, f64)>,
    /// per set: (dB SPL, dBFS) of the settled idle at the end of `*_catch`
    pub catch: Vec<(f64, f64)>,
    /// the same end, A-weighted (dBFS)
    pub catch_a: Vec<f64>,
    pub begin: usize,
    pub end: usize,
    pub rpm: f64,
}

/// (A-weighted level in dB SPL, the same in dBFS of the file written with `g`), rms over all ears, of sound that is played
/// at `rate` samples a second (a loop over the crank angle is not played at the rate of its file).
pub fn a_weighted(x: &[Vec<f32>], g: f32, rate: f64) -> (f64, f64) {
    // +2 dB: the weighting is 0 dB at 1 kHz
    weighted(x, g, rate, |f2| {
        let a = 12194f64.powi(2) * f2 * f2 / ((f2 + 20.6f64.powi(2)) * ((f2 + 107.7f64.powi(2)) * (f2 + 737.9f64.powi(2))).sqrt() * (f2 + 12194f64.powi(2)));
        a * a * 10f64.powf(0.2)
    })
}
/// The same as broadcasting measures loudness (K, ITU-R BS.1770): less strict with bass.
pub fn k_weighted(x: &[Vec<f32>], g: f32, rate: f64) -> (f64, f64) {
    weighted(x, g, rate, |f2| {
        let (h, s) = (f2 / (f2 + 38.1f64.powi(2)), f2 / 1500f64.powi(2));
        h * h * 10f64.powf(0.4 * s * s / (1.0 + s * s))
    })
}
/// `w`: weight of the power, from the square of the frequency.
fn weighted(x: &[Vec<f32>], g: f32, rate: f64, w: impl Fn(f64) -> f64) -> (f64, f64) {
    let mut sum = 0.0;
    for c in x {
        let n = c.len().next_power_of_two();
        let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
        re.iter_mut().zip(c).for_each(|(a, &b)| *a = b as f64);
        dsp::fft(&mut re, &mut im);
        let e: f64 = (0..n).map(|k| {
            let f2 = (k.min(n - k) as f64 * rate / n as f64).powi(2);
            (re[k] * re[k] + im[k] * im[k]) * w(f2)
        }).sum();
        sum += e / n as f64 / c.len() as f64;
    }
    let r = (sum / x.len() as f64).sqrt().max(1e-9);
    (20.0 * (r / 2e-5).log10(), 20.0 * (r * g as f64).log10())
}

fn scenario(duration: f64, tracks: &str) -> Result<Json, String> {
    Json::parse(&format!(r#"{{"duration":{duration},"start":{{"rpm":0}},"tracks":{tracks}}}"#))
}

/// The run with some channels only.
fn only(t: &Take, keep: impl Fn(&str) -> bool) -> Take {
    let ch = t.names.iter().zip(&t.ch).map(|(n, x)| if keep(n) { x.clone() } else { vec![0.0; x.len()] }).collect();
    Take { names: t.names.clone(), ch, tele: t.tele.clone(), cfl: t.cfl, wall: t.wall.clone(), burnt: t.burnt, trim: t.trim, knocks: t.knocks, secs: t.secs }
}

/// What the three sets hear, without what lies below hearing (the body heaving with every compression).
fn hear(t: &Take, e: &Json) -> Vec<Vec<Vec<f32>>> {
    let here = Listener::read(e, e);
    let l = [Listener::driver(), Listener { place: Place::Street, ..here }, Listener { place: Place::Street, pos: FAR, ..here }];
    l.iter().enumerate().map(|(i, &l)| {
        let mut x = if i == 0 { mix(&stems(t, e, l)).to_vec() } else { vec![mix(&stems_at(t, e, l, [l.pos, l.pos]))[0].clone()] };
        for c in &mut x {
            high_pass(c, 26.0);
            high_pass(c, 26.0);
        }
        x
    }).collect()
}

/// Second order, Butterworth.
fn high_pass(x: &mut [f32], f: f64) {
    let w = std::f64::consts::TAU * f / 48e3;
    let (c, al) = (w.cos(), w.sin() * std::f64::consts::FRAC_1_SQRT_2);
    let (b0, a0) = ((1.0 + c) / 2.0, 1.0 + al);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0, 0.0, 0.0);
    for v in x {
        let i = *v as f64;
        let y = (b0 * (i - 2.0 * x1 + x2) + 2.0 * c * y1 - (1.0 - al) * y2) / a0;
        (x2, x1, y2, y1) = (x1, i, y1, y);
        *v = y as f32;
    }
}

/// From `from` for `secs`, faded in over `fade_in` and out over `fade_out` seconds.
fn piece(x: &[Vec<f32>], from: f64, secs: f64, fade_in: f64, fade_out: f64) -> Vec<Vec<f32>> {
    let (a, n) = ((from * 48e3).round() as usize, (secs * 48e3).round() as usize);
    x.iter().map(|c| {
        let mut p = c[a..(a + n).min(c.len())].to_vec();
        let len = p.len();
        let (i, o) = ((fade_in * 48e3) as usize, (fade_out * 48e3) as usize);
        for k in 0..i.min(len) { p[k] *= k as f32 / i as f32; }
        for k in 0..o.min(len) { p[len - 1 - k] *= k as f32 / o as f32; }
        p
    }).collect()
}

fn time_of(t: &[Tele], revs: f64) -> f64 {
    let i = t.partition_point(|x| x.revs < revs).clamp(1, t.len() - 1);
    let (a, b) = (&t[i - 1], &t[i]);
    a.t + (b.t - a.t) * (revs - a.revs) / (b.revs - a.revs)
}

fn peak(x: &[&Vec<Vec<f32>>]) -> f32 {
    x.iter().flat_map(|p| p.iter()).map(|c| dsp::peak(c)).fold(1e-9, f32::max)
}

fn write_wav(out: &Path, name: &str, x: &[Vec<f32>], g: f32) -> Result<(), String> {
    let c: Vec<&[f32]> = x.iter().map(|c| &c[..]).collect();
    dsp::write_wav(&out.join(format!("{name}.wav")), &c, 48_000, g).map_err(|e| e.to_string())
}

pub fn write(eng: &Json, out: &Path) -> Result<Table, String> {
    const OFF: f64 = 1.7; // key let go
    // the engine may fire from here on: by then the mixture has reached the cylinders (fuel from 0.35 s)
    const SPARK: f64 = 2.0;
    let none = r#""spark":[[0,0]],"fuel":[[0,0]],"throttle":[[0,0.03]]"#;
    // key let go `let_go` s after the spark
    let catching = |let_go: f64| scenario(SPARK + 4.6, &format!(r#"{{"starter":[[0,0],[{KEY},1],[{0},0]],"fuel":[[0,0],[0.35,1]],"spark":[[0,0],[{SPARK},1]],"throttle":[[0,0.03],[{1},0.04],[{2},0.03],[{3},0]]}}"#, SPARK + let_go, SPARK + 0.3, SPARK + 1.1, SPARK + 1.5));
    // first run: when does it fire by itself with the starter turning?
    let t = run(eng, &catching(2.0)?, Grid::default(), 1, &|_| {})?;
    let outrun = t.tele.iter().find(|x| x.t > SPARK && x.rpm > 330.0).ok_or("the engine does not catch")?.t;
    let scenes = [
        scenario(5.2, &format!(r#"{{"starter":[[0,0],[{KEY},1]],{none}}}"#))?,
        scenario(3.2, &format!(r#"{{"starter":[[0,0],[{KEY},1],[{OFF},0]],{none}}}"#))?,
        // the driver lets go of the key a moment after it has caught
        catching(outrun - SPARK + 0.25)?,
    ];
    let takes: Vec<Take> = std::thread::scope(|s| {
        let jobs: Vec<_> = scenes.iter().map(|sc| s.spawn(move || run(eng, sc, Grid::default(), 1, &|_| {}))).collect();
        jobs.into_iter().map(|j| j.join().expect("run")).collect::<Result<_, _>>()
    })?;
    let [cranking, given_up, caught] = &takes[..] else { return Err("three runs".into()) };

    // the loop: whole engine cycles once the speed has settled
    let t = &cranking.tele;
    let settled = t.partition_point(|x| x.t < 1.15);
    let r0 = (t[settled].revs / 2.0).ceil() * 2.0;
    let (a, b) = (time_of(t, r0), time_of(t, r0 + 2.0 * CYCLES));
    let rpm = 2.0 * CYCLES / (b - a) * 60.0;
    // the loudest the engine turns under the starter, and when it outruns it
    let fastest = t[settled..].iter().map(|x| x.rpm).fold(0.0, f64::max);
    let fired = caught.tele.iter().find(|x| x.t > SPARK && x.rpm > fastest + 40.0).ok_or("the engine does not catch")?.t;
    let from = (fired - 0.05).max(SPARK);
    println!("starter: {rpm:.0} rpm on average, the loop {:.2} s after {:.2} s of spin-up, engine fires about {:.2} s after the spark", b - a, a - KEY, fired - SPARK);

    let start = KEY - 0.002;
    let (i0, n) = (((a - start) * 48e3).round() as usize, ((b - a) * 48e3).round() as usize);
    let fade = 6000;
    let crank: Vec<Vec<Vec<f32>>> = hear(cranking, eng).iter().map(|set| set.iter().map(|c| {
        let c = &c[(start * 48e3).round() as usize..];
        let mut y = c[..i0 + n].to_vec();
        // the end of the loop runs into what came before its start
        for k in 0..fade {
            let w = (k as f32 + 0.5) / fade as f32;
            y[i0 + n - fade + k] = y[i0 + n - fade + k] * (1.0 - w).powf(0.7) + c[i0 - fade + k] * w.powf(0.7);
        }
        for k in 0..96 { y[k] *= k as f32 / 96.0; }
        y
    }).collect()).collect();
    let given: Vec<Vec<Vec<f32>>> = hear(given_up, eng).iter().map(|x| piece(x, OFF - 0.004, 1.15, 0.004, 0.3)).collect();
    let release: Vec<Vec<Vec<f32>>> = hear(&only(caught, |n| n.starts_with("starter")), eng).iter().map(|x| piece(x, from, 1.3, 0.004, 0.3)).collect();
    let truth = hear(&only(caught, |n| !n.starts_with("starter")), eng);
    let true_level: Vec<f64> = truth.iter().map(|x| spl(&piece(&piece(x, from, 3.8, 0.004, 0.4), 2.3, 1.0, 0.0, 0.0))).collect();
    let catch: Vec<Vec<Vec<f32>>> = truth.into_iter().enumerate().map(|(k, x)| piece(&for_the_ear(eng, k, x), from, 3.8, 0.004, 0.4)).collect();

    let mut table = Table { crank: vec![], catch: vec![], catch_a: vec![], begin: i0, end: i0 + n, rpm };
    for (i, set) in SETS.iter().enumerate() {
        let g = 0.89 / peak(&[&crank[i], &given[i], &release[i]]);
        write_wav(out, &format!("{set}_crank"), &crank[i], g)?;
        write_wav(out, &format!("{set}_crank_out"), &given[i], g)?;
        write_wav(out, &format!("{set}_release"), &release[i], g)?;
        let lp: Vec<Vec<f32>> = crank[i].iter().map(|c| c[i0..].to_vec()).collect();
        table.crank.push(a_weighted(&lp, g, 48e3));

        let g = 0.89 / peak(&[&catch[i]]);
        write_wav(out, &format!("{set}_catch"), &catch[i], g)?;
        let tail = piece(&catch[i], 2.3, 1.0, 0.0, 0.0);
        let r = (tail.iter().map(|c| dsp::rms(c).powi(2)).sum::<f64>() / tail.len() as f64).sqrt().max(1e-9);
        table.catch_a.push(a_weighted(&tail, g, 48e3).1);
        table.catch.push((true_level[i], file_level(eng, i, &tail, g, 48e3, 20.0 * (r * g as f64).log10())));
    }
    Ok(table)
}
