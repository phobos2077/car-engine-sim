//! A coarse tyre rolling on asphalt, heard from beside the road. Lugs and the grain of the road press on the tread as it rolls
//! through the patch where it touches (force = shape of tread and road, smoothed by the pressure there); the belt shakes and
//! sends that out, louder in front of and behind the patch where tyre and road form a horn; grooves squeeze air out as they shut
//! and suck it in as they open. Everything repeats after whole turns, so the sound loops by itself.
use crate::dsp::fft;
use crate::json::Json;
use crate::noise::Rng;
use std::f64::consts::{PI, TAU};

const RHO: f64 = 1.204;

/// Spectrum of `x` of any length that is a power of two.
fn to(x: Vec<f64>) -> (Vec<f64>, Vec<f64>) { let mut re = x; let mut im = vec![0.0; re.len()]; fft(&mut re, &mut im); (re, im) }
fn back((re, im): (Vec<f64>, Vec<f64>)) -> Vec<f64> {
    let n = re.len() as f64;
    let (mut re, mut im) = (re, im.into_iter().map(|v| -v).collect::<Vec<_>>());
    fft(&mut re, &mut im);
    re.into_iter().map(|v| v / n).collect()
}

/// Horn between tread and road: gain in pressure (measured on standing tyres: nothing below 200 Hz, 10 to 20 dB from 700 Hz to 3 kHz).
fn horn(f: f64, most: f64) -> f64 {
    let x = (f / 700.0).powi(2);
    1.0 + (10f64.powf(most / 20.0) - 1.0) * x / (1.0 + x) / (1.0 + (f / 4500.0).powi(2))
}

/// One tyre at `speed` m/s for `turns` turns in `n` samples (a power of two) that loop; pressure (Pa) in the open 1 m away. The
/// second value is the rate at which it plays. Takes with the same turns and samples stay in step at every speed.
pub fn roll(t: &Json, speed: f64, turns: usize, n: usize, seed: u64) -> (Vec<f64>, f64) {
    let round = PI * t.f_or("diameter", 0.74);
    let turns = turns.max(1) as f64;
    let way = turns * round;                    // metres in all
    let dt = way / speed / n as f64;
    let dx = way / n as f64;
    let mut r = Rng::new(seed);
    // lugs of unequal length around the tyre, or it would sing one note
    let count = t.f_or("lugs", 38.0) as usize;
    let uneven = t.f_or("uneven", 0.2);
    let mut long: Vec<f64> = (0..count).map(|_| 1.0 + uneven * (2.0 * r.uni() - 1.0)).collect();
    let sum: f64 = long.iter().sum();
    long.iter_mut().for_each(|l| *l *= round / sum);
    let starts: Vec<f64> = long.iter().scan(0.0, |a, l| { let s = *a; *a += l; Some(s) }).collect();
    let (gap, depth) = (t.f_or("gap", 0.3), t.f_or("depth", 0.012));
    let lanes = 8;
    let wide = t.f_or("width", 0.24) / lanes as f64;
    let patch = t.f_or("patch", 0.16);
    let (stiff, grain) = (t.f_or("stiffness", 9e6), t.f_or("grain", 0.001));
    let freq = |k: usize| k.min(n - k) as f64 / (n as f64 * dt);
    let (mut force, mut air) = (vec![(vec![0.0; n], vec![0.0; n])], vec![(vec![0.0; n], vec![0.0; n])]);
    for lane in 0..lanes {
        // rows of lugs lie staggered and slanted
        let row = lane * 4 / lanes;
        let shift = [0.0, 0.55, 0.3, 0.8][row] * round / count as f64 + lane as f64 * t.f_or("slant", 0.6) * wide;
        let tread: Vec<f64> = (0..n).map(|i| {
            let s = (i as f64 * dx + shift).rem_euclid(round);
            let k = starts.partition_point(|v| *v <= s) - 1;
            // rounded edges, 2 mm
            let (u, g) = (s - starts[k], gap * long[k]);
            let e = |x: f64| 0.5 + 0.5 * (x / 0.002).clamp(-1.0, 1.0);
            e(u - g) * e(long[k] - u)
        }).collect();
        // the road: stones of about 10 mm, and longer waves that grow with their length
        let mut road = to((0..n).map(|_| r.gauss()).collect());
        let mut power = 0.0;
        for k in 0..n {
            let waves = k.min(n - k) as f64 / way;      // per metre
            let w = if waves < 1.0 { 0.0 } else { (1.0 / (1.0 + (waves / 90.0).powi(4))) * (1.0 + 40.0 / waves) };
            road.0[k] *= w; road.1[k] *= w;
            power += (road.0[k].powi(2) + road.1[k].powi(2)) / (n * n) as f64;
        }
        let g = grain / power.sqrt();
        // rubber touches the tops of the stones only
        let road: Vec<f64> = back(road).into_iter().map(|v| (v * g).max(-0.5 * grain)).collect();
        let press: Vec<f64> = tread.iter().zip(&road).map(|(a, b)| a * (0.0022 + b)).collect();
        let press = to(press);
        // air that can be shut in: the grooves, and under the lugs the hollows between the stones
        let hollow = t.f_or("hollow", 2.5);
        let open = to(tread.iter().zip(&road).map(|(a, b)| (1.0 - a) - a * hollow * b / depth).collect());
        for k in 1..n {
            let wave = if k <= n / 2 { k as f64 } else { k as f64 - n as f64 } * TAU / way;
            // pressure under the patch: even, with ends that rise within `edge` metres
            let edge = 1.0 / (1.0 + (wave * t.f_or("edge", 0.0025)).powi(2)).sqrt();
            let h = |l: f64| if (wave * l).abs() < 1e-9 { 1.0 } else { (wave * l / 2.0).sin() / (wave * l / 2.0) };
            let w = stiff * wide * patch * h(patch) * edge;
            force[0].0[k] += w * press.0[k];
            force[0].1[k] += w * press.1[k];
            // grooves lose a share of their volume within `edge` where they shut, and get it back at the other end
            let s = t.f_or("squeeze", 0.09) * wide * depth * edge;
            // d2/dt2 of volume = v2 * d/dx of the rate of shutting
            let c = s * speed * speed * wave;
            air[0].0[k] -= c * open.1[k];
            air[0].1[k] += c * open.0[k];
        }
    }
    let (f, a) = (force.pop().unwrap(), air.pop().unwrap());
    let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
    let (tread_hz, damp) = (t.f_or("tread_hz", 950.0), t.f_or("damping", 0.35));
    let mass = t.f_or("belt_mass", 1.6);     // kg that move with the patch
    for k in 1..n {
        let q = freq(k);
        let x = q / tread_hz;
        // lugs as springs under the belt: what gets through to it, with their resonance; and what the lugs send out themselves
        let through = 1.0 / ((1.0 - x * x).powi(2) + (2.0 * damp * x).powi(2)).sqrt() + t.f_or("lug_sound", 0.12) * x * x / (1.0 + x * x);
        // walls and air inside sway at low frequencies
        let sway: f64 = [(85.0, 0.12, 1.2), (185.0, 0.05, 0.8), (330.0, 0.15, 0.5)].iter().map(|m: &(f64, f64, f64)| {
            let y = q / m.0;
            m.2 / ((1.0 - y * y).powi(2) + (2.0 * m.1 * y).powi(2)).sqrt() * y * y
        }).sum::<f64>();
        // bending waves slower than sound cancel most of what they send
        let sends = (q / 1400.0).min(1.0).powf(0.8);
        let v = RHO / (4.0 * PI) * t.f_or("area", 0.10) / mass * through * (1.0 + sway) * sends * t.f_or("shake", 0.22);
        let h = horn(q, t.f_or("horn", 14.0)) / (1.0 + (q / 9000.0).powi(2));
        let p = RHO / (4.0 * PI);
        // a quarter turn apart: shaking and pumping are not in step
        let turn = if k <= n / 2 { p } else { -p };
        re[k] = h * (v * f.0[k] - turn * a.1[k]);
        im[k] = h * (v * f.1[k] + turn * a.0[k]);
    }
    // beside the car the far tyres and the round trip under the floor fill in what one patch leaves out; nothing above 20 kHz
    for k in 0..n { if freq(k) > 20e3 || freq(k) < 25.0 { re[k] = 0.0; im[k] = 0.0; } }
    (back((re, im)), 1.0 / dt)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn level(x: &[f64]) -> f64 { 10.0 * (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64 / 4e-10).log10() }

    /// Measured: 30 to 40 dB more for ten times the speed.
    #[test]
    fn louder_with_speed() {
        let t = Json::obj(vec![]);
        let l: Vec<f64> = [12.0, 24.0].iter().map(|v| level(&roll(&t, *v, (v * 1.17) as usize, 1 << 17, 3).0)).collect();
        let slope = (l[1] - l[0]) / 2f64.log10();
        assert!((24.0..48.0).contains(&slope), "{l:?} {slope}");
    }
    /// The strongest tone is that of the lugs, and it follows the speed.
    #[test]
    fn hums_with_its_lugs() {
        let t = Json::parse("{\"grain\": 0.00001, \"uneven\": 0.0}").unwrap();
        for v in [10.0, 25.0] {
            let (x, rate) = roll(&t, v, (v * 0.6) as usize, 1 << 16, 1);
            let (re, im) = to(x.clone());
            let k = (1..x.len() / 2).max_by(|a, b| (re[*a].powi(2) + im[*a].powi(2)).total_cmp(&(re[*b].powi(2) + im[*b].powi(2)))).unwrap();
            let f = k as f64 * rate / x.len() as f64;
            let lugs = v / (PI * 0.74) * 38.0;
            let n = f / lugs;
            assert!((n - n.round()).abs() < 0.02 && n.round() >= 1.0, "{f} Hz, lugs {lugs}");
        }
    }
    #[test]
    fn loops_without_a_seam() {
        let (x, _) = roll(&Json::obj(vec![]), 20.0, 6, 1 << 15, 2);
        let step = |a: usize, b: usize| (x[a] - x[b]).abs();
        let usual = (1..x.len()).map(|i| step(i, i - 1)).fold(0.0, f64::max);
        assert!(step(0, x.len() - 1) <= usual);
    }
}
