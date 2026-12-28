//! From letters to orders for lips, tongue, soft palate and folds. A consonant is a narrow place laid over the vowel (Story 2005),
//! so the tongue is already on its way to the next vowel while the lips are shut. Data: `consonants` in voices/*.json.
use crate::json::Json;

#[derive(Clone, Debug)]
pub struct Sound {
    pub name: String,
    /// place (0 = glottis, 1 = lips), area there (m2), length of the narrowing (share of the way) and how much more of it lies towards the glottis
    pub at: f64, pub area: f64, pub range: f64, pub skew: f64,
    /// 1 = just the area above, more = pressed on over a longer way
    pub much: f64,
    /// opening of the soft palate, half gap of the folds at the back (m, 0 = voiced)
    pub nose: f64, pub gap: f64,
    /// strength of the hiss and where the jet hits teeth or lips
    pub hiss: f64, pub hits: f64,
    /// highest corner of that hiss (Hz): thin sharp jets hiss higher than wide soft ones
    pub tone: f64,
    /// beats per second of a rolled sound, 0 = held
    pub beat: f64,
    /// how much wider the throat behind it gets while it lasts
    pub swell: f64,
    /// how far its place moves with the tongue of the next vowel (share of the way, forwards for I and E, back for U and O)
    pub follow: f64,
    /// how long it lasts (s), how fast it is formed (s), and how long before its end the folds close again
    pub secs: f64, pub tau: f64, pub early: f64,
}
impl Sound {
    /// Factor for the vowel's area at `x`, when this sound is formed `much` and the vowel leaves `there` at its place.
    #[inline]
    pub fn narrow(&self, x: f64, much: f64, there: f64) -> f64 {
        let r = 2.0 * self.range * if x < self.at { self.skew } else { 1.0 } / (1.0 + self.skew);
        let c = 1.0 - much * (1.0 - (self.area / there).min(1.0)) * (-(16f64.ln()) * ((x - self.at) / r).powi(2)).exp();
        // soft lips and tongue meet softly: the last of the way slows down, but ends shut
        let w = (0.8 * (self.much - 1.0)).clamp(0.0, 0.15);
        if c <= -w { 0.0 } else if c < w { (c + w).powi(2) / (4.0 * w) } else { c }
    }
}
pub fn sounds(j: &Json) -> Result<Vec<Sound>, String> {
    let Some(Json::Obj(m)) = j.at("consonants") else { return Ok(vec![]) };
    m.iter().map(|(n, c)| {
        let s = Sound {
            name: n.clone(), at: c.f_or("at", 1.0), area: c.f_or("area", 0.0) * 1e-4, range: c.f_or("range", 0.1), skew: c.f_or("skew", 1.0), much: c.f_or("much", 1.0),
            nose: c.f_or("nose", 0.0), gap: c.f_or("gap", 0.0) * 1e-3, hiss: c.f_or("hiss", 0.0), beat: c.f_or("beat", 0.0).clamp(0.0, 40.0), follow: c.f_or("follow", 0.0).clamp(0.0, 0.15), swell: c.f_or("swell", 0.0).clamp(0.0, 1.0), hits: c.f_or("hits", 1.0), tone: c.f_or("tone", 6000.0).max(600.0), secs: c.f_or("secs", 0.09), tau: c.f_or("tau", 0.012), early: c.f_or("early", 0.0),
        };
        if (0.1..=1.0).contains(&s.at) && s.range > 0.005 && s.skew > 0.0 && (0.0..3.0).contains(&s.much) && s.tau > 1e-3 { Ok(s) } else { Err(format!("consonant {n} cannot be formed")) }
    }).collect()
}

/// `Apart`: the folds are held this far apart (half gap, m), whatever the mouth does. `Breathe`: a quick deep breath,
/// `Sway`: vibrato of a held note.
pub enum Order { On(bool), Vowel(String), Close(Option<String>), Apart(f64), Tune(f64), Show(String), Breathe, Sway(f64) }

/// Cyrillic letters and pairs of letters.
const ALSO: [(&str, &str); 33] = [("А", "A"), ("О", "O"), ("У", "U"), ("Э", "E"), ("Е", "E"), ("И", "I"), ("Й", "Y"), ("М", "M"), ("Н", "N"), ("С", "S"), ("З", "Z"), ("Ш", "SH"), ("Щ", "SH"), ("Ж", "ZH"), ("Ф", "F"), ("В", "V"),
    ("П", "P"), ("Б", "B"), ("Т", "T"), ("Д", "D"), ("К", "K"), ("Г", "G"), ("Л", "L"), ("Р", "R"), ("Х", "X"), ("Ц", "TS"), ("Ч", "TSH"), ("Ё", "YO"), ("Ю", "YU"), ("Я", "YA"), ("Ы", "I"), ("Ь", ""), ("Ъ", "")];

enum Part { Vowel(String, bool), Close(Sound) }

/// Words of a text, each with its sounds.
fn read(text: &str, vowels: &[String], closes: &[Sound]) -> Result<Vec<(String, Vec<Part>)>, String> {
    let mut plain = text.to_uppercase();
    for (a, b) in ALSO { plain = plain.replace(a, b); }
    // as in "chat" and "cat"
    plain = plain.replace("CH", "TSH").replace('C', "K");
    let mut words = vec![];
    for w in plain.split(|c: char| c.is_whitespace() || ",.!?;:".contains(c)).filter(|w| !w.is_empty()) {
        let (mut parts, mut rest) = (vec![], w);
        while !rest.is_empty() {
            if rest.starts_with('-') { rest = &rest[1..]; continue; }
            // a short I
            if rest.starts_with('Y') && !closes.iter().any(|c| c.name == "Y") { parts.push(Part::Vowel("I".into(), true)); rest = &rest[1..]; continue; }
            let c = closes.iter().filter(|c| rest.starts_with(c.name.as_str())).max_by_key(|c| c.name.len());
            if let Some(c) = c { parts.push(Part::Close(c.clone())); rest = &rest[c.name.len()..]; }
            else if let Some(v) = vowels.iter().filter(|v| *v != "neutral" && rest.starts_with(v.as_str())).max_by_key(|v| v.len()) { parts.push(Part::Vowel(v.clone(), false)); rest = &rest[v.len()..]; }
            else { return Err(format!("no sound for \u{201c}{}\u{201d}; there are {} {}", rest.chars().next().unwrap(), vowels.iter().filter(|v| *v != "neutral").cloned().collect::<Vec<_>>().join(" "), closes.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(" "))); }
        }
        words.push((w.to_string(), parts));
    }
    if words.is_empty() { return Err("nothing to say".into()); }
    Ok(words)
}

/// When (s) what is ordered. `each`: seconds per vowel, 0 = as spoken: long alone, short between consonants.
pub fn orders(text: &str, vowels: &[String], closes: &[Sound], each: f64) -> Result<Vec<(f64, Order)>, String> {
    let words = read(text, vowels, closes)?;
    if words.iter().map(|w| w.1.len()).sum::<usize>() > 400 { return Err("too long for one go".into()); }
    let mut o = vec![];
    let mut t = 0.0;
    for (i, (word, parts)) in words.into_iter().enumerate() {
        let spoken = parts.iter().any(|p| matches!(p, Part::Close(_)));
        let long = if each > 0.0 { each } else if spoken { 0.13 } else { 0.9 };
        let next = |k: usize| parts[k..].iter().find_map(|p| if let Part::Vowel(v, _) = p { Some(v.clone()) } else { None });
        let last = parts.iter().rposition(|p| matches!(p, Part::Vowel(_, false)));
        // the mouth is there before the voice
        o.push((t, Order::Show(word)));
        // (a hiss at the start begins with lips at rest, or a tight U would swallow it)
        let hiss = matches!(parts.first(), Some(Part::Close(s)) if s.gap > 0.0 && s.much <= 1.0) && vowels.iter().any(|v| v == "neutral");
        if let Some(v) = next(0) { o.push((t, Order::Vowel(if hiss { "neutral".into() } else { v }))); }
        // (a rolled one starts to beat with the voice)
        if let Some(Part::Close(s)) = parts.first().filter(|p| matches!(p, Part::Close(s) if s.beat == 0.0)) { o.push((t, Order::Close(Some(s.name.clone())))); }
        t += if i == 0 { 0.15 } else { 0.2 };
        // the folds need a while to start: a voiced sound at the start is timed from the voice, not from the breath
        let lead = if matches!(parts.first(), Some(Part::Close(s)) if s.gap < 5e-4) { 0.1 } else { 0.0 };
        let count = parts.len() as f64;
        for (k, p) in parts.iter().enumerate() {
            if k == 0 { o.push((t, Order::On(true))); t += lead; }
            // the melody falls slowly over the word
            if spoken { o.push((t, Order::Tune(1.07 - 0.17 * k as f64 / count))); }
            match p {
                Part::Vowel(v, short) => {
                    o.push((t, Order::Close(None)));
                    o.push((t, Order::Vowel(v.clone())));
                    let s = if *short { 0.09 } else if spoken && Some(k) == last && each == 0.0 { 1.5 * long } else { long };
                    if spoken { t += s; } else {
                        o.push((t, Order::Tune(1.03)));
                        o.push((t + s * 0.4, Order::Tune(1.0)));
                        if k + 1 == parts.len() { o.push((t + s * 0.8, Order::Tune(0.93))); }
                        t += s;
                    }
                }
                Part::Close(s) => {
                    o.push((t, Order::Close(Some(s.name.clone()))));
                    // half way the tongue leaves for the next vowel
                    if let Some(v) = next(k) { o.push((t + if k == 0 && hiss { 0.8 } else { 0.25 } * s.secs, Order::Vowel(v))); }
                    // after the last vowel the tongue and lips go to rest
                    else if vowels.iter().any(|v| v == "neutral") { o.push((t + 0.1 * s.secs, Order::Vowel("neutral".into()))); }
                    let stop = s.much > 1.0 && s.nose == 0.0;
                    let end = k + 1 == parts.len();
                    // hisses and hums at either end of a word last longer
                    let secs = s.secs * if (end || k == 0) && !stop { 1.5 } else { 1.0 };
                    if s.gap > 0.0 {
                        // of a stop the folds part only when the mouth is shut, and are on their way together when it opens
                        o.push((t + if stop && k > 0 { 0.025 } else { 0.0 }, Order::Apart(s.gap)));
                        if !end { o.push((t + (secs - s.early).max(0.0), Order::Apart(0.0))); }
                    }
                    t += secs;
                    // at the end of a word: a stop opens while there is still breath, others fade first
                    if end { o.push((t + if stop { 0.0 } else { 0.13 }, Order::Close(None))); if stop { t += if s.gap > 0.0 { 0.05 } else { -0.04 }; } }
                }
            }
        }
        o.push((t, Order::On(false)));
        t += 0.16;
        o.push((t, Order::Apart(0.0)));
        o.push((t, Order::Tune(1.0)));
    }
    o.push((t + 0.25, Order::Show(String::new())));
    o.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(o)
}

/// One note: beats, half tones above the lowest of the song and the notes slurred to it; a breath after it.
struct Note { steps: Vec<(f64, f64)>, breath: bool, rest: bool }

/// "G4/.5 C5 D5/.5~C5/.5 , -/1": name and octave / beats (1 if left out), ~ slurs, a comma is a breath, - a rest, | is nothing.
fn notes(text: &str) -> Result<Vec<Note>, String> {
    let mut all: Vec<Note> = vec![];
    for w in text.split_whitespace().filter(|w| *w != "|") {
        if w == "," { if let Some(n) = all.last_mut() { n.breath = true; } continue; }
        let mut n = Note { steps: vec![], breath: false, rest: w.starts_with('-') };
        for s in w.split('~') {
            let (name, beats) = s.split_once('/').unwrap_or((s, "1"));
            let beats: f64 = beats.parse().ok().filter(|b| (0.05..=32.0).contains(b)).ok_or(format!("note {s}: how many beats?"))?;
            if n.rest { n.steps.push((beats, 0.0)); continue; }
            let mut c = name.chars();
            let mut h = match c.next() { Some('C') => 0.0, Some('D') => 2.0, Some('E') => 4.0, Some('F') => 5.0, Some('G') => 7.0, Some('A') => 9.0, Some('B') => 11.0, _ => return Err(format!("no note {s}")) };
            let mut left = c.as_str();
            if let Some(l) = left.strip_prefix('#') { h += 1.0; left = l; } else if let Some(l) = left.strip_prefix('b') { h -= 1.0; left = l; }
            h += 12.0 * left.parse::<f64>().ok().filter(|o| (0.0..=9.0).contains(o)).ok_or(format!("note {s}: which octave?"))?;
            n.steps.push((beats, h));
        }
        all.push(n);
    }
    let low = all.iter().filter(|n| !n.rest).flat_map(|n| n.steps.iter().map(|s| s.1)).fold(f64::MAX, f64::min);
    if low == f64::MAX { return Err("a song needs notes".into()); }
    for n in &mut all { for s in &mut n.steps { s.1 -= low; } }
    Ok(all)
}

/// A syllable: what comes before its vowel, the vowel, what follows at the end of a word.
struct Syllable { word: Option<String>, before: Vec<Part>, vowel: String, after: Vec<Part> }

fn syllables(text: &str, vowels: &[String], closes: &[Sound]) -> Result<Vec<Syllable>, String> {
    let mut all: Vec<Syllable> = vec![];
    let mut before = vec![];
    let mut name = String::new();
    for (word, parts) in read(text, vowels, closes)? {
        if !name.is_empty() { name.push(' '); }
        name.push_str(&word);
        let had = parts.iter().any(|p| matches!(p, Part::Vowel(_, false)));
        for p in parts {
            if let Part::Vowel(v, false) = p { all.push(Syllable { word: Some(std::mem::take(&mut name)).filter(|w| !w.is_empty()), before: std::mem::take(&mut before), vowel: v, after: vec![] }); }
            else { before.push(p); }
        }
        // the end of a word belongs to its last vowel; a word without a vowel leans on the next one
        if had { all.last_mut().unwrap().after = std::mem::take(&mut before); }
    }
    if all.is_empty() { return Err("words to sing need vowels".into()); }
    if let Some(s) = all.last_mut() { s.after.append(&mut before); }
    Ok(all)
}

/// A song as orders: one syllable for every note (slurred notes share one), the vowel on the beat, consonants just before it.
/// A single syllable is sung on all notes; more verses than the melody has start it again. Pitches are given as multiples of the voice's own.
/// `low`: how much lower or higher than others this voice sings.
pub fn sing(song: &Json, words: &str, low: f64, vowels: &[String], closes: &[Sound]) -> Result<Vec<(f64, Order)>, String> {
    let tune = notes(song.at("notes").and_then(|n| n.str()).ok_or("a song needs notes")?)?;
    let words = if words.trim().is_empty() { song.at("words").and_then(|w| w.str()).unwrap_or("LA") } else { words };
    let text = syllables(words, vowels, closes)?;
    let beat = 60.0 / song.f_or("bpm", 80.0).clamp(20.0, 300.0);
    let low = low * song.f_or("low", 1.0).clamp(0.3, 3.0);
    let sung = tune.iter().filter(|n| !n.rest).count();
    let count = if text.len() == 1 { sung } else { text.len() };
    if count > 2000 { return Err("too long for one go".into()); }
    let secs = |p: &Part| match p { Part::Close(s) => s.secs * 0.85, Part::Vowel(..) => 0.07 };
    let voiced = |p: Option<&Part>| !matches!(p, Some(Part::Close(s)) if s.gap >= 5e-4);
    // all notes with a syllable, and when they start
    let mut plan = vec![];
    let (mut at, mut k) = (0.6, 0);
    'all: loop { for n in &tune {
        if k == count { break 'all; }
        let long: f64 = n.steps.iter().map(|s| s.0 * beat).sum();
        if !n.rest { plan.push((at, long, n, &text[k % text.len()], k + 1 == count)); k += 1; }
        // nobody waits for the singer, who takes a little time to breathe
        at += long + if n.breath { 0.25 } else { 0.0 };
    } }
    let mut o = vec![(0.0, Order::Vowel(plan[0].3.vowel.clone())), (0.0, Order::Breathe)];
    let mut fresh = true;
    // when the last vowel began, so that consonants never eat more than half of it
    let mut since = 0.0;
    for (i, &(at, long, n, s, last)) in plan.iter().enumerate() {
        // consonants of this syllable end on the beat
        let need: f64 = s.before.iter().map(secs).sum();
        let fit = (0.5 * (at - since) / need.max(1e-9)).min(1.0);
        let mut t = at - need * fit;
        if fresh { o.push((t - if voiced(s.before.first()) { 0.1 } else { 0.03 }, Order::On(true))); }
        if let Some(w) = &s.word { o.push((t, Order::Show(w.clone()))); }
        for (m, p) in s.before.iter().enumerate() { form(&mut o, t, p, secs(p) * fit, fresh && m == 0, Some(&s.vowel)); t += secs(p) * fit; }
        o.push((at, Order::Close(None)));
        o.push((at, Order::Apart(0.0)));
        o.push((at, Order::Vowel(s.vowel.clone())));
        // the pitch slides over in about 50 ms, so that it is there on the beat
        let mut b = at;
        for (m, (beats, h)) in n.steps.iter().enumerate() {
            let goal = low * 2f64.powf(h / 12.0);
            let was = o.iter().rev().find_map(|x| if let Order::Tune(v) = x.1 { Some(v) } else { None }).unwrap_or(goal);
            for q in 1..=6 { o.push((b - 0.05 + 0.01 * q as f64, Order::Tune(if fresh && m == 0 { goal } else { was * (goal / was).powf(q as f64 / 6.0) }))); }
            b += beats * beat;
        }
        let steady = n.steps.last().unwrap().0 * beat;
        if steady > 0.7 { o.push((at + long - steady + 0.3, Order::Sway(0.014))); }
        // the end: of a word, of a breath, of the song
        let next = plan.get(i + 1);
        let end = at + long;
        let pause = last || n.breath || next.is_some_and(|x| x.0 > end + 0.05);
        let lead = next.map_or(0.0, |x| x.3.before.iter().map(secs).sum::<f64>());
        let tail: f64 = s.after.iter().map(secs).sum();
        let stop = if last { end } else if pause { end - (0.25 + lead).min(0.4 * long) } else { end - lead.min(0.3 * long) };
        let fit = (0.4 * (stop - at) / tail.max(1e-9)).min(1.0);
        let mut t = stop - tail * fit;
        o.push((t - 0.02, Order::Sway(0.0)));
        for p in &s.after { form(&mut o, t, p, secs(p) * fit, false, None); t += secs(p) * fit; }
        if pause {
            o.push((stop, Order::On(false)));
            if !s.after.is_empty() { o.push((stop + 0.06, Order::Close(None))); o.push((stop + 0.06, Order::Apart(0.0))); }
            if !last { o.push((stop + 0.05, Order::Breathe)); }
        } else if !s.after.is_empty() && next.is_some_and(|x| x.3.before.is_empty()) { o.push((stop, Order::Close(None))); o.push((stop, Order::Apart(0.0))); }
        fresh = pause;
        since = at;
        if last { o.push((end + 0.5, Order::Show(String::new()))); o.push((end + 0.5, Order::Tune(1.0))); }
    }
    o.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(o)
}
/// One consonant (or a short I) of a syllable from `t` on.
fn form(o: &mut Vec<(f64, Order)>, t: f64, p: &Part, secs: f64, first: bool, vowel: Option<&String>) {
    match p {
        Part::Vowel(v, _) => { o.push((t, Order::Close(None))); o.push((t, Order::Apart(0.0))); o.push((t, Order::Vowel(v.clone()))); }
        Part::Close(s) => {
            o.push((if first { t - 0.1 } else { t }, Order::Close(Some(s.name.clone()))));
            if let Some(v) = vowel { o.push((t + 0.25 * secs, Order::Vowel(v.clone()))); }
            let stop = s.much > 1.0 && s.nose == 0.0;
            o.push((t + if stop && !first { 0.02 } else { 0.0 }, Order::Apart(s.gap)));
            if s.gap > 0.0 { o.push((t + (secs - s.early).max(0.03), Order::Apart(0.0))); }
        }
    }
}
