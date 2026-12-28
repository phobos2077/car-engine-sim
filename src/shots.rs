//! Finished shots for a game: recorded at a fixed level, louder is cut off.
use crate::json::Json;
use crate::{files, places, steel};

/// One file to make. The game that wants it keeps the list (a recipe); the simulator knows no games.
pub struct Take { pub file: String, pub gun: Json, pub place: Json, pub from: [f64; 3], pub ear: [f64; 3], pub level: f64 }

const KEYS: [&str; 9] = ["file", "gun", "place", "from", "ear", "secs", "level", "set", "note"];

/// Keys of a file: `gun`, `place` (names or .json files), `file` (name without .wav), `from` (muzzle, m), `ear` (counted from the
/// muzzle; without: the shooter's), `secs`, `level` (dB at which the recorder is full), `set` ({"gun.barrel": 0.4, "place.secs": 2}).
pub fn read(j: &Json) -> Result<Take, String> {
    if let Json::Obj(m) = j { if let Some(k) = m.keys().find(|k| !KEYS.contains(&k.as_str())) { return Err(format!("`{k}` is no key of a shot; known: {}", KEYS.join(", "))); } }
    let word = |k: &str| j.at(k).and_then(|v| v.str()).ok_or(format!("a shot needs `{k}`"));
    let three = |k: &str| j.at(k).map(|v| { let n: Vec<f64> = v.arr().iter().filter_map(|v| v.num()).collect(); n.try_into().map_err(|_| format!("`{k}`: three numbers")) }).transpose();
    let number = |k: &str, d: f64| j.at(k).map_or(Ok(d), |v| v.num().ok_or(format!("`{k}`: a number")));
    let (gun, place) = (word("gun")?, word("place")?);
    let mut both = Json::obj(vec![("gun", files::load("guns", gun)?), ("place", files::load("environments", place)?)]);
    if let Some(Json::Obj(m)) = j.at("set") {
        for (k, v) in m {
            if both.at(k).is_none() { return Err(format!("`{k}` is not in the file; write gun.<name> or place.<name>")); }
            both.set(k, v.clone())?;
        }
    }
    let (gun_j, mut place_j) = (both.at("gun").unwrap().clone(), both.at("place").unwrap().clone());
    place_j.set("secs", number("secs", place_j.f_or("secs", 2.0))?.into())?;
    let head: [f64; 3] = gun_j.nums("head").try_into().map_err(|_| "the gun's `head`: three numbers")?;
    let file = j.at("file").and_then(|v| v.str()).map_or(format!("{gun}_{place}"), String::from);
    Ok(Take { file, gun: gun_j, place: place_j, from: three("from")?.unwrap_or([0.0, 1.5, 0.0]), ear: three("ear")?.unwrap_or(head), level: number("level", 103.0)? })
}

/// A recipe: {"level": .., "files": [{..}, ..]}. What stands beside `files` counts for all of them, `over` (command line) beats both.
pub fn recipe(j: &Json, over: &Json) -> Result<Vec<Take>, String> {
    let (Json::Obj(all), Json::Obj(over)) = (j, over) else { return Err("a recipe is an object".into()) };
    let one = |own: &Json| {
        let Json::Obj(own) = own else { return Err("`files`: a list of objects".to_string()) };
        let mut m = all.clone();
        m.remove("files");
        for (k, v) in own.iter().chain(over) {
            match (m.get_mut(k), v) { (Some(Json::Obj(a)), Json::Obj(b)) => a.extend(b.clone()), _ => { m.insert(k.clone(), v.clone()); } }
        }
        read(&Json::Obj(m))
    };
    match all.get("files") { Some(f) => f.arr().iter().map(one).collect(), None => Ok(vec![one(&Json::obj(vec![]))?]) }
}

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

/// 48 kHz, starts with the sound, ends when it is 66 dB down.
pub fn take(t: &Take) -> Result<Vec<f32>, String> {
    let list = |v: &[f64]| Json::Arr(v.iter().map(|&v| v.into()).collect());
    let (from, d) = (t.from, t.ear);
    let q = Json::obj(vec![("environment", t.place.clone()), ("source", "gun".into()), ("gun", t.gun.clone()), ("from", list(&from)), ("ear", list(&[from[0] + d[0], from[1] + d[1], from[2] + d[2]]))]);
    let b = places::answer(&q)?;
    let n = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
    let count = (b.len() - 4 - n) / 16;
    let y = recorded(b[4 + n..4 + n + 4 * count].chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())), t.level);
    let top = y.iter().fold(1e-9f32, |a, v| a.max(v.abs()));
    let first = y.iter().position(|v| v.abs() > 0.03 * top).unwrap_or(0).saturating_sub(24);
    let last = y.iter().rposition(|v| v.abs() > 5e-4 * top).unwrap_or(y.len() - 1);
    let fade = 2400.min(last - first);
    Ok((first..last).map(|i| (y[i] * 0.9).clamp(-1.0, 1.0) * ((last - i) as f32 / fade as f32).min(1.0) * ((i - first) as f32 / 16.0).min(1.0)).collect())
}
