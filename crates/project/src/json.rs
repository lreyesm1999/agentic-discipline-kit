//! Python's `json` module: what it accepts, how it refuses, and the text it writes.
//!
//! `serde_json` cannot stand in for it on files that people edit: Python reads `NaN` and
//! integers of any size, and its message says the line and the column. A lone surrogate
//! escape is refused here, because Rust text cannot hold one.

use crate::text::str_repr;
use adk_assurance::json::py_float_repr;
use serde_json::{Map, Number, Value};
use std::cmp::Ordering;

/// Python stops with a `RecursionError` at a depth that depends on the machine.
const MAX_DEPTH: usize = 200;
/// `sys.get_int_max_str_digits()`.
const MAX_DIGITS: usize = 4300;

/// A decoded document. Objects keep the order of their keys.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// Decimal digits, as many as the document has.
    Int(String),
    Float(f64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

/// `JSONDecodeError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid {
    pub message: String,
    pub line: usize,
    pub column: usize,
    /// Where it is, counted in characters.
    pub position: usize,
}

impl std::fmt::Display for Invalid {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{}: line {} column {} (char {})",
            self.message, self.line, self.column, self.position
        )
    }
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.as_object()?
            .iter()
            .find_map(|(name, value)| (name == key).then_some(value))
    }

    /// `object[key] = value`: a known key keeps its place.
    pub fn set(&mut self, key: &str, value: Json) {
        if let Json::Object(entries) = self {
            match entries.iter_mut().find(|(name, _)| name == key) {
                Some(entry) => entry.1 = value,
                None => entries.push((key.to_owned(), value)),
            }
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Object(entries) => Some(entries),
            _ => None,
        }
    }

    /// `float(value)` of a number.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Int(digits) => digits.parse().ok(),
            Json::Float(number) => Some(*number),
            _ => None,
        }
    }

    /// `bool(value)`.
    pub fn truthy(&self) -> bool {
        match self {
            Json::Null => false,
            Json::Bool(flag) => *flag,
            Json::Int(digits) => digits != "0",
            Json::Float(number) => *number != 0.0,
            Json::Str(text) => !text.is_empty(),
            Json::Array(items) => !items.is_empty(),
            Json::Object(entries) => !entries.is_empty(),
        }
    }

    /// `repr(value)`.
    pub fn repr(&self) -> String {
        match self {
            Json::Null => "None".into(),
            Json::Bool(true) => "True".into(),
            Json::Bool(false) => "False".into(),
            Json::Int(digits) => digits.clone(),
            Json::Float(number) => py_float_repr(*number),
            Json::Str(text) => str_repr(text),
            Json::Array(items) => {
                let items: Vec<String> = items.iter().map(Json::repr).collect();
                format!("[{}]", items.join(", "))
            }
            Json::Object(entries) => {
                let entry = |(k, v): &(String, Json)| format!("{}: {}", str_repr(k), v.repr());
                let entries: Vec<String> = entries.iter().map(entry).collect();
                format!("{{{}}}", entries.join(", "))
            }
        }
    }

    /// `str(value)`.
    pub fn text(&self) -> String {
        match self {
            Json::Str(text) => text.clone(),
            other => other.repr(),
        }
    }

    /// The order of two numbers, exact for integers that a float cannot hold.
    pub fn number_cmp(&self, other: &Json) -> Option<Ordering> {
        if let (Json::Int(a), Json::Int(b)) = (self, other) {
            let sign = |text: &str| !text.starts_with('-');
            let size = |text: &str| {
                let digits = text.trim_start_matches('-');
                (digits.len(), digits.to_owned())
            };
            return Some(match (sign(a), sign(b)) {
                (true, true) => size(a).cmp(&size(b)),
                (false, false) => size(b).cmp(&size(a)),
                (positive, _) => positive.cmp(&!positive),
            });
        }
        self.as_f64()?.partial_cmp(&other.as_f64()?)
    }

    /// For readers that use `serde_json`. A number that it cannot hold becomes the nearest
    /// one that it can, and `NaN` and the infinities become null.
    pub fn to_value(&self) -> Value {
        match self {
            Json::Null => Value::Null,
            Json::Bool(flag) => Value::Bool(*flag),
            Json::Int(digits) => digits
                .parse::<i64>()
                .map(Number::from)
                .or_else(|_| digits.parse::<u64>().map(Number::from))
                .ok()
                .or_else(|| Number::from_f64(digits.parse().ok()?))
                .map_or(Value::Null, Value::Number),
            Json::Float(number) => Number::from_f64(*number).map_or(Value::Null, Value::Number),
            Json::Str(text) => Value::String(text.clone()),
            Json::Array(items) => Value::Array(items.iter().map(Json::to_value).collect()),
            Json::Object(entries) => Value::Object(
                entries
                    .iter()
                    .map(|(key, value)| (key.clone(), value.to_value()))
                    .collect::<Map<_, _>>(),
            ),
        }
    }
}

impl From<&Value> for Json {
    fn from(value: &Value) -> Self {
        match value {
            Value::Null => Json::Null,
            Value::Bool(flag) => Json::Bool(*flag),
            Value::Number(number) if number.is_f64() => {
                Json::Float(number.as_f64().unwrap_or(f64::NAN))
            }
            Value::Number(number) => Json::Int(number.to_string()),
            Value::String(text) => Json::Str(text.clone()),
            Value::Array(items) => Json::Array(items.iter().map(Json::from).collect()),
            Value::Object(map) => {
                let entry = |(key, value): (&String, &Value)| (key.clone(), Json::from(value));
                Json::Object(map.iter().map(entry).collect())
            }
        }
    }
}

/// `json.dumps(value, indent=2)`.
pub fn dumps(value: &Json) -> String {
    let mut out = String::new();
    write(&mut out, value, 0);
    out
}

/// `json.dumps(report, indent=2)`, which is what every command prints with `--json`.
pub fn render(report: &Value) -> String {
    dumps(&Json::from(report))
}

fn write(out: &mut String, value: &Json, depth: usize) {
    let line = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Json::Int(digits) => out.push_str(digits),
        Json::Float(number) => out.push_str(&match number {
            n if n.is_nan() => "NaN".to_owned(),
            n if n.is_infinite() => if *n > 0.0 { "Infinity" } else { "-Infinity" }.to_owned(),
            n => py_float_repr(*n),
        }),
        Json::Str(text) => write_text(out, text),
        Json::Array(items) if items.is_empty() => out.push_str("[]"),
        Json::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                line(out, depth + 1);
                write(out, item, depth + 1);
            }
            line(out, depth);
            out.push(']');
        }
        Json::Object(entries) if entries.is_empty() => out.push_str("{}"),
        Json::Object(entries) => {
            out.push('{');
            for (index, (key, item)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                line(out, depth + 1);
                write_text(out, key);
                out.push_str(": ");
                write(out, item, depth + 1);
            }
            line(out, depth);
            out.push('}');
        }
    }
}

fn write_text(out: &mut String, text: &str) {
    out.push_str(&adk_assurance::json::encode(&Value::from(text)));
}

/// `json.loads(text)`.
pub fn loads(text: &str) -> Result<Json, Invalid> {
    let characters: Vec<char> = text.chars().collect();
    let parser = Parser { text: &characters };
    if characters.first() == Some(&'\u{feff}') {
        return parser.fail("Unexpected UTF-8 BOM (decode using utf-8-sig)", 0);
    }
    let (value, end) = parser.value(parser.blank(0), 0)?;
    let end = parser.blank(end);
    if end != characters.len() {
        return parser.fail("Extra data", end);
    }
    Ok(value)
}

/// `json.loads(bytes)`: the encoding is found from the first bytes.
pub fn loads_bytes(bytes: &[u8]) -> crate::error::Result<Json> {
    use crate::error::Error;
    let wide = |bytes: &[u8], width: usize, big: bool| -> Option<String> {
        if !bytes.len().is_multiple_of(width) {
            return None;
        }
        let units = bytes.chunks(width).map(|unit| {
            let join = |sum: u32, byte: &u8| (sum << 8) | u32::from(*byte);
            if big {
                unit.iter().fold(0, join)
            } else {
                unit.iter().rev().fold(0, join)
            }
        });
        if width == 4 {
            return units.map(char::from_u32).collect();
        }
        let units = units.map(|unit| unit as u16);
        char::decode_utf16(units).collect::<Result<_, _>>().ok()
    };
    // `json.detect_encoding`.
    let text = match bytes {
        [0, 0, 0xfe, 0xff, rest @ ..] => wide(rest, 4, true),
        [0xff, 0xfe, 0, 0, rest @ ..] => wide(rest, 4, false),
        [0xfe, 0xff, rest @ ..] => wide(rest, 2, true),
        [0xff, 0xfe, rest @ ..] => wide(rest, 2, false),
        [0xef, 0xbb, 0xbf, rest @ ..] => Some(crate::text::decode(rest)?),
        [0, 0, _, _, ..] => wide(bytes, 4, true),
        [0, _, _, _, ..] => wide(bytes, 2, true),
        [_, 0, 0, 0, ..] => wide(bytes, 4, false),
        [_, 0, _, _, ..] => wide(bytes, 2, false),
        [0, _] => wide(bytes, 2, true),
        [_, 0] => wide(bytes, 2, false),
        _ => Some(crate::text::decode(bytes)?),
    };
    let text = text.ok_or_else(|| Error::Value("the document is not valid UTF-16 or 32".into()))?;
    loads(&text).map_err(|invalid| Error::Value(invalid.to_string()))
}

struct Parser<'a> {
    text: &'a [char],
}

type Parsed<T> = Result<(T, usize), Invalid>;

impl Parser<'_> {
    fn fail<T>(&self, message: impl Into<String>, position: usize) -> Result<T, Invalid> {
        let before = &self.text[..position.min(self.text.len())];
        let line = before.iter().filter(|c| **c == '\n').count() + 1;
        let start = before
            .iter()
            .rposition(|c| *c == '\n')
            .map_or(0, |at| at + 1);
        Err(Invalid {
            message: message.into(),
            line,
            column: position - start + 1,
            position,
        })
    }

    fn at(&self, position: usize) -> Option<char> {
        self.text.get(position).copied()
    }

    fn blank(&self, mut position: usize) -> usize {
        while matches!(self.at(position), Some(' ' | '\t' | '\n' | '\r')) {
            position += 1;
        }
        position
    }

    fn word(&self, position: usize, word: &str) -> bool {
        let rest = &self.text[position..];
        rest.len() >= word.len() && word.chars().zip(rest).all(|(a, b)| a == *b)
    }

    fn value(&self, position: usize, depth: usize) -> Parsed<Json> {
        if depth > MAX_DEPTH {
            return self.fail("Too deeply nested", position);
        }
        let Some(first) = self.at(position) else {
            return self.fail("Expecting value", position);
        };
        match first {
            '"' => {
                let (text, end) = self.string(position + 1)?;
                return Ok((Json::Str(text), end));
            }
            '{' => return self.object(position + 1, depth),
            '[' => return self.array(position + 1, depth),
            _ => {}
        }
        for (word, value) in [
            ("null", Json::Null),
            ("true", Json::Bool(true)),
            ("false", Json::Bool(false)),
            ("NaN", Json::Float(f64::NAN)),
            ("Infinity", Json::Float(f64::INFINITY)),
            ("-Infinity", Json::Float(f64::NEG_INFINITY)),
        ] {
            if self.word(position, word) {
                return Ok((value, position + word.len()));
            }
        }
        self.number(position)
    }

    fn digits(&self, mut position: usize) -> usize {
        while self.at(position).is_some_and(|c| c.is_ascii_digit()) {
            position += 1;
        }
        position
    }

    fn number(&self, start: usize) -> Parsed<Json> {
        let first = start + usize::from(self.at(start) == Some('-'));
        let mut end = match self.at(first) {
            Some('0') => first + 1,
            Some('1'..='9') => self.digits(first),
            _ => return self.fail("Expecting value", start),
        };
        let whole = end;
        if self.at(end) == Some('.') && self.digits(end + 1) > end + 1 {
            end = self.digits(end + 1);
        }
        if matches!(self.at(end), Some('e' | 'E')) {
            let sign = usize::from(matches!(self.at(end + 1), Some('+' | '-')));
            let from = end + 1 + sign;
            if self.digits(from) > from {
                end = self.digits(from);
            }
        }
        let text: String = self.text[start..end].iter().collect();
        if end != whole {
            return Ok((Json::Float(text.parse().unwrap_or(f64::NAN)), end));
        }
        let count = whole - first;
        if count > MAX_DIGITS {
            return self.fail(
                format!("Exceeds the limit ({MAX_DIGITS} digits) for integers: {count} digits"),
                start,
            );
        }
        let text = if text == "-0" { "0".into() } else { text };
        Ok((Json::Int(text), end))
    }

    /// Four digits that are not the last of the document, as CPython asks.
    fn hex(&self, from: usize) -> Option<u32> {
        self.at(from + 4)?;
        let digits = self.text.get(from..from + 4)?;
        let digit = |sum: u32, c: &char| Some(sum * 16 + c.to_digit(16)?);
        digits.iter().try_fold(0, digit)
    }

    fn string(&self, from: usize) -> Parsed<String> {
        let begin = from - 1;
        let mut text = String::new();
        let mut at = from;
        loop {
            let Some(character) = self.at(at) else {
                return self.fail("Unterminated string starting at", begin);
            };
            at += 1;
            match character {
                '"' => return Ok((text, at)),
                '\\' => {}
                '\0'..='\u{1f}' => return self.fail("Invalid control character at", at - 1),
                other => {
                    text.push(other);
                    continue;
                }
            }
            let Some(escape) = self.at(at) else {
                return self.fail("Unterminated string starting at", begin);
            };
            at += 1;
            text.push(match escape {
                '"' | '\\' | '/' => escape,
                'b' => '\u{8}',
                'f' => '\u{c}',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'u' => {
                    let bad = "Invalid \\uXXXX escape";
                    let Some(mut unit) = self.hex(at) else {
                        return self.fail(bad, at - 1);
                    };
                    at += 4;
                    if (0xd800..0xdc00).contains(&unit)
                        && self.word(at, "\\u")
                        && self.at(at + 6).is_some()
                    {
                        let Some(low) = self.hex(at + 2) else {
                            return self.fail(bad, at + 1);
                        };
                        if (0xdc00..0xe000).contains(&low) {
                            unit = 0x10000 + (((unit - 0xd800) << 10) | (low - 0xdc00));
                            at += 6;
                        }
                    }
                    match char::from_u32(unit) {
                        Some(character) => character,
                        None => return self.fail("Lone surrogate escape", at - 6),
                    }
                }
                _ => return self.fail("Invalid \\escape", at - 2),
            });
        }
    }

    fn object(&self, from: usize, depth: usize) -> Parsed<Json> {
        let mut result = Json::Object(Vec::new());
        let mut at = self.blank(from);
        if self.at(at) == Some('}') {
            return Ok((result, at + 1));
        }
        loop {
            if self.at(at) != Some('"') {
                return self.fail("Expecting property name enclosed in double quotes", at);
            }
            let (key, end) = self.string(at + 1)?;
            at = self.blank(end);
            if self.at(at) != Some(':') {
                return self.fail("Expecting ':' delimiter", at);
            }
            let (value, end) = self.value(self.blank(at + 1), depth + 1)?;
            result.set(&key, value);
            at = self.blank(end);
            match self.at(at) {
                Some('}') => return Ok((result, at + 1)),
                Some(',') => at = self.blank(at + 1),
                _ => return self.fail("Expecting ',' delimiter", at),
            }
        }
    }

    fn array(&self, from: usize, depth: usize) -> Parsed<Json> {
        let mut items = Vec::new();
        let mut at = self.blank(from);
        if self.at(at) == Some(']') {
            return Ok((Json::Array(items), at + 1));
        }
        loop {
            let (value, end) = self.value(at, depth + 1)?;
            items.push(value);
            at = self.blank(end);
            match self.at(at) {
                Some(']') => return Ok((Json::Array(items), at + 1)),
                Some(',') => at = self.blank(at + 1),
                _ => return self.fail("Expecting ',' delimiter", at),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_that_serde_cannot_hold_survive() {
        let text =
            "{\n  \"big\": 123456789012345678901234567890,\n  \"nan\": NaN,\n  \"empty\": []\n}";
        assert_eq!(dumps(&loads(text).unwrap()), text);
        assert_eq!(loads("-0").unwrap(), Json::Int("0".into()));
        let int = |text: &str| Json::Int(text.into());
        for (small, large) in [("9", "10"), ("-10", "-9"), ("-1", "0"), ("0", "1")] {
            assert_eq!(int(small).number_cmp(&int(large)), Some(Ordering::Less));
            assert_eq!(int(large).number_cmp(&int(small)), Some(Ordering::Greater));
        }
    }

    #[test]
    fn what_rust_text_cannot_hold_is_refused() {
        assert_eq!(
            loads(r#""\ud800""#).unwrap_err().message,
            "Lone surrogate escape"
        );
        let deep = "[".repeat(2 * MAX_DEPTH);
        assert_eq!(loads(&deep).unwrap_err().message, "Too deeply nested");
        assert!(loads(&"9".repeat(MAX_DIGITS + 1)).is_err());
    }

    #[test]
    fn bytes_in_any_unicode_encoding() {
        let utf16 =
            |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let expected = Json::Array(vec![Json::Str("é".into())]);
        assert_eq!(loads_bytes(&utf16("[\"é\"]")).unwrap(), expected);
        assert_eq!(loads_bytes(&utf16("\u{feff}[\"é\"]")).unwrap(), expected);
        assert_eq!(loads_bytes("\u{feff}[\"é\"]".as_bytes()).unwrap(), expected);
        assert!(loads_bytes(&[0xff, 0xfe, 0x5b]).is_err());
    }
}
