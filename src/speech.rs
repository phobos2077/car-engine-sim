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
    /// least area (m2) towards the lips while it lasts, however round the vowel beside it; 0 = as the vowel
    pub lips: f64,
    /// the same for the tongue at its place and behind it: a high vowel would take the slit's breath away
    pub room: f64,
    /// highest corner of that hiss (Hz): thin sharp jets hiss higher than wide soft ones
    pub tone: f64,
    /// what hits an edge hisses in a band: below `low` it is weak, above `edge` it soon ends (Hz, 0 = neither)
    pub low: f64, pub edge: f64,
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
            nose: c.f_or("nose", 0.0), gap: c.f_or("gap", 0.0) * 1e-3, hiss: c.f_or("hiss", 0.0), beat: c.f_or("beat", 0.0).clamp(0.0, 40.0), follow: c.f_or("follow", 0.0).clamp(0.0, 0.15), swell: c.f_or("swell", 0.0).clamp(0.0, 1.0), hits: c.f_or("hits", 1.0), lips: c.f_or("lips", 0.0).clamp(0.0, 6.0) * 1e-4, room: c.f_or("room", 0.0).clamp(0.0, 6.0) * 1e-4, tone: c.f_or("tone", 6000.0).max(600.0), low: c.f_or("low", 0.0).clamp(0.0, 12e3), edge: c.f_or("edge", 0.0).clamp(0.0, 16e3), secs: c.f_or("secs", 0.09), tau: c.f_or("tau", 0.012), early: c.f_or("early", 0.0),
        };
        if (0.1..=1.0).contains(&s.at) && s.range > 0.005 && s.skew > 0.0 && (0.0..3.0).contains(&s.much) && s.tau > 1e-3 { Ok(s) } else { Err(format!("consonant {n} cannot be formed")) }
    }).collect()
}

/// `Apart`: the folds are held this far apart (half gap, m), whatever the mouth does. `Breathe`: a quick deep breath,
/// `Ready`: the folds come together before the breath, else a voiced sound at the start would begin as a hiss,
/// `Sway`: vibrato of a held note, `Force`: share of the usual breath, `Soft`: how far the folds stay apart while they sound (m),
/// `Under`: a second narrowing that is formed while the first is shut.
pub enum Order { On(bool), Vowel(String), Close(Option<String>), Apart(f64), Tune(f64), Show(String), Breathe, Ready, Sway(f64), Force(f64), Soft(f64), Under(Option<String>) }

/// How a vowel is said. `Soft`: the I that a soft consonant leaves before Е, only passed through. `Open`: a written О that is said O or A, but the stress is not known.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Way { Short, Soft, Plain, Strong, Weak, Open }
#[derive(Clone)]
enum Part { Vowel(String, Way), Close(Sound) }
impl Part { fn full(&self) -> bool { matches!(self, Part::Vowel(_, w) if !matches!(w, Way::Short | Way::Soft)) } }
/// `name`: as written, for the page; `pause`: a stop or comma after it, `stop`: which one; `guess`: which vowel is likely stressed if
/// nothing says so; `lean`: a small word that has no stress of its own before another.
struct Word { name: String, parts: Vec<Part>, pause: bool, stop: char, guess: usize, lean: bool }
impl Word {
    /// How much stress each part carries: 1 = stressed, 0.4 = just before it, less elsewhere.
    fn weights(&self) -> Vec<f64> {
        let full: Vec<usize> = (0..self.parts.len()).filter(|&k| self.parts[k].full()).collect();
        let known = full.iter().position(|&k| matches!(self.parts[k], Part::Vowel(_, Way::Strong)));
        let mut w = vec![0.0; self.parts.len()];
        for (n, &k) in full.iter().enumerate() {
            w[k] = match known {
                _ if self.lean => 0.3,
                Some(s) => if n == s { 1.0 } else if n + 1 == s { 0.4 } else if k == 0 || k + 1 == self.parts.len() { 0.3 } else { 0.15 },
                None => if n == self.guess || full.len() == 1 { 0.9 } else { 0.4 },
            };
        }
        w
    }
}
/// Small words that lean on the next one.
const LEAN: &str = "И А НА НЕ НИ ПО ДО ОТ ОБ О ИЗ ЗА ПОД НАД ПРИ БЕЗ ДЛЯ ЖЕ ЛИ БЫ НО КО ВО СО У";
/// Which vowel of a word without an accent is likely the stressed one: endings carry no stress, a consonant at the end pulls it there.
fn likely(w: &str) -> usize {
    let l: Vec<char> = w.chars().filter(|c| *c != STRESS).collect();
    let is = |c: &char| VOWELS.contains(*c) || "AEIOU".contains(*c);
    let count = l.iter().filter(|c| is(c)).count();
    let ends = |e: &[&str]| e.iter().any(|e| w.ends_with(e));
    let back = if ends(&["АЯ", "ОЕ", "ЫЕ", "ИЕ", "УЮ", "ЯЯ", "ЕЕ", "ОГО", "ЕГО", "ЫМИ", "ИМИ"]) { 3 } else if ends(&["ЫЙ", "ИЙ", "ОЙ", "ЫХ", "ИХ", "ЫМ", "ОМ", "ЕМ", "СЯ", "ЛСЯ"]) { 2 } else if l.last().is_some_and(is) { 2 } else { 1 };
    count.saturating_sub(back)
}

/// How long the tongue stays high after a soft consonant before Е (s).
const SOFT: f64 = 0.065;
const STRESS: char = '\u{301}';
const VOICELESS: &str = "ПФКТШСХЦЧЩ";
const VOWELS: &str = "АОУЭЕИЫЁЮЯ";

/// Where common words have their stress; words that are written alike and stressed apart are left out.
const KNOWN: &str = "э́то э́тот э́та э́ти э́ту э́той э́том э́тому э́того э́тим э́тих э́тими она́ оно́ они́ его́ ему́ меня́ тебя́ себя́ тебе́ себе́ тобо́й собо́й тобо́ю собо́ю моя́ твоя́ своя́ мои́ твои́ свои́ \
    моего́ твоего́ своего́ моему́ твоему́ своему́ мое́й твое́й свое́й на́ша ва́ша на́ши ва́ши кото́рый кото́рая кото́рое кото́рые кого́ кому́ чего́ чему́ того́ тому́ одного́ никто́ ничто́ \
    никого́ ничего́ никому́ сама́ само́ самого́ когда́ тогда́ всегда́ никогда́ куда́ туда́ сюда́ никуда́ отку́да отту́да отсю́да почему́ потому́ поэ́тому что́бы пото́м тепе́рь сейча́с сего́дня \
    за́втра вчера́ опя́ть сно́ва ско́ро до́лго давно́ уже́ то́лько про́сто мо́жно ну́жно на́до хорошо́ пло́хо мно́го ма́ло немно́го о́чень совсе́м вообще́ коне́чно сли́шком далеко́ высоко́ \
    глубоко́ бы́стро домо́й обра́тно вокру́г о́коло по́сле пе́ред ме́жду че́рез е́сли и́ли хотя́ пока́ спаси́бо пожа́луйста приве́т оди́н одна́ одно́ одни́ пе́рвый второ́й тре́тий мо́жет могу́ \
    мо́гут хочу́ хо́чет хоте́л хоте́ла бы́ло бы́ли была́ бу́дет бу́дут зна́ю зна́ет говори́т говорю́ говори́ть сказа́л сказа́ла смотрю́ смо́трит стои́т стою́ люблю́ лю́бит пошла́ большо́й \
    больша́я хоро́ший хоро́шая до́брый до́брое но́вый но́вая огро́мный огро́мная огро́мное молодо́й родно́й родна́я дорого́й холо́дный холо́дная челове́к вода́ окно́ го́род го́лос доро́га \
    пого́да со́лнце мо́ре по́ле не́бо у́тро ра́но ве́тер со́рок мину́та рабо́та любо́вь де́ло сло́во ме́сто ле́то молоко́ село́ весна́ зима́ ночно́й го́ры ко́шка соба́ка поэ́т голова́ борода́ \
    дере́вня мно́ю заче́м";

/// Russian spelling as it is spoken: letters, and which of them is stressed.
fn russian(w: &str) -> Vec<(char, bool)> {
    let mut v: Vec<(char, bool)> = vec![];
    for c in w.chars() { if c == STRESS { if let Some(l) = v.last_mut() { l.1 = true; } } else { v.push((c, false)); } }
    if !v.iter().any(|l| l.1) {
        // (without a В, К or С that leans on it)
        let from = if v.len() > 2 && v[1].0 == 'Ъ' { 2 } else { 0 };
        let word: String = v[from..].iter().map(|l| l.0).collect::<String>().to_lowercase();
        let known = KNOWN.split_whitespace().find(|k| k.chars().filter(|c| *c != STRESS).eq(word.chars()));
        if let Some(at) = known.and_then(|k| k.chars().position(|c| c == STRESS)) { v[from + at - 1].1 = true; }
    }
    if !v.iter().any(|l| l.1) { if let Some(l) = v.iter_mut().find(|l| l.0 == 'Ё') { l.1 = true; } }
    // (where, from, to; a dot is a letter that is silent)
    let plain: String = v.iter().map(|l| l.0).collect();
    let as_written = ["МНОГО", "СТРОГО", "ДОРОГО", "УБОГО", "ПОЛОГО", "ОТЛОГО"].iter().any(|x| plain.ends_with(x));
    for (place, from, to) in [('>', "ТЬСЯ", "Ц..А"), ('>', "ТСЯ", "Ц.А"), ('>', "ОГО", "ОВО"), ('>', "ЕГО", "ЕВО"), ('<', "ЧТО", "ШТО"), ('<', "СЕГОДНЯ", "СЕВОДНЯ"), ('<', "КОНЕЧНО", "КОНЕШНО"), (' ', "СТН", "С.Н"), (' ', "ЗДН", "З.Н"), (' ', "ЛНЦ", ".НЦ"), (' ', "ВСТВ", ".СТВ"), (' ', "СЧ", "Щ."), (' ', "ГК", "ХК")] {
        if from == "ОГО" && as_written { continue; }
        let (f, t): (Vec<char>, Vec<char>) = (from.chars().collect(), to.chars().collect());
        let n = f.len();
        for i in 0..(v.len() + 1).saturating_sub(n) {
            if (place == '>' && i + n != v.len()) || (place == '<' && i != 0) { continue; }
            if (0..n).all(|k| v[i + k].0 == f[k]) { for k in 0..n { v[i + k].0 = t[k]; } }
        }
        v.retain(|l| l.0 != '.');
    }
    // the last of several consonants decides for all; at the end of a word the voice is gone
    for i in (0..v.len()).rev() {
        let next = v[i + 1..].iter().map(|l| l.0).find(|c| !"ЬЪ".contains(*c));
        let pairs = [('Б', 'П'), ('В', 'Ф'), ('Г', 'К'), ('Д', 'Т'), ('Ж', 'Ш'), ('З', 'С')];
        if next.is_none_or(|c| c == '_' || VOICELESS.contains(c)) { if let Some(p) = pairs.iter().find(|p| p.0 == v[i].0) { v[i].0 = p.1; } }
        else if next.is_some_and(|c| "БГДЖЗ".contains(c)) { if let Some(p) = pairs.iter().find(|p| p.1 == v[i].0) { v[i].0 = p.0; } }
    }
    v
}

fn no_sound(c: char, vowels: &[String], closes: &[Sound]) -> String {
    format!("no sound for \u{201c}{c}\u{201d}; there are {} {}", vowels.iter().filter(|v| *v != "neutral").cloned().collect::<Vec<_>>().join(" "), closes.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(" "))
}
fn close(name: &str, vowels: &[String], closes: &[Sound]) -> Result<Part, String> {
    closes.iter().find(|c| c.name == name).map(|c| Part::Close(c.clone())).ok_or_else(|| no_sound(name.chars().next().unwrap_or('?'), vowels, closes))
}

/// Sounds of one Russian word.
fn cyrillic(w: &str, lean: bool, vowels: &[String], closes: &[Sound]) -> Result<Vec<Part>, String> {
    let v = russian(w);
    let known = v.iter().any(|l| l.1);
    let alone = v.iter().filter(|l| VOWELS.contains(l.0)).count() < 2;
    let mut o = vec![];
    for (i, &(c, strong)) in v.iter().enumerate() {
        let before = i.checked_sub(1).map(|k| v[k].0);
        let glide = before.is_none_or(|b| VOWELS.contains(b) || "ЬЪ_".contains(b));
        let hard = before.is_some_and(|b| "ЖШЦ".contains(b));
        let way = if strong { Way::Strong } else if lean || known && !alone { Way::Weak } else { Way::Plain };
        let say = |o: &mut Vec<Part>, y: bool, l: &str, way: Way| { if y { o.push(Part::Vowel("I".into(), Way::Short)); } o.push(Part::Vowel(l.into(), way)); };
        match c {
            'А' => say(&mut o, false, "A", way),
            'О' => match way { Way::Weak => say(&mut o, false, "A", way), Way::Plain if !alone => say(&mut o, false, "O", Way::Open), _ => say(&mut o, false, "O", way) },
            'У' => say(&mut o, false, "U", way),
            'Э' => say(&mut o, false, "E", way),
            'Ы' => say(&mut o, false, "Ы", way),
            'И' => say(&mut o, before == Some('Ь'), if hard { "Ы" } else { "I" }, way),
            // without stress it lies between I and E, but not at the end of a word
            'Е' => {
                if !glide && !hard && (way != Way::Weak || i + 1 == v.len()) { o.push(Part::Vowel("I".into(), Way::Soft)); }
                say(&mut o, glide, if way == Way::Weak && !glide && i + 1 < v.len() { if hard { "Ы" } else { "ɪ" } } else if hard { "E" } else { "Je" }, way)
            }
            'Ё' => say(&mut o, !before.is_some_and(|b| "ЖШЧЩ".contains(b)), "O", way),
            'Ю' => say(&mut o, !before.is_some_and(|b| "ЖШЧЩ".contains(b)), "U", way),
            'Я' => say(&mut o, !before.is_some_and(|b| "ЖШЧЩЦ".contains(b)), "A", way),
            'Й' => o.push(Part::Vowel("I".into(), Way::Short)),
            'Ь' | 'Ъ' | '_' => {}
            'Ц' => { o.push(close("T", vowels, closes)?); o.push(close("S", vowels, closes)?); }
            'Ч' => { o.push(close("T", vowels, closes)?); o.push(close("SH", vowels, closes)?); }
            _ => {
                let name = [('М', "M"), ('Н', "N"), ('С', "S"), ('З', "Z"), ('Ш', "SH"), ('Щ', "SH"), ('Ж', "ZH"), ('Ф', "F"), ('В', "V"), ('П', "P"), ('Б', "B"), ('Т', "T"), ('Д', "D"), ('К', "K"), ('Г', "G"), ('Л', "L"), ('Р', "R"), ('Х', "X")]
                    .iter().find(|x| x.0 == c).map(|x| x.1).ok_or_else(|| no_sound(c, vowels, closes))?;
                o.push(close(name, vowels, closes)?);
            }
        }
    }
    Ok(o)
}
/// Sounds of one word in Latin letters.
fn latin(w: &str, vowels: &[String], closes: &[Sound]) -> Result<Vec<Part>, String> {
    // as in "chat" and "cat"
    let plain = w.replace("CH", "TSH").replace('C', "K");
    let (mut parts, mut rest) = (vec![], plain.as_str());
    while let Some(first) = rest.chars().next() {
        if first == '_' { rest = &rest[1..]; continue; }
        // a short I
        if first == 'Y' && !closes.iter().any(|c| c.name == "Y") { parts.push(Part::Vowel("I".into(), Way::Short)); rest = &rest[1..]; continue; }
        if let Some(c) = closes.iter().filter(|c| rest.starts_with(c.name.as_str())).max_by_key(|c| c.name.len()) { parts.push(Part::Close(c.clone())); rest = &rest[c.name.len()..]; }
        else if let Some(v) = vowels.iter().filter(|v| *v != "neutral" && rest.starts_with(v.as_str())).max_by_key(|v| v.len()) { parts.push(Part::Vowel(v.clone(), Way::Plain)); rest = &rest[v.len()..]; }
        else { return Err(no_sound(first, vowels, closes)); }
    }
    Ok(parts)
}

/// Words of a text, each with its sounds. "Ж=жэ" shows the first and says the second, _ joins two words, an acute accent marks the stress.
fn read(text: &str, vowels: &[String], closes: &[Sound]) -> Result<Vec<Word>, String> {
    let mut words: Vec<Word> = vec![];
    // В, К, С belong to the word that follows
    let mut held = String::new();
    let mut take = |w: &str, words: &mut Vec<Word>, end: bool| -> Result<(), String> {
        let w: String = w.trim_matches('-').chars().filter(|c| *c != '-').collect();
        let (name, sound) = w.split_once('=').unwrap_or((&w, &w));
        let is_cyrillic = sound.chars().any(|c| ('А'..='Я').contains(&c) || c == 'Ё');
        if !end && held.is_empty() && is_cyrillic && ["В", "К", "С"].contains(&sound) && name == sound { held = w; return Ok(()); }
        let clean = |s: &str| s.chars().filter(|c| *c != STRESS).collect::<String>();
        if w.is_empty() {
            if !held.is_empty() && end { let h = std::mem::take(&mut held); words.push(Word { name: h.clone(), parts: cyrillic(&h, false, vowels, closes)?, pause: false, stop: '.', guess: 0, lean: false }); }
            return Ok(());
        }
        let h = std::mem::take(&mut held);
        let guess = likely(sound);
        if !h.is_empty() && !is_cyrillic { words.push(Word { name: h.clone(), parts: cyrillic(&h, false, vowels, closes)?, pause: false, stop: '.', guess: 0, lean: false }); }
        if is_cyrillic && !h.is_empty() { words.push(Word { name: format!("{h} {}", clean(name)), parts: cyrillic(&format!("{h}Ъ{sound}"), false, vowels, closes)?, pause: false, stop: '.', guess, lean: false }); }
        else { words.push(Word { name: clean(name), parts: if is_cyrillic { cyrillic(sound, false, vowels, closes)? } else { latin(sound, vowels, closes)? }, pause: false, stop: '.', guess, lean: is_cyrillic && name == sound && LEAN.split(' ').any(|l| l == sound) }); }
        Ok(())
    };
    let mut w = String::new();
    let all: Vec<char> = text.to_uppercase().chars().collect();
    let mut quote = false;
    for (k, &c) in all.iter().enumerate() {
        let mark = |c: char| "'`\u{b4}\u{2bc}\u{2018}\u{2019}".contains(c);
        if mark(c) {
            // де'вочки: an apostrophe after a vowel is an accent too, unless it closes a quotation
            let inside = all.get(k + 1).is_some_and(|&n| n.is_alphabetic() || mark(n));
            if quote && !inside { quote = false; } else if w.is_empty() { quote = inside; }
            else if w.chars().last().is_some_and(|l| VOWELS.contains(l)) { w.push(STRESS); continue; }
        }
        if c.is_alphanumeric() || c == STRESS || "-=_".contains(c) { w.push(c); continue; }
        let stop = c == '\n' || !(c.is_whitespace() || "\"'`\u{b4}\u{2bc}\u{2018}\u{2019}\u{ab}\u{bb}\u{201c}\u{201d}\u{201e}()".contains(c));
        // a dash between two words is a pause too
        let dash = !w.is_empty() && w.chars().all(|c| c == '-');
        take(&w, &mut words, stop)?;
        w.clear();
        if stop || dash { if let Some(l) = words.last_mut() { if !l.pause { l.stop = if dash || ",;:\n".contains(c) { ',' } else if "?!".contains(c) { c } else { '.' }; } l.pause = true; } }
    }
    take(&w, &mut words, true)?;
    if words.is_empty() { return Err("nothing to say".into()); }
    let last = words.len() - 1;
    words[last].stop = if "?!".contains(words[last].stop) { words[last].stop } else { '.' };
    for (k, w) in words.iter_mut().enumerate() {
        w.lean &= !w.pause && k < last;
        if w.lean { w.parts = cyrillic(&w.name, true, vowels, closes)?; }
    }
    Ok(words)
}

/// Text as orders over time. `each`: seconds per vowel, 0 = as spoken.
///
/// The rhythm is that of a Russian speaker: the stressed vowel is long, loud and clear, the one before it half as long, all others short
/// and dull; the last stress before a stop is the longest. The pitch falls slowly over the phrase, climbs for every stress, and says at the
/// last one what the stop is: down for a full stop, up for a comma, far up and back for a question.
pub fn orders(text: &str, vowels: &[String], closes: &[Sound], each: f64) -> Result<Vec<(f64, Order)>, String> {
    let words = read(text, vowels, closes)?;
    if words.iter().map(|w| w.parts.len()).sum::<usize>() > 600 { return Err("too long for one go".into()); }
    let spoken = words.iter().any(|w| w.parts.iter().any(|p| matches!(p, Part::Close(_))));
    // words flow into each other up to a comma or stop; vowels alone are each a breath
    struct Group { names: Vec<(usize, String)>, parts: Vec<Part>, weight: Vec<f64>, stop: char }
    let mut groups: Vec<Group> = vec![];
    let mut on = false;
    for w in words {
        if !on { groups.push(Group { names: vec![], parts: vec![], weight: vec![], stop: '.' }); }
        let g = groups.last_mut().unwrap();
        g.names.push((g.parts.len(), w.name.clone()));
        g.weight.extend(w.weights());
        g.parts.extend(w.parts);
        g.stop = w.stop;
        on = spoken && !w.pause;
    }
    let schwa = vowels.iter().any(|v| v == "neutral");
    let mut o = vec![];
    let mut t = 0.0;
    let all = groups.len();
    // nobody says two syllables quite alike
    let odd = |k: usize, i: usize| ((k * 7 + i * 31) as f64 * 2.399).sin();
    for (i, Group { names, parts, weight, stop }) in groups.into_iter().enumerate() {
        let next = |k: usize| parts[k..].iter().find_map(|p| if let Part::Vowel(v, _) = p { Some(v.clone()) } else { None });
        let last = parts.iter().rposition(|p| p.full());
        // the last stress carries the meaning of the stop
        let main = weight.iter().rposition(|&w| w >= 0.9).or(last);
        // the mouth is there before the voice
        o.push((t, Order::Show(names[0].1.clone())));
        // (a hiss at the start begins with lips at rest, or a tight U would swallow it)
        let hiss = matches!(parts.first(), Some(Part::Close(s)) if s.gap > 0.0 && s.much <= 1.0) && schwa;
        if let Some(v) = next(0) { o.push((t, Order::Vowel(if hiss { "neutral".into() } else { v }))); }
        // (a rolled one starts to beat with the voice)
        if let Some(Part::Close(s)) = parts.first().filter(|p| matches!(p, Part::Close(s) if s.beat == 0.0)) { o.push((t, Order::Close(Some(s.name.clone())))); }
        t += if i == 0 || !spoken { 0.15 } else { 0.12 };
        let start = t;
        // the folds need a while to start: a voiced sound at the start is timed from the voice, not from the breath
        let lead = if matches!(parts.first(), Some(Part::Close(s)) if s.gap < 5e-4) { 0.1 } else { 0.0 };
        // a single word is said with care, a sentence faster
        let pace = if names.len() > 1 { 1.0 } else { 1.25 };
        let mut stress: Vec<(f64, f64, bool)> = vec![];
        for (k, p) in parts.iter().enumerate() {
            if k == 0 { if lead > 0.0 { o.push((t - 0.1, Order::Ready)); } o.push((t, Order::On(true))); t += lead; }
            if let Some(n) = names.iter().find(|n| n.0 == k && k > 0) { o.push((t, Order::Show(n.1.clone()))); }
            let w = weight[k];
            match p {
                Part::Vowel(v, way) => {
                    o.push((t, Order::Close(None)));
                    // far from the stress the tongue hardly leaves its rest
                    o.push((t, Order::Vowel(if spoken && schwa && w <= 0.3 && v == "A" { "ə".into() } else { v.clone() })));
                    if !spoken {
                        let s = if each > 0.0 { each } else if *way == Way::Short { 0.09 } else { 0.9 };
                        o.push((t, Order::Tune(1.03)));
                        o.push((t + s * 0.4, Order::Tune(1.0)));
                        if k + 1 == parts.len() { o.push((t + s * 0.8, Order::Tune(0.93))); }
                        t += s;
                        continue;
                    }
                    let end = Some(k) == last;
                    let s = match way { Way::Short => 0.065, Way::Soft => SOFT, _ => {
                        let long = 0.04 + 0.085 * w + if Some(k) == main { 0.03 } else { 0.0 };
                        if each > 0.0 { each } else { long * if !end { 1.0 } else if parts.len() < 3 { 1.8 } else { 1.45 } * (1.0 + 0.07 * odd(k, i)) }
                    } } * if each > 0.0 { 1.0 } else { pace };
                    if p.full() {
                        // loud and firm, or weak with folds that hardly touch
                        o.push((t - 0.02, Order::Force(0.86 + 0.2 * w)));
                        o.push((t - 0.02, Order::Soft(1e-4 * (3.0 - 1.4 * w))));
                        if w >= 0.4 { stress.push((t + 0.5 * s, w + 0.1 * odd(k, i + 5), Some(k) == main)); }
                    }
                    t += s;
                }
                Part::Close(s) => {
                    o.push((t - if k > 0 { before(&o, s) } else { 0.0 }, Order::Close(Some(s.name.clone()))));
                    // half way the tongue leaves for the next vowel
                    if let Some(v) = next(k) { o.push((t + if k == 0 && hiss { 0.8 } else { 0.25 } * 0.76 * s.secs, Order::Vowel(v))); }
                    // after the last vowel the tongue and lips go to rest
                    else if schwa { o.push((t + 0.1 * s.secs, Order::Vowel("neutral".into()))); }
                    let stop = s.much > 1.0 && s.nose == 0.0 && s.beat == 0.0;
                    let end = k + 1 == parts.len();
                    // hisses and hums at either end of a word last longer, two in a row are shorter
                    let beside = |k: Option<usize>| k.and_then(|k| parts.get(k)).is_some_and(|p| matches!(p, Part::Close(_)));
                    let pair = beside(Some(k + 1)) || beside(k.checked_sub(1));
                    let air = s.gap > 5e-4 && s.much <= 1.0;
                    let secs = pace * s.secs * if air { 0.9 } else if names.len() > 1 { 0.62 } else { 0.8 } * if (end || k == 0) && !stop { 1.4 } else if pair && !air { 0.88 } else if air && k > 0 && matches!(&parts[k - 1], Part::Close(p) if p.much > 1.0 && p.nose == 0.0) { 0.65 } else { 1.0 };
                    if s.gap > 0.0 {
                        // of a stop the folds part only when the mouth is shut, and are on their way together when it opens
                        o.push((t + if stop && k > 0 { 0.025 } else if k > 0 { 0.015 } else { 0.0 }, Order::Apart(s.gap)));
                        if !end { o.push((t + (secs - s.early).max(0.0), Order::Apart(0.0))); }
                    }
                    t += secs;
                    // at the end of a word: a stop opens while there is still breath, others fade first
                    if end { o.push((t + if stop { 0.0 } else { 0.13 }, Order::Close(None))); if stop { t += if s.gap > 0.0 { 0.05 } else { -0.04 }; } }
                }
            }
        }
        if spoken {
            melody(&mut o, start, t, &stress, stop);
            // the voice fades out
            for q in 0..=4 { let x = q as f64 / 4.0; o.push((t - 0.09 + 0.09 * x, Order::Force(0.95 - 0.2 * x))); o.push((t - 0.09 + 0.09 * x, Order::Soft(1e-4 * (1.8 + 1.4 * x)))); }
        }
        o.push((t, Order::On(false)));
        if spoken && t - start > 1.5 && i + 1 < all { o.push((t + 0.04, Order::Breathe)); }
        t += if !spoken || t - start < 0.6 { 0.16 } else if stop == ',' { 0.14 } else { 0.38 };
        o.push((t, Order::Apart(0.0)));
        if !spoken || i + 1 == all { o.push((t, Order::Tune(1.0))); }
    }
    o.push((t + 0.25, Order::Show(String::new())));
    in_order(&mut o, closes);
    Ok(o)
}

/// How long before its time a hiss is begun after a vowel (s): the slit must be there when the folds part, else a hole is heard between them.
fn before(o: &[(f64, Order)], s: &Sound) -> f64 {
    let open = o.iter().rev().find_map(|x| if let Order::Close(c) = &x.1 { Some(c.is_none()) } else { None }).unwrap_or(true);
    if s.much <= 1.0 && s.hiss > 0.0 && open { 2.0 * s.tau } else { 0.0 }
}

/// In time order; and a stop that opens into a hiss (Ч, Ц) has the slit ready behind it.
fn in_order(o: &mut Vec<(f64, Order)>, closes: &[Sound]) {
    o.sort_by(|a, b| a.0.total_cmp(&b.0));
    let shuts: Vec<(f64, Option<&Sound>)> = o.iter().filter_map(|x| if let Order::Close(c) = &x.1 { Some((x.0, c.as_ref().and_then(|c| closes.iter().find(|s| s.name == *c)))) } else { None }).collect();
    let mut under = vec![];
    for w in shuts.windows(2) {
        if let (Some(a), Some(b)) = (w[0].1, w[1].1) {
            if a.much > 1.0 && a.nose == 0.0 && a.beat == 0.0 && b.much <= 1.0 && b.hiss > 0.0 {
                under.push((w[0].0 + 0.4 * (w[1].0 - w[0].0), Order::Under(Some(b.name.clone()))));
                under.push((w[1].0 + 0.001, Order::Under(None)));
            }
        }
    }
    o.extend(under);
    o.sort_by(|a, b| a.0.total_cmp(&b.0));
}

/// Pitch of a spoken phrase. `stress`: middle of the vowel, its weight, is it the one that carries the meaning.
fn melody(o: &mut Vec<(f64, Order)>, from: f64, to: f64, stress: &[(f64, f64, bool)], stop: char) {
    let long = (to - from).max(0.1);
    // a rise and fall around a moment, in half tones; quicker before than after
    let hill = |x: f64, up: f64, down: f64| (-0.5 * (x / if x < 0.0 { up } else { down }).powi(2)).exp();
    // from 0 to 1 around a moment
    let step = |x: f64, w: f64| 0.5 + 0.5 * (x / w).tanh();
    let (first, last) = if stop == ',' { (1.0, -1.5) } else { (1.5, -3.0) };
    let mut t = from - 0.1;
    while t < to {
        let x = ((t - from) / long).clamp(0.0, 1.0);
        let mut h = first + (last - first) * x.sqrt();
        for (n, &(at, w, is)) in stress.iter().enumerate() {
            let strong = w * if stop == '!' { 1.4 } else { 1.0 };
            h += if !is { strong * if n == 0 { 6.5 } else { 5.0 } * hill(t - at, 0.06, 0.09) } else { match stop {
                '?' => 8.0 * hill(t - at - 0.03, 0.06, 0.08) - 2.0 * step(t - at - 0.12, 0.05),
                ',' => 6.0 * hill(t - at - 0.04, 0.07, 0.12),
                // high at its start, then down to the bottom of the voice
                _ => strong * 5.0 * hill(t - at + 0.05, 0.06, 0.07) - 3.0 * step(t - at - 0.02, 0.05),
            } };
        }
        o.push((t, Order::Tune(2f64.powf(h / 12.0))));
        t += 0.015;
    }
}

/// One note: beats, half tones above the lowest of the song and the notes slurred to it; a breath after it, the end of a line of text.
#[derive(Clone)]
struct Note { steps: Vec<(f64, f64)>, breath: bool, rest: bool, end: bool }
impl Note { fn beats(&self) -> f64 { self.steps.iter().map(|s| s.0).sum() } }

/// "G4/.5 C5 D5/.5~C5/.5 , -/1": name and octave / beats (1 if left out), ~ slurs, a comma is a breath, - a rest, | the end of a line of text.
fn notes(text: &str) -> Result<Vec<Note>, String> {
    let mut all: Vec<Note> = vec![];
    for w in text.split_whitespace() {
        if w == "|" { if let Some(n) = all.last_mut() { n.end = true; } continue; }
        if w == "," { if let Some(n) = all.last_mut() { n.breath = true; } continue; }
        let mut n = Note { steps: vec![], breath: false, rest: w.starts_with('-'), end: false };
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

/// A syllable: what comes before its vowel, the vowel, what follows at the end of a word. `of`: number of its word.
#[derive(Clone)]
struct Syllable { word: Option<String>, of: usize, before: Vec<Part>, vowel: String, open: bool, after: Vec<Part> }

fn syllables(text: &str, vowels: &[String], closes: &[Sound]) -> Result<Vec<Syllable>, String> {
    let mut all: Vec<Syllable> = vec![];
    let mut before = vec![];
    let mut name = String::new();
    for (of, w) in read(text, vowels, closes)?.into_iter().enumerate() {
        if !name.is_empty() { name.push(' '); }
        name.push_str(&w.name);
        let had = w.parts.iter().any(|p| p.full());
        for p in w.parts {
            match p {
                Part::Vowel(v, way) if !matches!(way, Way::Short | Way::Soft) => all.push(Syllable { word: Some(std::mem::take(&mut name)).filter(|w| !w.is_empty()), of, before: std::mem::take(&mut before), vowel: v, open: way == Way::Open, after: vec![] }),
                p => before.push(p),
            }
        }
        // the end of a word belongs to its last vowel; a word without a vowel leans on the next one
        if had { all.last_mut().unwrap().after = std::mem::take(&mut before); }
    }
    if all.is_empty() { return Err("words to sing need vowels".into()); }
    if let Some(s) = all.last_mut() { s.after.append(&mut before); }
    Ok(all)
}

/// Lines of a song text in their order: (is it the chorus, lines). "Припев" or "Chorus" above lines names them, alone it repeats them; a
/// chorus written once is sung after every verse. None: no lines to go by.
fn verses(text: &str, verse: usize, all: usize) -> Option<Vec<(bool, Vec<String>)>> {
    // (twice), [1] and numbers are no words
    let mut plain = String::new();
    let mut depth = 0;
    for c in text.chars() { match c { '(' | '[' => depth += 1, ')' | ']' => depth = (depth - 1).max(0), _ if depth == 0 && !c.is_ascii_digit() => plain.push(c), _ => {} } }
    if plain.lines().filter(|l| l.chars().any(|c| c.is_alphabetic())).count() < 2 { return None; }
    let mut out: Vec<(Option<bool>, Vec<String>)> = vec![];
    let (mut now, mut named): (Vec<String>, Option<bool>) = (vec![], None);
    let mut chorus: Option<Vec<String>> = None;
    for line in plain.lines().chain(["", "."]) {
        let low = line.trim().to_lowercase();
        let label = ["припев", "chorus", "refrain"].iter().find(|l| low.starts_with(**l)).map(|l| (true, l.len())).or(["куплет", "verse"].iter().find(|l| low.starts_with(**l)).map(|l| (false, l.len())));
        let empty = !low.chars().any(|c| c.is_alphabetic());
        if (empty || label.is_some()) && !now.is_empty() {
            if named == Some(true) && chorus.is_none() { chorus = Some(now.clone()); }
            out.push((named.take(), std::mem::take(&mut now)));
        }
        // a name with nothing under it: again
        if (label.is_some() || low == ".") && named == Some(true) { if let Some(c) = &chorus { out.push((Some(true), c.clone())); } named = None; }
        if let Some((is, n)) = label {
            if named.is_none() || is { named = Some(is); }
            let rest: String = low[n..].trim_matches(|c: char| !c.is_alphabetic()).into();
            if !rest.is_empty() { now.push(rest); }
        } else if !empty { now.push(line.trim_start_matches(|c: char| !c.is_alphabetic()).trim_end().into()); }
        else if low.is_empty() && named == Some(true) && chorus.is_some() { out.push((Some(true), chorus.clone().unwrap())); named = None; }
    }
    // what has no name: a verse if the chorus has one, else verse and chorus in turn
    let mut o: Vec<(bool, Vec<String>)> = vec![];
    for (is, lines) in out {
        if is.is_none() && lines.len() == all && all > verse { let mut a = lines; let b = a.split_off(verse); o.push((false, a)); o.push((true, b)); continue; }
        let is = is.unwrap_or(chorus.is_none() && verse < all && o.last().is_some_and(|x| !x.0));
        if !is && o.last().is_some_and(|x| !x.0) { if let Some(c) = &chorus { o.push((true, c.clone())); } }
        o.push((is, lines));
    }
    if o.last().is_some_and(|x| !x.0) { if let Some(c) = chorus { o.push((true, c)); } }
    Some(o)
}

/// Gives a line of notes as many as there are syllables: too few syllables: short notes are slurred to the one before, too many: long notes are split.
fn fit(line: &[Note], count: usize) -> Vec<Note> {
    let mut n = line.to_vec();
    while n.iter().filter(|x| !x.rest).count() > count.max(1) {
        let Some(k) = (1..n.len()).filter(|&k| !n[k].rest && !n[k - 1].rest).min_by(|&a, &b| n[a].beats().total_cmp(&n[b].beats())) else { break };
        let x = n.remove(k);
        n[k - 1].breath |= x.breath;
        n[k - 1].steps.extend(x.steps);
    }
    while n.iter().filter(|x| !x.rest).count() < count {
        let k = (0..n.len()).filter(|&k| !n[k].rest).max_by(|&a, &b| n[a].beats().total_cmp(&n[b].beats())).unwrap();
        let mut b = n[k].clone();
        if n[k].steps.len() > 1 { b.steps = n[k].steps.split_off(1); } else { n[k].steps[0].0 *= 0.5; b.steps[0].0 *= 0.5; }
        n[k].breath = false;
        n.insert(k + 1, b);
    }
    n
}

/// A song as orders: one syllable for every note (slurred notes share one), the vowel on the beat, consonants just before it.
/// Words in lines are laid line by line on the lines of the melody (`chorus`: how many of them the verse has);
/// words in one line run on, a single syllable is sung on all notes. Pitches are multiples of the voice's own.
/// `low`: how much lower or higher than others this voice sings.
pub fn sing(song: &Json, words: &str, low: f64, vowels: &[String], closes: &[Sound]) -> Result<Vec<(f64, Order)>, String> {
    let tune = notes(song.at("notes").and_then(|n| n.str()).ok_or("a song needs notes")?)?;
    let words = if words.trim().is_empty() { song.at("words").and_then(|w| w.str()).unwrap_or("LA") } else { words };
    let beat = 60.0 / song.f_or("bpm", 80.0).clamp(20.0, 300.0);
    // seconds the beat waits for a breath; half tones by which a note is reached from below and left downwards
    let rest = song.f_or("pause", 0.4).clamp(0.0, 3.0);
    let (scoop, fall) = (song.f_or("scoop", 0.0).clamp(0.0, 12.0), song.f_or("fall", 0.0).clamp(0.0, 12.0));
    let low = low * song.f_or("low", 1.0).clamp(0.3, 3.0);
    let lines: Vec<&[Note]> = tune.split_inclusive(|n| n.end).collect();
    let verse = (song.f_or("chorus", lines.len() as f64) as usize).clamp(1, lines.len());
    let mut pairs: Vec<(Note, Option<Syllable>)> = vec![];
    let run = |pairs: &mut Vec<(Note, Option<Syllable>)>, notes: &[Note], text: Vec<Syllable>| {
        let mut text = text.into_iter().peekable();
        // (the rest at the end of a line belongs to it)
        while text.peek().is_some() { for n in notes { if text.peek().is_none() && !n.rest { break; } let s = if n.rest { None } else { text.next() }; pairs.push((n.clone(), s)); } }
    };
    if let Some(v) = verses(words, verse, lines.len()) {
        let mut of = 0;
        for (is, text) in v {
            let part = if is && verse < lines.len() { &lines[verse..] } else { &lines[..verse] };
            let mut read = |t: &str| -> Result<Vec<Syllable>, String> { let mut s = syllables(t, vowels, closes)?; let most = s.iter().map(|s| s.of).max().unwrap_or(0) + 1; for s in &mut s { s.of += of; } of += most; Ok(s) };
            // more or fewer lines than the melody has: it goes round
            if text.len() > 1 || part.len() == 1 {
                for (l, t) in part.iter().cycle().zip(&text) {
                    let s = read(t)?;
                    let n = fit(l, s.len());
                    run(&mut pairs, &n, s);
                }
            } else { let s = read(&text.join("\n"))?; run(&mut pairs, &part.concat(), s); }
        }
    } else {
        let s = syllables(words, vowels, closes)?;
        let sung = tune.iter().filter(|n| !n.rest).count();
        let s = if s.len() == 1 { vec![s[0].clone(); sung] } else { s };
        run(&mut pairs, &tune, s);
    }
    if pairs.len() > 4000 { return Err("too long for one go".into()); }
    // the longest note of a word has its stress; a written О elsewhere is an A
    let mut most = std::collections::BTreeMap::new();
    for (n, s) in &pairs { if let Some(s) = s { let m = most.entry(s.of).or_insert(0.0f64); *m = m.max(n.beats()); } }
    for (n, s) in &mut pairs { if let Some(s) = s { if s.open && n.beats() < most[&s.of] - 1e-9 { s.vowel = "A".into(); } } }

    let secs = |p: &Part| match p { Part::Close(s) => s.secs * 0.85, Part::Vowel(_, Way::Soft) => SOFT, Part::Vowel(..) => 0.07 };
    let voiced = |p: Option<&Part>| !matches!(p, Some(Part::Close(s)) if s.gap >= 5e-4);
    // all notes with a syllable, and when they start
    let mut plan = vec![];
    let mut at = 0.6;
    let end = pairs.iter().rposition(|p| p.1.is_some()).unwrap_or(0);
    for (k, (n, s)) in pairs.iter().enumerate() {
        let long = n.beats() * beat;
        if let Some(s) = s { plan.push((at, long, n, s, k == end)); }
        // nobody waits for the singer, who takes a little time to breathe
        at += long + if n.breath { rest } else { 0.0 };
    }
    let mut o = vec![(0.0, Order::Vowel(plan[0].3.vowel.clone())), (0.0, Order::Breathe), (0.0, Order::Soft(8e-5))];
    let mut fresh = true;
    // when the last vowel began, so that consonants never eat more than half of it
    let mut since = 0.0;
    for (i, &(at, long, n, s, last)) in plan.iter().enumerate() {
        // consonants of this syllable end on the beat
        let need: f64 = s.before.iter().map(secs).sum();
        let fit = (0.5 * (at - since) / need.max(1e-9)).min(1.0);
        let mut t = at - need * fit;
        if fresh {
            let ready = voiced(s.before.first());
            if ready { o.push((t - 0.13, Order::Ready)); }
            o.push((t - if ready { 0.1 } else { 0.03 }, Order::On(true)));
        }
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
            if scoop > 0.0 && m == 0 {
                // deeper into a long note, which carries the stress
                let deep = scoop * if n.beats() >= 1.0 { 1.0 } else { 0.5 };
                o.retain(|x| !(x.0 > b - 0.045 && matches!(x.1, Order::Tune(_))));
                for q in 0..=12 { o.push((b - 0.03 + 0.0125 * q as f64, Order::Tune(goal * 2f64.powf(-deep / 12.0 * (1.0 - q as f64 / 12.0).powi(2))))); }
            }
            b += beats * beat;
        }
        if fall > 0.0 && n.beats() >= 1.0 {
            let goal = low * 2f64.powf(n.steps.last().unwrap().1 / 12.0);
            for q in 1..=20 { let x = q as f64 / 20.0; o.push((at + long * (0.55 + 0.45 * x) - 0.05, Order::Tune(goal * 2f64.powf(-fall / 12.0 * x * x)))); }
        }
        let steady = n.steps.last().unwrap().0 * beat;
        if steady > 0.7 && fall == 0.0 { o.push((at + long - steady + 0.3, Order::Sway(0.014))); }
        // the end: of a word, of a breath, of the song
        let next = plan.get(i + 1);
        let end = at + long;
        let pause = last || n.breath || next.is_some_and(|x| x.0 > end + 0.05);
        let lead = next.map_or(0.0, |x| x.3.before.iter().map(secs).sum::<f64>());
        let tail: f64 = s.after.iter().map(secs).sum();
        let stop = if last { end } else if pause { end - (0.65 + lead - next.map_or(0.0, |x| x.0 - end)).clamp(0.0, 0.4 * long) } else { end - lead.min(0.3 * long) };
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
    in_order(&mut o, closes);
    Ok(o)
}
/// One consonant (or a short I) of a syllable from `t` on.
fn form(o: &mut Vec<(f64, Order)>, t: f64, p: &Part, secs: f64, first: bool, vowel: Option<&String>) {
    match p {
        Part::Vowel(v, _) => { o.push((t, Order::Close(None))); o.push((t, Order::Apart(0.0))); o.push((t, Order::Vowel(v.clone()))); }
        Part::Close(s) => {
            o.push((t - if first { 0.1 } else { before(o, s) }, Order::Close(Some(s.name.clone()))));
            if let Some(v) = vowel { o.push((t + 0.25 * secs, Order::Vowel(v.clone()))); }
            let stop = s.much > 1.0 && s.nose == 0.0;
            o.push((t + if stop && !first { 0.02 } else if !first && s.gap > 0.0 { 0.015 } else { 0.0 }, Order::Apart(s.gap)));
            if s.gap > 0.0 { o.push((t + (secs - s.early).max(0.03), Order::Apart(0.0))); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sounds_of(w: &str) -> String {
        let j = Json::parse(include_str!("../voices/man.json")).unwrap();
        let v: Vec<String> = ["A", "E", "I", "O", "U", "neutral"].map(String::from).to_vec();
        read(w, &v, &sounds(&j).unwrap()).unwrap().iter().map(|w| w.parts.iter().map(|p| match p { Part::Vowel(_, Way::Short) => "Y".into(), Part::Vowel(_, Way::Soft) => "'".into(), Part::Vowel(v, Way::Open) => format!("{v}?"), Part::Vowel(v, _) => v.clone(), Part::Close(s) => s.name.clone() }).collect::<Vec<_>>().join(" ") + if w.pause { "," } else { "" }).collect::<Vec<_>>().join(" | ")
    }
    #[test]
    fn russian_is_read_as_spoken() {
        for (w, s) in [("мама", "M A M A"), ("го\u{301}род", "G O R A T"), ("вода\u{301}", "V A D A"), ("нора", "N O? R A"), ("ёж", "Y O SH"), ("счастье", "SH A S T Y Je"), ("моего", "M A Y Je V O"), ("много", "M N O G A"),
            ("лодка", "L O? T K A"), ("просьба", "P R O? Z B A"), ("учится", "U T SH I T S A"), ("что", "SH T O"), ("жена\u{301}", "ZH Ы N A"), ("солнце", "S O N T S E"), ("в лесу\u{301}, к дому", "V L ɪ S U, | G D O? M U"), ("Ж=жэ", "ZH E"),
            ("шесть", "SH E S T"), ("дворе\u{301}", "D V A R ' Je"), ("дворе'", "D V A R ' Je"), ("го'род", "G O R A T"), ("го’род", "G O R A T"), ("'нора'", "N O? R A"), ("'нора''", "N A R A"), ("на горе', да", "N A | G A R ' Je, | D A"), ("мо\u{301}ре", "M O R ' Je"), ("нет, это", "N ' Je T, | E T A"), ("chat cat", "T SH A T | K A T"), ("да - нет", "D A, | N ' Je T"), ("мы\nон", "M Ы, | O N"), ("объём", "A B Y O M"), ("в этом", "V E T A M"), ("сегодня хорошо", "S ɪ V O D N Y A | X A R A SH O"), ("электричка", "E L ' Je K T R I T SH K A"), ("la-la", "L A L A")] {
            assert_eq!(sounds_of(w).trim_end_matches(','), s, "{w}");
        }
    }
    #[test]
    fn chorus_is_found_and_repeated() {
        let show = |t: &str| verses(t, 2, 4).map(|v| v.iter().map(|x| format!("{}{}", if x.0 { "C" } else { "V" }, x.1.join("+"))).collect::<Vec<_>>().join(" "));
        assert_eq!(show("а б в"), None);
        // named once, named again without words, never named, both in one piece
        assert_eq!(show("1. а\nб\n\nПрипев:\nк\nл\n\n2. в\nг\n\nд\nе").unwrap(), "Vа+б Cк+л Vв+г Cк+л Vд+е Cк+л");
        assert_eq!(show("а\nб\nПрипев:\nк\nл (2 раза)\n\nв\nг\n\nПрипев.\n\nд\nе\nПрипев").unwrap(), "Vа+б Cк+л Vв+г Cк+л Vд+е Cк+л");
        assert_eq!(show("а\nб\n\nк\nл\n\nв\nг\n\nк\nл").unwrap(), "Vа+б Cк+л Vв+г Cк+л");
        assert_eq!(show("а\nб\nк\nл\n\nв\nг\nк\nл").unwrap(), "Vа+б Cк+л Vв+г Cк+л");
    }
    #[test]
    fn whole_text_lies_on_the_melody() {
        // two verses, the chorus once: as many syllables as the anthem has notes, line by line
        let line = |n: usize| vec!["ля"; n].join(" ");
        let part = |l: &[usize]| l.iter().map(|&n| line(n)).collect::<Vec<_>>().join("\n");
        let text = format!("{}\n\nПрипев:\n{}\n\n{}", part(&[12, 11, 12, 11]), part(&[12, 10, 12, 10]), part(&[12, 11, 12, 11]));
        let j = Json::parse(include_str!("../voices/man.json")).unwrap();
        let song = Json::parse(include_str!("../phrases/anthem_ussr.json")).unwrap();
        let v: Vec<String> = ["A", "E", "I", "O", "U", "neutral"].map(String::from).to_vec();
        let c = sounds(&j).unwrap();
        let beats = |w: &str| { let o = sing(&song, w, 1.0, &v, &c).unwrap(); (o.iter().filter(|x| matches!(&x.1, Order::Show(s) if !s.is_empty())).count(), o.last().unwrap().0) };
        let (one, two) = (beats(&line(90)), beats(&text));
        assert_eq!((one.0, two.0), (90, 180));
        assert!((two.1 / one.1 - 2.0).abs() < 0.02, "{} s and {} s", one.1, two.1);
        // a line with a syllable too many or too few does not move the others
        let odd = beats(&text.replacen("ля ", "ля ля ", 1).replacen("ля\n", "\n", 1));
        assert!((odd.1 - two.1).abs() < 0.01);
    }
    #[test]
    fn notes_are_scooped_and_left_falling() {
        let j = Json::parse(include_str!("../voices/man.json")).unwrap();
        let v: Vec<String> = ["A", "E", "I", "O", "U", "neutral"].map(String::from).to_vec();
        let song = Json::parse(r#"{"bpm":60,"scoop":3,"fall":4,"notes":"C4 C4 -/2 ,"}"#).unwrap();
        let tune: Vec<(f64, f64)> = sing(&song, "la la", 1.0, &v, &sounds(&j).unwrap()).unwrap().into_iter().filter_map(|(t, o)| if let Order::Tune(x) = o { Some((t, x)) } else { None }).collect();
        let at = |t: f64| tune.iter().rev().find(|x| x.0 <= t).unwrap().1;
        // the notes begin at 0.6 and 1.6 s
        assert!((at(0.58) - 2f64.powf(-3.0 / 12.0)).abs() < 1e-6 && (at(0.9) - 1.0).abs() < 1e-6);
        assert!(at(1.54) < 0.85 && (at(1.9) - 1.0).abs() < 1e-6 && at(2.58) < 0.81);
    }
    #[test]
    fn rests_between_lines_are_kept() {
        let j = Json::parse(include_str!("../voices/man.json")).unwrap();
        let song = Json::parse(r#"{"bpm": 60, "pause": 0, "notes": "C4 C4 C4/2 -/3 , | D4 D4 D4/2 -/3 ,"}"#).unwrap();
        let v: Vec<String> = ["A", "E", "I", "O", "U", "neutral"].map(String::from).to_vec();
        for (words, breaths) in [("ля ля ля\nля ля ля\nля ля ля", 2), ("ля ля ля ля ля ля", 1), ("ля ля\nля ля ля ля", 1)] {
            let o = sing(&song, words, 1.0, &v, &sounds(&j).unwrap()).unwrap();
            let at = |on: bool| o.iter().filter(|x| matches!(x.1, Order::On(b) if b == on)).map(|x| x.0).collect::<Vec<_>>();
            let (on, off) = (at(true), at(false));
            assert_eq!((on.len(), off.len()), (breaths + 1, breaths + 1), "{words}");
            for k in 0..breaths { assert!((2.7..3.8).contains(&(on[k + 1] - off[k])), "{words}: rest of {} s", on[k + 1] - off[k]); }
        }
    }
    #[test]
    fn lines_fit_their_notes() {
        let n = notes("C4 D4/.5 E4/2 ,").unwrap();
        for k in 1..8 { let f = fit(&n, k); assert_eq!(f.len(), k); assert!((f.iter().map(|x| x.beats()).sum::<f64>() - 3.5).abs() < 1e-9); assert!(f.last().unwrap().breath && f.iter().filter(|x| x.breath).count() == 1); }
    }
}
