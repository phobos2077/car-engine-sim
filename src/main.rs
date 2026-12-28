use engine_sim::json::Json;
use engine_sim::listen::{mix, stems, Listener, Place, Stem, FAR};
use engine_sim::sim::{run, Grid, Take};
use engine_sim::{dsp, files, loops, server, shots, voice};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const HELP: &str = "engine_sim: sound of an engine from its physics

  (nothing) | serve [port]           run the engine in your browser: 3D view, controls, sound (serve: does not open it)
  render <scenario> [--out prefix]   one scenario (name, a .json file, or JSON text) -> WAVs: mix and stems
  demo                               all scenarios + a page to listen -> out/listen/listen.html
  loops [--out dir]                  loops over speed and load, starter, catch, stop, for three places, for games -> out/loops/
  shots <recipe.json> [--out dir]    gunshots for games, as the recipe lists them -> out/shots/ (keys: docs/model.md 'Shots for games')
  shots --gun m16 --place street     one shot; also with a recipe, then for all its files: --from x,y,z --ear x,y,z (from the muzzle)
                                     --secs s --level dB --file name --set gun.barrel=0.4 --set place.secs=2
  voice 'MAMA ZIMA'                   a human voice, Latin or Russian letters as they sound: SH, ZH, X -> out/voice.wav
                                     --voice man|woman|file --out file.wav --each s --set pitch=140 (push, gap, body, nose, vibrato, unrest)
  phrase anthem_ussr                 a phrase or song of the folder phrases; the same options, --words 'text' or --words file.txt
  site <dir> <engine_sim.wasm>       writes the browser version (static files)
  export                             writes the built-in engines, scenarios, environments, guns, voices and phrases as files to change
  measure <file.wav> ...             third-octave levels of recordings

  --engine <name|file>   engines/<name>.json (default fastback)
  --set path=value       change a parameter, e.g. --set intake.blower.ratio=0.9 (repeatable)
  --listener x,y,z       metres; car centre 0,0,0 on the ground, -z = front, x = right
  --ground 0..1          strength of the ground reflection
  --place open|street|cabin|all   surroundings; cabin = driver's seat
  --over n --dx metres   grid: 48 kHz x n, cell size (default 4, 0.011)
  --seed n               another run of the same engine
  --channels             also write every single source";

fn db(x: f64) -> f64 {
    20.0 * (x.max(1e-9) / 2e-5).log10()
}

fn main() {
    if let Err(e) = cli() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn cli() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let opt = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned();
    // the scenario may name its engine; changes by --set come on top of whichever it is
    let scene = match (a.first().map(|s| s.as_str()), a.get(1)) {
        (Some("render"), Some(n)) => Some(files::load("scenarios", n)?),
        _ => None,
    };
    let named = scene.as_ref().and_then(|s| s.at("engine")).and_then(|v| v.str()).map(String::from);
    let mut eng = files::load("engines", &opt("--engine").or(named).unwrap_or("fastback".into()))?;
    for (i, x) in a.iter().enumerate() {
        if x == "--set" && a[0] != "shots" && a[0] != "voice" && a[0] != "phrase" {
            let (k, v) = a.get(i + 1).and_then(|s| s.split_once('=')).ok_or("--set needs path=value")?;
            if eng.at(k).is_none() {
                eprintln!("note: `{k}` is not in the engine file");
            }
            eng.set(k, Json::parse(v)?)?;
        }
    }
    let mut g = Grid::default();
    if let Some(o) = opt("--over") { g.over = o.parse().map_err(|_| "--over: whole number")?; }
    if let Some(o) = opt("--dx") { g.dx = o.parse().map_err(|_| "--dx: metres")?; }
    let seed = opt("--seed").and_then(|s| s.parse().ok()).unwrap_or(1);
    let threads = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).max(1);
    match a.first().map(|s| s.as_str()) {
        Some("render") => {
            let sc = scene.ok_or("which scenario?")?;
            let t = run(&eng, &sc, g, seed, &|_| {})?;
            report(&t);
            let mut l = Listener::read(&eng, &sc);
            if let Some(p) = opt("--listener") {
                let v: Vec<f64> = p.split(',').filter_map(|x| x.parse().ok()).collect();
                l.pos = v.try_into().map_err(|_| "--listener x,y,z")?;
            }
            if let Some(q) = opt("--ground") { l.ground = q.parse().map_err(|_| "--ground 0..1")?; }
            let out = opt("--out").unwrap_or("out/render".into());
            if let Some(d) = Path::new(&out).parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
            let w = |n: &str, x: &[&[f32]]| -> Result<(), String> {
                println!("  {n:14} {:6.1} dB SPL at the listener, peak {:.2} Pa", db(dsp::rms(x[0])), dsp::peak(x[0]));
                dsp::write_wav(Path::new(&format!("{out}{n}.wav")), x, 48_000, 0.89 / x.iter().map(|c| dsp::peak(c)).fold(1e-9, f32::max)).map_err(|e| e.to_string())
            };
            println!("  loose shield: {} knocks", t.knocks);
            let place = opt("--place").unwrap_or_default();
            for p in if place == "all" { vec!["open", "street", "cabin"] } else { vec![place.as_str()] } {
                let l = match p { "" => l, "cabin" => Listener::driver(), p => Listener { place: Place::parse(p), ..l } };
                let k = if place == "all" { format!("_{p}") } else { String::new() };
                let s = stems(&t, &eng, l);
                let m = mix(&s);
                w(&k, &[&m[0], &m[1]])?;
                for x in &s { w(&format!("{k}_{}", x.name), &[&x.ear[0], &x.ear[1]])?; }
            }
            if a.iter().any(|x| x == "--channels") {
                for (n, x) in t.names.iter().zip(&t.ch) { w(&format!("_ch_{n}"), &[x])?; }
            }
            Ok(())
        }
        Some("demo") => demo(&eng, threads),
        Some("loops") => {
            let out = opt("--out").map(PathBuf::from).unwrap_or("out/loops".into());
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let shots: Vec<_> = files::all("scenarios").into_iter().filter(|s| s.0 == "stop").collect();
            loops::write_set(&eng, &out, &shots, threads)?;
            println!("{}", out.display());
            Ok(())
        }
        Some("shots") => {
            let out = opt("--out").map(PathBuf::from).unwrap_or("out/shots".into());
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let mut over = Json::obj(vec![]);
            for k in ["gun", "place", "file"] { if let Some(v) = opt(&format!("--{k}")) { over.set(k, v.as_str().into())?; } }
            for k in ["secs", "level"] { if let Some(v) = opt(&format!("--{k}")) { over.set(k, Json::parse(&v)?)?; } }
            for k in ["from", "ear"] { if let Some(v) = opt(&format!("--{k}")) { over.set(k, Json::parse(&format!("[{v}]"))?)?; } }
            let mut set = std::collections::BTreeMap::new();
            for (i, _) in a.iter().enumerate().filter(|x| x.1 == "--set") {
                let (k, v) = a.get(i + 1).and_then(|s| s.split_once('=')).ok_or("--set needs path=value")?;
                set.insert(k.to_string(), Json::parse(v)?);
            }
            if !set.is_empty() { over.set("set", Json::Obj(set))?; }
            let list = match a.get(1).filter(|n| !n.starts_with("--")) {
                Some(n) => Json::parse(&std::fs::read_to_string(n).map_err(|e| format!("{n}: {e}"))?).map_err(|e| format!("{n}: {e}"))?,
                None => Json::obj(vec![]),
            };
            let jobs = shots::recipe(&list, &over)?;
            let next = AtomicUsize::new(0);
            let failed = std::sync::Mutex::new(vec![]);
            std::thread::scope(|s| for _ in 0..threads.min(jobs.len()) {
                s.spawn(|| while let Some(take) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let p = out.join(format!("{}.wav", take.file));
                    let r = shots::take(take).and_then(|x| dsp::write_wav(&p, &[&x], 48_000, 1.0).map_err(|e| e.to_string()));
                    match r { Ok(()) => println!("{}", p.display()), Err(e) => failed.lock().unwrap().push(format!("{}: {e}", take.file)) }
                });
            });
            let f = failed.into_inner().unwrap();
            if f.is_empty() { Ok(()) } else { Err(f.join("; ")) }
        }
        Some(kind @ ("voice" | "phrase")) => {
            let j = files::load("voices", &opt("--voice").unwrap_or("man".into()))?;
            let text = a.get(1).filter(|t| !t.starts_with("--")).ok_or("which words? e.g. voice \"MAMA\"; or which phrase? e.g. phrase anthem_ussr")?;
            let mut set = Json::obj(vec![]);
            for (i, _) in a.iter().enumerate().filter(|x| x.1 == "--set") {
                let (k, v) = a.get(i + 1).and_then(|s| s.split_once('=')).ok_or("--set needs name=value")?;
                set.set(k, Json::parse(v)?)?;
            }
            let each = opt("--each").map_or(Ok(0.0), |s| s.parse::<f64>()).map_err(|_| "--each: seconds")?.clamp(0.0, 20.0);
            let x = if kind == "phrase" { let w = opt("--words").unwrap_or_default(); voice::phrase(&j, &files::load("phrases", text)?, &if w.ends_with(".txt") { std::fs::read_to_string(&w).map_err(|e| format!("{w}: {e}"))? } else { w }, &set, g.over, seed)? } else { voice::say(&j, text, &set, each, g.over, seed)? };
            let m: Vec<f32> = (0..x[0].len()).map(|i| x[0][i] + x[1][i] + x[2][i]).collect();
            let out = opt("--out").unwrap_or("out/voice.wav".into());
            dsp::write_wav(Path::new(&out), &[&m], 48_000, 0.89 / dsp::peak(&m).max(1e-9)).map_err(|e| e.to_string())?;
            println!("{out}: {:.1} s, {:.0} dB at 1 m, peak {:.2} Pa", m.len() as f64 / 48e3, db(dsp::rms(&m)), dsp::peak(&m));
            Ok(())
        }
        None => server::serve(None, true),
        Some("serve") => server::serve(a.get(1).and_then(|p| p.parse().ok()), false),
        Some("site") => site(Path::new(a.get(1).ok_or("which folder?")?), Path::new(a.get(2).ok_or("which .wasm file?")?)),
        Some("export") => {
            for kind in ["engines", "scenarios", "environments", "guns", "voices", "phrases"] {
                std::fs::create_dir_all(kind).map_err(|e| e.to_string())?;
                for (n, t) in files::built_in(kind) {
                    let p = Path::new(kind).join(format!("{n}.json"));
                    // never over somebody's changes
                    if !p.exists() { std::fs::write(&p, t).map_err(|e| e.to_string())?; println!("{}", p.display()); }
                }
            }
            Ok(())
        }
        Some("measure") => {
            for f in &a[1..] {
                let (x, r) = dsp::read_wav(Path::new(f))?;
                let t = dsp::thirds(&x, r as f64);
                let top = 10.0 * t.iter().map(|v| 10f64.powf(v.1 / 10.0)).sum::<f64>().log10();
                println!("{f}\n  {}", t.iter().map(|v| format!("{:.0}:{:.0}", v.0, v.1 - top)).collect::<Vec<_>>().join(" "));
            }
            Ok(())
        }
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}

fn report(t: &Take) {
    println!("{:.1} s of sound in {:.1} s, largest CFL {:.2}, pipe walls {:.0}-{:.0} K, {:.2} g burnt in the exhaust", t.ch[0].len() as f64 / 48e3, t.secs, t.cfl,
        t.wall.iter().fold(f64::MAX, |a, &b| a.min(b)), t.wall.iter().fold(0.0, |a: f64, &b| a.max(b)), t.burnt * 1e3);
    for x in t.tele.iter().step_by((t.tele.len() / 16).max(1)) {
        println!("  t {:5.2}  rpm {:4.0}  throttle {:.2}  manifold {:.2} bar  torque {:4.0} Nm  misfires {:3}  {:3.0} km/h", x.t, x.rpm, x.throttle, x.map, x.torque, x.misfires, x.speed * 3.6);
    }
    println!("  level at 1 m from each source:");
    for (n, c) in t.names.iter().zip(&t.ch) {
        println!("  {n:14} {:6.1} dB", db(dsp::rms(c)));
    }
}

/// Render every scenario and write the page to listen and compare (plain files, opens without the app).
fn demo(eng: &Json, threads: usize) -> Result<(), String> {
    let out = PathBuf::from("out/listen");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let sc = files::all("scenarios");
    let next = AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some((n, sc)) = sc.get(i) else { return };
                let one = || -> Result<Json, String> {
                    let other = sc.at("engine").and_then(|v| v.str());
                    let e = match other { Some(n) => files::load("engines", n)?, None => eng.clone() };
                    let t = run(&e, sc, Grid::default(), 1, &|_| {})?;
                    let here = Listener::read(&e, sc);
                    let w = |k: &str, x: &[&[f32]]| dsp::write_wav(&out.join(format!("{n}_{k}.wav")), x, 48_000, 0.89 / x.iter().map(|c| dsp::peak(c)).fold(1e-6, f32::max)).map_err(|e| e.to_string());
                    let (mut st, mut level) = (vec![], 0.0);
                    for (k, l) in [("street", Listener { place: Place::Street, ..here }), ("cabin", Listener::driver()), ("far", Listener { place: Place::Street, pos: FAR, ..here }), ("open", Listener { place: Place::Open, ..here })] {
                        if other.is_some() && k != "open" { continue; }
                        let q = stems(&t, &e, l);
                        let m = mix(&q);
                        w(k, &[&m[0], &m[1]])?;
                        if st.is_empty() { level = db(dsp::rms(&m[0])); st = q; }
                    }
                    for Stem { name, ear } in &st { w(name, &[&ear[0], &ear[1]])?; }
                    println!("{n}: {:.0} s sound in {:.0} s", t.ch[0].len() as f64 / 48e3, t.secs);
                    Ok(Json::obj(vec![
                        ("name", n.as_str().into()), ("title", sc.s("title").into()), ("db", level.round().into()), ("places", Json::Bool(other.is_none())),
                        ("rpm", Json::Arr(t.tele.iter().step_by(25).map(|x| x.rpm.round().into()).collect())), ("secs", sc.f("duration").into()),
                    ]))
                };
                match one() {
                    Ok(j) => rows.lock().unwrap().push((i, j)),
                    Err(e) => eprintln!("{n}: {e}"),
                }
            });
        }
    });
    let mut v = rows.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    if v.len() != sc.len() {
        return Err("not every scenario could be rendered".into());
    }
    let data = Json::Arr(v.into_iter().map(|x| x.1).collect()).text();
    let page = files::LISTEN.replace("/*DATA*/[]", &data);
    std::fs::write(out.join("listen.html"), page).map_err(|e| e.to_string())?;
    println!("{}", out.join("listen.html").display());
    Ok(())
}

/// The browser version: the same page, with the simulator as WebAssembly instead of this program behind it.
fn site(dir: &Path, wasm: &Path) -> Result<(), String> {
    let web = dir.join("web");
    let w = |p: PathBuf, b: &[u8]| std::fs::write(&p, b).map_err(|e| format!("{}: {e}", p.display()));
    std::fs::create_dir_all(&web).map_err(|e| e.to_string())?;
    for (n, t) in files::PAGES {
        match *n {
            "index.html" | "places.html" | "voice.html" => w(dir.join(n), t.replace("<html lang=\"en\">", "<html lang=\"en\" data-browser>").as_bytes())?,
            "runs.html" => {}
            _ => w(web.join(n), t.as_bytes())?,
        }
    }
    w(web.join("engine-worker.js"), files::WORKER.as_bytes())?;
    // (what is marked as private is for this computer only)
    for kind in ["engines", "environments", "guns", "voices", "phrases"] {
        w(web.join(format!("{kind}.json")), Json::Arr(files::all(kind).into_iter().filter(|(_, j)| !matches!(j.at("private"), Some(Json::Bool(true)))).map(|(n, j)| Json::obj(vec![("name", n.as_str().into()), ("data", j)])).collect()).text().as_bytes())?;
    }
    w(web.join("engine_sim.wasm"), &std::fs::read(wasm).map_err(|e| format!("{}: {e}", wasm.display()))?)?;
    println!("{}", dir.display());
    Ok(())
}
