use engine_sim::json::Json;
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
