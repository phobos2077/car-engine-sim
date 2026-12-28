use engine_sim::json::Json;
use engine_sim::action::cycle;
use engine_sim::shots::{recipe, take};
use engine_sim::shot::{blast_at, fire, Gun, Shot, NEAR};
use engine_sim::{files, places};

/// Head and the four sounds of an answer.
fn ask(env: &Json, source: &str, more: &str) -> Result<(Json, Vec<Vec<f32>>), String> {
    let mut q = Json::parse(&format!("{{\"source\":\"{source}\",\"ground\":\"asphalt\"{more}}}")).unwrap();
    q.set("environment", env.clone())?;
    if q.at("ear").is_none() { q.set("ear", env.at("ear").unwrap().clone())?; }
    if q.at("from").is_none() { q.set("from", env.at("source").unwrap().clone())?; }
    let b = places::answer(&q)?;
    let n = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
    let head = Json::parse(std::str::from_utf8(&b[4..4 + n]).unwrap())?;
    let x: Vec<f32> = b[4 + n..].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    let k = head.f("n") as usize;
    assert_eq!(x.len(), 4 * k);
    Ok((head, x.chunks(k).map(|c| c.to_vec()).collect()))
}
fn env(name: &str) -> Json { files::load("environments", name).unwrap() }
fn top(x: &[f32]) -> (usize, f32) { x.iter().enumerate().fold((0, 0.0), |a, (i, v)| if v.abs() > a.1 { (i, v.abs()) } else { a }) }

#[test]
fn every_environment_answers() {
    for (name, e) in files::all("environments") {
        for s in ["pulse", "drum", "pot", "grenade", "rifle", "pistol", "revolver"] {
            let through = e.nums("low")[4] == 0.0 && e.nums("low")[5] == 0.0;
            match ask(&e, s, "") {
                Ok((_, x)) => assert!(x.iter().all(|c| c.iter().all(|v| v.is_finite()) && top(c).1 > 0.0), "{name} {s}"),
                Err(m) => assert!(!through && m.contains("both ends"), "{name} {s}: {m}"),
            }
        }
    }
}

/// Over bare ground: the direct sound after r / c with 1 / r, then one echo from the ground, and nothing else.
#[test]
fn ground_echo_as_on_paper() {
    let (h, x) = ask(&env("open"), "pulse", ",\"from\":[0,2,0],\"ear\":[6,2,0]").unwrap();
    let (near, far) = (6.0f64, (36.0f64 + 16.0).sqrt());
    assert!((h.f("first") - (far - near) / 343.0 * 1e3).abs() < 0.02, "{}", h.f("first"));
    let p = top(&x[1]).1;
    // the pulse has an upper and a lower peak of the same size: always the upper one
    let up = |x: &[f32]| (0..x.len()).max_by(|&a, &b| x[a].total_cmp(&x[b])).unwrap();
    let (i, j) = (up(&x[1]), up(&ask(&env("open"), "pulse", ",\"from\":[0,2,0],\"ear\":[12,2,0]").unwrap().1[1]));
    assert!(((j - i) as f64 / 48e3 - 6.0 / 343.0).abs() < 5e-5);
    let rest: Vec<f32> = x[0].iter().zip(&x[1]).map(|(a, b)| a - b).collect();
    assert!((top(&rest).1 as f64 / p as f64 / (near / far) - 0.85).abs() < 0.04, "{}", top(&rest).1 / p);
    assert!(top(&x[0][(0.05 * 48e3) as usize..]).1 < 1e-4 * p);
}

/// The room dies away about as fast as Eyring's formula says for its walls.
#[test]
fn garage_echo_against_eyring() {
    let e = env("garage");
    let (h, _) = ask(&e, "pulse", "").unwrap();
    let (s, k) = ([15.6, 15.6, 24.0, 24.0, 10.4, 10.4], e.nums("high"));
    let area: f64 = s.iter().sum();
    let lost = s.iter().zip(&k).map(|(s, k)| s * (1.0 - k * k)).sum::<f64>() / area;
    let paper = 0.161 * 62.4 / (-area * (1.0 - lost).ln());
    let t = h.f("dies");
    assert!(t > 0.7 * paper && t < 2.2 * paper, "{t} s, on paper {paper} s");
}

#[test]
fn shock_only_above_the_speed_of_sound() {
    let e = env("open");
    let (h, x) = ask(&e, "rifle", ",\"from\":[0,1.65,0],\"ear\":[3,1.65,0]").unwrap();
    // Whitham at 3 m, a little rounded by 48 kHz
    let p = top(&x[1]).1 as f64;
    assert!(p > 0.6 * h.f("bullet.peak") && p < 1.3 * h.f("bullet.peak"), "{p} Pa");
    assert!(top(&ask(&e, "revolver", "").unwrap().1[1]).1 < 1.0, "a slow bullet only hisses: below 94 dB at 3 m");
}

/// A faster blow is louder, soft earth quieter than asphalt.
#[test]
fn blows_follow_speed_and_ground() {
    let e = env("open");
    let p = |s: f64, g: &str| { let mut m = format!(",\"speed\":{s},\"tilt\":38"); if g == "earth" { m += ",\"ground\":\"earth\""; } top(&ask(&e, "drum", &m).unwrap().1[1]).1 };
    assert!(p(4.0, "asphalt") > 1.5 * p(1.0, "asphalt"));
    assert!(p(3.4, "earth") < p(3.4, "asphalt"));
}

#[test]
fn bad_places_are_refused() {
    let mut e = env("garage");
    e.set("low", Json::Arr(vec![1.2.into(); 6])).unwrap();
    assert!(ask(&e, "pulse", "").is_err());
}

fn shotgun(change: &[(&str, f64)]) -> Shot {
    let mut j = files::load("guns", "shotgun").unwrap();
    for (k, v) in change { j.set(k, (*v).into()).unwrap(); }
    fire(&Gun::new(&j).unwrap(), 0.03)
}
fn most(x: &[f64]) -> f64 { x.iter().fold(0.0, |a, v| a.max(v.abs())) }
fn db(p: f64) -> f64 { 20.0 * (p / 2e-5).log10() }

/// Pressures and speeds of ordinary 12 gauge shells, levels as measured beside such guns.
#[test]
fn shotgun_like_a_real_one() {
    let (short, long) = (shotgun(&[]), shotgun(&[("barrel", 0.66)]));
    println!("{:.0} m/s, {:.0} MPa; long {:.0} m/s", short.speed, short.top / 1e6, long.speed);
    assert!((60e6..85e6).contains(&short.top) && (330.0..390.0).contains(&short.speed) && (385.0..430.0).contains(&long.speed));
    let at = |s: &Shot, cos: f64, r: f64| db(most(&blast_at(s, cos, r, 192e3)) / r);
    let (ear, side, far) = (at(&short, -0.97, 0.74), at(&short, 0.0, 1.0), at(&short, 0.0, 10.0));
    println!("ear {ear:.0}, beside {side:.0}, at 10 m {far:.0}; long, beside {:.0} dB", at(&long, 0.0, 1.0));
    assert!((152.0..164.0).contains(&ear) && (158.0..170.0).contains(&side));
    // weak shocks lose more than 1 / r
    assert!(side - far > 20.0 && side - far < 27.0);
    assert!(at(&short, 1.0, 1.0) > side + 5.0 && side > at(&short, -1.0, 1.0) + 5.0, "loudest ahead");
    assert!(at(&long, 0.0, 1.0) < side - 3.0, "a long barrel is quieter");
}

/// The air before the charge comes first, then the blast, then suction; no false ringing at the end.
#[test]
fn blast_has_its_parts() {
    let s = shotgun(&[]);
    let p = most(&s.blast);
    let i = s.blast.iter().position(|v| *v > 0.5 * p).unwrap();
    assert!(i as f64 / 192e3 > s.out + NEAR / 1200.0 && (i as f64) / 192e3 < s.out + NEAR / 343.0, "faster than sound, slower than the gas");
    let before = most(&s.blast[..i - 18]);
    assert!(before > 0.005 * p && before < 0.2 * p, "{before} before {p}");
    assert!(s.blast[i..i + 400].iter().fold(0.0f64, |a, v| a.min(*v)) < -0.05 * p);
    let step = s.blast[i + 1000..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
    assert!(step < 0.01 * p, "{step} against {p}");
}

#[test]
fn gun_fires_everywhere() {
    for (g, gun) in files::all("guns") {
        for (name, e) in files::all("environments") {
            let (h, x) = ask(&e, "gun", &format!(",\"true_ear\":1,\"gun\":{}", gun.text())).unwrap();
            assert!(x.iter().all(|c| c.iter().all(|v| v.is_finite())) && h.f("peak") > 130.0 && h.f("peak") < 185.0, "{g} {name} {}", h.f("peak"));
        }
    }
}

/// The parts add up to the whole, the metal stays far below the blast, an empty shell only clicks.
#[test]
fn parts_of_a_shot() {
    let gun = files::load("guns", "shotgun").unwrap().text();
    let e = files::all("environments").into_iter().find(|(n, _)| n == "open").unwrap().1;
    let get = |more: &str| ask(&e, "gun", &format!(",\"gun\":{gun}{more}")).unwrap();
    let (all, blast, gas, metal) = (get(""), get(",\"part\":\"blast\""), get(",\"part\":\"gas\""), get(",\"part\":\"metal\""));
    let top = most(&all.1[0].iter().map(|v| *v as f64).collect::<Vec<_>>());
    for i in 0..all.1[0].len() {
        let sum = blast.1[0][i] as f64 + gas.1[0][i] as f64 + metal.1[0][i] as f64;
        assert!((sum - all.1[0][i] as f64).abs() < 1e-3 * top, "{i}");
    }
    let dry = get(",\"fired\":0");
    println!("all {:.0}, metal {:.0}, dry {:.0} dB", all.0.f("peak"), metal.0.f("peak"), dry.0.f("peak"));
    assert!(metal.0.f("peak") < all.0.f("peak") - 20.0 && dry.0.f("peak") < metal.0.f("peak") && dry.0.f("peak") > 80.0);
}

/// As the ear hears it: at the level of life, mostly sound that a speaker can play, and farther is quieter.
#[test]
fn ear_keeps_the_bang() {
    let gun = files::load("guns", "shotgun").unwrap().text();
    let e = files::all("environments").into_iter().find(|(n, _)| n == "desert").unwrap().1;
    let get = |ear: &str| ask(&e, "gun", &format!(",\"true_ear\":1,\"gun\":{gun},\"ear\":{ear}")).unwrap().1[2].iter().map(|v| *v as f64).collect::<Vec<_>>();
    let near = get("[0.3,1.7,1]");
    let far = get("[60,1.65,-50]");
    println!("near {:.0}, far {:.0} dB", db(most(&near)), db(most(&far)));
    assert!(db(most(&near)) > 145.0 && db(most(&far)) < db(most(&near)) - 15.0);
    // first difference: what is left without the bass
    let (all, high) = near.windows(2).fold((0.0, 0.0), |a, w| (a.0 + w[1] * w[1], a.1 + (w[1] - w[0]).powi(2)));
    assert!(high / all > 1e-3, "{}", high / all);
}

/// Speeds of the game's bullets, pressures below what such cartridges are allowed, levels as measured at the shooter's ear.
#[test]
fn revolver_and_rifle_like_real_ones() {
    for (name, speed, top, ear) in [("revolver", 225.0..260.0, 60e6..125e6, 143.0..160.0), ("m16", 920.0..1000.0, 280e6..380e6, 152.0..162.0)] {
        let j = files::load("guns", name).unwrap();
        let s = fire(&Gun::new(&j).unwrap(), 0.03);
        let at = db(most(&blast_at(&s, -0.97, 0.8, 192e3)) / 0.8);
        println!("{name} {:.0} m/s, {:.0} MPa, ear {at:.0} dB", s.speed, s.top / 1e6);
        assert!(speed.contains(&s.speed) && top.contains(&s.top) && ear.contains(&at), "{name}");
        assert_eq!(s.leak.is_empty(), name != "revolver");
        let c = cycle(&Gun::new(&j).unwrap(), &j, &s);
        // 700 to 850 rounds a minute
        if name == "m16" { assert!((0.068..0.088).contains(&c.home) && (4.0..6.5).contains(&c.speed) && c.knocks.iter().any(|k| k.rear), "{} {}", c.home, c.speed); } else { assert!(c.knocks.is_empty()); }
    }
}

/// Files for games: start at once, never over full, the garage rings longer than the street, the street longer than the desert, bare ground hardly.
#[test]
fn finished_shots() {
    let list = Json::parse(r#"{"gun":"revolver","files":[{"place":"open"},{"place":"desert"},{"place":"street"},{"place":"garage","from":[0,1.5,0.6]},{"place":"street","ear":[3,0.15,-59.9],"file":"far"}]}"#).unwrap();
    let list = recipe(&list, &Json::obj(vec![])).unwrap();
    assert_eq!(list.iter().map(|t| t.file.as_str()).collect::<Vec<_>>(), ["revolver_open", "revolver_desert", "revolver_street", "revolver_garage", "far"]);
    let all: Vec<Vec<f32>> = list.iter().map(|t| take(t).unwrap()).collect();
    for (t, x) in list.iter().zip(&all) {
        assert!(x.len() > 1000 && x.iter().all(|v| v.abs() <= 1.0), "{}", t.file);
        assert!(x[..480].iter().any(|v| v.abs() > 0.3), "{} starts late", t.file);
    }
    let power = |x: &[f32]| x.iter().skip(4800).take(4800).map(|v| (*v as f64).powi(2)).sum::<f64>();
    for i in 0..3 { assert!(power(&all[i + 1]) > 4.0 * power(&all[i]), "{i}"); }
}

/// What the command line says beats the file, the file beats the recipe; changes add up; a wrong name is an error, not silence.
#[test]
fn recipes_of_shots() {
    let j = |s: &str| Json::parse(s).unwrap();
    let list = j(r#"{"level":110,"gun":"m16","place":"open","set":{"gun.barrel":0.4},"files":[{"file":"a"},{"file":"b","level":100,"set":{"gun.flash":0.5}}]}"#);
    let t = recipe(&list, &j("{}")).unwrap();
    assert_eq!((t[0].level, t[1].level, t[0].gun.f("barrel"), t[1].gun.f("barrel"), t[1].gun.f("flash")), (110.0, 100.0, 0.4, 0.4, 0.5));
    let t = recipe(&list, &j(r#"{"level":120,"set":{"gun.barrel":0.3}}"#)).unwrap();
    assert_eq!((t[1].level, t[1].gun.f("barrel"), t[1].gun.f("flash")), (120.0, 0.3, 0.5));
    for bad in [r#"{"gun":"m16"}"#, r#"{"gun":"m16","place":"open","set":{"gun.barel":1}}"#, r#"{"gun":"m16","place":"open","eer":[0,0,0]}"#, r#"{"gun":"m16","place":"open","ear":[0,1]}"#] {
        assert!(recipe(&j(bad), &j("{}")).is_err(), "{bad}");
    }
}

/// Every end of the page's sliders gives an answer in time, also a leaking revolver with hardly any powder; a charge may stay stuck.
#[test]
fn odd_loads_never_hang() {
    let t = std::time::Instant::now();
    let with = |name: &str, change: &[(&str, f64)]| { let mut j = files::load("guns", name).unwrap(); for (k, v) in change { j.set(k, (*v).into()).unwrap(); } fire(&Gun::new(&j).unwrap(), 0.03) };
    for s in [
        with("revolver", &[("barrel", 0.225), ("powder", 0.00012), ("load", 0.0119), ("flash", 0.31)]),
        with("revolver", &[("barrel", 0.257), ("powder", 0.000115), ("load", 0.0153), ("gap_width", 0.0004)]),
        with("m16", &[("barrel", 0.254), ("powder", 0.00223), ("load", 0.0054), ("flash", 1.0)]),
        with("shotgun", &[("barrel", 0.915), ("powder", 0.00095), ("load", 0.0517)]),
    ] {
        assert!(!s.stuck && s.speed > 50.0 && s.blast.len() > 5000 && s.blast.iter().all(|v| v.is_finite()));
    }
    let s = with("revolver", &[("friction", 3e7), ("powder", 0.00012)]);
    assert!(s.stuck && s.speed == 0.0 && s.blast.iter().all(|v| v.is_finite()));
    assert!(t.elapsed().as_secs_f64() < 20.0, "{:?}", t.elapsed());
}

/// A hammer on steel clicks: energy high up, over within milliseconds, no single tone that rings like a pot.
#[test]
fn hammer_clicks_like_steel() {
    let e = files::all("environments").into_iter().find(|(n, _)| n == "open").unwrap().1;
    for (name, gun) in files::all("guns") {
        let h = gun.nums("head");
        let x = ask(&e, "gun", &format!(",\"fired\":0,\"gun\":{},\"from\":[0,1.5,0],\"ear\":[{},{},{}]", gun.text(), h[0], 1.5 + h[1], h[2])).unwrap().1.swap_remove(0);
        let x: Vec<f64> = x.iter().map(|v| *v as f64).collect();
        let i = (0..x.len()).max_by(|a, b| x[*a].abs().total_cmp(&x[*b].abs())).unwrap();
        let sum = |a: usize, b: usize| x[a..b].iter().map(|v| v * v).sum::<f64>() / (b - a) as f64;
        // mean frequency from the slope of the wave
        let (a, b) = x[i - 100..i + 400].windows(2).fold((0.0, 0.0), |s, w| (s.0 + w[1] * w[1], s.1 + (w[1] - w[0]).powi(2)));
        let mid = (b / a).sqrt().min(2.0) / 2.0;
        let mid = mid.asin() * 48e3 / std::f64::consts::PI;
        let fall = 10.0 * (sum(i, i + 96) / sum(i + 960, i + 1440)).log10();
        println!("{name}: {mid:.0} Hz, {fall:.0} dB down after 20 ms");
        assert!((6e3..15e3).contains(&mid) && fall > 30.0, "{name}: {mid:.0} Hz, {fall:.0} dB");
    }
}

/// Late echoes are a wash, not single cracks: the level hardly jumps from one 2 ms piece to the next, also behind a fast bullet.
#[test]
fn tails_do_not_crackle() {
    for t in recipe(&Json::parse(r#"{"gun":"m16","secs":2.4,"files":[{"place":"street"},{"place":"desert"}]}"#).unwrap(), &Json::obj(vec![])).unwrap() {
        let x = take(&t).unwrap();
        let level: Vec<f64> = x[9600..43_200].chunks(96).map(|c| 10.0 * (c.windows(2).map(|w| ((w[1] - w[0]) as f64).powi(2)).sum::<f64>() + 1e-14).log10()).collect();
        let jump = (level.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f64>() / level.len() as f64 / 2.0).sqrt();
        println!("{}: {jump:.1} dB", t.file);
        assert!(jump < 2.2, "{} {jump:.1}", t.file);
    }
}
