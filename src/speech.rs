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
            nose: c.f_or("nose", 0.0), gap: c.f_or("gap", 0.0) * 1e-3, hiss: c.f_or("hiss", 0.0), follow: c.f_or("follow", 0.0).clamp(0.0, 0.15), swell: c.f_or("swell", 0.0).clamp(0.0, 1.0), hits: c.f_or("hits", 1.0), tone: c.f_or("tone", 6000.0).max(600.0), secs: c.f_or("secs", 0.09), tau: c.f_or("tau", 0.012), early: c.f_or("early", 0.0),
        };
        if (0.1..=1.0).contains(&s.at) && s.range > 0.005 && s.skew > 0.0 && (0.0..3.0).contains(&s.much) && s.tau > 1e-3 { Ok(s) } else { Err(format!("consonant {n} cannot be formed")) }
    }).collect()
}

/// `Apart`: the folds are held this far apart (half gap, m), whatever the mouth does.
pub enum Order { On(bool), Vowel(String), Close(Option<String>), Apart(f64), Tune(f64), Show(String) }

/// Cyrillic letters and pairs of letters.
const ALSO: [(&str, &str); 29] = [("А", "A"), ("О", "O"), ("У", "U"), ("Э", "E"), ("Е", "E"), ("И", "I"), ("Й", "Y"), ("М", "M"), ("Н", "N"), ("С", "S"), ("З", "Z"), ("Ш", "SH"), ("Щ", "SH"), ("Ж", "ZH"), ("Ф", "F"), ("В", "V"),
    ("П", "P"), ("Б", "B"), ("Т", "T"), ("Д", "D"), ("К", "K"), ("Г", "G"), ("Л", "L"), ("Р", "R"), ("Х", "X"), ("Ц", "TS"), ("Ч", "TSH"), ("Ё", "O"), ("Ь", "")];

enum Part { Vowel(String, bool), Close(Sound) }

/// When (s) what is ordered. `each`: seconds per vowel, 0 = as spoken: long alone, short between consonants.
pub fn orders(text: &str, vowels: &[String], closes: &[Sound], each: f64) -> Result<Vec<(f64, Order)>, String> {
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
        if let Some(Part::Close(s)) = parts.first() { o.push((t, Order::Close(Some(s.name.clone())))); }
        t += if i == 0 { 0.15 } else { 0.2 };
        let count = parts.len() as f64;
        for (k, p) in parts.iter().enumerate() {
            if k == 0 { o.push((t, Order::On(true))); }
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
