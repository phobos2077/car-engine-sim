//! Minimal JSON reader / writer (no crates: the build needs no downloads).
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}

impl Json {
    pub fn parse(s: &str) -> Result<Json, String> {
        let b = s.as_bytes();
        let mut i = 0;
        let v = value(b, &mut i)?;
        ws(b, &mut i);
        if i != b.len() {
            return Err(format!("trailing text at byte {i}"));
        }
        Ok(v)
    }
    /// Dotted path, array indices allowed: `exhaust.pipes.3.len`.
    pub fn at(&self, path: &str) -> Option<&Json> {
        let mut v = self;
        for k in path.split('.') {
            v = match v {
                Json::Obj(m) => m.get(k)?,
                Json::Arr(a) => a.get(k.parse::<usize>().ok()?)?,
                _ => return None,
            };
        }
        Some(v)
    }
    pub fn set(&mut self, path: &str, val: Json) -> Result<(), String> {
        let (head, rest) = match path.split_once('.') {
            Some((h, r)) => (h, Some(r)),
            None => (path, None),
        };
        let slot = match self {
            Json::Obj(m) => m.entry(head.to_string()).or_insert_with(|| if rest.is_some() { Json::Obj(BTreeMap::new()) } else { Json::Null }),
            Json::Arr(a) => {
                let i: usize = head.parse().map_err(|_| format!("bad index {head}"))?;
                a.get_mut(i).ok_or(format!("index {i} out of range"))?
            }
            _ => return Err(format!("{head}: parent is not an object")),
        };
        match rest {
            Some(r) => slot.set(r, val),
            None => {
                *slot = val;
                Ok(())
            }
        }
    }
    pub fn num(&self) -> Option<f64> {
        if let Json::Num(x) = self { Some(*x) } else { None }
    }
    pub fn str(&self) -> Option<&str> {
        if let Json::Str(x) = self { Some(x) } else { None }
    }
    pub fn arr(&self) -> &[Json] {
        if let Json::Arr(x) = self { x } else { &[] }
    }
    pub fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }
    /// Required number. A missing key is an error, never a silent default.
    pub fn f(&self, path: &str) -> f64 {
        self.at(path).and_then(|v| v.num()).unwrap_or_else(|| panic!("config: number `{path}` missing"))
    }
    pub fn f_or(&self, path: &str, d: f64) -> f64 {
        self.at(path).and_then(|v| v.num()).unwrap_or(d)
    }
    pub fn s(&self, path: &str) -> &str {
        self.at(path).and_then(|v| v.str()).unwrap_or_else(|| panic!("config: text `{path}` missing"))
    }
    pub fn nums(&self, path: &str) -> Vec<f64> {
        self.at(path).unwrap_or_else(|| panic!("config: list `{path}` missing")).arr().iter().filter_map(|v| v.num()).collect()
    }
    pub fn obj(items: Vec<(&str, Json)>) -> Json {
        Json::Obj(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
    pub fn text(&self) -> String {
        let mut s = String::new();
        self.write(&mut s);
        s
    }
    fn write(&self, o: &mut String) {
        match self {
            Json::Null => o.push_str("null"),
            Json::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
            Json::Num(x) => {
                if x.is_finite() { let _ = write!(o, "{x}"); } else { o.push_str("null") }
            }
            Json::Str(s) => quote(s, o),
            Json::Arr(a) => {
                o.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 { o.push(',') }
                    v.write(o);
                }
                o.push(']');
            }
            Json::Obj(m) => {
                o.push('{');
                for (i, (k, v)) in m.iter().enumerate() {
                    if i > 0 { o.push(',') }
                    quote(k, o);
                    o.push(':');
                    v.write(o);
                }
                o.push('}');
            }
        }
    }
}

impl From<f64> for Json { fn from(x: f64) -> Json { Json::Num(x) } }
impl From<&str> for Json { fn from(x: &str) -> Json { Json::Str(x.into()) } }

fn quote(s: &str, o: &mut String) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 32 => { let _ = write!(o, "\\u{:04x}", c as u32); }
            c => o.push(c),
        }
    }
    o.push('"');
}

fn ws(b: &[u8], i: &mut usize) {
    while *i < b.len() && b[*i].is_ascii_whitespace() { *i += 1 }
}

fn value(b: &[u8], i: &mut usize) -> Result<Json, String> {
    ws(b, i);
    match b.get(*i) {
        None => Err("unexpected end".into()),
        Some(b'{') => {
            *i += 1;
            let mut m = BTreeMap::new();
            loop {
                ws(b, i);
                match b.get(*i) {
                    Some(b'}') => { *i += 1; return Ok(Json::Obj(m)) }
                    Some(b',') => { *i += 1; continue }
                    Some(b'"') => {
                        let k = string(b, i)?;
                        ws(b, i);
                        if b.get(*i) != Some(&b':') { return Err(format!("`:` expected at byte {i}")) }
                        *i += 1;
                        m.insert(k, value(b, i)?);
                    }
                    _ => return Err(format!("key expected at byte {i}")),
                }
            }
        }
        Some(b'[') => {
            *i += 1;
            let mut a = vec![];
            loop {
                ws(b, i);
                match b.get(*i) {
                    Some(b']') => { *i += 1; return Ok(Json::Arr(a)) }
                    Some(b',') => { *i += 1 }
                    None => return Err("unexpected end in list".into()),
                    _ => a.push(value(b, i)?),
                }
            }
        }
        Some(b'"') => Ok(Json::Str(string(b, i)?)),
        _ => {
            let s = *i;
            while *i < b.len() && !matches!(b[*i], b',' | b']' | b'}') && !b[*i].is_ascii_whitespace() { *i += 1 }
            match std::str::from_utf8(&b[s..*i]).unwrap_or("") {
                "null" => Ok(Json::Null),
                "true" => Ok(Json::Bool(true)),
                "false" => Ok(Json::Bool(false)),
                t => t.parse().map(Json::Num).map_err(|_| format!("bad value `{t}` at byte {s}")),
            }
        }
    }
}

fn string(b: &[u8], i: &mut usize) -> Result<String, String> {
    *i += 1;
    let mut o: Vec<u8> = vec![];
    while let Some(&c) = b.get(*i) {
        *i += 1;
        match c {
            b'"' => return String::from_utf8(o).map_err(|e| e.to_string()),
            b'\\' => {
                let e = *b.get(*i).ok_or("unexpected end")?;
                *i += 1;
                match e {
                    b'n' => o.push(b'\n'),
                    b't' => o.push(b'\t'),
                    b'r' => o.push(b'\r'),
                    b'u' => {
                        let h = b.get(*i..*i + 4).and_then(|h| std::str::from_utf8(h).ok()).ok_or("bad \\u")?;
                        let u = u32::from_str_radix(h, 16).map_err(|e| e.to_string())?;
                        *i += 4;
                        o.extend(char::from_u32(u).unwrap_or('?').to_string().bytes());
                    }
                    e => o.push(e),
                }
            }
            c => o.push(c),
        }
    }
    Err("unterminated text".into())
}
