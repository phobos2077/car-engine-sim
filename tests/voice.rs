//! The voice against theory and against what is measured on people. Run: cargo test --release --test voice
use engine_sim::dsp;
use engine_sim::json::Json;
use engine_sim::tract::{Mouth, Tube, Wall, C, MU, RHO};
use engine_sim::voice::{peaks, Voice};
use std::f64::consts::PI;

const HARD: Wall = Wall { m: 1e9, b: 0.0, k: 0.0 };
const SOFT: Wall = Wall { m: 15.4, b: 3500.0, k: 380000.0 };
const DT: f64 = 1.0 / 192e3;
fn data(name: &str) -> Json { Json::parse(&std::fs::read_to_string(format!("{}/voices/{name}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap() }
fn within(a: f64, b: f64, part: f64, what: &str) { assert!((a / b - 1.0).abs() < part, "{what}: {a:.4} against {b:.4}"); }
/// Flow out of the open end of an even tube after a puff at the closed one.
fn open_tube(len: f64, area: f64, wall: Wall, loss: f64, n: usize) -> Vec<f64> {
    let mut t = Tube::new(len, DT, wall, loss);
    t.shape(len, |_| area, 0.0);
    let mut m = Mouth::default();
    (0..n).map(|k| {
        t.press(&[]);
        t.push();
        t.q[0] = if k == 0 { 1e-3 } else { 0.0 };
        let n = t.n;
        t.q[n] = m.flow(t.q[n], t.p[n - 1], area, 0.5 * t.dx, DT);
        t.q[n]
    }).collect()
}
/// Pressure in an even tube closed at both ends that starts squeezed evenly.
fn closed(len: f64, area: f64, wall: Wall, loss: f64, first: impl Fn(f64) -> f64, n: usize) -> Vec<f64> {
    let mut t = Tube::new(len, DT, wall, loss);
    t.shape(len, |_| area, 0.0);
    for i in 0..t.n { t.p[i] = first((i as f64 + 0.5) / t.n as f64); }
    (0..n).map(|_| { t.press(&[]); t.push(); t.p[0] }).collect()
}
struct Take { sound: Vec<f32>, flow: Vec<f64>, area: Vec<f64>, pitch: f64, v: Voice }
fn sing(j: &Json, orders: &str, secs: f64, over: usize) -> Take {
    let mut v = Voice::new(j, over, 5).unwrap();
    v.wish.on = true;
    v.wish.shape = vec![("A".into(), 1.0)];
    v.wish.take(&Json::parse(orders).unwrap());
    v.block(28_800);
    let (mut sound, mut flow, mut area) = (vec![], vec![], vec![]);
    for _ in 0..(secs * 48e3) as usize {
        let x = v.block(1);
        sound.push(x[0][0] + x[1][0] + x[2][0]);
        flow.push(v.flow);
        area.push(v.folds.area);
    }
    // pitch: the middle of what the voice hears of itself
    let mut p: Vec<f64> = (0..15).map(|_| { v.block(960); v.pitch }).collect();
    p.sort_by(f64::total_cmp);
    Take { sound, flow, area, pitch: p[7], v }
}
fn db(x: &[f32]) -> f64 { 20.0 * (dsp::rms(x) / 2e-5).log10() }

#[test]
fn even_tube_sounds_where_theory_says() {
    let (l, a) = (0.17, 3e-4);
    let h = open_tube(l, a, HARD, 0.3, 32768);
    let p = peaks(&h, 1.0 / DT, 4000.0);
    // quarter waves of the tube with the air that moves along before a baffled opening
    let whole = l + 8.0 / (3.0 * PI) * (a / PI).sqrt();
    for (k, p) in p.iter().take(3).enumerate() { within(p.0, (2 * k + 1) as f64 * C / (4.0 * whole), 0.012, &format!("resonance {}", k + 1)); }
}
#[test]
fn walls_and_air_layer_damp_as_kirchhoff_says() {
    // first standing wave of a closed tube: how fast it dies
    let (l, a) = (0.35, 2e-4);
    for (k, loss) in [(1.0, 1.0), (4.0, 1.0)] {
        let x = closed(l, a, HARD, loss, |x| (k * PI * x).cos(), 19200);
        let f = k * C / (2.0 * l);
        let top = |a: usize| x[a..a + (2.0 / f / DT) as usize].iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let rate = (top(0) / top(9600)).ln() / (9600.0 * DT);
        let r = (a / PI).sqrt();
        let theory = 0.5 * (2.0 / r) * (2.0 * PI * f * MU / RHO / 2.0).sqrt() * (1.0 + 0.4 / 0.84);
        within(rate, theory, 0.22, &format!("damping at {f:.0} Hz"));
    }
}
/// A shut mouth and glottis: the air is a spring, the walls are the weight. Measured on men at 210 Hz (Hanna et al. 2016).
#[test]
fn shut_throat_swings_on_its_soft_walls() {
    let x = closed(0.17, 3.2e-4, SOFT, 5.0, |_| 100.0, 38400);
    let p = peaks(&x, 1.0 / DT, 600.0);
    let best = p.iter().filter(|p| p.0 > 100.0).max_by(|a, b| b.1.total_cmp(&a.1)).expect("a resonance");
    let round = (4.0 * PI * 3.2e-4f64).sqrt();
    let theory = (RHO * C * C * round / 3.2e-4 / SOFT.m).sqrt() / (2.0 * PI);
    within(best.0, theory, 0.08, "resonance of the walls");
    assert!((150.0..270.0).contains(&best.0), "{best:?}");
}
#[test]
fn vowels_have_their_resonances() {
    for who in ["man", "woman"] {
        let j = data(who);
        let mut v = Voice::new(&j, 4, 1).unwrap();
        for n in ["A", "O", "U", "E", "I"] {
            v.hold(j.f(&format!("vowels.{n}.length")), &j.nums(&format!("vowels.{n}.d")));
            let p: Vec<f64> = peaks(&v.answer_of_tract(6000), v.rate(), 6000.0).into_iter().filter(|p| p.0 > 180.0 && p.1 < 900.0).map(|p| p.0).collect();
            for (k, w) in j.nums(&format!("wanted.{n}")).iter().take(3).enumerate() { within(p[k], *w, 0.03, &format!("{who} {n} formant {}", k + 1)); }
        }
    }
}
/// The folds start by themselves, keep the pitch, close in every swing, and let through as much as people do.
#[test]
fn folds_swing_by_themselves() {
    for (who, pitch, mean, top, loud) in [("man", 110.0, 90.0..280.0, 200.0..550.0, 56.0..76.0), ("woman", 205.0, 60.0..230.0, 110.0..380.0, 52.0..72.0)] {
        let t = sing(&data(who), "{}", 0.5, 4);
        within(t.pitch, pitch, 0.05, &format!("{who}: pitch"));
        let m = 1e6 * t.flow.iter().sum::<f64>() / t.flow.len() as f64;
        let most = 1e6 * t.flow.iter().fold(0.0f64, |a, &b| a.max(b));
        assert!(mean.contains(&m) && top.contains(&most), "{who}: flow {m:.0}, at most {most:.0} ml/s");
        let (hi, lo) = t.area.iter().fold((0.0f64, 1.0f64), |a, &b| (a.0.max(b), a.1.min(b)));
        assert!(lo < 0.35 * hi, "{who}: the folds do not close, {:.1} to {:.1} mm2", lo * 1e6, hi * 1e6);
        // the flow is cut off faster than it grows: that makes the voice bright
        let step = |s: f64| t.flow.windows(2).map(|w| s * (w[1] - w[0])).fold(0.0f64, f64::max);
        assert!(step(-1.0) > 1.3 * step(1.0), "{who}: no sharp cut-off");
        assert!(loud.contains(&db(&t.sound)), "{who}: {:.1} dB at 1 m", db(&t.sound));
    }
}
#[test]
fn too_little_breath_gives_no_voice_and_more_is_louder() {
    let j = data("man");
    let x: Vec<f64> = [120.0, 450.0, 1000.0].iter().map(|p| db(&sing(&j, &format!("{{\"push\":{p}}}"), 0.3, 4).sound)).collect();
    assert!(x[0] < x[1] - 20.0, "{x:?}");
    assert!(x[2] > x[1] + 3.0, "{x:?}");
}
#[test]
fn pitch_follows_the_muscles() {
    for (who, list) in [("man", [90.0, 140.0, 210.0]), ("woman", [165.0, 260.0, 380.0])] {
        for p in list { within(sing(&data(who), &format!("{{\"pitch\":{p}}}"), 0.6, 4).pitch, p, 0.06, &format!("{who} at {p} Hz")); }
    }
}
/// What leaves the lungs leaves the body.
#[test]
fn air_is_neither_made_nor_lost() {
    let mut v = Voice::new(&data("man"), 4, 5).unwrap();
    v.wish.on = true;
    v.wish.shape = vec![("A".into(), 1.0)];
    v.wish.nose = 0.4;
    v.block(38_400);
    let (first, mut out) = (v.air, 0.0);
    for _ in 0..48_000 {
        v.block(1);
        let nose = &v.sides[v.sides.len() - 1].tube;
        out += (v.tract.q[v.tract.n] + nose.q[nose.n]) / 48e3;
    }
    // the walls of the airways give a little with every change of pressure
    within(out, first - v.air, 0.05, "air out of mouth and nose against air out of the lungs");
}
#[test]
fn light_grid_sounds_like_the_fine_one() {
    let j = data("man");
    let (a, b) = (sing(&j, "{\"unrest\":0}", 0.7, 4), sing(&j, "{\"unrest\":0}", 0.7, 2));
    assert!((db(&a.sound) - db(&b.sound)).abs() < 2.5, "{:.1} {:.1}", db(&a.sound), db(&b.sound));
}
/// Wild orders bend the voice but do not break it, and it fetches its breath by itself.
#[test]
fn stands_wild_orders() {
    std::thread::scope(|s| for who in ["man", "woman"] { for over in [2, 4] { s.spawn(move || {
        let mut v = Voice::new(&data(who), over, 9).unwrap();
        let mut r = engine_sim::noise::Rng::new(4 + over as u64);
        v.wish.breathe = true;
        for k in 0..60 {
            let n = ["A", "O", "U", "E", "I"];
            v.wish.on = r.uni() < 0.8;
            v.wish.shape = vec![(n[(r.uni() * 5.0) as usize].into(), 1.0), (n[(r.uni() * 5.0) as usize].into(), r.uni())];
            v.wish.take(&Json::parse(&format!("{{\"pitch\":{},\"push\":{},\"gap\":{},\"body\":{},\"nose\":{},\"unrest\":{}}}", 60.0 + 500.0 * r.uni(), 2500.0 * r.uni(), -0.3 + 2.0 * r.uni(), r.uni(), r.uni(), 4.0 * r.uni())).unwrap());
            let x = v.block(9_600);
            let top = x.iter().map(|x| dsp::peak(x)).fold(0.0, f32::max);
            assert!(top.is_finite() && top < 60.0, "{who}, grid {over}, order {k}: {top} Pa, {:?}", v.wish);
        }
        assert!(v.air > 0.0, "{who}: lungs at {:.2} l", v.air * 1e3);
    }); } });
}
#[test]
fn breath_comes_back() {
    let t = sing(&data("man"), "{\"push\":900}", 0.1, 2);
    let mut v = t.v;
    v.wish.breathe = true;
    v.air = 3e-4;
    let mut secs = 0.0;
    while secs < 6.0 && (v.air < 2e-3) { v.block(4_800); secs += 0.1; }
    assert!(v.air >= 2e-3, "only {:.2} l after 6 s", v.air * 1e3);
}

/// Levels (dB) of mouth and nose every 10 ms, and the share of the loudest 10 ms above 4 kHz of the mouth.
fn spoken(who: &str, text: &str, over: usize) -> [Vec<f32>; 3] { engine_sim::voice::say(&data(who), text, &Json::obj(vec![]), 0.0, over, 1).unwrap() }
fn steps(x: &[f32]) -> Vec<f64> { x.chunks(480).map(db).collect() }
fn sharp(x: &[f32]) -> Vec<f64> { let d: Vec<f32> = x.windows(3).map(|w| w[0] - 2.0 * w[1] + w[2]).collect(); steps(&d) }

#[test]
fn shut_lips_silence_the_mouth_and_leave_the_nose() {
    for who in ["man", "woman"] {
        // the vowel before is over at 0.28 s, the lips are shut for at least 50 ms after that
        let (m, p) = (spoken(who, "AMA", 4), spoken(who, "APA", 4));
        let (mouth, nose, stop) = (steps(&m[0]), steps(&m[1]), steps(&p[0]));
        let k = (30..45).min_by(|&a, &b| mouth[a].total_cmp(&mouth[b])).unwrap();
        let loud = mouth.iter().cloned().fold(-99.0, f64::max);
        assert!(mouth[k] < loud - 40.0, "{who}: M, mouth {:.0} dB of {loud:.0}", mouth[k]);
        assert!(nose[k] > loud - 20.0, "{who}: M, nose {:.0} dB of {loud:.0}", nose[k]);
        assert!(stop[30..45].iter().cloned().fold(99.0, f64::min) < loud - 40.0, "{who}: P is not silent");
        assert!(steps(&p[1])[25..60].iter().all(|&n| n < loud - 30.0), "{who}: P through the nose");
        // and the voice is back
        assert!(stop[45..70].iter().cloned().fold(-99.0, f64::max) > loud - 6.0, "{who}: no voice after P");
    }
}

#[test]
fn hisses_are_sharp_and_differ() {
    for who in ["man", "woman"] {
        let top = |t: &str| { let x = spoken(who, t, 4); let k = sharp(&x[0]); let a = steps(&x[0]); (30..45).map(|i| k[i] - a[i]).fold(-99.0, f64::max) };
        let (s, sh, f, m) = (top("ASA"), top("ASHA"), top("AFA"), top("ALA"));
        assert!(s > sh + 1.0 && sh > m + 10.0 && f > m + 5.0, "{who}: S {s:.0}, SH {sh:.0}, F {f:.0}, L {m:.0} dB");
    }
}

#[test]
fn every_consonant_can_be_said_with_every_vowel() {
    let names: Vec<String> = engine_sim::speech::sounds(&data("man")).unwrap().into_iter().map(|s| s.name).collect();
    assert!(names.len() >= 18);
    std::thread::scope(|s| for who in ["man", "woman"] { for v in ["A", "O", "U", "E", "I"] { let names = &names; s.spawn(move || {
        for over in [2, 4] {
            let text: String = names.iter().map(|c| format!("{v}{c}")).collect::<String>() + v;
            let x = spoken(who, &text, over);
            assert!(x.iter().flatten().all(|s| s.is_finite()), "{who} {text}");
            // nothing bursts, the voice goes on to the end
            let mouth = steps(&x[0]);
            let end = &mouth[mouth.len() - 70..mouth.len() - 40];
            assert!(dsp::peak(&x[0]) < 3.0, "{who} {text}: {} Pa", dsp::peak(&x[0]));
            assert!(end.iter().cloned().fold(-99.0, f64::max) > 40.0, "{who} {text}: silent at the end");
        }
    }); } });
}

#[test]
fn letters_are_read_as_written() {
    assert!(spoken("man", "мама", 2) == spoken("man", "MAMA", 2));
    let e = engine_sim::voice::say(&data("man"), "MAQA", &Json::obj(vec![]), 0.0, 2, 1).unwrap_err();
    assert!(e.contains('Q'), "{e}");
    assert!(engine_sim::voice::say(&data("man"), " .", &Json::obj(vec![]), 0.0, 2, 1).is_err());
}

#[test]
fn words_wait_for_the_breath() {
    // forty seconds without a place to breathe, sung loudly: the singer stops between two words, quickly, and leaves none out
    let song = Json::parse(&format!("{{\"bpm\": 60, \"notes\": \"{}\"}}", vec!["C4"; 40].join(" "))).unwrap();
    let text = (0..40).map(|k| ["ма", "ла", "на", "ра"][k % 4]).collect::<Vec<_>>().join(" ");
    std::thread::scope(|s| for who in ["man", "woman"] { let (song, text) = (&song, &text); s.spawn(move || {
        let mut v = Voice::new(&data(who), 2, 1).unwrap();
        v.wish.breathe = true;
        v.wish.push *= 1.6;
        v.sing(song, text).unwrap();
        let (mut said, mut breaths, mut long, mut secs) = (vec![], 0, 0.0f64, 0.0);
        let mut left = v.left();
        while v.left() > 0.0 {
            v.block(480);
            assert!(v.air > 2.4e-4, "{who} runs out of air");
            if !v.saying.is_empty() && said.last() != Some(&v.saying) { said.push(v.saying.clone()); }
            // while the words wait, their end comes no nearer
            if left - v.left() < 0.005 { if secs == 0.0 { breaths += 1; } secs += 0.01; long = long.max(secs); } else { secs = 0.0; }
            left = v.left();
        }
        assert_eq!(said.len(), 40, "{who}");
        assert!((1..=8).contains(&breaths) && long < 1.3, "{who}: {breaths} breaths, the longest {long:.2} s");
    }); });
}

#[test]
fn round_lips_and_a_high_tongue_do_not_swallow_the_hiss() {
    // SH and CH between or before U, O and I against the same with A: 2 to 4 kHz, where they are told from F
    for who in ["man", "woman"] {
        let loud = |t: &str| { let x = whole(&spoken(who, t, 4)); x[9600..].chunks(1440).filter(|c| band(c, 1500.0, 9000.0) > band(c, 80.0, 900.0)).map(|c| band(c, 2000.0, 4000.0)).fold(-99.0, f64::max) };
        for (round, open) in [("УШУ", "АША"), ("УЧУ", "АЧА"), ("ОЧО", "АЧА"), ("ИЧИ", "АЧА"), ("ЧИ", "ЧА"), ("ЧЕРТО́ВСКИ", "ЧА")] {
            let (r, o) = (loud(round), loud(open));
            assert!(r > o - 9.0, "{who}: {round} {r:.0} dB, {open} {o:.0} dB");
        }
    }
}

/// Energy (dB) between two frequencies.
fn band(x: &[f32], from: f64, to: f64) -> f64 {
    let n = 8192;
    let mut re: Vec<f64> = (0..n).map(|i| if i < x.len() { x[i] as f64 * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / x.len().min(n) as f64).cos()) } else { 0.0 }).collect();
    let mut im = vec![0.0; n];
    dsp::fft(&mut re, &mut im);
    let k = |f: f64| (f / 48e3 * n as f64) as usize;
    10.0 * (k(from)..k(to)).map(|i| re[i] * re[i] + im[i] * im[i]).sum::<f64>().log10()
}
fn whole(x: &[Vec<f32>; 3]) -> Vec<f32> { (0..x[0].len()).map(|i| x[0][i] + x[1][i] + x[2][i]).collect() }
fn part(x: &[f32], from: f64, to: f64) -> &[f32] { &x[(from * 48e3) as usize..(to * 48e3) as usize] }

#[test]
fn hum_of_m_and_n_is_low_and_l_is_not() {
    // recorded: 500 to 1500 Hz lies 14 to 30 dB below the lowest band of a hum
    for who in ["man", "woman"] {
        let low = |t: &str| { let x = whole(&spoken(who, t, 4)); let c = part(&x, 0.365, 0.43); band(c, 80.0, 400.0) - band(c, 500.0, 1500.0) };
        let (m, n, l) = (low("AMA"), low("ANA"), low("ALA"));
        assert!(m > 12.0 && n > 12.0 && l < m - 6.0 && l < n - 6.0, "{who}: M {m:.0}, N {n:.0}, L {l:.0} dB");
    }
}

#[test]
fn voiced_sounds_at_the_start_are_heard() {
    // the folds must swing for a while before the mouth opens
    for who in ["man", "woman"] { for t in ["VA", "LA", "MA", "NA", "ZA"] {
        let x = whole(&spoken(who, t, 4));
        let e = steps(&x);
        let loud = e.iter().cloned().fold(-99.0, f64::max);
        let voice = e.iter().position(|&v| v > loud - 32.0).unwrap();
        let open = e.iter().position(|&v| v > loud - 5.0).unwrap();
        assert!(open >= voice + 4, "{who} {t}: voice at {voice}, open at {open}");
    } }
}

#[test]
fn r_beats() {
    for who in ["man", "woman"] {
        let x = whole(&spoken(who, "ARA", 4));
        // 6 ms windows over the consonant; gaps are at least 12 dB below what is around
        let e: Vec<f64> = part(&x, 0.20, 0.42).chunks(288).map(|c| band(c, 500.0, 3500.0)).collect();
        let top = e.iter().cloned().fold(-99.0, f64::max);
        let gaps = (1..e.len()).filter(|&i| e[i] < top - 12.0 && e[i - 1] >= top - 12.0).count();
        assert!(gaps >= 2, "{who}: {gaps} beats, {e:.0?}");
    }
}

#[test]
fn songs_are_in_tune_and_breath_lasts() {
    let song = Json::parse(include_str!("../phrases/anthem_ussr.json")).unwrap();
    std::thread::scope(|s| for who in ["man", "woman"] { let song = &song; s.spawn(move || {
        let j = data(who);
        let mut v = Voice::new(&j, 2, 1).unwrap();
        // twice through, so that the breath must be won back
        v.sing(song, &vec!["la"; 180].join(" ")).unwrap();
        // the last line: lowest and highest are known
        let mut sung = vec![];
        let ends = v.left();
        assert!((130.0..180.0).contains(&ends), "{ends} s");
        let mut last = vec![];
        while v.left() > 0.0 {
            let x = v.block(960);
            if v.wish.on && v.pitch > 0.0 { sung.push(v.pitch); }
            if (0.7..2.0).contains(&v.left()) { last.push(v.pitch); }
            assert!(x[0].iter().all(|s| s.is_finite()));
            assert!(v.air > 3e-4, "{who} runs out of air {:.0} s before the end", v.left());
        }
        let base = j.f_or("pitch", 0.0) * song.f_or("low", 1.0) * j.f_or("sings", 1.0);
        assert!(sung.len() as f64 * 0.02 > 0.75 * ends, "{who}: voice for {} s only", sung.len() as f64 * 0.02);
        // (the highest note is held for 5 % of the time, the lowest for 4 %)
        sung.sort_by(f64::total_cmp);
        within(sung[sung.len() * 97 / 100], base * 2f64.powf(17.0 / 12.0), 0.03, "highest note");
        within(sung[sung.len() * 2 / 100], base, 0.05, "lowest note");
        // the song ends an octave above its lowest note
        within(last.iter().sum::<f64>() / last.len() as f64, base * 2.0, 0.02, "last note");
    }); });
    let v = |w: &str| Voice::new(&data("man"), 2, 1).unwrap().sing(&song, w);
    assert!(v("Ля ля в лес").is_ok() && v("с в к").is_err());
    let mut bad = song.clone();
    bad.set("notes", Json::Str("H4/1".into())).unwrap();
    assert!(Voice::new(&data("man"), 2, 1).unwrap().sing(&bad, "").is_err());
}
