//! Minimal lenient JSON parser (port of JsonMini.java).

use std::collections::BTreeMap;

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
    pub fn as_map(&self) -> Option<&BTreeMap<String, Json>> {
        match self {
            Json::Obj(m) => Some(m),
            _ => None,
        }
    }
    pub fn as_list(&self) -> Option<&Vec<Json>> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
    pub fn as_string(&self) -> String {
        match self {
            Json::Null => String::new(),
            Json::Str(s) => s.clone(),
            Json::Bool(b) => b.to_string(),
            Json::Num(n) => {
                if n.fract() == 0.0 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            _ => String::new(),
        }
    }
    pub fn as_int(&self) -> i32 {
        match self {
            Json::Num(n) => *n as i32,
            Json::Str(s) => s.trim().parse().unwrap_or(0),
            _ => 0,
        }
    }
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.as_map().and_then(|m| m.get(key))
    }
}

pub fn parse(text: &str) -> Json {
    let chars: Vec<char> = text.chars().collect();
    let mut p = Parser {
        chars: &chars,
        pos: 0,
    };
    p.ws();
    p.value()
}

struct Parser<'a> {
    chars: &'a [char],
    pos: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.pos < self.chars.len() && self.chars[self.pos].is_whitespace() {
            self.pos += 1;
        }
    }
    fn eat(&mut self, c: char) -> bool {
        self.ws();
        if self.pos < self.chars.len() && self.chars[self.pos] == c {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn starts_with(&self, s: &str) -> bool {
        let rest: String = self.chars[self.pos..].iter().take(s.len()).collect();
        rest == s
    }
    fn value(&mut self) -> Json {
        self.ws();
        if self.pos >= self.chars.len() {
            return Json::Null;
        }
        match self.chars[self.pos] {
            '{' => self.object(),
            '[' => self.array(),
            '"' => Json::Str(self.string()),
            't' if self.starts_with("true") => {
                self.pos += 4;
                Json::Bool(true)
            }
            'f' if self.starts_with("false") => {
                self.pos += 5;
                Json::Bool(false)
            }
            'n' if self.starts_with("null") => {
                self.pos += 4;
                Json::Null
            }
            _ => self.number(),
        }
    }
    fn object(&mut self) -> Json {
        let mut out = BTreeMap::new();
        self.pos += 1;
        if self.eat('}') {
            return Json::Obj(out);
        }
        while self.pos < self.chars.len() {
            self.ws();
            let key = self.string();
            self.eat(':');
            let value = self.value();
            out.insert(key, value);
            if self.eat('}') {
                break;
            }
            self.eat(',');
        }
        Json::Obj(out)
    }
    fn array(&mut self) -> Json {
        let mut out = Vec::new();
        self.pos += 1;
        if self.eat(']') {
            return Json::Arr(out);
        }
        while self.pos < self.chars.len() {
            out.push(self.value());
            if self.eat(']') {
                break;
            }
            self.eat(',');
        }
        Json::Arr(out)
    }
    fn string(&mut self) -> String {
        if self.pos >= self.chars.len() || self.chars[self.pos] != '"' {
            return String::new();
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.chars.len() {
            let c = self.chars[self.pos];
            self.pos += 1;
            if c == '"' {
                break;
            }
            if c == '\\' && self.pos < self.chars.len() {
                let e = self.chars[self.pos];
                self.pos += 1;
                match e {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    'u' => {
                        if self.pos + 4 <= self.chars.len() {
                            let hex: String = self.chars[self.pos..self.pos + 4].iter().collect();
                            if let Ok(mut code) = u32::from_str_radix(&hex, 16) {
                                self.pos += 4;
                                // Surrogate pair.
                                if (0xD800..0xDC00).contains(&code)
                                    && self.pos + 6 <= self.chars.len()
                                    && self.chars[self.pos] == '\\'
                                    && self.chars[self.pos + 1] == 'u'
                                {
                                    let hex2: String =
                                        self.chars[self.pos + 2..self.pos + 6].iter().collect();
                                    if let Ok(low) = u32::from_str_radix(&hex2, 16) {
                                        if (0xDC00..0xE000).contains(&low) {
                                            code =
                                                0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                            self.pos += 6;
                                        }
                                    }
                                }
                                if let Some(ch) = char::from_u32(code) {
                                    out.push(ch);
                                }
                            } else {
                                self.pos += 4;
                            }
                        }
                    }
                    other => out.push(other),
                }
            } else {
                out.push(c);
            }
        }
        out
    }
    fn number(&mut self) -> Json {
        let start = self.pos;
        while self.pos < self.chars.len()
            && matches!(
                self.chars[self.pos],
                '-' | '+' | '0'..='9' | '.' | 'e' | 'E'
            )
        {
            self.pos += 1;
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        Json::Num(text.parse().unwrap_or(0.0))
    }
}

pub fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Serialize back to JSON text. Object keys come out sorted
/// (BTreeMap), so the output is deterministic — usable as a
/// canonical form for hashing.
pub fn stringify(v: &Json) -> String {
    let mut out = String::new();
    write_json(v, &mut out);
    out
}

fn write_json(v: &Json, out: &mut String) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Num(n) => {
            if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 {
                out.push_str(&format!("{}", *n as i64));
            } else if n.is_finite() {
                out.push_str(&format!("{n}"));
            } else {
                out.push_str("null");
            }
        }
        Json::Str(text) => {
            out.push('"');
            out.push_str(&escape(text));
            out.push('"');
        }
        Json::Arr(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(item, out);
            }
            out.push(']');
        }
        Json::Obj(map) => {
            out.push('{');
            for (i, (key, value)) in map.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('"');
                out.push_str(&escape(key));
                out.push_str("\":");
                write_json(value, out);
            }
            out.push('}');
        }
    }
}
