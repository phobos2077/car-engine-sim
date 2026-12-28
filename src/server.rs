//! The program's local pages: http://127.0.0.1:<port>. Only this computer can reach it.
use crate::{dsp, files};
use crate::json::Json;
use crate::listen::{stems, Listener, Place, Stem};
use crate::live::responses_for;
use crate::stream::{stream, Live};
use crate::sim::{run, Grid, Take};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

struct Job {
    progress: f64,
    error: Option<String>,
    eng: Json,
    sc: Json,
    take: Option<Take>,
    /// the last place listened from, all stems
    heard: Option<(String, Arc<Vec<Stem>>)>,
}
/// The one running engine and its number.
type Running = Arc<Mutex<(u64, Option<Arc<Live>>)>>;
type Jobs = Arc<Mutex<(u64, BTreeMap<u64, Job>)>>;
const KEEP: usize = 12;

/// `open`: show the page in the browser. Without a wished port the first free one from 8770 on is taken.
pub fn serve(port: Option<u16>, open: bool) -> Result<(), String> {
    let ports = port.map_or(8770..=8779, |p| p..=p);
    let (l, port) = ports.clone().find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok().map(|l| (l, p))).ok_or(format!("port {} is in use", ports.start()))?;
    let url = format!("http://127.0.0.1:{port}");
    println!("The engine runs at {url}\nA human voice: {url}/voice\nFinished runs, spectrum, single sources: {url}/runs\nClose this window or press Ctrl+C to end.");
    if open {
        let _ = if cfg!(windows) { std::process::Command::new("cmd").args(["/c", "start", "", &url]).spawn() } else { std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(&url).spawn() };
    }
    let jobs: Jobs = Default::default();
    let running: Running = Default::default();
    for s in l.incoming().flatten() {
        let (j, l) = (jobs.clone(), running.clone());
        std::thread::spawn(move || {
            let _ = handle(s, &j, &l, port);
        });
    }
    Ok(())
}

fn send(s: &mut TcpStream, code: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    write!(s, "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len())?;
    s.write_all(body)
}
fn json(s: &mut TcpStream, j: Json) -> std::io::Result<()> {
    send(s, "200 OK", "application/json", j.text().as_bytes())
}
fn list(kind: &str) -> Json {
    Json::Arr(files::all(kind).into_iter().map(|(n, j)| Json::obj(vec![("name", n.as_str().into()), ("data", j)])).collect())
}

fn handle(mut s: TcpStream, jobs: &Jobs, running: &Running, port: u16) -> std::io::Result<()> {
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut it = line.split_whitespace();
    let (method, url) = (it.next().unwrap_or("").to_string(), it.next().unwrap_or("").to_string());
    let (mut len, mut own) = (0usize, true);
    let here = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? <= 2 {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            let v = v.trim();
            match k.to_ascii_lowercase().as_str() {
                "content-length" => len = v.parse().unwrap_or(0),
                "host" => own &= here.iter().any(|x| x == v),
                "origin" => own &= here.iter().any(|x| v == format!("http://{x}")),
                _ => {}
            }
        }
    }
    // other web pages in the browser must not drive the simulator
    if !own || len > 1 << 20 {
        return send(&mut s, "403 Forbidden", "text/plain", b"local use only");
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    let parts: Vec<&str> = url.trim_matches('/').split('/').collect();
    match (method.as_str(), parts.as_slice()) {
        ("GET", [""]) => send(&mut s, "200 OK", "text/html; charset=utf-8", files::page("index.html").unwrap().as_bytes()),
        ("GET", ["runs"]) => send(&mut s, "200 OK", "text/html; charset=utf-8", files::page("runs.html").unwrap().as_bytes()),
        ("GET", ["places"]) => send(&mut s, "200 OK", "text/html; charset=utf-8", files::page("places.html").unwrap().as_bytes()),
        ("GET", ["voice"]) => send(&mut s, "200 OK", "text/html; charset=utf-8", files::page("voice.html").unwrap().as_bytes()),
        ("GET", ["web", n]) if n.ends_with(".js") => match files::page(n) {
            Some(t) => send(&mut s, "200 OK", "text/javascript; charset=utf-8", t.as_bytes()),
            None => send(&mut s, "404 Not Found", "text/plain", b""),
        },
        // a new running engine; it ends the one before
        ("POST", ["api", "live"]) => {
            let Ok(eng) = Json::parse(&String::from_utf8_lossy(&body)) else { return send(&mut s, "400 Bad Request", "text/plain", b"engine expected") };
            let mut r = running.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(old) = r.1.take() {
                old.close();
            }
            r.0 += 1;
            r.1 = Some(Arc::new(Live::new(eng)));
            let id = r.0;
            drop(r);
            json(&mut s, Json::obj(vec![("id", (id as f64).into())]))
        }
        (_, ["api", "live", id, rest @ ..]) => {
            let live = {
                let r = running.lock().unwrap_or_else(|e| e.into_inner());
                r.1.clone().filter(|_| id.parse() == Ok(r.0))
            };
            let Some(live) = live else { return send(&mut s, "404 Not Found", "text/plain", b"this engine no longer runs") };
            let read = || Json::parse(&String::from_utf8_lossy(&body));
            match (method.as_str(), rest) {
                ("GET", ["stream"]) => {
                    s.set_nodelay(true)?;
                    write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n")?;
                    stream(&mut s, &live)
                }
                ("POST", ["control"]) => {
                    if let Ok(j) = read() { live.control(&j); }
                    send(&mut s, "204 No Content", "text/plain", b"")
                }
                ("POST", ["engine"]) => {
                    let Ok(j) = read() else { return send(&mut s, "400 Bad Request", "text/plain", b"engine expected") };
                    *live.next.lock().unwrap() = Some(j);
                    send(&mut s, "204 No Content", "text/plain", b"")
                }
                // response from every group of sources to both ears: /responses/<x,y,z>/<ground>/<place>
                ("GET", ["responses", pos, ground, place]) => {
                    let v: Vec<f64> = pos.split(',').filter_map(|x| x.parse().ok()).collect();
                    if v.len() != 3 { return send(&mut s, "400 Bad Request", "text/plain", b"x,y,z expected"); }
                    let mut l = Listener { pos: [v[0], v[1], v[2]], ground: ground.parse().unwrap_or(0.85), place: Place::parse(place) };
                    if l.place == Place::Cabin { l = Listener::driver(); }
                    let eng = live.eng.lock().unwrap().clone();
                    match std::panic::catch_unwind(|| responses_for(&eng, l)) {
                        Ok(Ok(b)) => send(&mut s, "200 OK", "application/octet-stream", &b),
                        _ => send(&mut s, "500 Internal Server Error", "text/plain", b"no response for this place"),
                    }
                }
                _ => send(&mut s, "404 Not Found", "text/plain", b""),
            }
        }
        ("GET", ["api", "engines"]) => json(&mut s, list("engines")),
        ("GET", ["api", "environments"]) => json(&mut s, list("environments")),
        ("GET", ["api", "guns"]) => json(&mut s, list("guns")),
        ("GET", ["api", "voices"]) => json(&mut s, list("voices")),
        ("GET", ["api", "phrases"]) => json(&mut s, list("phrases")),
        ("POST", ["api", "voice"]) => {
            let Ok(q) = Json::parse(&String::from_utf8_lossy(&body)) else { return send(&mut s, "400 Bad Request", "text/plain", b"question expected") };
            match std::panic::catch_unwind(|| crate::voice::answer(&q)) {
                Ok(Ok(b)) => send(&mut s, "200 OK", "application/octet-stream", &b),
                Ok(Err(e)) => send(&mut s, "422 Unprocessable Content", "text/plain; charset=utf-8", e.as_bytes()),
                _ => send(&mut s, "500 Internal Server Error", "text/plain", b"this voice could not be calculated"),
            }
        }
        ("POST", ["api", "place"]) => {
            let Ok(q) = Json::parse(&String::from_utf8_lossy(&body)) else { return send(&mut s, "400 Bad Request", "text/plain", b"question expected") };
            match std::panic::catch_unwind(|| crate::places::answer(&q)) {
                Ok(Ok(b)) => send(&mut s, "200 OK", "application/octet-stream", &b),
                Ok(Err(e)) => send(&mut s, "422 Unprocessable Content", "text/plain; charset=utf-8", e.as_bytes()),
                _ => send(&mut s, "500 Internal Server Error", "text/plain", b"this place could not be calculated"),
            }
        }
        ("GET", ["api", "scenarios"]) => json(&mut s, list("scenarios")),
        ("POST", ["api", "render"]) => {
            let q = match Json::parse(&String::from_utf8_lossy(&body)) {
                Ok(q) if q.at("engine").is_some() && q.at("scenario.duration").is_some() => q,
                _ => return send(&mut s, "400 Bad Request", "text/plain", b"engine and scenario expected"),
            };
            let (eng, sc) = (q.at("engine").unwrap().clone(), q.at("scenario").unwrap().clone());
            if sc.f("duration") > 60.0 {
                return send(&mut s, "400 Bad Request", "text/plain", b"60 s at most");
            }
            let id = {
                let mut j = jobs.lock().unwrap();
                j.0 += 1;
                let id = j.0;
                j.1.insert(id, Job { progress: 0.0, error: None, eng: eng.clone(), sc: sc.clone(), take: None, heard: None });
                while j.1.len() > KEEP {
                    j.1.pop_first();
                }
                id
            };
            let jj = jobs.clone();
            std::thread::spawn(move || {
                let p = jj.clone();
                let seed = sc.f_or("seed", 1.0) as u64;
                // wrong numbers in the page end this job's thread, not the app: report them
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&eng, &sc, Grid::default(), seed, &|x| if let Some(j) = p.lock().unwrap().1.get_mut(&id) { j.progress = x })));
                if let Some(j) = jj.lock().unwrap_or_else(|e| e.into_inner()).1.get_mut(&id) {
                    match res {
                        Ok(Ok(t)) => j.take = Some(t),
                        Ok(Err(e)) => j.error = Some(e),
                        Err(e) => j.error = Some(e.downcast_ref::<String>().cloned().unwrap_or("the simulation stopped".into())),
                    }
                }
            });
            json(&mut s, Json::obj(vec![("id", (id as f64).into())]))
        }
        ("GET", ["api", "job", id]) => {
            let j = jobs.lock().unwrap();
            let r = match id.parse().ok().and_then(|i: u64| j.1.get(&i)) {
                None => Json::obj(vec![("error", "no such render".into())]),
                Some(j) => {
                    let mut o = vec![("progress", j.progress.into()), ("done", Json::Bool(j.take.is_some()))];
                    if let Some(e) = &j.error {
                        o.push(("error", e.as_str().into()));
                    }
                    if let Some(t) = &j.take {
                        let pick = |f: fn(&crate::sim::Tele) -> f64| Json::Arr(t.tele.iter().step_by(20).map(|x| Json::Num((f(x) * 100.0).round() / 100.0)).collect());
                        o.extend([("rpm", pick(|x| x.rpm)), ("throttle", pick(|x| x.throttle)), ("map", pick(|x| x.map)), ("torque", pick(|x| x.torque)), ("secs", t.secs.into())]);
                    }
                    Json::obj(o)
                }
            };
            drop(j);
            json(&mut s, r)
        }
        // /api/wav/<id>/<stem>/<x,y,z>/<ground>/<place>: stems at a listener, all with one gain; a new place needs no new simulation
        ("GET", ["api", "wav", id, stem, pos, ground, place]) => {
            let v: Vec<f64> = pos.split(',').filter_map(|x| x.parse().ok()).collect();
            let g: f64 = ground.parse().unwrap_or(0.85);
            let id: u64 = id.parse().unwrap_or(0);
            let key = format!("{pos}/{ground}/{place}");
            let out = {
                // stays locked: the other stems of the same place wait and take what is ready
                let mut j = jobs.lock().unwrap();
                j.1.get_mut(&id).and_then(|j| {
                    if j.heard.as_ref().map_or(true, |h| h.0 != key) {
                        let mut l = Listener::read(&j.eng, &j.sc);
                        if v.len() == 3 {
                            l = Listener { pos: [v[0], v[1], v[2]], ground: g, place: Place::parse(place) };
                        }
                        if l.place == Place::Cabin {
                            l = Listener::driver();
                        }
                        j.heard = Some((key, Arc::new(stems(j.take.as_ref()?, &j.eng, l))));
                    }
                    j.heard.as_ref().map(|h| h.1.clone())
                })
            };
            match out.as_ref().and_then(|o| o.iter().find(|x| x.name == *stem).map(|x| (o, x))) {
                None => send(&mut s, "404 Not Found", "text/plain", b""),
                Some((all, x)) => {
                    let top = all.iter().flat_map(|s| &s.ear).map(|x| dsp::peak(x)).fold(1e-9, f32::max);
                    let f = std::env::temp_dir().join(format!("engine_sim_{}_{id}_{stem}.wav", std::process::id()));
                    dsp::write_wav(&f, &[&x.ear[0], &x.ear[1]], 48_000, 0.5 / top)?;
                    let b = std::fs::read(&f)?;
                    let _ = std::fs::remove_file(&f);
                    write!(s, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nX-Full-Scale-Pa: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", top / 0.5, b.len())?;
                    s.write_all(&b)
                }
            }
        }
        _ => send(&mut s, "404 Not Found", "text/plain", b""),
    }
}
