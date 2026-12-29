//! From the flow around the car (air.rs) and the rolling tyre (tyre.rs) to loops for a game. The flow gives level and spectrum at the
//! driver's ears up to the smallest eddies the cells can carry; above that the spectrum goes on with the slope that small eddies
//! have, and swells with the measured speed of the air at the window that carries them. The pressures are random like any noise
//! (kurtosis near 3), so loops of any length are drawn from the spectra: `wind <recipe> --takes dir --out dir`.
use crate::dsp::{fft, write_wav};
use crate::json::Json;
use crate::noise::Rng;
use crate::tyre;
use std::f64::consts::{PI, TAU};
use std::path::Path;

const P0: f64 = 4e-10;       // (20 uPa)^2
/// cells an eddy needs across to be carried along; frequency = speed of the air / this many cells
const EDDY_CELLS: f64 = 8.0;

pub struct Take { pub speed: f64, pub rate: f64, pub yaw: f64, points: usize, data: Vec<f32> }
impl Take {
    pub fn read(p: &Path) -> Result<Take, String> {
        let j = Json::parse(&std::fs::read_to_string(p.with_extension("json")).map_err(|e| format!("{}: {e}", p.display()))?)?;
        let b = std::fs::read(p.with_extension("f32")).map_err(|e| e.to_string())?;
        Ok(Take { speed: j.f("speed"), rate: j.f("rate"), yaw: j.f("yaw"), points: j.f("points") as usize, data: b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect() })
    }
    /// What: 0 = pressure, 1..3 = velocity.
    fn row(&self, mic: usize, what: usize) -> Vec<f64> { self.data.chunks_exact(4 * self.points).map(|r| r[4 * mic + what] as f64).collect() }
    fn pressure(&self, mic: usize) -> Vec<f64> { self.row(mic, 0) }
}

/// Power per Hz over frequency, from overlapping pieces.
pub struct Psd { step: f64, v: Vec<f64> }
impl Psd {
    pub fn of(x: &[f64], rate: f64, piece: usize) -> Psd {
        let n = piece.min(x.len()).next_power_of_two() / if piece.min(x.len()).is_power_of_two() { 1 } else { 2 };
        let win: Vec<f64> = (0..n).map(|i| 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()).collect();
        let norm = 2.0 / (rate * win.iter().map(|w| w * w).sum::<f64>());
        let (mut v, mut count) = (vec![0.0; n / 2], 0.0);
        let mut at = 0;
        while at + n <= x.len() {
            let mean = x[at..at + n].iter().sum::<f64>() / n as f64;
            let mut re: Vec<f64> = (0..n).map(|i| (x[at + i] - mean) * win[i]).collect();
            let mut im = vec![0.0; n];
            fft(&mut re, &mut im);
            for k in 1..n / 2 { v[k] += norm * (re[k] * re[k] + im[k] * im[k]); }
            count += 1.0;
            at += n / 2;
        }
        v.iter_mut().for_each(|p| *p /= f64::max(count, 1.0));
        Psd { step: rate / n as f64, v }
    }
    /// Averaged over a sixth of an octave to each side.
    pub fn at(&self, f: f64) -> f64 {
        let (a, b) = ((f / 1.12 / self.step).floor().max(1.0) as usize, (f * 1.12 / self.step).ceil() as usize);
        let s = &self.v[a.min(self.v.len() - 1)..=b.min(self.v.len() - 1)];
        s.iter().sum::<f64>() / s.len() as f64
    }
    fn mean(list: &[Psd]) -> Psd { Psd { step: list[0].step, v: (0..list[0].v.len()).map(|k| list.iter().map(|p| p.v[k]).sum::<f64>() / list.len() as f64).collect() } }
}

/// `p` as far as the cells carry it, then on with `slope` dB per octave (of octave bands).
fn carried_on(p: &Psd, top: f64, slope: f64) -> impl Fn(f64) -> f64 + '_ {
    let end = p.at(top);
    // an octave band is as wide as its frequency: one power less per Hz
    let e = slope / (10.0 * 2f64.log10()) - 1.0;
    move |f| if f <= top { p.at(f) } else { end * (f / top).powf(e) }
}

/// Noise that loops: `n` samples (a power of two) with the given power per Hz.
fn noise(n: usize, rate: f64, seed: u64, psd: impl Fn(f64) -> f64) -> Vec<f64> {
    let mut r = Rng::new(seed);
    let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
    let step = rate / n as f64;
    for k in 1..n / 2 {
        let a = (psd(k as f64 * step) * step / 4.0).sqrt();
        let (x, y) = (a * r.gauss(), a * r.gauss());
        (re[k], im[k], re[n - k], im[n - k]) = (x, y, x, -y);
    }
    fft(&mut re, &mut im);
    re
}
fn rms(x: &[f64]) -> f64 { (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt() }
pub fn db(p: f64) -> f64 { 10.0 * (p.max(1e-20) / P0).log10() }
/// A-weighting as a factor on power.
pub fn a_weight(f: f64) -> f64 {
    let q = f * f;
    let r = 12194f64.powi(2) * q * q / ((q + 20.6f64.powi(2)) * ((q + 107.7f64.powi(2)) * (q + 737.9f64.powi(2))).sqrt() * (q + 12194f64.powi(2)));
    r * r * 1.585
}
fn total(psd: impl Fn(f64) -> f64, from: f64, to: f64, a: bool) -> f64 {
    let (mut s, mut f) = (0.0, from);
    while f < to { let w = f * 0.02; s += psd(f) * w * if a { a_weight(f) } else { 1.0 }; f += w; }
    s
}

/// Swelling of the hiss: small eddies are as strong as the air that carries them is fast. Same swings as the measured speed at the window.
fn swell(t: &Take, mics: &[usize], power: f64, n: usize, rate: f64, seed: u64) -> Vec<f64> {
    let speeds: Vec<Vec<f64>> = mics.iter().map(|&m| {
        let (u, v, w) = (t.row(m, 1), t.row(m, 2), t.row(m, 3));
        (0..u.len()).map(|i| (u[i] * u[i] + v[i] * v[i] + w[i] * w[i] + (0.1 * t.speed).powi(2)).sqrt().ln()).collect()
    }).collect();
    let p = Psd::mean(&speeds.iter().map(|s| Psd::of(s, t.rate, (t.rate * 0.5) as usize)).collect::<Vec<_>>());
    let lowest = p.step * 1.5;
    // slower than the take could show: as strong as the slowest it does show
    let g = noise(n, rate, seed, |f| if f > 120.0 { 0.0 } else { p.at(f.max(lowest)) });
    let e: Vec<f64> = g.iter().map(|v| (power * v).exp()).collect();
    let m = rms(&e);
    e.into_iter().map(|v| v / m).collect()
}

pub struct Out<'a> { dir: &'a Path, table: Vec<(String, Vec<f64>, Vec<f64>)> }
impl Out<'_> {
    /// Writes a loop as loud as 16 bits allow and notes its true level and the level of the file.
    fn put(&mut self, set: &str, speed: f64, x: &[f64], rate: f64, spl_add: f64) -> Result<(), String> {
        let peak = x.iter().fold(0.0f64, |a, v| a.max(v.abs()));
        // rare peaks are rounded off, or the file would be needlessly quiet
        let most = (4.0 * rms(x)).min(peak);
        let y: Vec<f32> = x.iter().map(|v| { let q = v / most; (if q.abs() > 0.8 { q.signum() * (0.8 + 0.2 * ((q.abs() - 0.8) / 0.2).tanh()) } else { q } * 0.94) as f32 }).collect();
        let name = format!("{set}_{:02.0}.wav", speed);
        write_wav(&self.dir.join(&name), &[&y], rate.round() as u32, 1.0).map_err(|e| format!("{name}: {e}"))?;
        let (l, f) = (db(rms(x).powi(2)) + spl_add, 20.0 * (crate::dsp::rms(&y)).log10());
        if self.table.last().is_none_or(|t| t.0 != set) { self.table.push((set.into(), vec![], vec![])); }
        let t = self.table.last_mut().unwrap();
        t.1.push(l); t.2.push(f);
        Ok(())
    }
}

pub fn build(r: &Json, takes: &Path, dir: &Path) -> Result<(), String> {
    let mics: Vec<&str> = r.at("ears").map_or(&[][..], |v| v.arr()).iter().map(|m| m.s("name")).collect();
    let mic = |n: &str| mics.iter().position(|m| *m == n).ok_or(format!("no ear called {n}"));
    let list = |k: &str| r.at("loops").and_then(|l| l.at(k)).map_or(&[][..], |v| v.arr());
    let all: Vec<Take> = list("takes").iter().filter_map(|t| t.str()).map(|t| Take::read(&takes.join(t))).collect::<Result<_, _>>()?;
    let l = |k: &str, d: f64| r.f_or(&format!("loops.{k}"), d);
    let (cell, split, slope) = (l("cell", 0.018), l("split", 160.0), l("slope", -5.5));
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut out = Out { dir, table: vec![] };
    let long = (l("secs", 10.9) * 48e3) as usize;
    let long = long.next_power_of_two();
    let deep = l("deep", 25.0);
    let piece = |t: &Take| (t.rate * 0.25) as usize;
    // crossover between what fills the cabin and what comes from the windows: steep, their powers add up to one
    let low = move |f: f64| 1.0 / (1.0 + (f / split).powi(10));
    let floor = move |f: f64| { let q = (f / deep).powi(4); q / (1.0 + q) };
    let psd = |t: &Take, names: &[&str]| -> Result<Psd, String> { Ok(Psd::mean(&names.iter().map(|n| mic(n).map(|m| Psd::of(&t.pressure(m), t.rate, piece(t)))).collect::<Result<Vec<_>, _>>()?)) };
    let top = |t: &Take| 1.2 * t.speed / (EDDY_CELLS * cell);
    println!("speed  dB  dBA in the driver's seat, octaves 31 .. 8k");
    let mut sides = [vec![], vec![]];
    for (i, t) in all.iter().enumerate() {
        let ears = psd(t, &["ear left", "ear right", "passenger"])?;
        let whole = carried_on(&ears, top(t), slope);
        out.put("cabin", t.speed, &noise(long / 4, 12e3, 11 + i as u64, |f| whole(f) * low(f) * floor(f)), 12e3, 0.0)?;
        let near = psd(t, &["ear left"])?;
        let near = carried_on(&near, top(t), slope);
        println!("{:4.0} {:5.0} {:5.0}   {}", t.speed, db(total(&near, 20.0, 16e3, false)), db(total(&near, 20.0, 16e3, true)),
            [31.5, 63.0, 125.0, 250.0, 500.0, 1e3, 2e3, 4e3, 8e3].map(|c: f64| format!("{:.0}", db(total(&near, c / 1.414, c * 1.414, false)))).join(" "));
    }
    for (i, t) in all.iter().enumerate() {
        // one recording serves both windows, each starts somewhere else in it
        let edge = [mic("window left back")?, mic("window left middle")?];
        let e = swell(t, &edge, l("swell", 1.5), long, 48e3, 70 + i as u64);
        let mean = psd(t, &["ear left", "ear right"])?;
        let q = carried_on(&mean, top(t), slope);
        // seats and headliner swallow treble, the walls of the ear's own turbulence end near 9 kHz
        let x: Vec<f64> = noise(long, 48e3, 40 + i as u64, |f| q(f) * (1.0 - low(f)) / (1.0 + (f / 9e3).powi(4))).iter().zip(&e).map(|(a, b)| a * b).collect();
        out.put("window", t.speed, &x, 48e3, 0.0)?;
        for (k, n) in ["ear left", "ear right"].iter().enumerate() {
            let one = psd(t, &[n])?;
            let c = carried_on(&one, top(t), slope);
            sides[k].push(db(total(|f| c(f) * (1.0 - low(f)), 20.0, 16e3, false)));
        }
    }
    for (i, t) in all.iter().enumerate() {
        let side = psd(t, &["beside left", "beside right"])?;
        let q = carried_on(&side, top(t), slope);
        let x = noise(long / 2, 48e3, 90 + i as u64, |f| q(f) * (f / 90.0).powi(4) / (1.0 + (f / 90.0).powi(4)) / (1.0 + (f / 9e3).powi(4)));
        // heard 1.85 m from the middle of the car; the table is for 1 m
        out.put("body", t.speed, &x, 48e3, 20.0 * 1.85f64.log10())?;
    }
    let ty = r.at("tyre").cloned().unwrap_or(Json::obj(vec![]));
    let speeds: Vec<f64> = r.nums("loops.tyre_speeds");
    let turns = l("tyre_turns", 75.0) as usize;
    let n = 1usize << 18;
    let at = turns as f64 * PI * ty.f_or("diameter", 0.74) / n as f64 * 48e3;      // m/s at which a loop plays at 48 kHz
    for (i, v) in speeds.iter().enumerate() {
        let (x, _) = tyre::roll(&ty, *v, turns, n, 5 + i as u64);
        out.put("tyre", *v, &x, 48e3, 3.01)?;      // two wheels of an axle
    }
    // how much louder the window away from a cross-wind gets
    let (mut lee, mut luff) = (0.0, 0.0);
    if let Some(y) = r.at("loops.yaw").and_then(|v| v.str()) {
        let y = Take::read(&takes.join(y))?;
        let base = all.iter().min_by(|a, b| (a.speed - y.speed).abs().total_cmp(&(b.speed - y.speed).abs())).unwrap();
        // air towards +x comes from the left: left is the side it meets
        let l = |t: &Take, n: &str| -> Result<f64, String> { let p = psd(t, &[n])?; Ok(db(total(|f| p.at(f), split, top(t), false))) };
        luff = (l(&y, "ear left")? - l(base, "ear left")?) / y.yaw;
        lee = (l(&y, "ear right")? - l(base, "ear right")?) / y.yaw;
        println!("cross-wind of {} degrees: window it meets {:+.1} dB, the other {:+.1} dB", y.yaw, luff * y.yaw, lee * y.yaw);
    }
    let row = |v: &[f64]| format!("[{}]", v.iter().map(|x| format!("{x:.1}")).collect::<Vec<_>>().join(", "));
    let mut spl: Vec<String> = out.table.iter().filter(|t| t.0 != "window").map(|t| format!("\t&\"{}\": {},", t.0, row(&t.1))).collect();
    spl.push(format!("\t&\"left\": {},", row(&sides[0])));
    spl.push(format!("\t&\"right\": {},", row(&sides[1])));
    let text = format!("class_name WindLoops\nextends RefCounted\n## Written by the simulator (engine_sim wind tools/audio/wind.json; docs/engine-sim.md \"Wind\"). Do not edit.\n\n\
## m/s of the takes\nconst SPEEDS: Array = {}\nconst TYRE_SPEEDS: Array = {}\n## m/s at which the tyre loops play at their own rate\nconst TYRE_REF: float = {at:.4}\n\
## dB SPL per take: in the driver's seat; `body` 1 m from the middle of the car, `tyre` 1 m from an axle\nconst SPL: Dictionary = {{\n{}\n}}\n\
## dBFS of the files\nconst FILE_DB: Dictionary = {{\n{}\n}}\n\
## dB per degree of cross-wind at the window away from it, and at the one it meets\nconst LEE_DB: float = {lee:.3}\nconst LUFF_DB: float = {luff:.3}\n",
        row(&all.iter().map(|t| t.speed).collect::<Vec<_>>()), row(&speeds), spl.join("\n"),
        out.table.iter().map(|t| format!("\t&\"{}\": {},", t.0, row(&t.2))).collect::<Vec<_>>().join("\n"));
    std::fs::write(dir.join("wind_loops.gd"), text).map_err(|e| e.to_string())?;
    println!("{}", dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Noise drawn from a spectrum has that spectrum, and its end fits its start.
    #[test]
    fn noise_keeps_level_and_loops() {
        let p = |f: f64| if (100.0..1000.0).contains(&f) { 1e-3 } else { 0.0 };
        let x = noise(1 << 16, 48e3, 3, p);
        assert!((rms(&x).powi(2) / 0.9 - 1.0).abs() < 0.1, "{}", rms(&x).powi(2));
        let m = Psd::of(&x, 48e3, 4096);
        assert!((m.at(400.0) / 1e-3 - 1.0).abs() < 0.25, "{}", m.at(400.0));
        assert!(m.at(5000.0) < 1e-6);
        let usual = x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
        assert!((x[0] - x[x.len() - 1]).abs() <= usual);
    }
    #[test]
    fn goes_on_with_the_slope() {
        let p = Psd { step: 1.0, v: vec![1.0; 400] };
        let f = carried_on(&p, 200.0, -6.0);
        let band = |c: f64| 10.0 * total(&f, c / 1.414, c * 1.414, false).log10();
        assert!((band(2000.0) - band(1000.0) + 6.0).abs() < 0.2, "{}", band(2000.0) - band(1000.0));
    }
}
