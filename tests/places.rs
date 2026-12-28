use engine_sim::json::Json;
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
    let gun = files::load("guns", "shotgun").unwrap().text();
    for (name, e) in files::all("environments") {
        let (h, x) = ask(&e, "gun", &format!(",\"true_ear\":1,\"gun\":{gun}")).unwrap();
        assert!(x.iter().all(|c| c.iter().all(|v| v.is_finite())) && h.f("peak") > 135.0 && h.f("peak") < 185.0, "{name} {}", h.f("peak"));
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
