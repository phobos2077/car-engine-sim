//! cargo run --release --example shot [gun] [key=value ...]: one shot, its numbers and its blast as text.
use engine_sim::{action, shot, steel};
fn main() {
    let name = std::env::args().nth(1).filter(|a| !a.contains('=')).unwrap_or("shotgun".into());
    let mut j = engine_sim::files::load("guns", &name).unwrap();
    for a in std::env::args().skip(1) { if let Some((k, v)) = a.split_once('=') { j.set(k, v.parse::<f64>().unwrap().into()).unwrap(); } }
    let t = std::time::Instant::now();
    let g = shot::Gun::new(&j).unwrap();
    let s = shot::fire(&g, 0.03);
    let db = |p: f64| 20.0 * (p.abs().max(1e-9) / 2e-5).log10();
    let peak = |x: &[f64]| x.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    eprintln!("{:.2} s; {:.0} m/s, breech {:.0} MPa, at the muzzle {:.1} MPa, out after {:.2} ms, burnt {:.0} %", t.elapsed().as_secs_f64(), s.speed, s.top / 1e6, s.last / 1e6, s.out * 1e3, s.burnt * 100.0);
    let i = s.blast.iter().position(|p| *p > 0.3 * peak(&s.blast)).unwrap_or(0);
    let plus = s.blast[i..].iter().position(|p| *p < 0.0).unwrap_or(0);
    eprintln!("mean blast at 0.6 m: {:.0} dB, positive for {:.2} ms", db(peak(&s.blast)), plus as f64 / shot::RATE * 1e3);
    for (n, c, r) in [("ahead 1 m", 1.0, 1.0), ("beside 1 m", 0.0, 1.0), ("ear 0.8 m", -0.95, 0.8), ("behind 1 m", -1.0, 1.0), ("beside 10 m", 0.0, 10.0), ("beside 50 m", 0.0, 50.0)] {
        let w = shot::blast_at(&s, c, r, 192e3); eprintln!("{n:12} {:.1} dB", db(peak(&w) / r));
    }
let level = |x: &[f32], a: f64, b: f64| { let y = &x[(a * 48e3) as usize..((b * 48e3) as usize).min(x.len())]; db((y.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / y.len() as f64).sqrt()) };
    let top = |x: &[f32]| db(x.iter().fold(0f32, |a, v| a.max(v.abs())) as f64);
    eprintln!("jet {:.0} dB at 1 m, gap {:.0}", top(&s.jet), if s.leak.is_empty() { 0.0 } else { top(&s.leak) });
    if std::env::var("QUICK").is_ok() { for v in &s.blast { println!("{v}"); } return; }
    let c = action::cycle(&g, &j, &s);
    if c.home > 0.0 { eprintln!("carrier {:.1} m/s, home after {:.0} ms, vent {:.0} dB", c.speed, c.home * 1e3, top(&c.vent)); for k in &c.knocks { eprintln!("  {:.1} ms {:.2} N s", k.t * 1e3, k.push); } }
    for fired in [true, false] { for (k, v) in [("", 0.0), ("only", 1.0), ("only", 2.0), ("only", 3.0), ("only", 4.0), ("only", 5.0), ("rough", 0.0), ("rough", 3e-5), ("crooked", 0.0), ("oval", 0.0)] {
        let mut j = j.clone();
        let part = ["", "bend", "pull", "wall", "back", "loose"][if k == "only" { v as usize } else { 0 }];
        if k == "only" { j.set(k, part.into()).unwrap(); } else if !k.is_empty() { j.set(k, v.into()).unwrap(); }
        let idle = shot::dry(&g);
        let m = steel::ring(&g, &j, if fired { &s } else { &idle }, if fired { &c.knocks } else { &[] }, 0.3, fired);
        eprintln!("{} {k:8}{part:6}{v:8} peak {:.0} dB; rms 0-3 ms {:.0}, 3-6 {:.0}, 6-12 {:.0}, 20-40 {:.0}, 80-120 {:.0}; recoil {:.1} m/s", if fired { "fired" } else { "dry  " }, top(&m.sound), level(&m.sound, 0.0, 0.003), level(&m.sound, 0.003, 0.006), level(&m.sound, 0.006, 0.012), level(&m.sound, 0.02, 0.04), level(&m.sound, 0.08, 0.12), m.recoil);
    } }

    for v in &s.blast { println!("{v:.2}"); }
}
