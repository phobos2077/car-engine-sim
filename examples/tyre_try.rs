use engine_sim::{dsp, json::Json, tyre};
fn main() {
    let t = Json::parse(&std::env::args().nth(1).unwrap_or("{}".into())).unwrap();
    for v in [8.0, 14.0, 22.0, 32.0, 45.0] {
        let (x, rate) = tyre::roll(&t, v, 75, 1 << 18, 5);
        let y: Vec<f32> = x.iter().map(|v| *v as f32).collect();
        let th = dsp::thirds(&y, rate);
        let aw = |f: f64| { let q = f * f; let r = 12194f64.powi(2) * q * q / ((q + 20.6f64.powi(2)) * ((q + 107.7f64.powi(2)) * (q + 737.9f64.powi(2))).sqrt() * (q + 12194f64.powi(2))); 20.0 * r.log10() + 2.0 };
        let tot = |a: bool| 10.0 * th.iter().map(|b| 10f64.powf((b.1 + if a { aw(b.0) } else { 0.0 }) / 10.0)).sum::<f64>().log10();
        let off = 20.0 * (dsp::rms(&y) / 2e-5).log10() - tot(false);
        let oct: Vec<String> = [63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0].iter().map(|c: &f64| format!("{:.0}", off + 10.0 * th.iter().filter(|b| b.0 > c / 1.45 && b.0 < c * 1.38).map(|b| 10f64.powf(b.1 / 10.0)).sum::<f64>().log10())).collect();
        println!("{v:4} m/s {rate:.0}  {:.0} dB {:.0} dBA at 1 m;  four tyres at 7.5 m: {:.0} dBA;  octaves {}", tot(false) + off, tot(true) + off, tot(true) + off + 6.0 - 17.5, oct.join(" "));
        dsp::write_wav(std::path::Path::new(&format!("out/tyre_{v}.wav")), &[&y], rate as u32, 0.5 / dsp::peak(&y)).unwrap();
    }
}
