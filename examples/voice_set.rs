//! Every vowel of a voice as its own WAV (one channel, 48 kHz), and what the folds do: cargo run --release --example voice_set voices/man.json out/set [orders as JSON] [vowels]
use engine_sim::{dsp, json::Json, voice};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let j = Json::parse(&std::fs::read_to_string(&a[0]).unwrap()).unwrap();
    let set = a.get(2).map_or(Json::obj(vec![]), |s| Json::parse(s).unwrap());
    let list = a.get(3).cloned().unwrap_or("A O U E I".into());
    let over = std::env::var("VOICE_OVER").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    let mut rows = std::thread::scope(|s| { let h: Vec<_> = list.split(' ').map(|n| {
        let (j, set, a) = (&j, &set, &a);
        s.spawn(move || {
            let x = voice::say(j, n, set, 1.6, over, 3).unwrap();
            let m: Vec<f32> = (0..x[0].len()).map(|i| x[0][i] + x[1][i] + x[2][i]).collect();
            let mid = &m[36000..m.len() - 40000];
            dsp::write_wav(std::path::Path::new(&format!("{}/{n}.wav", a[1])), &[&m], 48000, 0.8 / dsp::peak(&m)).unwrap();
            let mut v = voice::Voice::new(j, over, 3).unwrap();
            v.wish.take(set);
            v.wish.on = true;
            v.wish.shape = vec![(n.to_string(), 1.0)];
            v.block(36000);
            let (mut u, mut ar, mut gap) = (vec![], vec![], [9.0f32; 2]);
            for _ in 0..4800 {
                v.block(1);
                u.push(v.flow * 1e6);
                ar.push(v.folds.area * 1e6);
                let mut e = vec![];
                v.folds.show(&mut e);
                let k = v.folds.slices();
                for m in 0..2 { gap[m] = gap[m].min((e[m * k + k / 2] + e[(m + 2) * k + k / 2]) * 1e3); }
            }
            let (top, low) = (ar.iter().fold(0.0, |a: f64, &b| a.max(b)), ar.iter().fold(1e9, |a: f64, &b| a.min(b)));
            let open = ar.iter().filter(|&&a| a > low + 0.05 * (top - low)).count() as f64 / ar.len() as f64;
            let cut = u.windows(2).map(|w| (w[0] - w[1]) * 48.0).fold(0.0, f64::max);
            (n, format!("{n}: {:4.1} dB at 1 m | pitch {:5.1} (learnt {:.2}) flow mean {:3.0} max {:3.0} ml/s, cut off at {:4.0} l/s2 | area {low:.1}-{top:.1} mm2, open {:.2} of the time | overlap lower {:.2} upper {:.2} mm", 20.0 * (dsp::rms(mid) / 2e-5).log10(), v.pitch, v.learnt, u.iter().sum::<f64>() / u.len() as f64, u.iter().fold(0.0, |a: f64, &b| a.max(b)), cut, open, -gap[0], -gap[1]))
        })
    }).collect(); h.into_iter().map(|h| h.join().unwrap()).collect::<Vec<_>>() });
    rows.sort_by_key(|r| list.find(r.0));
    for r in rows { println!("{}", r.1); }
}
