//! Material for the game: seamless loops over engine speed and load heard from three places, start-up, stop, level table.
use crate::dsp;
use crate::ear;
use crate::shots;
use crate::starter_set;
use crate::json::Json;
use crate::listen::{mix, stem_of, stems, stems_at, Listener, Place, FAR};
use crate::sim::{run, Grid, Take, Tele};
use std::path::Path;

pub const RPMS: [f64; 12] = [850.0, 1100.0, 1400.0, 1750.0, 2200.0, 2700.0, 3300.0, 4000.0, 4700.0, 5400.0, 6100.0, 6800.0];
/// The engine's own list (`loops.speeds`), else all of `RPMS`. Neighbours up to 1.65 apart still blend well.
pub fn speeds(e: &Json) -> Vec<f64> {
    if e.at("loops.speeds").is_some() { e.nums("loops.speeds") } else { RPMS.to_vec() }
}
/// name, throttle
pub const LOADS: [(&str, f64); 2] = [("off", 0.0), ("full", 1.0)];
/// Samples per engine cycle in every loop: all loops then run in step at one common playback rate.
pub const PER_CYCLE: usize = 3072;
/// Where the game listens: at the driver's seat (two ears), beside the car, 15 m down the street (one ear each; the game
/// gives them their direction).
pub const SETS: [&str; 3] = ["inside", "near", "far"];
/// With `loops.mics` two dry microphones instead: over the open engine bay without the exhaust, and at the tail pipes. The game
/// puts them where they are on the car and works out what bodywork, ground and cabin do to them.
pub const MICS: [&str; 2] = ["bay", "exhaust"];

pub fn sets(e: &Json) -> &'static [&'static str] {
    if e.at("loops.mics").is_some() { &MICS } else { &SETS }
}

/// Time (s) at which the crank has turned `revs`.
fn time_at(t: &[Tele], revs: f64) -> f64 {
    let i = t.partition_point(|x| x.revs < revs).clamp(1, t.len() - 1);
    let (a, b) = (&t[i - 1], &t[i]);
    a.t + (b.t - a.t) * (revs - a.revs) / (b.revs - a.revs)
}

/// Whole engine cycles of a steady run, sampled evenly over the crank angle (starting at angle 0 of the cycle); the end
/// fades into what came before the start, at the same crank angle.
pub fn cut_loop(x: &[f32], t: &[Tele], cycles: usize) -> Vec<f32> {
    let fade = ((0.25 * t[0].rpm / 120.0).ceil() as usize).max(1);
    let r0 = (t[0].revs / 2.0).ceil() * 2.0;
    let step = 120.0 / t[0].rpm * 48e3 / PER_CYCLE as f64; // samples of x per sample of the loop
    let fc = 0.95f64.min(0.95 / step);
    let half = (12.0 / fc).ceil();
    let at = |k: usize| -> f64 {
        let p = time_at(t, r0 + 2.0 * k as f64 / PER_CYCLE as f64) * 48e3;
        let (i0, i1) = ((p - half).ceil().max(0.0) as usize, ((p + half) as usize).min(x.len() - 1));
        (i0..=i1).map(|i| {
            let d = i as f64 - p;
            let s = if d.abs() < 1e-9 { fc } else { (std::f64::consts::PI * fc * d).sin() / (std::f64::consts::PI * d) };
            x[i] as f64 * s * (0.5 + 0.5 * (std::f64::consts::PI * d / half).cos())
        }).sum()
    };
    let (n, f) = (cycles * PER_CYCLE, fade * PER_CYCLE);
    (0..n).map(|i| {
        let y = at(f + i);
        if i < n - f { return y as f32; }
        let w = ((i + f - n) as f64 + 0.5) / f as f64;
        // between equal gain (engine orders add in phase) and equal power (noise does not)
        (y * (1.0 - w).powf(0.7) + at(i + f - n) * w.powf(0.7)) as f32
    }).collect()
}

/// Number of engine cycles for a loop of at least `secs` in which the blower also makes (nearly) whole pulses, so that its
/// tone keeps its phase where the loop closes.
pub fn cycles_for(secs: f64, rpm: f64, pulses_per_cycle: f64) -> f64 {
    let n0 = (secs * rpm / 120.0).ceil().max(4.0);
    let off = |n: f64| { let x = n * pulses_per_cycle; (x - x.round()).abs() };
    (0..14).map(|i| n0 + i as f64).find(|&n| off(n) < 0.045).unwrap_or(n0)
}

/// Where the three sets listen.
pub fn listeners(e: &Json) -> [Listener; 3] {
    let here = Listener::read(e, e);
    let place = if e.f_or("loops.blur", 0.0) > 0.0 { Place::Blur } else { Place::Street };
    [Listener::driver(), Listener { place, ..here }, Listener { place, pos: FAR, ..here }]
}

/// Through a recorder that is full at `loops.record` dB (one level per set), as on the page: without what lies below
/// hearing, louder is cut off. Still in Pa. Engines without that entry stay as they are.
pub fn recorder(e: &Json, set: usize, x: Vec<Vec<f32>>) -> Vec<Vec<f32>> {
    if e.at("loops.press").is_some() {
        // nothing is cut off; `tame` rounds off the peaks later
        return x.into_iter().map(|mut c| { starter_set::high_pass(&mut c, 22.0); c }).collect();
    }
    let level = e.at(&format!("loops.mics.{}.record", MICS[set.min(1)])).and_then(|l| l.num()).or_else(|| e.at("loops.record")?.arr().get(set)?.num());
    let Some(level) = level else { return x };
    let full = (2e-5 * 10f64.powf(level / 20.0)) as f32;
    x.into_iter().map(|mut c| {
        starter_set::high_pass(&mut c, 22.0);
        shots::recorded(c.into_iter(), level).into_iter().map(|v| v * full).collect()
    }).collect()
}

/// Compression in two parts (`loops.press`), for a range that loudspeakers cannot play:
/// - levels: how loud a sound of `level` dB is played: above `above` dB only 1/`ratio` of the rest counts. That needs no change of
///   the waveform, so the files are left alone and the table hands the two numbers to the game;
/// - peaks: `tame`.
pub fn pressed(e: &Json, level: f64) -> f64 {
    let above = e.f_or("loops.press.above", 1e3);
    if level <= above { level } else { above + (level - above) / e.f_or("loops.press.ratio", 1.0) }
}

/// The peaks: a limiter that sees them coming (`look`, s), so the volume dips smoothly around each instead of its top being cut
/// off. The ceiling is the same for all sounds as the game plays them: `crest` dB above the level (loudest fifth of a second) of
/// the loudest one, `top` dB. A quiet idle keeps all its peaks. `closed`: a loop, its end is its start.
pub fn tame(e: &Json, x: &[Vec<f32>], rate: f64, closed: bool) -> Vec<Vec<f32>> {
    if e.at("loops.press").is_none() { return x.to_vec(); }
    let half = (0.5 * e.f_or("loops.press.look", 0.006) * rate).round().max(1.0) as usize;
    let part = (0.2 * rate) as usize;
    let loudest = |c: &[f32]| c.chunks(part.min(c.len())).filter(|p| p.len() * 2 >= part.min(c.len())).map(dsp::rms).fold(1e-9, f64::max);
    x.iter().map(|c| {
        let n = c.len() as isize;
        let at = |v: &[f64], i: isize| if closed { v[i.rem_euclid(n) as usize] } else { v[i.clamp(0, n - 1) as usize] };
        let shape: Vec<f64> = (0..=2 * half).map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * (i as f64 + 1.0) / (2 * half + 2) as f64).cos()).collect();
        let sum: f64 = shape.iter().sum();
        let level = 20.0 * (loudest(c) / 2e-5).log10();
        let crest = e.f_or("loops.press.crest", 8.0) + pressed(e, e.f_or("loops.press.top", level)) - pressed(e, level);
        let over = 10f64.powf(crest.max(3.0) / 20.0);
        let mut y = c.clone();
        for _ in 0..6 {
            // the volume sinks with the peaks, so the limit follows it down
            let top = over * loudest(&y);
            if dsp::peak(&y) as f64 <= 1.01 * top { break; }
            let need: Vec<f64> = c.iter().map(|&v| (top / (v.abs() as f64).max(1e-12)).min(1.0)).collect();
            let h = half as isize;
            let least: Vec<f64> = (0..n).map(|i| (i - h..=i + h).map(|k| at(&need, k)).fold(1.0, f64::min)).collect();
            y = (0..n).map(|i| (c[i as usize] as f64 * shape.iter().enumerate().map(|(k, w)| w * at(&least, i + k as isize - h)).sum::<f64>() / sum) as f32).collect();
        }
        y
    }).collect()
}

/// What the sets hear, before any recorder: per set one channel, or two for the driver's ears.
pub fn heard(t: &Take, e: &Json) -> Vec<Vec<Vec<f32>>> {
    if e.at("loops.mics").is_some() {
        return MICS.iter().map(|&m| {
            let p = e.nums(&format!("loops.mics.{m}.pos"));
            let l = Listener { pos: [p[0], p[1], p[2]], ground: 0.0, place: if m == "bay" { Place::Hood } else { Place::Open } };
            let t = starter_set::only(t, |n| (stem_of(n) == "exhaust") == (m == "exhaust"));
            vec![mix(&stems_at(&t, e, l, [l.pos, l.pos]))[0].clone()]
        }).collect();
    }
    listeners(e).iter().enumerate().map(|(i, &l)| if i == 0 { mix(&stems(t, e, l)).to_vec() } else { vec![mix(&stems_at(t, e, l, [l.pos, l.pos]))[0].clone()] }).collect()
}

/// The same as recorded.
fn hear(t: &Take, e: &Json) -> Vec<Vec<Vec<f32>>> {
    heard(t, e).into_iter().enumerate().map(|(i, x)| recorder(e, i, x)).collect()
}

/// The driver's seat as the ear hears it at the true level, if the engine asks for it (`loops.inside_range`).
pub fn for_the_ear(e: &Json, set: usize, x: Vec<Vec<f32>>) -> Vec<Vec<f32>> {
    let range = e.f_or("loops.inside_range", 0.0);
    if set == 0 && range > 0.0 { ear::heard(&x, e.f_or("loops.inside_target", 78.0), range) } else { x }
}

/// Level of a file for the game's table: `rms`, or its loudness where the ear's correction is in.
pub fn file_level(e: &Json, set: usize, x: &[Vec<f32>], g: f32, rate: f64, rms: f64) -> f64 {
    if set > 0 || e.f_or("loops.inside_range", 0.0) <= 0.0 { return rms; }
    starter_set::k_weighted(x, g, rate).1 + e.f_or("loops.inside_level", 0.0)
}

/// dB SPL, rms over all ears.
pub fn spl(x: &[Vec<f32>]) -> f64 {
    20.0 * ((x.iter().map(|c| dsp::rms(c).powi(2)).sum::<f64>() / x.len() as f64).sqrt().max(1e-9) / 2e-5).log10()
}

/// Writes one sound; returns (level at the listener in dB SPL, level of the file in dBFS), both rms over all ears.
fn save(out: &Path, name: &str, x: &[Vec<f32>]) -> Result<(f64, f64), String> {
    let g = 0.89 / x.iter().map(|c| dsp::peak(c)).fold(1e-9, f32::max);
    let c: Vec<&[f32]> = x.iter().map(|c| &c[..]).collect();
    dsp::write_wav(&out.join(format!("{name}.wav")), &c, 48_000, g).map_err(|e| e.to_string())?;
    let r = (x.iter().map(|c| dsp::rms(c).powi(2)).sum::<f64>() / x.len() as f64).sqrt().max(1e-9);
    Ok((20.0 * (r / 2e-5).log10(), 20.0 * (r * g as f64).log10()))
}

/// Loops over speed and load, the start (starter, catch) and stop for the three sets, and the table of their levels as GDScript.
pub fn write_set(eng: &Json, out: &Path, shots: &[(String, Json)], threads: usize) -> Result<(), String> {
    let rpms = &speeds(eng)[..];
    let mut e = eng.clone();
    e.set("limiter_rpm", Json::Num(9000.0))?; // the grid reaches past the limiter
    let total = rpms.len() * LOADS.len() + shots.len();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(vec![]);
    let loops = std::sync::Mutex::new(vec![]);
    let err = std::sync::Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if i >= total { return; }
                let one = || -> Result<Vec<(f64, f64)>, String> {
                    if i < rpms.len() * LOADS.len() {
                        let l = one_loop(&e, i)?;
                        loops.lock().unwrap().push((i, l));
                        return Ok(vec![]);
                    }
                    let (n, sc) = &shots[i - rpms.len() * LOADS.len()];
                    // from the moment the ignition goes off
                    let (from, to) = (1.2, 3.6);
                    let t = run(eng, sc, Grid::default(), 1, &|_| {})?;
                    println!("{n}: rpm every 0.1 s {:?}", t.tele.iter().step_by(100).map(|x| x.rpm.round()).collect::<Vec<_>>());
                    hear(&t, eng).into_iter().enumerate().map(|(k, x)| {
                        let set = sets(eng)[k];
                        let cut = |x: &[Vec<f32>]| -> Vec<Vec<f32>> { x.iter().map(|c| {
                            let mut c = c[(from * 48e3) as usize..(to * 48e3) as usize].to_vec();
                            let (n, f) = (c.len(), 24_000);
                            for i in 0..f { c[n - 1 - i] *= i as f32 / f as f32; }
                            for i in 0..96 { c[i] *= i as f32 / 96.0; }
                            c
                        }).collect() };
                        let level = spl(&cut(&x));
                        let x = tame(eng, &cut(&for_the_ear(eng, k, x)), 48e3, false);
                        let g = 0.89 / x.iter().map(|c| dsp::peak(c)).fold(1e-9, f32::max);
                        Ok((level, file_level(eng, k, &x, g, 48e3, save(out, &format!("{set}_{n}"), &x)?.1)))
                    }).collect()
                };
                match one() {
                    Ok(r) => { println!("{} of {total}", i + 1); rows.lock().unwrap().push((i, r)); }
                    Err(e) => *err.lock().unwrap() = Some(e),
                }
            });
        }
    });
    if let Some(e) = err.into_inner().unwrap() {
        return Err(e);
    }
    let mut loops = loops.into_inner().unwrap();
    loops.sort_by_key(|x| x.0);
    let mut rows = rows.into_inner().unwrap();
    rows.retain(|x: &(usize, Vec<_>)| !x.1.is_empty());
    let (mut loops, truth): (Vec<_>, Vec<_>) = loops.into_iter().map(|x| x.1).unzip();
    in_step(&mut loops);
    let idle: Vec<(f64, f64)> = loops[0].iter().zip(&truth[0]).map(|(x, t)| {
        let a = |x: &[Vec<f32>]| starter_set::a_weighted(x, 0.89 / x.iter().map(|c| dsp::peak(c)).fold(1e-9, f32::max), rpms[0] / 120.0 * PER_CYCLE as f64);
        (a(t).0, a(x).1)
    }).collect();
    let starter = starter_set::write(eng, out)?;
    // the corrected loops are evened out by their loudness: their level is that of a few deep tones
    let file = |set: usize, i: usize, x: &[Vec<f32>], rms: f64| -> f64 {
        let g = 0.89 / x.iter().map(|c| dsp::peak(c)).fold(1e-9, f32::max);
        file_level(&e, set, x, g, rpms[i / LOADS.len()] / 120.0 * PER_CYCLE as f64, rms)
    };
    for (i, l) in loops.iter().enumerate() {
        let name = format!("{:04}_{}", rpms[i / LOADS.len()] as u32, LOADS[i % LOADS.len()].0);
        rows.push((i, l.iter().enumerate().zip(&truth[i]).map(|((k, x), t)| Ok((spl(t), file(k, i, x, save(out, &format!("{}_{name}", sets(eng)[k]), x)?.1)))).collect::<Result<_, String>>()?));
    }
    rows.sort_by_key(|x| x.0);
    let list = |k: usize, set: usize, i0: usize| -> String {
        (0..rpms.len()).map(|r| { let v = rows[i0 + r * LOADS.len()].1[set]; format!("{:.1}", if k == 0 { v.0 } else { v.1 }) }).collect::<Vec<_>>().join(", ")
    };
    let mut g = format!("class_name EngineLoops\nextends RefCounted\n## Written by `engine_sim loops`; do not edit.\n## {}.\n\nconst CYCLE_SAMPLES: int = {PER_CYCLE}      ## samples per engine cycle (two turns) in every loop\nconst RATE: float = 48000.0\nconst RPM: Array[float] = {:?}\nconst LOADS: Array[String] = {:?}\n", eng.s("title"), rpms, LOADS.map(|l| l.0));
    for (k, name, what) in [(0, "SPL", "level at the listening place (dB SPL, rms)"), (1, "FILE_DB", "level of the file (dBFS, rms; loudness where the ear's correction is in)")] {
        g += &format!("## set -> [off, full] -> per speed: {what}\nconst {name}: Dictionary = {{\n");
        for (i, set) in sets(eng).iter().enumerate() {
            g += &format!("\t&\"{set}\": [[{}],\n\t\t[{}]],\n", list(k, i, 0), list(k, i, 1));
        }
        g += "}\n";
    }
    if e.at("loops.press").is_some() {
        g += &format!("## how loud to play them: above x dB SPL only 1/y of the rest counts\nconst PRESS := Vector2({:.1}, {:.2})\n", e.f_or("loops.press.above", 1e3), e.f_or("loops.press.ratio", 1.0));
    }
    g += "## set_shot -> (level at the listening place, level of the file)\nconst SHOTS: Dictionary = {\n";
    for (j, (n, _)) in shots.iter().enumerate() {
        for (i, set) in sets(eng).iter().enumerate() {
            let v = rows[rpms.len() * LOADS.len() + j].1[i];
            g += &format!("\t&\"{set}_{n}\": Vector2({:.1}, {:.1}),\n", v.0, v.1);
        }
    }
    for (i, set) in sets(eng).iter().enumerate() {
        // where files are levelled by loudness, the end of the catch is as loud as the idle loop it hands over to
        // with and without its deep bass: half of what the two ways of weighing differ
        let (level, file) = if i == 0 && e.f_or("loops.inside_range", 0.0) > 0.0 {
            let k = rows[0].1[i];
            (k.0, starter.catch[i].1 + 0.5 * ((starter.catch_a[i] - idle[i].1) - (starter.catch[i].1 - k.1)))
        } else { starter.catch[i] };
        g += &format!("\t&\"{set}_catch\": Vector2({:.1}, {:.1}),\n", level, file);
    }
    g += "}\n";
    for (name, what, v) in [("STARTER", "the cranking engine: (A-weighted level at the listening place, A-weighted level of the file)", &starter.crank), ("IDLE_A", "the same of the idle loop off the throttle", &idle)] {
        g += &format!("## set -> {what}\nconst {name}: Dictionary = {{\n");
        for (i, set) in sets(eng).iter().enumerate() {
            g += &format!("\t&\"{set}\": Vector2({:.1}, {:.1}),\n", v[i].0, v[i].1);
        }
        g += "}\n";
    }
    g += &format!("## loop of `*_crank.wav` (samples); before it: solenoid and spin-up\nconst CRANK_LOOP := Vector2i({}, {})\nconst CRANK_RPM: float = {:.0}      ## mean speed of the crank in that loop\n", starter.begin, starter.end, starter.rpm);
    std::fs::write(out.join("engine_loops.gd"), g).map_err(|e| e.to_string())
}

/// The way from the cylinders to the ear takes a fixed time, so the same beat arrives at another crank angle at every speed
/// and neighbouring loops would partly cancel while they are blended. Every loop is therefore turned (they are closed
/// circles) to where its mean cycle fits best to the loops it is blended with: the next lower speed and the other load.
fn in_step(loops: &mut [Vec<Vec<Vec<f32>>>]) {
    let speeds = loops.len() / LOADS.len();
    let mean = |x: &[Vec<f32>]| -> Vec<Vec<f64>> {
        x.iter().map(|c| {
            let mut m = vec![0.0; PER_CYCLE];
            c.iter().enumerate().for_each(|(i, &v)| m[i % PER_CYCLE] += v as f64);
            let r = m.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-12);
            m.iter().map(|v| v / r).collect()
        }).collect()
    };
    let n = LOADS.len();
    for set in 0..loops[0].len() {
        // full throttle first, it is the louder one
        for i in (0..speeds).flat_map(|r| [r * n + 1, r * n]) {
            let mut to = vec![];
            if i >= n { to.push(mean(&loops[i - n][set])); }
            if i % n == 0 { to.push(mean(&loops[i + 1][set])); }
            let m = mean(&loops[i][set]);
            let fit = |k: usize| -> f64 {
                to.iter().flat_map(|t| t.iter().zip(&m)).map(|(t, m)| (0..PER_CYCLE).map(|j| t[j] * m[(j + k) % PER_CYCLE]).sum::<f64>()).sum()
            };
            let best = (0..PER_CYCLE).map(|k| (fit(k), k)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            if !to.is_empty() {
                for c in loops[i][set].iter_mut() { c.rotate_left(best.1); }
            }
        }
    }
}

/// Per set the loop for each ear, and the same without the ear's correction.
type Pair = (Vec<Vec<Vec<f32>>>, Vec<Vec<Vec<f32>>>);
fn one_loop(e: &Json, i: usize) -> Result<Pair, String> {
    let (rpm, (_, thr)) = (speeds(e)[i / LOADS.len()], LOADS[i % LOADS.len()]);
    // long at idle, where the ear follows single beats
    let idle = e.f_or("loops.idle_secs", 3.0);
    let secs = (idle - (rpm - 850.0) / 3150.0 * (idle - 1.2)).clamp(1.2, idle);
    let pulses = 2.0 * e.f_or("intake.blower.ratio", 0.0) * e.f_or("intake.blower.pockets", 0.0);
    let cycles = cycles_for(secs, rpm, pulses) as usize;
    let dur = (cycles as f64 + 3.0) * 120.0 / rpm + 1.5;
    // pipes as warm as in normal driving: minutes at full throttle would heat them until the exhaust turns shrill
    let sc = Json::parse(&format!(r#"{{"duration":{dur},"start":{{"rpm":{rpm},"warm":2.0}},"tracks":{{"rpm":[[0,{rpm}]],"throttle":[[0,{0}],[0.05,{0}],[0.15,{thr}]]}}}}"#, if thr > 0.0 { 0.05 } else { 0.0 }))?;
    // off the throttle a lone bang in the pipe would come back with every turn of the loop
    let mut e = e.clone();
    if thr == 0.0 && e.f_or("loops.bangs", 1.0) == 0.0 { e.set("exhaust.afterfire", Json::Num(0.0))?; }
    let e = &e;
    let t = run(e, &sc, Grid::default(), 1 + i as u64, &|_| {})?;
    // the echoes need a moment to build up
    let from = t.tele.partition_point(|x| x.t < t.tele[0].t + 0.9);
    let cut = |x: &[Vec<f32>]| -> Vec<Vec<f32>> { x.iter().map(|c| cut_loop(c, &t.tele[from..], cycles)).collect() };
    Ok(hear(&t, e).into_iter().enumerate().map(|(k, x)| { let t = cut(&x); (tame(e, &cut(&for_the_ear(e, k, x)), rpm / 120.0 * PER_CYCLE as f64, true), t) }).unzip())
}
