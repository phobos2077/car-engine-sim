//! cargo run --release --example shot [key=value ...]: one shot of the sawn-off shotgun, its numbers and its blast as text.
use engine_sim::{json::Json, shot};
fn main() {
    let mut j = Json::parse("{}").unwrap();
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
    eprintln!("rest {:.0} dB at 1 m", 20.0 * (s.rest.iter().fold(0f32, |a, v| a.max(v.abs())) as f64 / 2e-5).log10());
    for v in &s.blast { println!("{v:.2}"); }
}
