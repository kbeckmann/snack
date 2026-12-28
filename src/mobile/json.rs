//! The JSON that crosses the C interface: enough to build events and to read
//! actions, so that no JSON crate is needed.
use std::borrow::Cow;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(Cow<'static, str>),
    List(Vec<Value>),
    Object(Vec<(Cow<'static, str>, Value)>),
    /// Already encoded.
    Raw(String),
}

impl From<bool> for Value { fn from(value: bool) -> Self { Self::Bool(value) } }
impl From<i64> for Value { fn from(value: i64) -> Self { Self::Int(value) } }
impl From<u64> for Value { fn from(value: u64) -> Self { Self::Int(value as i64) } }
impl From<u32> for Value { fn from(value: u32) -> Self { Self::Int(value.into()) } }
impl From<usize> for Value { fn from(value: usize) -> Self { Self::Int(value as i64) } }
impl From<&str> for Value { fn from(value: &str) -> Self { Self::Text(value.to_owned().into()) } }
impl From<&String> for Value { fn from(value: &String) -> Self { Self::Text(value.clone().into()) } }
impl From<String> for Value { fn from(value: String) -> Self { Self::Text(value.into()) } }
impl From<Vec<Value>> for Value { fn from(value: Vec<Value>) -> Self { Self::List(value) } }
impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(value: Option<T>) -> Self { value.map_or(Self::Null, Into::into) }
}

/// `object! { "name": value, … }`
macro_rules! object {
    ($($name:literal: $value:expr),* $(,)?) => {
        $crate::mobile::json::Value::Object(vec![$((std::borrow::Cow::Borrowed($name), $crate::mobile::json::Value::from($value))),*])
    };
}
pub(super) use object;

impl Value {
    pub fn get(&self, name: &str) -> Option<&Value> {
        let Self::Object(fields) = self else { return None; };
        fields.iter().find(|(field, _)| field == name).map(|(_, value)| value)
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        match self.get(name) { Some(Self::Text(text)) => Some(text), _ => None }
    }

    pub fn int(&self, name: &str) -> Option<i64> {
        match self.get(name) { Some(Self::Int(value)) => Some(*value), _ => None }
    }

    pub fn bool(&self, name: &str) -> Option<bool> {
        match self.get(name) { Some(Self::Bool(value)) => Some(*value), _ => None }
    }

    pub fn encode(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        use std::fmt::Write;
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Self::Int(value) => { let _ = write!(out, "{value}"); }
            Self::Float(value) if value.is_finite() => { let _ = write!(out, "{value}"); }
            Self::Float(_) => out.push_str("null"),
            Self::Text(text) => write_text(text, out),
            Self::Raw(json) => out.push_str(json),
            Self::List(values) => {
                out.push('[');
                for (index, value) in values.iter().enumerate() {
                    if index > 0 { out.push(','); }
                    value.write(out);
                }
                out.push(']');
            }
            Self::Object(fields) => {
                out.push('{');
                for (index, (name, value)) in fields.iter().enumerate() {
                    if index > 0 { out.push(','); }
                    write_text(name, out);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut parser = Parser { text, at: 0 };
        let value = parser.value(0)?;
        parser.blank();
        (parser.at == text.len()).then_some(value)
    }
}

fn write_text(text: &str, out: &mut String) {
    use std::fmt::Write;
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // Line separators end a line for some JSON readers.
            '\0'..='\u{1f}' | '\u{7f}' | '\u{2028}' | '\u{2029}' => { let _ = write!(out, "\\u{:04x}", character as u32); }
            _ => out.push(character),
        }
    }
    out.push('"');
}

/// Deeper input is refused, so that it cannot exhaust the stack.
const MAX_DEPTH: usize = 32;

struct Parser<'a> { text: &'a str, at: usize }

impl Parser<'_> {
    fn peek(&self) -> Option<u8> { self.text.as_bytes().get(self.at).copied() }

    fn blank(&mut self) { while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) { self.at += 1; } }

    fn take(&mut self, expected: u8) -> Option<()> {
        self.blank();
        if self.peek()? != expected { return None; }
        self.at += 1;
        Some(())
    }

    fn word(&mut self, word: &str, value: Value) -> Option<Value> {
        if !self.text[self.at..].starts_with(word) { return None; }
        self.at += word.len();
        Some(value)
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH { return None; }
        self.blank();
        match self.peek()? {
            b'n' => self.word("null", Value::Null),
            b't' => self.word("true", Value::Bool(true)),
            b'f' => self.word("false", Value::Bool(false)),
            b'"' => self.string().map(|text| Value::Text(text.into())),
            b'[' => {
                self.at += 1;
                let mut values = Vec::new();
                self.blank();
                if self.peek()? == b']' { self.at += 1; return Some(Value::List(values)); }
                loop {
                    values.push(self.value(depth + 1)?);
                    self.blank();
                    match self.peek()? { b',' => self.at += 1, b']' => { self.at += 1; return Some(Value::List(values)); } _ => return None }
                }
            }
            b'{' => {
                self.at += 1;
                let mut fields = Vec::new();
                self.blank();
                if self.peek()? == b'}' { self.at += 1; return Some(Value::Object(fields)); }
                loop {
                    self.blank();
                    let name = self.string()?;
                    self.take(b':')?;
                    fields.push((name.into(), self.value(depth + 1)?));
                    self.blank();
                    match self.peek()? { b',' => self.at += 1, b'}' => { self.at += 1; return Some(Value::Object(fields)); } _ => return None }
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = self.at;
                while matches!(self.peek(), Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')) { self.at += 1; }
                let number = &self.text[start..self.at];
                number.parse().map(Value::Int).ok().or_else(|| number.parse().map(Value::Float).ok())
            }
            _ => None,
        }
    }

    fn string(&mut self) -> Option<String> {
        if self.peek()? != b'"' { return None; }
        self.at += 1;
        let mut out = String::new();
        loop {
            let rest = &self.text[self.at..];
            let end = rest.find(['"', '\\'])?;
            if rest[..end].bytes().any(|byte| byte < 0x20) { return None; }
            out.push_str(&rest[..end]);
            self.at += end + 1;
            if rest.as_bytes()[end] == b'"' { return Some(out); }
            let escape = self.peek()?;
            self.at += 1;
            out.push(match escape {
                b'"' => '"', b'\\' => '\\', b'/' => '/', b'n' => '\n', b'r' => '\r', b't' => '\t', b'b' => '\u{8}', b'f' => '\u{c}',
                b'u' => {
                    let first = self.hex()?;
                    let code = if (0xd800..0xdc00).contains(&first) {
                        if !self.text[self.at..].starts_with("\\u") { return None; }
                        self.at += 2;
                        let second = self.hex()?;
                        if !(0xdc00..0xe000).contains(&second) { return None; }
                        0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00)
                    } else { first };
                    char::from_u32(code)?
                }
                _ => return None,
            });
        }
    }

    fn hex(&mut self) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + 4)?;
        if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) { return None; }
        self.at += 4;
        u32::from_str_radix(digits, 16).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_reads_back_the_same() {
        let value = object! {
            "text": "a \"quoted\" \\ line\nand\ttab \u{1} 👋🏽 é \u{2028}", "yes": true, "none": None::<i64>,
            "list": vec![Value::Int(-5), Value::Int(i64::MAX), object! {}, Value::List(Vec::new())],
        };
        let text = value.encode();
        assert!(!text.contains('\n') && !text.contains('\u{2028}'));
        assert_eq!(Value::parse(&text), Some(value));
        assert_eq!(Value::parse(r#" { "a" : [ 1 , 2.5 , "\ud83d\udc4b\/" ] } "#).unwrap().encode(), r#"{"a":[1,2.5,"👋/"]}"#);
    }

    #[test]
    fn bad_input_is_refused() {
        for text in ["", "{", "[1,]", "{\"a\"}", "{\"a\":1,}", "nul", "\"open", "\"\\x\"", "\"\\ud800\"", "\"\\ud800\\u0041\"", "\"\\u+123\"",
            "1 2", "--1", "{'a':1}", "\"line\nbreak\"", "\"\\u12", "\\", "é"] {
            assert_eq!(Value::parse(text), None, "{text}");
        }
        assert_eq!(Value::parse(&"[".repeat(100_000)), None);
        assert_eq!(Value::parse(&format!("{}{}", "[".repeat(100), "]".repeat(100))), None);
    }
}
