//! What the shots taught the engine: hard metal parts and street echoes that blur.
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
