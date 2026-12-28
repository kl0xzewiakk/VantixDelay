//! Tiny JSON reader and writer. Objects keep the order of their keys.

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<Value>),
    Obj(Obj),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Obj(pub Vec<(String, Value)>);

impl From<bool> for Value { fn from(v: bool) -> Self { Value::Bool(v) } }
impl From<f64> for Value { fn from(v: f64) -> Self { Value::Num(v) } }
impl From<i32> for Value { fn from(v: i32) -> Self { Value::Num(v as f64) } }
impl From<i64> for Value { fn from(v: i64) -> Self { Value::Num(v as f64) } }
impl From<&str> for Value { fn from(v: &str) -> Self { Value::Str(v.into()) } }
impl From<String> for Value { fn from(v: String) -> Self { Value::Str(v) } }
impl From<Obj> for Value { fn from(v: Obj) -> Self { Value::Obj(v) } }
impl From<Vec<Value>> for Value { fn from(v: Vec<Value>) -> Self { Value::List(v) } }

impl Obj {
    pub fn new() -> Self { Obj::default() }
    pub fn get(&self, k: &str) -> Option<&Value> { self.0.iter().find(|x| x.0 == k).map(|x| &x.1) }
    pub fn set(&mut self, k: &str, v: impl Into<Value>) {
        let v = v.into();
        match self.0.iter_mut().find(|x| x.0 == k) { Some(x) => x.1 = v, None => self.0.push((k.into(), v)) }
    }
    pub fn with(mut self, k: &str, v: impl Into<Value>) -> Self { self.set(k, v); self }
    pub fn str<'a>(&'a self, k: &str, def: &'a str) -> &'a str { match self.get(k) { Some(Value::Str(s)) => s, _ => def } }
    pub fn int(&self, k: &str, def: i32) -> i32 {
        match self.get(k) { Some(Value::Num(n)) if *n >= i32::MIN as f64 && *n <= i32::MAX as f64 => *n as i32, _ => def }
    }
    pub fn bool(&self, k: &str, def: bool) -> bool { match self.get(k) { Some(Value::Bool(b)) => *b, _ => def } }
}

struct Reader<'a> { s: &'a str, b: &'a [u8], p: usize }
type R<T> = Result<T, String>;

pub fn parse_object(s: &str) -> R<Obj> {
    let mut r = Reader { s, b: s.as_bytes(), p: 0 };
    let v = r.value(0)?;
    r.skip();
    match v { Value::Obj(o) if r.p == s.len() => Ok(o), _ => Err("Expected a JSON object".into()) }
}

impl Reader<'_> {
    fn peek(&self) -> u8 { self.b.get(self.p).copied().unwrap_or(0) }

    fn skip(&mut self) {
        loop {
            match self.peek() {
                b' ' | b'\n' | b'\r' | b'\t' => self.p += 1,
                0xEF if self.b[self.p..].starts_with(b"\xEF\xBB\xBF") => self.p += 3,
                _ => return,
            }
        }
    }

    fn expect(&mut self, c: u8) -> R<()> {
        self.skip();
        if self.peek() != c { return Err(format!("Expected '{}' at position {}", c as char, self.p)); }
        self.p += 1;
        Ok(())
    }

    fn value(&mut self, depth: i32) -> R<Value> {
        if depth > 32 { return Err("JSON is nested too deeply".into()); }
        self.skip();
        if self.p >= self.b.len() { return Err("Unexpected end of JSON".into()); }
        match self.peek() {
            b'{' => {
                let mut o = Obj::new();
                self.p += 1;
                self.skip();
                if self.peek() == b'}' { self.p += 1; return Ok(o.into()); }
                loop {
                    self.skip();
                    let k = self.string()?;
                    self.expect(b':')?;
                    let v = self.value(depth + 1)?;
                    o.set(&k, v);
                    self.skip();
                    if self.peek() == b',' { self.p += 1; continue; }
                    self.expect(b'}')?;
                    return Ok(o.into());
                }
            }
            b'[' => {
                let mut l = Vec::new();
                self.p += 1;
                self.skip();
                if self.peek() == b']' { self.p += 1; return Ok(l.into()); }
                loop {
                    l.push(self.value(depth + 1)?);
                    self.skip();
                    if self.peek() == b',' { self.p += 1; continue; }
                    self.expect(b']')?;
                    return Ok(l.into());
                }
            }
            b'"' => return Ok(self.string()?.into()),
            _ => {}
        }
        for (w, v) in [("true", Value::Bool(true)), ("false", Value::Bool(false)), ("null", Value::Null)] {
            if self.b[self.p..].starts_with(w.as_bytes()) { self.p += w.len(); return Ok(v); }
        }
        let st = self.p;
        while matches!(self.peek(), b'+' | b'-' | b'.' | b'e' | b'E' | b'0'..=b'9') { self.p += 1; }
        self.s[st..self.p].parse::<f64>().ok().filter(|n| n.is_finite()).map(Value::Num).ok_or_else(|| format!("Invalid JSON near position {st}"))
    }

    fn hex(&mut self) -> R<u32> {
        let v = self.b.get(self.p..self.p + 4).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u32::from_str_radix(h, 16).ok());
        self.p += 4;
        v.ok_or_else(|| "Bad unicode escape".into())
    }

    fn string(&mut self) -> R<String> {
        if self.peek() != b'"' { return Err(format!("Expected a string at position {}", self.p)); }
        self.p += 1;
        let mut out = String::new();
        loop {
            // Quotes and backslashes are single bytes, so slices between them are always whole characters.
            let st = self.p;
            while self.p < self.b.len() && !matches!(self.b[self.p], b'"' | b'\\') { self.p += 1; }
            out.push_str(&self.s[st..self.p]);
            if self.p + 1 >= self.b.len() && self.peek() != b'"' { return Err("Unterminated string".into()); }
            self.p += 1;
            if self.b[self.p - 1] == b'"' { return Ok(out); }
            let c = self.s[self.p..].chars().next().unwrap_or('\\');
            self.p += c.len_utf8();
            match c {
                'n' => out.push('\n'), 'r' => out.push('\r'), 't' => out.push('\t'), 'b' => out.push('\u{8}'), 'f' => out.push('\u{c}'),
                'u' => {
                    let mut v = self.hex()?;
                    if (0xD800..0xDC00).contains(&v) && self.b[self.p.min(self.b.len())..].starts_with(b"\\u") {
                        self.p += 2;
                        let low = self.hex()?;
                        if (0xDC00..0xE000).contains(&low) { v = 0x10000 + ((v - 0xD800) << 10) + (low - 0xDC00); }
                    }
                    out.push(char::from_u32(v).unwrap_or('\u{FFFD}'));
                }
                c => out.push(c),
            }
        }
    }
}

impl Value {
    pub fn write(&self) -> String { let mut s = String::new(); put(&mut s, self, None); s }
    pub fn pretty(&self) -> String { let mut s = String::new(); put(&mut s, self, Some(0)); s }
}

fn line(s: &mut String, ind: Option<usize>) {
    if let Some(n) = ind { s.push_str("\r\n"); s.extend(std::iter::repeat(' ').take(n * 2)); }
}

fn put(s: &mut String, v: &Value, ind: Option<usize>) {
    let next = ind.map(|n| n + 1);
    match v {
        Value::Null => s.push_str("null"),
        Value::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
        Value::Num(n) => s.push_str(&n.to_string()),
        Value::Str(t) => quote(s, t),
        Value::List(l) => {
            s.push('[');
            for (i, x) in l.iter().enumerate() { if i > 0 { s.push(','); } line(s, next); put(s, x, next); }
            if !l.is_empty() { line(s, ind); }
            s.push(']');
        }
        Value::Obj(o) => {
            s.push('{');
            for (i, (k, x)) in o.0.iter().enumerate() {
                if i > 0 { s.push(','); }
                line(s, next);
                quote(s, k);
                s.push_str(if ind.is_some() { ": " } else { ":" });
                put(s, x, next);
            }
            if !o.0.is_empty() { line(s, ind); }
            s.push('}');
        }
    }
}

fn quote(s: &mut String, t: &str) {
    s.push('"');
    for c in t.chars() {
        match c {
            '"' | '\\' => { s.push('\\'); s.push(c); }
            c if c < ' ' || c == '<' || c == '\u{2028}' || c == '\u{2029}' => s.push_str(&format!("\\u{:04x}", c as u32)),
            c => s.push(c),
        }
    }
    s.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_and_bad_input() {
        let t = "\u{FEFF}{\"a\":[1,-2.5,true,null],\"b\":\"za\u{17C}\\u00f3\\ud83d\\ude00\\n<\\\"\",\"c\":{}}";
        let o = parse_object(t).unwrap();
        assert_eq!(o.str("b", ""), "za\u{17C}\u{F3}\u{1F600}\n<\"");
        assert_eq!(parse_object(&Value::from(o.clone()).pretty()).unwrap(), o);
        for bad in ["", "{", "{\"a\"", "{\"a\":\"", "{\"a\":\"\\", "{\"a\":\"\\u12", "{\"a\":\"\\ud800\\u", "[1]", "{} x", "{\"a\":-}", "{\"a\":\"\\\u{17C}"] { assert!(parse_object(bad).is_err(), "{bad}"); }
    }
}
