use std::collections::BTreeMap;
use std::fmt;

/// Ordered JSON document used by the configuration, IPC, library and status
/// surfaces. Objects use a sorted map, matching the previous implementation.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Json {
    #[default]
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

impl Json {
    pub fn object() -> Self {
        Json::Object(BTreeMap::new())
    }

    pub fn array() -> Self {
        Json::Array(Vec::new())
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }

    pub fn is_object(&self) -> bool {
        matches!(self, Json::Object(_))
    }

    pub fn is_array(&self) -> bool {
        matches!(self, Json::Array(_))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Number(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&Vec<Json>> {
        match self {
            Json::Array(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_array_mut(&mut self) -> Option<&mut Vec<Json>> {
        match self {
            Json::Array(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&BTreeMap<String, Json>> {
        match self {
            Json::Object(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_object_mut(&mut self) -> Option<&mut BTreeMap<String, Json>> {
        match self {
            Json::Object(value) => Some(value),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        self.as_object().and_then(|object| object.get(key))
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Json> {
        self.as_object_mut().and_then(|object| object.get_mut(key))
    }

    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn str_field(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Json::as_str)
    }

    pub fn num_field(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(Json::as_f64)
    }

    pub fn bool_field(&self, key: &str) -> Option<bool> {
        self.get(key).and_then(Json::as_bool)
    }

    pub fn array_field(&self, key: &str) -> Option<&Vec<Json>> {
        self.get(key).and_then(Json::as_array)
    }

    pub fn object_field(&self, key: &str) -> Option<&BTreeMap<String, Json>> {
        self.get(key).and_then(Json::as_object)
    }

    /// Internal construction helper. Panics only when a product invariant is
    /// violated (the document was created as an object by construction).
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<Json>) -> &mut Self {
        match self {
            Json::Object(object) => {
                object.insert(key.into(), value.into());
            }
            _ => panic!("not a JSON object"),
        }
        self
    }

    pub fn push(&mut self, value: impl Into<Json>) -> &mut Self {
        match self {
            Json::Array(array) => array.push(value.into()),
            _ => panic!("not a JSON array"),
        }
        self
    }

    pub fn remove(&mut self, key: &str) -> Option<Json> {
        self.as_object_mut().and_then(|object| object.remove(key))
    }

    pub fn dump(&self) -> String {
        let mut out = String::with_capacity(256);
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Json::Number(value) => {
                if !value.is_finite() {
                    out.push_str("null");
                } else {
                    write_number(*value, out);
                }
            }
            Json::String(value) => quote(value, out),
            Json::Array(values) => {
                out.push('[');
                for (index, value) in values.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    value.write(out);
                }
                out.push(']');
            }
            Json::Object(values) => {
                out.push('{');
                let mut first = true;
                for (key, value) in values {
                    if !first {
                        out.push(',');
                    }
                    first = false;
                    quote(key, out);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }

    pub fn parse(text: &str) -> Result<Json, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut parser = Parser {
            text,
            bytes: text.as_bytes(),
            pos: 0,
        };
        parser.skip();
        let value = parser.value(0)?;
        parser.skip();
        if parser.pos != text.len() {
            return Err(format!("trailing data at byte {}", parser.pos));
        }
        Ok(value)
    }
}

impl From<bool> for Json {
    fn from(value: bool) -> Self {
        Json::Bool(value)
    }
}
impl From<i32> for Json {
    fn from(value: i32) -> Self {
        Json::Number(value as f64)
    }
}
impl From<u32> for Json {
    fn from(value: u32) -> Self {
        Json::Number(value as f64)
    }
}
impl From<i64> for Json {
    fn from(value: i64) -> Self {
        Json::Number(value as f64)
    }
}
impl From<u64> for Json {
    fn from(value: u64) -> Self {
        Json::Number(value as f64)
    }
}
impl From<f64> for Json {
    fn from(value: f64) -> Self {
        Json::Number(value)
    }
}
impl From<&str> for Json {
    fn from(value: &str) -> Self {
        Json::String(value.to_string())
    }
}
impl From<String> for Json {
    fn from(value: String) -> Self {
        Json::String(value)
    }
}
impl From<Vec<Json>> for Json {
    fn from(value: Vec<Json>) -> Self {
        Json::Array(value)
    }
}
impl From<BTreeMap<String, Json>> for Json {
    fn from(value: BTreeMap<String, Json>) -> Self {
        Json::Object(value)
    }
}

impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.dump())
    }
}

fn write_number(value: f64, out: &mut String) {
    use std::fmt::Write as _;
    if value == 0.0 {
        out.push_str(if value.is_sign_negative() { "-0" } else { "0" });
        return;
    }
    let _ = write!(out, "{value}");
}

fn quote(value: &str, out: &mut String) {
    use std::fmt::Write as _;
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\n' | b'\r' | b'\t')
        {
            self.pos += 1;
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        if self.pos < self.bytes.len() && self.bytes[self.pos] == byte {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn literal(&mut self, text: &[u8]) -> bool {
        if self.bytes[self.pos..].starts_with(text) {
            self.pos += text.len();
            true
        } else {
            false
        }
    }

    fn fail<T>(&self) -> Result<T, String> {
        Err(format!("invalid JSON at byte {}", self.pos))
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > 64 || self.pos >= self.bytes.len() {
            return self.fail();
        }
        if self.literal(b"null") {
            return Ok(Json::Null);
        }
        if self.literal(b"true") {
            return Ok(Json::Bool(true));
        }
        if self.literal(b"false") {
            return Ok(Json::Bool(false));
        }
        if self.bytes[self.pos] == b'"' {
            return Ok(Json::String(self.string()?));
        }
        if self.take(b'[') {
            let mut values = Vec::new();
            self.skip();
            if self.take(b']') {
                return Ok(Json::Array(values));
            }
            loop {
                self.skip();
                values.push(self.value(depth + 1)?);
                self.skip();
                if self.take(b']') {
                    return Ok(Json::Array(values));
                }
                if !self.take(b',') {
                    return self.fail();
                }
            }
        }
        if self.take(b'{') {
            let mut object = BTreeMap::new();
            self.skip();
            if self.take(b'}') {
                return Ok(Json::Object(object));
            }
            loop {
                self.skip();
                let key = self.string()?;
                self.skip();
                if !self.take(b':') {
                    return self.fail();
                }
                self.skip();
                let value = self.value(depth + 1)?;
                object.insert(key, value);
                self.skip();
                if self.take(b'}') {
                    return Ok(Json::Object(object));
                }
                if !self.take(b',') {
                    return self.fail();
                }
            }
        }
        self.number()
    }

    fn string(&mut self) -> Result<String, String> {
        if !self.take(b'"') {
            return self.fail();
        }
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let byte = self.bytes[self.pos];
            if byte == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if byte < 0x20 {
                return self.fail();
            }
            if byte != b'\\' {
                let start = self.pos;
                while self.pos < self.bytes.len() {
                    let b = self.bytes[self.pos];
                    if b == b'"' || b == b'\\' {
                        break;
                    }
                    if b < 0x20 {
                        return self.fail();
                    }
                    self.pos += 1;
                }
                // `self.text` is valid `&str` and stop bytes (`"`, `\`, `< 0x20`) are all ASCII `< 0x80`.
                out.push_str(&self.text[start..self.pos]);
                continue;
            }
            self.pos += 1;
            if self.pos >= self.bytes.len() {
                return self.fail();
            }
            let escape = self.bytes[self.pos];
            self.pos += 1;
            match escape {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'b' => out.push('\u{0008}'),
                b'f' => out.push('\u{000c}'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    let mut code = self.hex4()?;
                    if (0xd800..=0xdbff).contains(&code) {
                        if !self.take(b'\\') || !self.take(b'u') {
                            return self.fail();
                        }
                        let low = self.hex4()?;
                        if !(0xdc00..=0xdfff).contains(&low) {
                            return self.fail();
                        }
                        code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                    } else if (0xdc00..=0xdfff).contains(&code) {
                        return self.fail();
                    }
                    let c = char::from_u32(code)
                        .ok_or_else(|| format!("invalid JSON at byte {}", self.pos))?;
                    out.push(c);
                }
                _ => return self.fail(),
            }
        }
        self.fail()
    }

    fn hex4(&mut self) -> Result<u32, String> {
        if self.pos + 4 > self.bytes.len() {
            return self.fail();
        }
        let mut value = 0u32;
        for _ in 0..4 {
            let byte = self.bytes[self.pos];
            self.pos += 1;
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => return self.fail(),
            };
            value = (value << 4) | digit as u32;
        }
        Ok(value)
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        if self.take(b'-') && self.pos == self.bytes.len() {
            return self.fail();
        }
        if self.take(b'0') {
            if self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                return self.fail();
            }
        } else {
            if self.pos >= self.bytes.len() || !matches!(self.bytes[self.pos], b'1'..=b'9') {
                return self.fail();
            }
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if self.take(b'.') {
            let digits = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if digits == self.pos {
                return self.fail();
            }
        }
        if self.take(b'e') || self.take(b'E') {
            let _ = self.take(b'+') || self.take(b'-');
            let digits = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if digits == self.pos {
                return self.fail();
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| format!("invalid JSON at byte {}", start))?;
        let value: f64 = text
            .parse()
            .map_err(|_| format!("invalid JSON at byte {}", start))?;
        if !value.is_finite() {
            return self.fail();
        }
        Ok(Json::Number(value))
    }
}
