//! Finished shots for a game: recorded at a fixed level, louder is cut off.
use crate::json::Json;
use crate::{files, places, steel};

/// Name, environment, and where the ear is, counted from the muzzle (none: the shooter's).
pub struct Take { pub name: &'static str, pub place: &'static str, pub ear: Option<[f64; 3]> }
/// Far away the garage has no version: nobody hears 60 m inside one.
pub const TAKES: [Take; 5] = [
    Take { name: "desert", place: "desert", ear: None },
    Take { name: "street", place: "street", ear: None },
    Take { name: "garage", place: "garage", ear: None },
    Take { name: "desert_far", place: "desert", ear: Some([52.0, 0.15, -30.0]) },
    Take { name: "street_far", place: "street", ear: Some([3.0, 0.15, -59.9]) },
];

/// Straight to 0.8, then a round knee to 1: what a full recorder does.
fn full(v: f64) -> f64 { let a = v.abs(); v.signum() * if a < 0.8 { a } else { 1.0 - 0.2 * (-(a - 0.8) / 0.2).exp() } }

/// What a recorder that is full at `level` dB makes of `x` (Pa, 48 kHz), 1 = full.
pub fn recorded(x: impl Iterator<Item = f32>, level: f64) -> Vec<f32> {
    let x: Vec<f64> = x.map(|v| v as f64 / (2e-5 * 10f64.powf(level / 20.0))).collect();
    // cut at four times the rate, so that the new overtones do not fold back
    let mut four = vec![0.0; 4 * x.len()];
    let h: Vec<f64> = (-64i32..=64).map(|i| { let q = i as f64 / 4.0 * std::f64::consts::PI; (if i == 0 { 1.0 } else { q.sin() / q }) * (0.5 + 0.5 * (std::f64::consts::PI * i as f64 / 65.0).cos()) }).collect();
    for (i, v) in x.iter().enumerate() { for (k, h) in h.iter().enumerate() { if let Some(o) = (4 * i + k).checked_sub(64).and_then(|j| four.get_mut(j)) { *o += v * h; } } }
    four.iter_mut().for_each(|v| *v = full(*v));
    steel::down(&four)
}

/// `level`: dB at which the recorder is full. 48 kHz, starts with the sound, ends when it is 66 dB down.
pub fn take(gun: &Json, t: &Take, level: f64) -> Result<Vec<f32>, String> {
    let mut e = files::load("environments", t.place)?;
    e.set("secs", (if t.place == "garage" { 1.6 } else { 2.4 }).into())?;
    let list = |v: &[f64]| Json::Arr(v.iter().map(|&v| v.into()).collect());
    let from = [0.0, 1.5, e.nums("source").get(2).copied().filter(|_| t.place == "garage").unwrap_or(0.0)];
    let head = gun.nums("head");
    let d = t.ear.unwrap_or([head[0], head[1], head[2]]);
    let q = Json::obj(vec![("environment", e), ("source", "gun".into()), ("gun", gun.clone()), ("from", list(&from)), ("ear", list(&[from[0] + d[0], from[1] + d[1], from[2] + d[2]]))]);
    let b = places::answer(&q)?;
    let n = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
    let count = (b.len() - 4 - n) / 16;
    let y = recorded(b[4 + n..4 + n + 4 * count].chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())), level);
    let top = y.iter().fold(1e-9f32, |a, v| a.max(v.abs()));
    let first = y.iter().position(|v| v.abs() > 0.03 * top).unwrap_or(0).saturating_sub(24);
    let last = y.iter().rposition(|v| v.abs() > 5e-4 * top).unwrap_or(y.len() - 1);
    let fade = 2400.min(last - first);
    Ok((first..last).map(|i| (y[i] * 0.9).clamp(-1.0, 1.0) * ((last - i) as f32 / fade as f32).min(1.0) * ((i - first) as f32 / 16.0).min(1.0)).collect())
}
