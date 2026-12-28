//! Engines, scenarios, environments and pages travel inside the program. Own files in the folders of these names where it is
//! started come on top; one with the same name replaces the built-in one.
use crate::json::Json;
use std::path::PathBuf;

macro_rules! inside {
    ($kind:literal: $($n:literal)*) => { &[$(($n, include_str!(concat!("../", $kind, "/", $n, ".json")))),*] };
}
const ENGINES: &[(&str, &str)] = inside!("engines": "bigblock_mufflers" "fastback" "fastback_muscle" "fastback_raw");
const ENVIRONMENTS: &[(&str, &str)] = inside!("environments": "cabin" "desert" "engine_bay" "garage" "open" "street");
const GUNS: &[(&str, &str)] = inside!("guns": "shotgun" "revolver" "m16");
const VOICES: &[(&str, &str)] = inside!("voices": "man" "woman");
const PHRASES: &[(&str, &str)] = inside!("phrases": "anthem_ussr" "alphabet_russian" "hello" "mama" "grass" "sasha" "karl" "cuckoo" "family");
const SCENARIOS: &[(&str, &str)] = inside!("scenarios": "blips" "check_1750" "check_idle" "crackle" "cruise" "idle" "limiter" "overrun" "pull" "startup" "stop" "sweep");

pub const PAGES: &[(&str, &str)] = &[
    ("index.html", include_str!("../web/index.html")), ("runs.html", include_str!("../web/runs.html")), ("places.html", include_str!("../web/places.html")), ("voice.html", include_str!("../web/voice.html")), ("voice.js", include_str!("../web/voice.js")), ("body.js", include_str!("../web/body.js")), ("gl.js", include_str!("../web/gl.js")),
    ("link.js", include_str!("../web/link.js")), ("live.js", include_str!("../web/live.js")), ("panel.js", include_str!("../web/panel.js")),
    ("scene.js", include_str!("../web/scene.js")), ("sound.js", include_str!("../web/sound.js")), ("places.js", include_str!("../web/places.js")),
];
pub const WORKER: &str = include_str!("../web/engine-worker.js");
pub const LISTEN: &str = include_str!("../web/listen.html");

pub fn page(name: &str) -> Option<&'static str> {
    PAGES.iter().find(|p| p.0 == name).map(|p| p.1)
}
pub fn built_in(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind { "engines" => ENGINES, "environments" => ENVIRONMENTS, "guns" => GUNS, "voices" => VOICES, "phrases" => PHRASES, _ => SCENARIOS }
}

/// `name`: JSON text, a path ending in .json, or a name in the own folder or in the program.
pub fn load(kind: &str, name: &str) -> Result<Json, String> {
    if name.trim_start().starts_with('{') {
        return Json::parse(name);
    }
    let own = if name.ends_with(".json") { PathBuf::from(name) } else { PathBuf::from(kind).join(format!("{name}.json")) };
    let text = match (std::fs::read_to_string(&own), built_in(kind).iter().find(|f| f.0 == name)) {
        (Ok(t), _) => t,
        (_, Some(f)) => f.1.to_string(),
        (Err(e), None) => return Err(format!("{}: {e}; built in: {}", own.display(), built_in(kind).iter().map(|f| f.0).collect::<Vec<_>>().join(", "))),
    };
    let mut j = Json::parse(&text).map_err(|e| format!("{name}: {e}"))?;
    // words of a song may lie beside it as plain text
    if kind == "phrases" { if let Ok(t) = std::fs::read_to_string(own.with_extension("txt")) { j.set("words", Json::Str(t))?; } }
    Ok(j)
}

/// All of them by name, in their `order`. Own files that cannot be read are named on the console.
pub fn all(kind: &str) -> Vec<(String, Json)> {
    let mut names: Vec<String> = built_in(kind).iter().map(|f| f.0.to_string()).collect();
    for f in std::fs::read_dir(kind).into_iter().flatten().flatten() {
        if let Some(n) = f.file_name().to_string_lossy().strip_suffix(".json") {
            if !names.iter().any(|x| x == n) { names.push(n.into()); }
        }
    }
    let mut v: Vec<(String, Json)> = names.into_iter().filter_map(|n| load(kind, &n).map_err(|e| eprintln!("left out: {e}")).ok().map(|j| (n, j))).collect();
    v.sort_by(|a, b| a.1.f_or("order", 0.0).total_cmp(&b.1.f_or("order", 0.0)));
    v
}
