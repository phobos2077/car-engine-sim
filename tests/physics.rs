//! The simulation against theory. Run: cargo test --release
use engine_sim::dsp;
use engine_sim::engine::{Ctl, Engine};
use engine_sim::gas::*;
use engine_sim::json::Json;
use engine_sim::sim::{run, Grid, Take};
use std::f64::consts::PI;

fn engine(name: &str, set: &[(&str, &str)]) -> Json {
    let p = format!("{}/engines/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let mut j = Json::parse(&std::fs::read_to_string(p).unwrap()).unwrap();
    for (k, v) in set {
        j.set(k, Json::parse(v).unwrap()).unwrap();
    }
    j
}
fn steady(e: &Json, rpm: f64, thr: f64, dur: f64, g: Grid) -> Take {
    let s = format!(r#"{{"duration":{dur},"start":{{"rpm":{rpm},"warm":1.5}},"tracks":{{"rpm":[[0,{rpm}]],"throttle":[[0,{thr}]]}}}}"#);
    run(e, &Json::parse(&s).unwrap(), g, 3, &|_| {}).unwrap()
}
const QUIET: [(&str, &str); 6] = [("noise.pipe", "0"), ("noise.valve_jet", "0"), ("noise.throttle", "0"), ("tolerance", "0"), ("spark.variation", "0"), ("exhaust.afterfire", "0")];
/// Level (dB) of the line at `order` x crank speed.
fn line(x: &[f32], rpm: f64, order: f64) -> f64 {
    let w = 2.0 * PI * rpm / 60.0 * order / 48e3;
    let n = x.len() as f64;
    let (mut a, mut b) = (0.0, 0.0);
    for (i, &v) in x.iter().enumerate() {
        let h = 0.5 - 0.5 * (2.0 * PI * i as f64 / n).cos();
        a += v as f64 * h * (w * i as f64).cos();
        b += v as f64 * h * (w * i as f64).sin();
    }
    10.0 * ((a * a + b * b) / (n * n) + 1e-20).log10()
}

#[test]
fn nozzle_chokes_where_theory_says() {
    let n = Nozzle::new(1.4);
    assert!((n.psi(0.3) - 0.6847).abs() < 1e-3, "{}", n.psi(0.3));
    assert!((n.psi(0.9) - (7.0f64 * (0.9f64.powf(2.0 / 1.4) - 0.9f64.powf(2.4 / 1.4))).sqrt()).abs() < 1e-3);
    assert_eq!(n.psi(1.0), 0.0);
}

/// Sod's shock tube: exact plateau values, and the error shrinks with the grid.
#[test]
fn shock_tube_matches_exact_solution() {
    let mut err = vec![];
    for dx in [0.01, 0.005, 0.0025] {
        let spec = PipeSpec { len: 1.0, d: vec![(0.0, 0.05), (1.0, 0.05)], t_wall: 300.0, t_gas: 300.0, liner: None };
        let mut n = Net::new(1.4, dx, &[spec], 0.0);
        n.fill(0, |x| if x < 0.5 { (1.0, 0.0, 1e5, 1.0, 0.0) } else { (0.125, 0.0, 1e4, 0.0, 0.0) });
        let c = 1e5f64.sqrt();
        let (mut t, end) = (0.0, 0.2 / c);
        while t < end {
            let dt = (0.8 / n.primitives()).min(end - t);
            let e = [[n.bc_closed(0, false), n.bc_closed(0, true)]];
            n.step(dt, &e);
            t += dt;
        }
        n.primitives();
        // plateau between contact and shock: p 0.30313, u 0.92745, rho 0.26557 (Toro, test 1)
        let cells = n.cells();
        let (r, u, p) = n.cell(0, (0.80 * cells as f64) as usize);
        assert!((p / 1e5 - 0.30313).abs() < 0.004 && (u / c - 0.92745).abs() < 0.01 && (r - 0.26557).abs() < 0.006, "dx {dx}: {r} {} {}", u / c, p / 1e5);
        // position of the shock: 0.5 + 1.75216 * 0.2
        let i = (0..cells).rev().find(|&i| n.cell(0, i).2 > 2e4).unwrap();
        err.push(((i as f64 + 0.5) / cells as f64 - 0.85043).abs());
        // the smooth rarefaction, exact profile
        let s: f64 = (0..cells).map(|i| (i, (i as f64 + 0.5) / cells as f64)).filter(|(_, x)| *x > 0.30 && *x < 0.46)
            .map(|(i, x)| { let u = 2.0 / 2.4 * (1.4f64.sqrt() + (x - 0.5) / 0.2); (n.cell(0, i).1 / c - u).abs() }).sum::<f64>() / cells as f64;
        err.push(s);
    }
    assert!(err[0] < 0.015 && err[2] < 0.012 && err[4] < 0.006, "shock position {err:?}");
    assert!(err[5] < 0.5 * err[1], "rarefaction error must fall with the grid: {err:?}");
}

/// Pipe closed at one end, open at the other: odd quarter waves of the length plus Levine & Schwinger's end correction.
#[test]
fn organ_pipe_resonances() {
    let (len, d) = (0.60, 0.05);
    let spec = PipeSpec { len, d: vec![(0.0, d), (1.0, d)], t_wall: T0, t_gas: T0, liner: None };
    let mut n = Net::new(1.4, 0.0075, &[spec], 0.0);
    n.fill(0, |x| (RHO0 * (1.0 + 3e-4 * (-(x * 12.0).powi(2)).exp()), 0.0, P0 * (1.0 + 4.2e-4 * (-(x * 12.0).powi(2)).exp()), 1.0, 0.0));
    let (fs, amb) = (96e3, Res { p: P0, t: T0, air: 1.0, fuel: 0.0 });
    let mut o = Open { t: T0, ..Default::default() };
    let mut x = vec![];
    for _ in 0..65536 {
        n.primitives();
        let e = [[n.bc_closed(0, false), n.bc_open(0, true, &mut o, 1.0 / fs, amb)]];
        n.step(1.0 / fs, &e);
        x.push((n.cell(0, 0).2 - P0) as f32);
    }
    let p = dsp::spectrum(&x, 65536);
    let c = (1.4 * R * T0).sqrt();
    for m in 0..3 {
        let want = (2 * m + 1) as f64 * c / 4.0 / (len + 0.6133 * d / 2.0);
        let k = |f: f64| (f * 65536.0 / fs) as usize;
        let best = (k(want * 0.9)..k(want * 1.1)).max_by(|&a, &b| p[a].total_cmp(&p[b])).unwrap();
        let f = best as f64 * fs / 65536.0;
        println!("mode {m}: {f:.1} Hz, theory {want:.1} Hz");
        assert!((f / want - 1.0).abs() < 0.01, "mode {m}: {f} Hz, theory {want} Hz");
    }
}

/// Round trip in a closed-open pipe: the reflected amplitude follows |R| = 1 - (ka)^2 / 2 at low ka.
#[test]
fn open_end_radiates_like_levine_schwinger() {
    let (fs, d) = (192e3, 0.08);
    let spec = PipeSpec { len: 6.0, d: vec![(0.0, d), (1.0, d)], t_wall: T0, t_gas: T0, liner: None };
    for f in [500.0, 1000.0] {
        let mut n = Net::new(1.4, 0.006, &[spec.clone()], 0.0);
        let c = (1.4f64 * R * T0).sqrt();
        // a tone burst travelling to the right
        let (w, k) = (0.6, 2.0 * PI * f / c);
        n.fill(0, |x| {
            let z = x * 6.0 - 3.0;
            let a = 30.0 * (-(z / w).powi(2)).exp() * (k * z).cos();
            (RHO0 * (1.0 + a / P0 / 1.4), a / (RHO0 * c), P0 + a, 1.0, 0.0)
        });
        let mut o = Open { t: T0, ..Default::default() };
        let amb = Res { p: P0, t: T0, air: 1.0, fuel: 0.0 };
        let energy = |n: &Net| (0..n.cells()).map(|i| (n.cell(0, i).2 - P0).powi(2) + (n.cell(0, i).1 * RHO0 * c).powi(2)).sum::<f64>();
        let e0 = energy(&n);
        for _ in 0..(6.0 / c * fs) as usize {
            n.primitives();
            let e = [[n.bc_closed(0, false), n.bc_open(0, true, &mut o, 1.0 / fs, amb)]];
            n.step(1.0 / fs, &e);
        }
        n.primitives();
        let got = (energy(&n) / e0).sqrt();
        let ka = 2.0 * PI * f / C0 * d / 2.0;
        let want = 1.0 - ka * ka / 2.0 + ka.powi(4) * 0.12;
        println!("{f} Hz: |R| {got:.3}, theory {want:.3}");
        assert!((got - want).abs() < 0.05, "{f} Hz: |R| {got}, theory {want}");
    }
}

/// Decay of a standing wave in a closed pipe against Kirchhoff's wall losses.
#[test]
fn boundary_layer_damping() {
    for (m, len) in [(1.0, 0.85), (5.0, 0.85)] {
        let (fs, d) = (192e3, 0.03);
        let spec = PipeSpec { len, d: vec![(0.0, d), (1.0, d)], t_wall: T0, t_gas: T0, liner: None };
        let mut n = Net::new(1.4, 0.005, &[spec], 0.0);
        n.fill(0, |x| { let q = 2e-4 * (PI * m * x).cos(); (RHO0 * (1.0 + q), 0.0, P0 * (1.0 + 1.4 * q), 1.0, 0.0) });
        n.viscosity();
        let c = (1.4 * R * T0).sqrt();
        let f = m * c / 2.0 / len;
        let amp = |n: &Net| (0..n.cells()).map(|i| { let q = n.cell(0, i); (q.2 - P0).powi(2) + (q.1 * RHO0 * c).powi(2) }).sum::<f64>().sqrt();
        let a0 = amp(&n);
        let t = 0.10;
        for _ in 0..(t * fs) as usize {
            n.primitives();
            let e = [[n.bc_closed(0, false), n.bc_closed(0, true)]];
            n.step(1.0 / fs, &e);
        }
        n.primitives();
        let got = (a0 / amp(&n)).ln() / t;
        let want = 2.0 / d * (PI * f * 1.57e-5).sqrt() * (1.0 + 0.4 / 0.84);
        println!("{f:.0} Hz: decay {got:.2} / s, Kirchhoff {want:.2} / s");
        assert!((got / want - 1.0).abs() < 0.2, "{f} Hz: {got} against {want}");
    }
}

/// Motored without valves and heat: p V^gamma stays constant.
#[test]
fn motored_compression_pressure() {
    let e = engine("fastback", &[("cam.in_lift", "0"), ("cam.ex_lift", "0"), ("adiabatic", "1"), ("blowby_area", "0"), ("cv0", "717.5"), ("cv1", "0"), ("tolerance", "0")]);
    let mut g = Engine::new(&e, 192e3, 0.03, 1).unwrap();
    let cr = e.f("compression");
    // cylinder 1 starts at top dead centre with 1 atm: bottom pressure p0 cr^-1.4
    g.set_rpm(1000.0);
    let c = Ctl { spark: false, dyno: Some(1000.0), ..Default::default() };
    let (mut lo, mut hi) = (f64::MAX, 0.0f64);
    let p0 = g.cyl[0].p;
    for _ in 0..(192e3 * 0.13) as usize {
        g.step(&c);
        lo = lo.min(g.cyl[0].p);
        hi = hi.max(g.cyl[0].p);
    }
    let want = cr.powf(1.4);
    println!("pressure ratio {:.3}, theory {want:.3}", hi / lo);
    assert!((hi / lo / want - 1.0).abs() < 0.003);
    assert!((hi / p0 - 1.0).abs() < 1e-3, "after a full cycle the pressure must return");
}

/// Motored with real valves and heat: gauge reading of a healthy 8.3:1 engine is 10-16 bar at full throttle.
#[test]
fn mass_and_energy_balance() {
    let e = engine("fastback", &[("gamma_intake", "1.4"), ("gamma_exhaust", "1.4"), ("cv0", "717.5"), ("cv1", "0"), ("friction", "0"), ("exhaust.friction", "0"), ("exhaust.afterfire", "0"), ("noise.pipe", "0"), ("noise.valve_jet", "0"), ("noise.throttle", "0"), ("exhaust.pipes.10.liner", "null")]);
    let mut e2 = e.clone();
    // no liner: its packing is a heat sink
    if let Some(Json::Obj(m)) = { fn f<'a>(j: &'a mut Json) -> Option<&'a mut Json> { if let Json::Obj(m) = j { if let Some(Json::Obj(x)) = m.get_mut("exhaust") { if let Some(Json::Arr(p)) = x.get_mut("pipes") { return p.last_mut(); } } } None } f(&mut e2) } {
        m.remove("liner");
    }
    let mut g = Engine::new(&e2, 192e3, 0.011, 1).unwrap();
    g.set_rpm(3000.0);
    let c = Ctl { throttle: 0.6, dyno: Some(3000.0), ..Default::default() };
    for _ in 0..40_000 { g.step(&c); }
    let (m0, e0) = g.totals();
    let s0 = g.sum;
    let count = |g: &Engine| (g.cyl.iter().map(|c| c.cycles).sum::<u32>(), g.cyl.iter().map(|c| c.misfires).sum::<u32>(), g.revs);
    let n0 = count(&g);
    for _ in 0..96_000 { g.step(&c); }
    let (m1, e1) = g.totals();
    let s = g.sum;
    let thru: f64 = 3000.0 / 120.0 * 0.5 * g.vd * 1.18; // kg of air in half a second at VE 1
    let dm = (m1 - m0) - ((s.m_in - s0.m_in) - (s.m_out - s0.m_out));
    let fuel = s.fuel_e - s0.fuel_e;
    let de = (e1 - e0) - ((s.e_in - s0.e_in) + fuel - (s.heat - s0.heat) - (s.work - s0.work));
    println!("mass error {:.2e} of throughput, energy error {:.2e} of the fuel; efficiency {:.3}", dm / thru, de / fuel, (s.work - s0.work) / fuel);
    assert!((dm / thru).abs() < 1e-3);
    assert!((de / fuel).abs() < 3e-3);
    let n1 = count(&g);
    let (cyc, mis) = (n1.0 - n0.0, n1.1 - n0.1);
    let want = (n1.2 - n0.2) * 4.0; // eight cylinders, one spark in two turns
    println!("{cyc} sparks in {:.1} turns, {mis} misfires", n1.2 - n0.2);
    assert!((cyc as f64 - want).abs() <= 1.0 && mis == 0, "every cylinder is lit once per cycle");
    let eff = (s.work - s0.work) / fuel;
    assert!(eff > 0.2 && eff < 0.45, "indicated efficiency {eff}");
}

/// Four cylinders of a flat-plane engine firing evenly into one pipe: only multiples of the firing order.
/// The same bank of a cross-plane V8 fires 90-180-270-180: strong half orders, the V8 burble.
#[test]
fn cross_plane_bank_has_half_orders() {
    let mut lv = vec![];
    let mut set = QUIET.to_vec();
    for i in 0..8 { set.push((["exhaust.pipes.0.len", "exhaust.pipes.1.len", "exhaust.pipes.2.len", "exhaust.pipes.3.len", "exhaust.pipes.4.len", "exhaust.pipes.5.len", "exhaust.pipes.6.len", "exhaust.pipes.7.len"][i], "0.4")); }
    set.push(("intake.runner_len", "[0.2]"));
    let takes: Vec<Take> = std::thread::scope(|sc| {
        // even bank 1-3-5-7 firing every 180 degrees; then the real order
        let h: Vec<_> = ["[1,8,3,6,7,2,5,4]", "[1,8,4,3,6,5,7,2]"].iter().map(|o| {
            let mut s = set.clone();
            s.push(("firing_order", o));
            sc.spawn(move || steady(&engine("bigblock_mufflers", &s), 2400.0, 0.3, 1.0, Grid::default()))
        }).collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for t in &takes {
        let i = t.names.iter().position(|n| n == "tail_left").unwrap();
        let rpm = (t.tele.last().unwrap().revs - t.tele[0].revs) / (t.tele.last().unwrap().t - t.tele[0].t) * 60.0;
        let x = &t.ch[i][..48000 - 48];
        let fire = line(x, rpm, 2.0).max(line(x, rpm, 4.0));
        let half = [0.5, 1.0, 1.5, 2.5, 3.0, 3.5].iter().map(|&o| line(x, rpm, o)).fold(f64::MIN, f64::max);
        println!("{:.1} rpm: firing orders {fire:.1} dB, half and odd orders {half:.1} dB", rpm);
        lv.push(half - fire);
    }
    assert!(lv[0] < -25.0, "even bank: half orders {:.1} dB below firing", -lv[0]);
    assert!(lv[1] > -8.0, "cross-plane bank: half orders at {:.1} dB", lv[1]);
}

/// Both banks into one stack: the firing frequency (4th order) stands out, and the blower's pockets sing at the intake.
#[test]
fn firing_and_blower_frequencies() {
    let e = engine("fastback", &QUIET);
    let t = steady(&e, 3000.0, 1.0, 1.0, Grid::default());
    let g = |n: &str| &t.ch[t.names.iter().position(|x| x == n).unwrap()][..47_900];
    let around = |x: &[f32], o: f64| (0..7).map(|i| line(x, 3000.0, o * (0.985 + 0.005 * i as f64))).fold(f64::MIN, f64::max);
    let (f4, f37) = (around(g("stack"), 4.0), around(g("stack"), 3.75));
    let b = 6.0 * e.f("intake.blower.ratio");
    let (s, off) = (around(g("intake"), b), around(g("intake"), b * 1.06));
    println!("4th order {f4:.1} dB, beside it {f37:.1}; blower order {b:.2}: {s:.1} dB, beside it {off:.1}");
    assert!(f4 > f37 + 12.0);
    assert!(s > off + 12.0);
}

/// Halving cells and time step changes the third-octave bands that carry the sound by well under 1 dB (quieter bands
/// hold no engine order, only what differs from cycle to cycle).
#[test]
fn converges_with_the_grid() {
    let e = engine("fastback", &QUIET);
    let grids = [Grid { over: 4, dx: 0.022 }, Grid { over: 4, dx: 0.011 }, Grid { over: 8, dx: 0.0055 }];
    let lv: Vec<Vec<(f64, f64)>> = std::thread::scope(|sc| {
        let h: Vec<_> = grids.iter().map(|&g| { let e = &e; sc.spawn(move || {
            let t = steady(e, 2500.0, 1.0, 0.96, g);
            dsp::thirds(&t.ch[t.names.iter().position(|x| x == "stack").unwrap()], 48e3)
        }) }).collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let top = lv[2].iter().map(|x| x.1).fold(f64::MIN, f64::max);
    let diff = |a: &Vec<(f64, f64)>, f0: f64, f1: f64| {
        let v: Vec<f64> = a.iter().zip(&lv[2]).filter(|(x, y)| x.0 > f0 && x.0 < f1 && y.1 > top - 22.0).map(|(x, y)| (x.1 - y.1).abs()).collect();
        v.iter().sum::<f64>() / v.len() as f64
    };
    let (c, m) = (diff(&lv[0], 60.0, 2200.0), diff(&lv[1], 60.0, 2200.0));
    println!("mean third-octave error up to 2 kHz: 22 mm {c:.2} dB, 11 mm {m:.2} dB");
    assert!(m < 0.8 && m < c + 0.1);
}

/// Free-running: the starter cranks near 200 rpm, the engine catches and idles; without spark it only cranks.
#[test]
fn starts_and_idles() {
    let e = engine("fastback", &[]);
    let sc = |spark: u32| Json::parse(&format!(r#"{{"duration":3.0,"start":{{"rpm":0}},"tracks":{{"starter":[[0,1],[1.3,0]],"spark":[[0,{spark}]],"throttle":[[0,0.03],[1.2,0.0]]}}}}"#)).unwrap();
    let r: Vec<Take> = std::thread::scope(|s| {
        let h: Vec<_> = [1, 0].iter().map(|&k| { let e = &e; let j = sc(k); s.spawn(move || run(e, &j, Grid { over: 4, dx: 0.02 }, 1, &|_| {}).unwrap()) }).collect();
        h.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let at = |t: &Take, s: f64| t.tele[(s * 1000.0) as usize].rpm;
    println!("fired: {:.0} rpm at 0.5 s, {:.0} at 2.9 s; no spark: {:.0} rpm at 1.2 s, {:.0} at 2.9 s", at(&r[0], 0.5), at(&r[0], 2.9), at(&r[1], 1.2), at(&r[1], 2.9));
    assert!(at(&r[1], 1.2) > 120.0 && at(&r[1], 1.2) < 300.0 && at(&r[1], 2.9) < 40.0);
    assert!(at(&r[0], 2.9) > 500.0 && at(&r[0], 2.9) < 1600.0);
}

/// A loop closes without a step, and the blower's tone keeps its phase.
#[test]
fn loops_are_seamless() {
    use engine_sim::loops::{cut_loop, cycles_for, PER_CYCLE};
    let (rpm, pulses) = (3000.0, 8.64);
    let cyc = cycles_for(1.0, rpm, pulses);
    assert!((cyc * pulses - (cyc * pulses).round()).abs() < 0.05);
    let tele: Vec<engine_sim::sim::Tele> = (0..4000).map(|i| engine_sim::sim::Tele { t: i as f64 * 1e-3, rpm, revs: 0.7 + i as f64 * 1e-3 * rpm / 60.0, ..Default::default() }).collect();
    let x: Vec<f32> = (0..48000 * 4).map(|i| { let r = 0.7 + i as f64 / 48e3 * rpm / 60.0; ((2.0 * PI * r * 0.5).sin() + (2.0 * PI * r * pulses / 2.0).sin()) as f32 }).collect();
    let l = cut_loop(&x, &tele, cyc as usize);
    assert_eq!(l.len(), cyc as usize * PER_CYCLE);
    // starts at angle 0 of the cycle and keeps the pitch
    let first: f64 = (0..PER_CYCLE).map(|i| l[i] as f64 * (2.0 * PI * i as f64 / PER_CYCLE as f64).sin()).sum::<f64>() * 2.0 / PER_CYCLE as f64;
    assert!((first - 1.0).abs() < 0.15, "fundamental {first} at angle 0");
    let step = l.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!((l[0] - l[l.len() - 1]).abs() < 1.5 * step, "step {} at the seam, {step} elsewhere", (l[0] - l[l.len() - 1]).abs());
    let f = l.len() - 4800;
    let (a, b) = (dsp::rms(&l[f..]), dsp::rms(&l[..f]));
    assert!((a / b - 1.0).abs() < 0.12, "level {a} at the seam, {b} elsewhere");
}

/// Compression of the loops: a quiet one keeps its peaks, a loud one loses them down to the ceiling, both without a click where the
/// circle closes and with their level ratio in the table untouched.
#[test]
fn peaks_are_rounded_off_only_where_it_is_loud() {
    use engine_sim::loops::{pressed, tame};
    let e = Json::parse(r#"{"loops":{"press":{"above":97,"ratio":2,"top":123,"crest":8,"look":0.006}}}"#).unwrap();
    assert_eq!(pressed(&e, 90.0), 90.0);
    assert!((pressed(&e, 123.0) - 110.0).abs() < 1e-9);
    // pulses 100 times a second, 48 periods
    let wave = |spl: f64| -> Vec<f32> {
        let x: Vec<f64> = (0..23040).map(|i| (-((i % 480) as f64 / 25.0)).exp() - 0.052).collect();
        let r = (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt();
        x.iter().map(|v| (v / r * 2e-5 * 10f64.powf(spl / 20.0)) as f32).collect()
    };
    let crest = |x: &[f32]| 20.0 * (dsp::peak(x) as f64 / dsp::rms(x)).log10();
    let quiet = wave(90.0);
    assert_eq!(tame(&e, &[quiet.clone()], 48e3, true)[0], quiet);
    let loud = wave(123.0);
    let y = &tame(&e, &[loud.clone()], 48e3, true)[0];
    assert!(crest(&loud) > 11.0 && (crest(y) - 8.0).abs() < 0.7, "{:.1} -> {:.1} dB", crest(&loud), crest(y));
    // the first and the last period are treated alike
    let n = y.len();
    assert!((0..480).all(|i| (y[i] - y[n - 480 + i]).abs() < 1e-3 * dsp::peak(y)));
}

/// The recorder of the loops leaves quiet sound alone, cuts loud sound off at its level, and is only there where the engine asks for it.
#[test]
fn loops_are_recorded_at_a_fixed_level() {
    use engine_sim::loops::recorder;
    let tone = |db: f64| vec![(0..9600).map(|i| (2e-5 * 10f64.powf(db / 20.0) * (2.0 * PI * 200.0 * i as f64 / 48e3).sin()) as f32).collect::<Vec<f32>>()];
    let peak = |x: &[Vec<f32>]| 20.0 * (dsp::peak(&x[0][4800..9000]) as f64 / 2e-5).log10();
    let e = Json::parse(r#"{"loops":{"mics":{"bay":{"record":113},"exhaust":{"record":113}}}}"#).unwrap();
    assert!((peak(&recorder(&e, 0, tone(100.0))) - 100.0).abs() < 0.2);
    let loud = peak(&recorder(&e, 0, tone(125.0)));
    assert!((loud - 113.0).abs() < 1.0, "peak {loud} dB");
    let raw = engine("fastback_raw", &[]);
    assert_eq!(recorder(&raw, 0, tone(125.0)), tone(125.0));
}

/// An engine pushed round on its mounts swings at the frequency of a torsion spring, and shields the car from fast shaking.
#[test]
fn engine_mounts_swing_and_isolate() {
    let c = engine("fastback", &[]);
    let dt = 1.0 / 48e3;
    let mut b = engine_sim::body::Body::new(&c, dt);
    let (mut cross, mut old) = (vec![], 0.0);
    for i in 0..48_000 {
        b.step(if i < 100 { 3000.0 } else { 0.0 }, 0.0, 0.0);
        if old < 0.0 && b.roll() >= 0.0 { cross.push(i as f64 * dt); }
        old = b.roll();
    }
    let f = 1.0 / (cross[1] - cross[0]);
    let want = (2.0 * 3.5e5 * 0.27f64.powi(2) / 20.0).sqrt() / (2.0 * PI);
    println!("roll {f:.2} Hz, spring alone {want:.2} Hz");
    assert!((f / want - 1.0).abs() < 0.12);
    let swing = |hz: f64| {
        let mut b = engine_sim::body::Body::new(&c, dt);
        let mut top = 0.0f64;
        for i in 0..48_000 {
            b.step(100.0 * (2.0 * PI * hz * i as f64 * dt).sin(), 0.0, 0.0);
            if i > 24_000 { top = top.max(b.roll().abs()); }
        }
        top * 2.0 * 3.5e5 * 0.27f64.powi(2) / 100.0
    };
    let (slow, fast) = (swing(3.0), swing(60.0));
    println!("force passed on: 3 Hz {slow:.2}, 60 Hz {fast:.3}");
    assert!(slow > 0.9 && slow < 1.5 && fast < 0.05);
}

/// A hard-walled box rings at the frequencies c / 2L of its sides.
#[test]
fn room_rings_at_its_modes() {
    let r = [0.97; 6];
    let h = engine_sim::listen::room([0.0; 3], [2.0, 1.1, 0.9], r, r, [0.05, 0.05, 0.05], [1.95, 0.05, 0.05], 0.3);
    let level = |f: f64| {
        let (a, b) = h.iter().enumerate().fold((0.0, 0.0), |s, (i, &v)| { let w = 2.0 * PI * f * i as f64 / 48e3; (s.0 + v as f64 * w.cos(), s.1 + v as f64 * w.sin()) });
        a.hypot(b)
    };
    for l in [2.0, 1.1] {
        let want = C0 / 2.0 / l;
        let best = (0..160).map(|i| want * (0.92 + 0.001 * i as f64)).max_by(|a, b| level(*a).total_cmp(&level(*b))).unwrap();
        println!("side {l} m: {best:.1} Hz, theory {want:.1}");
        assert!((best / want - 1.0).abs() < 0.015);
    }
}

#[test]
fn fast_convolution_equals_the_sum() {
    let mut r = engine_sim::noise::Rng::new(3);
    let mut v = |n: usize| (0..n).map(|_| r.white() as f32).collect::<Vec<f32>>();
    let (x, a, b) = (v(9000), v(700), v(500));
    let mut o = [vec![0.0f32; 9000], vec![0.0f32; 9000]];
    engine_sim::listen::convolve2(&x, &a, &b, &mut o);
    for i in [0usize, 10, 699, 3396, 3397, 5000, 8999] {
        for (h, y) in [(&a, &o[0]), (&b, &o[1])] {
            let s: f32 = (0..h.len().min(i + 1)).map(|k| h[k] * x[i - k]).sum();
            assert!((s - y[i]).abs() < 1e-2, "{i}: {s} {}", y[i]);
        }
    }
}

/// The running engine of the 3D page: starts with the key, revs, stops, survives new engine data and nonsense.
#[test]
fn live_engine_answers_the_driver() {
    use engine_sim::stream::{stream, Live};
    use std::io::Write;
    struct Page<'a> { live: &'a Live, buf: Vec<u8>, seen: Vec<(f64, f32, f32)>, sound: f64, peak: f32, names: Vec<String>, groups: usize, metas: usize, errors: usize, step: usize }
    impl Write for Page<'_> {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.buf.extend_from_slice(b);
            while self.buf.len() >= 8 {
                let u = |i: usize| u32::from_le_bytes(self.buf[i..i + 4].try_into().unwrap()) as usize;
                let (kind, n) = (u(0), u(4));
                if self.buf.len() < 8 + n { break; }
                let m: Vec<u8> = self.buf.drain(..8 + n).skip(8).collect();
                let f = |i: usize| f32::from_le_bytes(m[8 + 4 * i..12 + 4 * i].try_into().unwrap());
                let at = || f64::from_le_bytes(m[..8].try_into().unwrap());
                match kind {
                    0 => {
                        let j = Json::parse(std::str::from_utf8(&m).unwrap()).unwrap();
                        self.names = j.at("scalars").unwrap().arr().iter().map(|x| x.str().unwrap().to_string()).collect();
                        self.groups = j.at("groups").unwrap().arr().len();
                        self.metas += 1;
                    }
                    1 => {
                        let k = |s: &str| self.names.iter().position(|x| x == s).unwrap();
                        self.seen.push((at() / 48e3, f(k("rpm")), f(k("map"))));
                    }
                    2 => {
                        let c = (n - 8) / 4 / self.groups;
                        assert_eq!(at(), self.sound, "sound without gaps");
                        self.sound += c as f64;
                        for i in 0..c * self.groups { assert!(f(i).is_finite()); self.peak = self.peak.max(f(i).abs()); }
                    }
                    _ => self.errors += 1,
                }
            }
            // the driver; the page has always played everything, so it runs as fast as it can
            let t = self.sound / 48e3;
            let plan = [(0.0, r#"{"ignition":1}"#), (3.0, r#"{"throttle":1}"#), (4.0, r#"{"throttle":0}"#), (5.5, r#"{"ignition":0}"#)];
            while self.step < plan.len() && t >= plan[self.step].0 { self.live.control(&Json::parse(plan[self.step].1).unwrap()); self.step += 1; }
            if t >= 4.5 && self.metas == 1 && self.errors == 0 {
                let mut e = self.live.eng.lock().unwrap().clone();
                e.set("bore", Json::Num(-1.0)).unwrap();
                *self.live.next.lock().unwrap() = Some(e);
            }
            if t >= 4.8 && self.metas == 1 {
                let mut e = self.live.eng.lock().unwrap().clone();
                e.set("compression", Json::Num(9.0)).unwrap();
                *self.live.next.lock().unwrap() = Some(e);
            }
            self.live.control(&Json::parse(&format!(r#"{{"played":{}}}"#, self.sound)).unwrap());
            if t > 7.5 { return Err(std::io::Error::other("page closed")); }
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    let live = Live::new(Json::parse(&std::fs::read_to_string("engines/fastback.json").unwrap()).unwrap());
    let mut p = Page { live: &live, buf: vec![], seen: vec![], sound: 0.0, peak: 0.0, names: vec![], groups: 0, metas: 0, errors: 0, step: 0 };
    assert!(stream(&mut p, &live).is_err(), "ends when the page closes");
    let top = |a: f64, b: f64| p.seen.iter().filter(|x| x.0 >= a && x.0 < b).map(|x| x.1).fold(0.0, f32::max);
    println!("cranking {:.0} rpm, idle {:.0}, throttle {:.0}, after the key {:.0}; peak {:.1} Pa, {} pictures, {} engines, {} refused", top(0.3, 0.7), top(2.6, 3.0), top(3.0, 4.2), top(7.3, 7.5), p.peak, p.seen.len(), p.metas, p.errors);
    assert!((100.0..500.0).contains(&top(0.3, 0.7)), "starter");
    assert!((600.0..1500.0).contains(&top(2.6, 3.0)), "idle");
    assert!(top(3.0, 4.2) > 5000.0, "revs up");
    assert!(top(7.3, 7.5) < 50.0, "stands still");
    assert!(p.metas >= 2 && p.errors >= 1, "new data taken, nonsense refused");
    assert!(top(5.2, 5.5) > 600.0, "the changed engine runs on");
    assert!(p.peak < 150.0, "no bang from the pedal");
}

/// How alike an engine cycle and the next one are in the bass (1 = the same).
fn likeness(x: &[f32], rpm: f64) -> f64 {
    let mut low = [0.0f64; 2];
    let y: Vec<f64> = x.iter().map(|&v| { low[0] += 0.02 * (v as f64 - low[0]); low[1] += 0.02 * (low[0] - low[1]); low[1] }).collect();
    let n = (120.0 / rpm * 48e3) as usize;
    let c: Vec<f64> = (0..y.len() / n - 2).map(|k| {
        let a = &y[k * n..(k + 1) * n];
        (n - n / 25..n + n / 25).map(|l| {
            let b = &y[k * n + l..k * n + l + n];
            a.iter().zip(b).map(|(p, q)| p * q).sum::<f64>() / (a.iter().map(|p| p * p).sum::<f64>() * b.iter().map(|p| p * p).sum::<f64>()).sqrt()
        }).fold(-1.0, f64::max)
    }).collect();
    c.iter().sum::<f64>() / c.len() as f64
}

/// The raw engine idles unevenly, each bank for itself, and no firing leaves the pipe as a click.
#[test]
fn raw_engine_idles_like_a_big_cam_v8() {
    let (raw, tame) = std::thread::scope(|s| {
        let job = |n: &'static str| s.spawn(move || steady(&engine(n, &[]), 850.0, 0.0, 2.5, Grid::default()));
        let (a, b) = (job("fastback_raw"), job("fastback"));
        (a.join().unwrap(), b.join().unwrap())
    });
    let ch = |t: &Take, n: &str| t.ch[t.names.iter().position(|x| x == n).unwrap()][9600..].to_vec();
    let (a, b) = (ch(&raw, "side_left"), ch(&tame, "stack"));
    let (la, lb) = (likeness(&a, 850.0), likeness(&b, 850.0));
    // steepest step from one sample to the next against the peak
    let step = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max) / dsp::peak(x);
    println!("one cycle and the next: raw {la:.2}, tame {lb:.2}; pipe {:.0} dB louder; steepest step {:.2}", 20.0 * (dsp::rms(&a) / dsp::rms(&b)).log10(), step(&a));
    assert!(la < 0.92 && lb > 0.97, "uneven against even");
    assert!(dsp::rms(&a) > 1.5 * dsp::rms(&b), "every firing has more to blow out");
    assert!(step(&a) < 0.4, "no clicks");
}

/// The ear's correction: a tone keeps its loudness, bass is lifted against it, directions stay.
#[test]
fn quiet_playback_keeps_the_loudness() {
    use engine_sim::ear::{heard, level};
    // ISO 226:2003 by definition: phon = dB at 1 kHz
    assert!((level(17, 40.0) - 40.0).abs() < 0.3 && (level(17, 80.0) - 80.0).abs() < 0.3);
    let tone = |f: f64, db: f64, g: f64| -> Vec<f32> { (0..48_000).map(|i| (g * 2e-5 * 2f64.sqrt() * 10f64.powf(db / 20.0) * (2.0 * PI * f * i as f64 / 48e3).sin()) as f32).collect() };
    let mid = |x: &[f32]| 20.0 * (dsp::rms(&x[12_000..36_000]) / 2e-5).log10();
    let y = heard(&[tone(1000.0, 100.0, 1.0), tone(1000.0, 100.0, 0.5)], 80.0, 0.6);
    let z = heard(&[tone(63.0, 100.0, 1.0)], 60.0, 0.6);
    println!("1 kHz at 100 dB plays at {:.1}, other ear {:.1} below; 63 Hz at 100 dB for 60 phon at {:.1}", mid(&y[0]), mid(&y[0]) - mid(&y[1]), mid(&z[0]));
    assert!((mid(&y[0]) - 80.0).abs() < 1.5);
    assert!((mid(&y[0]) - mid(&y[1]) - 6.02).abs() < 0.05);
    assert!((mid(&z[0]) - level(5, 60.0)).abs() < 2.5, "63 Hz needs more than 1 kHz");
}
