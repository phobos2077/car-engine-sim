//! What the shots taught the engine: hard metal parts and street echoes that blur.
use engine_sim::json::Json;
use engine_sim::listen::{mix, stems, Listener, Place};
use engine_sim::sim::{run, Grid};
use engine_sim::{files, places};

/// Share of the sound above about 5 kHz, from the slope of the wave (dB).
fn treble(x: &[f32]) -> f64 {
    let (mut a, mut b) = (0.0, 0.0);
    for w in x.windows(3) { a += (w[1] as f64).powi(2); b += (w[0] as f64 - 2.0 * w[1] as f64 + w[2] as f64).powi(2); }
    10.0 * (b / a).log10()
}

/// The new parts add ticks at idle and leave the rest of the engine as it was.
#[test]
fn hard_parts_tick() {
    let eng = files::load("engines", "fastback_raw").unwrap();
    let mut sc = files::load("scenarios", "idle").unwrap();
    sc.set("duration", 1.2.into()).unwrap();
    let one = |hard: f64| {
        let mut e = eng.clone();
        e.set("mech.hard", hard.into()).unwrap();
        let t = run(&e, &sc, Grid { over: 1, dx: 0.035 }, 1, &|_| {}).unwrap();
        let l = Listener { place: Place::Street, ..Listener::read(&e, &sc) };
        stems(&t, &e, l)
    };
    let (on, off) = std::thread::scope(|s| { let a = s.spawn(|| one(0.0)); (one(1.0), a.join().unwrap()) });
    let get = |s: &Vec<engine_sim::listen::Stem>, n: &str| s.iter().find(|s| s.name == n).unwrap().ear[0].clone();
    assert_eq!(get(&on, "exhaust"), get(&off, "exhaust"));
    let (a, b) = (treble(&get(&off, "mech")), treble(&get(&on, "mech")));
    println!("treble of the metal {a:.0} dB, with hard parts {b:.0} dB");
    assert!(b > a + 8.0);
    assert!(mix(&on)[0].iter().all(|v| v.is_finite()));
}

/// The street's echoes go on, fall, and have no single late cracks.
#[test]
fn street_echo_is_a_wash() {
    let h = places::street([0.9, 0.27, 0.8], [-3.6, 1.6, 2.6], 0.9);
    let e = |a: f64, b: f64| h[(a * 48e3) as usize..(b * 48e3) as usize].iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
    let (early, mid, late) = (e(0.02, 0.12), e(0.2, 0.3), e(0.5, 0.6));
    println!("echo energy {early:.2e} {mid:.2e} {late:.2e}");
    assert!(early > 5.0 * mid && mid > 5.0 * late && late > 0.0);
    let l: Vec<f64> = h[9600..33_600].chunks(240).map(|c| 10.0 * (c.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() + 1e-20).log10()).collect();
    let jump = (l.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f64>() / l.len() as f64 / 2.0).sqrt();
    println!("jumps {jump:.1} dB");
    assert!(jump < 2.5);
}

/// The healthy engine is lumpy where the raw one stumbles, and its shield keeps still.
#[test]
fn muscle_engine_is_healthy() {
    let one = |name: &str| {
        let e = files::load("engines", name).unwrap();
        let sc = Json::parse(r#"{"title":"t","duration":4,"start":{"rpm":850,"warm":2},"tracks":{"throttle":[[0,0]],"rpm":[[0,850]]}}"#).unwrap();
        let t = run(&e, &sc, Grid { over: 1, dx: 0.035 }, 1, &|_| {}).unwrap();
        let x = &stems(&t, &e, Listener { place: Place::Open, ..Listener::read(&e, &sc) })[0].ear[0];
        // level of every firing, then how much the same cylinder's firings differ
        let n = 48e3 * 120.0 / 850.0 / 8.0;
        let l: Vec<f64> = (8..(x.len() as f64 / n) as usize - 1).map(|k| 10.0 * x[(k as f64 * n) as usize..((k + 1) as f64 * n) as usize].iter().map(|v| (*v as f64).powi(2)).sum::<f64>().log10()).collect();
        let odd = (0..8).map(|c| { let v: Vec<f64> = l.iter().skip(c).step_by(8).copied().collect(); let m = v.iter().sum::<f64>() / v.len() as f64; (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt() }).sum::<f64>() / 8.0;
        (odd, t.knocks)
    };
    let ((a, k), (b, _)) = std::thread::scope(|s| { let r = s.spawn(|| one("fastback_raw")); (one("fastback_muscle"), r.join().unwrap()) });
    println!("firing to firing: muscle {a:.2} dB, {k} knocks, raw {b:.2} dB");
    assert!(a < 2.6 && a < 0.8 * b && k == 0);
}

/// At full throttle the exhaust is made of pulses that come back every cycle, not of noise like a fan.
#[test]
fn exhaust_is_pulses_not_a_fan() {
    let share = |noise: Option<f64>| {
        let mut e = files::load("engines", "fastback_muscle").unwrap();
        if let Some(n) = noise { e.set("noise.pipe", n.into()).unwrap(); }
        let sc = Json::parse(r#"{"title":"t","duration":1.5,"start":{"rpm":4500,"warm":1.5},"tracks":{"throttle":[[0,1]],"rpm":[[0,4500]]}}"#).unwrap();
        let t = run(&e, &sc, Grid { over: 1, dx: 0.035 }, 1, &|_| {}).unwrap();
        let x = &stems(&t, &e, Listener { place: Place::Open, ..Listener::read(&e, &sc) })[0].ear[0];
        // means of 24 samples keep what is below 1.5 kHz, their differences what is above 400 Hz
        let mean = |x: &[f64]| x.windows(24).map(|w| w.iter().sum::<f64>() / 24.0).collect::<Vec<_>>();
        let less = |x: &[f64]| x.windows(25).map(|w| w[24] - w[0]).collect::<Vec<_>>();
        let d = less(&less(&mean(&mean(&x.iter().map(|v| *v as f64).collect::<Vec<_>>()))));
        let n = (48e3f64 * 120.0 / 4500.0).round() as usize;
        let (mut same, mut all) = (0.0, 0.0);
        for i in 4800..d.len() - n { same += d[i] * d[i + n]; all += d[i] * d[i]; }
        same / all
    };
    let (now, windy) = std::thread::scope(|s| { let w = s.spawn(|| share(Some(0.32))); (share(None), w.join().unwrap()) });
    println!("{:.0} % comes back after a cycle, {:.0} % with the noise of before", 100.0 * now, 100.0 * windy);
    assert!(now > 0.75 && now > windy + 0.15);
}
