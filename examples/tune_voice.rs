//! Fits throat and mouth of every vowel to wished resonances: cargo run --release --example tune_voice voices/man.json
//! Wishes stand in the file: wanted: {"length": .., "A": [f1, f2, f3, f4], ..}. The shape is the mean throat plus the two modes of real vowels plus small smooth changes; costs keep
//! it near a real one. Writes the vowels back into the file.
use engine_sim::{json::Json, voice};
use std::f64::consts::PI;

struct Base { mean: Vec<f64>, one: Vec<f64>, two: Vec<f64>, len: f64, wide: f64 }
impl Base {
    /// x: two modes, length (%), six smooth changes (%)
    fn shape(&self, x: &[f64]) -> (f64, Vec<f64>) {
        let n = self.mean.len();
        let d = (0..n).map(|i| {
            let s = (i as f64 + 0.5) / n as f64;
            let fine: f64 = (0..6).map(|k| x[3 + k] * 0.05 * ((k + 1) as f64 * PI * s).cos()).sum();
            // the larynx tube keeps its width
            let free = ((s - 0.08) / 0.08).clamp(0.0, 1.0);
            ((self.mean[i] + self.wide * 10.0 * (x[0] * self.one[i] + x[1] * self.two[i])).max(1.0) * (fine * free).exp()).clamp(2.2, 30.0)
        }).collect();
        (self.len * (1.0 + 0.02 * x[2]), d)
    }
}
fn cost(v: &mut voice::Voice, b: &Base, x: &[f64], want: &[f64]) -> (f64, Vec<(f64, f64)>) {
    let (len, d) = b.shape(x);
    if !(0.931..1.12).contains(&(len / b.len)) { return (1e3, vec![]); }
    v.hold(len, &d);
    let p: Vec<(f64, f64)> = voice::peaks(&v.answer_of_tract(6000), v.rate(), 6000.0).into_iter().filter(|p| p.0 > 180.0 && p.1 < 900.0).collect();
    let mut c = 0.0;
    for (k, w) in want.iter().enumerate() {
        let f = p.get(k).map_or(9e3, |p| p.0);
        c += [1.0, 1.0, 0.6, 0.15][k.min(3)] * (f / w).ln().powi(2) * 2e3;
    }
    c += 0.03 * (x[0].powi(2) + x[1].powi(2)) / 9.0 + 0.15 * x[2].powi(2) + 0.12 * x[3..].iter().map(|v| v * v).sum::<f64>();
    // too narrow a place blows and hisses
    c += d.iter().map(|&d| (3.6 - d).max(0.0).powi(2)).sum::<f64>() * 0.5;
    (c, p)
}
/// Nelder, Mead.
fn least(mut f: impl FnMut(&[f64]) -> f64, x0: &[f64], step: &[f64], most: usize) -> (f64, Vec<f64>) {
    let n = x0.len();
    let mut s: Vec<(f64, Vec<f64>)> = (0..=n).map(|i| { let mut x = x0.to_vec(); if i > 0 { x[i - 1] += step[i - 1]; } (f(&x), x) }).collect();
    for _ in 0..most {
        s.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mid: Vec<f64> = (0..n).map(|k| s[..n].iter().map(|p| p.1[k]).sum::<f64>() / n as f64).collect();
        let at = |t: f64| -> Vec<f64> { (0..n).map(|k| mid[k] + t * (s[n].1[k] - mid[k])).collect() };
        let (r, e, c) = (at(-1.0), at(-2.0), at(0.5));
        let fr = f(&r);
        if fr < s[0].0 { let fe = f(&e); s[n] = if fe < fr { (fe, e) } else { (fr, r) }; }
        else if fr < s[n - 1].0 { s[n] = (fr, r); }
        else {
            let fc = f(&c);
            if fc < s[n].0 { s[n] = (fc, c); } else { let b = s[0].1.clone(); for p in &mut s[1..] { for k in 0..n { p.1[k] = 0.5 * (p.1[k] + b[k]); } p.0 = f(&p.1); } }
        }
    }
    s.sort_by(|a, b| a.0.total_cmp(&b.0));
    s.swap_remove(0)
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut j = Json::parse(&std::fs::read_to_string(&a[0]).unwrap()).unwrap();
    let t = j.at("wanted").expect("wanted").clone();
    let base = Base { mean: j.nums("vowels.neutral.d"), one: j.nums("modes.one"), two: j.nums("modes.two"), len: t.f_or("length", j.f("vowels.neutral.length")), wide: j.f_or("modes.scale", 1.0) };
    // one grid for all vowels, the same as the voice will have
    j.set("tract.shortest", Json::Num((base.len * 0.93 * 1e4).round() / 1e4)).unwrap();
    let light = j.clone();
    let Json::Obj(m) = &t else { panic!("targets expected") };
    let done: Vec<(String, f64, Vec<f64>)> = std::thread::scope(|s| {
        let h: Vec<_> = m.iter().filter(|(n, _)| *n != "length").map(|(n, w)| {
            let (light, base) = (&light, &base);
            let want: Vec<f64> = w.arr().iter().filter_map(|v| v.num()).collect();
            s.spawn(move || {
                let mut v = voice::Voice::new(light, 4, 1).unwrap();
                // where among the real vowels to begin
                let mut first: Vec<(f64, Vec<f64>)> = vec![];
                for p in -6..=6 { for q in -6..=6 { let mut x = vec![0.0; 9]; x[0] = p as f64 * 0.95; x[1] = q as f64 * 0.7; first.push((cost(&mut v, base, &x, &want).0, x)); } }
                first.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut fine = voice::Voice::new(light, 4, 1).unwrap();
                let best = first[..4].iter().map(|x| least(|x| cost(&mut fine, base, x, &want).0, &x.1, &[0.4, 0.4, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0], 260)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                let (c, p) = cost(&mut fine, base, &best.1, &want);
                println!("{n} cost {c:.2} want {want:?} got {} | {}", p.iter().map(|p| format!("{:.0}({:.0})", p.0, p.1)).collect::<Vec<_>>().join(" "), best.1.iter().map(|v| format!("{v:.2}")).collect::<Vec<_>>().join(" "));
                let (l, d) = base.shape(&best.1);
                (n.clone(), l, d)
            })
        }).collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    });
    j.set("vowels.neutral.length", Json::Num(base.len)).unwrap();
    for (n, l, d) in done {
        let v = Json::obj(vec![("length", Json::Num((l * 1e5).round() / 1e5)), ("d", Json::Arr(d.iter().map(|d| Json::Num((d * 100.0).round() / 100.0)).collect()))]);
        j.set(&format!("vowels.{n}"), v).unwrap();
    }
    std::fs::write(&a[0], neat(&j, 0) + "\n").unwrap();
}
/// JSON to read: objects over lines, lists in one.
fn neat(j: &Json, d: usize) -> String {
    match j {
        Json::Obj(m) if d < 3 && !m.is_empty() => format!("{{\n{}\n{}}}", m.iter().map(|(k, v)| format!("{}{}: {}", "  ".repeat(d + 1), Json::from(k.as_str()).text(), neat(v, d + 1))).collect::<Vec<_>>().join(",\n"), "  ".repeat(d)),
        j => j.text(),
    }
}
