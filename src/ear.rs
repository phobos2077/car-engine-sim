//! What stays of a loud sound when it is played back quietly: the ear hears less bass and less of what is soft at a low level
//! (ISO 226:2003). `heard` changes the balance so that it feels as it does at the true level.
use crate::dsp::fft;
use std::f64::consts::TAU;

const N: usize = 1024;
const HOP: usize = N / 4;
const F: [f64; 29] = [20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0];
const AF: [f64; 29] = [0.532, 0.506, 0.480, 0.455, 0.432, 0.409, 0.387, 0.367, 0.349, 0.330, 0.315, 0.301, 0.288, 0.276, 0.267, 0.259, 0.253, 0.250, 0.246, 0.244, 0.243, 0.243, 0.243, 0.242, 0.242, 0.245, 0.254, 0.271, 0.301];
const LU: [f64; 29] = [-31.6, -27.2, -23.0, -19.1, -15.9, -13.0, -10.3, -8.1, -6.2, -4.5, -3.1, -2.0, -1.1, -0.4, 0.0, 0.3, 0.5, 0.0, -2.7, -4.1, -1.0, 1.7, 2.5, 1.2, -2.1, -7.1, -11.2, -10.7, -3.1];
const TF: [f64; 29] = [78.5, 68.7, 59.5, 51.1, 44.0, 37.5, 31.5, 26.5, 22.1, 17.9, 14.4, 11.4, 8.6, 6.2, 4.4, 3.0, 2.2, 2.4, 3.5, 1.7, -1.3, -4.2, -6.0, -5.4, -1.5, 6.0, 12.6, 13.9, 12.3];

/// Level (dB SPL) of a tone in band `b` that is as loud as `phon` dB at 1 kHz.
pub fn level(b: usize, phon: f64) -> f64 {
    let a = 4.47e-3 * (10f64.powf(0.025 * phon) - 1.15) + (0.4 * 10f64.powf((TF[b] + LU[b]) / 10.0 - 9.0)).powf(AF[b]);
    10.0 / AF[b] * a.log10() - LU[b] + 94.0
}
/// The other way round, 0 to `most` phon (the standard ends at 120; beyond, its formula is carried on).
fn phon(b: usize, spl: f64, most: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, most);
    for _ in 0..24 {
        let m = 0.5 * (lo + hi);
        if level(b, m) < spl { lo = m } else { hi = m }
    }
    0.5 * (lo + hi)
}

/// `x`: ears in Pa at 48 kHz. The loudest band plays at `target` phon, `range` is the share of the range of loudness that stays.
/// Both ears get the same change, so directions stay.
pub fn heard(x: &[Vec<f32>], target: f64, range: f64) -> Vec<Vec<f32>> {
    heard_after(x, target, range, 0.06, false)
}
/// `release` (s): how fast the ear lets go of a loud moment. Echoes behind a very short crack need less than the running engine.
/// `fixed`: `target` stands for 120 phon in life instead of the loudest moment, so nothing is made as loud as anything else; what is
/// quieter in life than it would play stays as quiet.
pub fn heard_after(x: &[Vec<f32>], target: f64, range: f64, release: f64, fixed: bool) -> Vec<Vec<f32>> {
    let len = x[0].len();
    let win: Vec<f64> = (0..N).map(|i| 0.5 - 0.5 * (TAU * i as f64 / N as f64).cos()).collect();
    let frames = len / HOP + 5;
    let bin = 48_000.0 / N as f64;
    let mut edge = vec![0.0];
    edge.extend((1..F.len()).map(|i| (F[i] * F[i - 1]).sqrt()));
    edge.push(48_000.0);
    // bins of every band; the lowest bands share the nearest bin
    let bins: Vec<(usize, usize)> = (0..F.len()).map(|b| {
        let (a, e) = ((edge[b] / bin).ceil() as usize, ((edge[b + 1] / bin).ceil() as usize).min(N / 2 + 1));
        if a < e { (a, e) } else { let k = (F[b] / bin).round() as usize; (k, k + 1) }
    }).collect();
    let spec: Vec<Vec<(Vec<f64>, Vec<f64>)>> = x.iter().map(|c| (0..frames).map(|j| {
        let from = j as isize * HOP as isize - (N - HOP) as isize;
        let mut re: Vec<f64> = (0..N).map(|i| { let k = from + i as isize; if k >= 0 && (k as usize) < len { c[k as usize] as f64 * win[i] } else { 0.0 } }).collect();
        let mut im = vec![0.0; N];
        fft(&mut re, &mut im);
        (re, im)
    }).collect()).collect();
    let scale = 2.0 / (N as f64 * 0.5).powi(2);
    // the ear follows a rise at once and lets go over `release`
    let keep = 10f64.powf(-(HOP as f64 / 48e3) / release * 0.4343);
    let mut last = [0.0f64; 29];
    let levels: Vec<[f64; 29]> = (0..frames).map(|j| {
        let mut l = [0.0; 29];
        for (b, &(a, e)) in bins.iter().enumerate() {
            let p = spec.iter().map(|c| (a..e).map(|k| c[j].0[k].powi(2) + c[j].1[k].powi(2)).sum::<f64>()).fold(0.0, f64::max) * scale / 4e-10 + 1e-3;
            last[b] = p.max(last[b] * keep + 1e-3);
            l[b] = 10.0 * last[b].log10();
        }
        l
    }).collect();
    let loud: Vec<[f64; 29]> = levels.iter().map(|l| std::array::from_fn(|b| phon(b, l[b], if fixed { 170.0 } else { 120.0 }))).collect();
    let mut tops: Vec<f64> = loud.iter().map(|l| l.iter().fold(0.0, |a: f64, &v| a.max(v))).collect();
    tops.sort_by(f64::total_cmp);
    let top = tops[((tops.len() - 1) as f64 * 0.995) as usize];
    let top = if fixed { 120.0 } else { top };
    let gains: Vec<Vec<f64>> = levels.iter().zip(&loud).map(|(l, p)| {
        let g: [f64; 29] = std::array::from_fn(|b| (level(b, (target + (p[b] - top) * range).clamp(0.0, 120.0).min(p[b])) - l[b]).clamp(-90.0, 20.0));
        (0..=N / 2).map(|k| {
            let f = (k as f64 * bin).clamp(F[0], F[28]);
            let i = F.partition_point(|&v| v <= f).clamp(1, 28);
            let w = (f / F[i - 1]).ln() / (F[i] / F[i - 1]).ln();
            10f64.powf((g[i - 1] * (1.0 - w) + g[i] * w) / 20.0)
        }).collect()
    }).collect();
    spec.into_iter().map(|c| {
        let mut out = vec![0.0f64; len];
        for (j, (mut re, mut im)) in c.into_iter().enumerate() {
            for k in 0..N {
                let g = gains[j][k.min(N - k)];
                re[k] *= g;
                im[k] *= -g; // conjugate: the forward transform then goes back
            }
            fft(&mut re, &mut im);
            let from = j as isize * HOP as isize - (N - HOP) as isize;
            for i in 0..N {
                let k = from + i as isize;
                if k >= 0 && (k as usize) < len { out[k as usize] += re[i] * win[i] / N as f64 / 1.5; }
            }
        }
        out.into_iter().map(|v| v as f32).collect()
    }).collect()
}
