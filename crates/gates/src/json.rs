//! Python's `json` module: what it reads, how it refuses, and how it writes.
//!
//! `serde_json::Value` holds the documents. [`Json`] exists for what Python also has:
//! integers of any size, `NaN` and the infinities.

use crate::error::{GateError, Result};
use crate::text;
use adk_assurance::json::py_float_repr;
use serde_json::{Map, Value};

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i128),
    /// The digits of an integer that does not fit the former.
    Big(String),
    Float(f64),
    Str(String),
    List(Vec<Json>),
    Dict(Vec<(String, Json)>),
}

impl From<&Value> for Json {
    fn from(value: &Value) -> Json {
        match value {
            Value::Null => Json::Null,
            Value::Bool(flag) => Json::Bool(*flag),
            Value::Number(number) => match (number.as_i64(), number.as_u64()) {
                (Some(integer), _) => Json::Int(integer.into()),
                (_, Some(integer)) => Json::Int(integer.into()),
                _ => Json::Float(number.as_f64().unwrap_or(f64::NAN)),
            },
            Value::String(text) => Json::Str(text.clone()),
            Value::Array(items) => Json::List(items.iter().map(Json::from).collect()),
            Value::Object(map) => {
                Json::Dict(map.iter().map(|(k, v)| (k.clone(), v.into())).collect())
            }
        }
    }
}

impl From<&str> for Json {
    fn from(text: &str) -> Json {
        Json::Str(text.to_owned())
    }
}

impl From<&String> for Json {
    fn from(text: &String) -> Json {
        Json::Str(text.clone())
    }
}

pub fn list<T>(items: &[T]) -> Json
where
    for<'a> Json: From<&'a T>,
{
    Json::List(items.iter().map(Json::from).collect())
}

/// A dictionary, in the order written.
pub fn dict<const N: usize>(pairs: [(&str, Json); N]) -> Json {
    Json::Dict(pairs.map(|(key, value)| (key.to_owned(), value)).into())
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Dict(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// `json.dumps(value, indent=2)`.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, Some(0), false);
        out
    }

    /// `json.dumps(value, sort_keys=True)`.
    pub fn sorted_line(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, None, true);
        out
    }

    fn write(&self, out: &mut String, indent: Option<usize>, sorted: bool) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
            Json::Int(integer) => out.push_str(&integer.to_string()),
            Json::Big(digits) => out.push_str(digits),
            Json::Float(float) => out.push_str(&match *float {
                f if f.is_nan() => "NaN".to_owned(),
                f64::INFINITY => "Infinity".to_owned(),
                f64::NEG_INFINITY => "-Infinity".to_owned(),
                f => py_float_repr(f),
            }),
            Json::Str(text) => write_string(out, text),
            Json::List(items) => write_items(out, indent, ['[', ']'], items, |out, item, deep| {
                item.write(out, deep, sorted);
            }),
            Json::Dict(pairs) => {
                let mut pairs: Vec<&(String, Json)> = pairs.iter().collect();
                if sorted {
                    pairs.sort_by(|a, b| a.0.cmp(&b.0));
                }
                write_items(
                    out,
                    indent,
                    ['{', '}'],
                    &pairs,
                    |out, (key, value), deep| {
                        write_string(out, key);
                        out.push_str(": ");
                        value.write(out, deep, sorted);
                    },
                );
            }
        }
    }

    /// `repr()`.
    pub fn repr(&self) -> String {
        match self {
            Json::Null => "None".to_owned(),
            Json::Bool(true) => "True".to_owned(),
            Json::Bool(false) => "False".to_owned(),
            Json::Int(integer) => integer.to_string(),
            Json::Big(digits) => digits.clone(),
            Json::Float(float) => py_float_repr(*float),
            Json::Str(text) => text::repr(text),
            Json::List(items) => {
                let items: Vec<String> = items.iter().map(Json::repr).collect();
                format!("[{}]", items.join(", "))
            }
            Json::Dict(pairs) => {
                let pairs: Vec<String> = pairs
                    .iter()
                    .map(|(key, value)| format!("{}: {}", text::repr(key), value.repr()))
                    .collect();
                format!("{{{}}}", pairs.join(", "))
            }
        }
    }

    /// `type(value).__name__`.
    pub fn type_name(&self) -> &'static str {
        match self {
            Json::Null => "NoneType",
            Json::Bool(_) => "bool",
            Json::Int(_) | Json::Big(_) => "int",
            Json::Float(_) => "float",
            Json::Str(_) => "str",
            Json::List(_) => "list",
            Json::Dict(_) => "dict",
        }
    }

    /// The same value, or `None` when `serde_json` would change it.
    pub fn to_value(&self) -> Option<Value> {
        Some(match self {
            Json::Null => Value::Null,
            Json::Bool(flag) => Value::Bool(*flag),
            Json::Int(integer) => match (i64::try_from(*integer), u64::try_from(*integer)) {
                (Ok(integer), _) => integer.into(),
                (_, Ok(integer)) => integer.into(),
                _ => return None,
            },
            Json::Big(_) => return None,
            Json::Float(float) => Value::Number(serde_json::Number::from_f64(*float)?),
            Json::Str(text) => Value::String(text.clone()),
            Json::List(items) => {
                Value::Array(items.iter().map(Json::to_value).collect::<Option<_>>()?)
            }
            Json::Dict(pairs) => {
                let mut map = Map::new();
                for (key, value) in pairs {
                    map.insert(key.clone(), value.to_value()?);
                }
                Value::Object(map)
            }
        })
    }
}

/// `repr()` of a document's value.
pub fn repr(value: &Value) -> String {
    Json::from(value).repr()
}

/// `str()` of a document's value.
pub fn show(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => repr(other),
    }
}

fn write_items<T>(
    out: &mut String,
    indent: Option<usize>,
    [open, close]: [char; 2],
    items: &[T],
    write: impl Fn(&mut String, &T, Option<usize>),
) {
    out.push(open);
    let deep = indent.map(|level| level + 1);
    let line = |out: &mut String, level: Option<usize>| {
        if let Some(level) = level {
            out.push('\n');
            out.push_str(&"  ".repeat(level));
        }
    };
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.push_str(if indent.is_some() { "," } else { ", " });
        }
        line(out, deep);
        write(out, item, deep);
    }
    if !items.is_empty() {
        line(out, indent);
    }
    out.push(close);
}

fn write_string(out: &mut String, text: &str) {
    out.push_str(&adk_assurance::json::encode(&Value::from(text)));
}

/// Why a text is not JSON: `JSONDecodeError`, or the `ValueError` of a huge integer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Syntax {
        message: &'static str,
        line: usize,
        column: usize,
    },
    Value(String),
}

/// What was read, and whether half of a surrogate pair was replaced: Python keeps it, and
/// Rust text cannot.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub json: Json,
    pub replaced: bool,
}

/// How deep a document may nest. Python stops at a depth that depends on its build.
const DEEPEST: usize = 900;

/// The longest integer Python converts.
const LONGEST_INTEGER: usize = 4300;

/// `json.loads(str)`.
pub fn loads(text: &str) -> std::result::Result<Loaded, Refusal> {
    let mut reader = Reader {
        text: text.chars().collect(),
        replaced: false,
        depth: 0,
    };
    if text.starts_with('\u{feff}') {
        return Err(reader.syntax("Unexpected UTF-8 BOM (decode using utf-8-sig)", 0));
    }
    let start = reader.blank(0);
    let (json, end) = reader.value(start)?;
    let end = reader.blank(end);
    if end != reader.text.len() {
        return Err(reader.syntax("Extra data", end));
    }
    Ok(Loaded {
        json,
        replaced: reader.replaced,
    })
}

struct Reader {
    text: Vec<char>,
    replaced: bool,
    depth: usize,
}

type Read<T> = std::result::Result<(T, usize), Refusal>;

impl Reader {
    fn at(&self, position: usize) -> Option<char> {
        self.text.get(position).copied()
    }

    fn syntax(&self, message: &'static str, position: usize) -> Refusal {
        let before = &self.text[..position.min(self.text.len())];
        let newline = before.iter().rposition(|c| *c == '\n');
        Refusal::Syntax {
            message,
            line: before.iter().filter(|c| **c == '\n').count() + 1,
            column: position + 1 - newline.map_or(0, |n| n + 1),
        }
    }

    fn blank(&self, mut position: usize) -> usize {
        while matches!(self.at(position), Some(' ' | '\t' | '\n' | '\r')) {
            position += 1;
        }
        position
    }

    fn literal(&self, position: usize, word: &str) -> bool {
        word.chars()
            .enumerate()
            .all(|(offset, c)| self.at(position + offset) == Some(c))
    }

    fn value(&mut self, position: usize) -> Read<Json> {
        match self.at(position) {
            Some('"') => {
                let (text, end) = self.string(position + 1)?;
                return Ok((Json::Str(text), end));
            }
            Some(open @ ('{' | '[')) => {
                self.depth += 1;
                if self.depth > DEEPEST {
                    return Err(Refusal::Value("JSON is nested too deeply".to_owned()));
                }
                let read = if open == '{' {
                    self.object(position + 1)
                } else {
                    self.array(position + 1)
                };
                self.depth -= 1;
                return read;
            }
            _ => {}
        }
        for (word, json) in [
            ("null", Json::Null),
            ("true", Json::Bool(true)),
            ("false", Json::Bool(false)),
            ("NaN", Json::Float(f64::NAN)),
            ("Infinity", Json::Float(f64::INFINITY)),
            ("-Infinity", Json::Float(f64::NEG_INFINITY)),
        ] {
            if self.literal(position, word) {
                return Ok((json, position + word.len()));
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

    fn number(&self, start: usize) -> Read<Json> {
        let first = start + usize::from(self.at(start) == Some('-'));
        let mut end = match self.at(first) {
            Some('0') => first + 1,
            Some('1'..='9') => self.digits(first),
            _ => return Err(self.syntax("Expecting value", start)),
        };
        let whole = end;
        if self.at(end) == Some('.') && self.digits(end + 1) > end + 1 {
            end = self.digits(end + 1);
        }
        if matches!(self.at(end), Some('e' | 'E')) {
            let sign = usize::from(matches!(self.at(end + 1), Some('+' | '-')));
            let exponent = self.digits(end + 1 + sign);
            if exponent > end + 1 + sign {
                end = exponent;
            }
        }
        let text: String = self.text[start..end].iter().collect();
        if end > whole {
            return Ok((Json::Float(text.parse().unwrap_or(f64::NAN)), end));
        }
        if whole - first > LONGEST_INTEGER {
            return Err(Refusal::Value(format!(
                "Exceeds the limit ({LONGEST_INTEGER} digits) for integer string conversion: \
                 value has {} digits; use sys.set_int_max_str_digits() to increase the limit",
                whole - first
            )));
        }
        Ok((text.parse().map_or(Json::Big(text), Json::Int), end))
    }

    fn hex(&self, start: usize) -> std::result::Result<u32, Refusal> {
        let mut code = 0;
        for position in start..start + 4 {
            let digit = self.at(position).and_then(|c| c.to_digit(16));
            code = code * 16
                + digit.ok_or_else(|| self.syntax("Invalid \\uXXXX escape", start - 1))?;
        }
        // The text cannot end here: the closing quote is missing.
        if start + 4 >= self.text.len() {
            return Err(self.syntax("Invalid \\uXXXX escape", start - 1));
        }
        Ok(code)
    }

    fn string(&mut self, start: usize) -> Read<String> {
        const ENDLESS: &str = "Unterminated string starting at";
        let mut out = String::new();
        let mut position = start;
        loop {
            let Some(character) = self.at(position) else {
                return Err(self.syntax(ENDLESS, start - 1));
            };
            position += 1;
            match character {
                '"' => return Ok((out, position)),
                '\\' => {}
                '\0'..='\x1f' => {
                    return Err(self.syntax("Invalid control character at", position - 1));
                }
                other => {
                    out.push(other);
                    continue;
                }
            }
            let Some(escape) = self.at(position) else {
                return Err(self.syntax(ENDLESS, start - 1));
            };
            position += 1;
            out.push(match escape {
                '"' | '\\' | '/' => escape,
                'b' => '\x08',
                'f' => '\x0c',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'u' => {
                    let code = self.hex(position)?;
                    position += 4;
                    let paired = (0xd800..0xdc00).contains(&code)
                        && position + 6 < self.text.len()
                        && self.literal(position, "\\u");
                    let low = if paired { self.hex(position + 2)? } else { 0 };
                    if (0xdc00..0xe000).contains(&low) {
                        position += 6;
                        char::from_u32(0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00))
                            .unwrap_or(char::REPLACEMENT_CHARACTER)
                    } else {
                        char::from_u32(code).unwrap_or_else(|| {
                            self.replaced = true;
                            char::REPLACEMENT_CHARACTER
                        })
                    }
                }
                _ => return Err(self.syntax("Invalid \\escape", position - 2)),
            });
        }
    }

    fn object(&mut self, start: usize) -> Read<Json> {
        let mut pairs: Vec<(String, Json)> = Vec::new();
        let mut places = std::collections::HashMap::new();
        let mut position = self.blank(start);
        if self.at(position) == Some('}') {
            return Ok((Json::Dict(pairs), position + 1));
        }
        loop {
            if self.at(position) != Some('"') {
                return Err(self.syntax(
                    "Expecting property name enclosed in double quotes",
                    position,
                ));
            }
            let (key, end) = self.string(position + 1)?;
            position = self.blank(end);
            if self.at(position) != Some(':') {
                return Err(self.syntax("Expecting ':' delimiter", position));
            }
            position = self.blank(position + 1);
            let (value, end) = self.value(position)?;
            // A repeated key keeps its first place and its last value.
            match places.get(&key) {
                Some(place) => {
                    let pair: &mut (String, Json) = &mut pairs[*place];
                    pair.1 = value;
                }
                None => {
                    places.insert(key.clone(), pairs.len());
                    pairs.push((key, value));
                }
            }
            position = self.blank(end);
            match self.at(position) {
                Some('}') => return Ok((Json::Dict(pairs), position + 1)),
                Some(',') => position = self.blank(position + 1),
                _ => return Err(self.syntax("Expecting ',' delimiter", position)),
            }
        }
    }

    fn array(&mut self, start: usize) -> Read<Json> {
        let mut items = Vec::new();
        let mut position = self.blank(start);
        if self.at(position) == Some(']') {
            return Ok((Json::List(items), position + 1));
        }
        loop {
            let (value, end) = self.value(position)?;
            items.push(value);
            position = self.blank(end);
            match self.at(position) {
                Some(']') => return Ok((Json::List(items), position + 1)),
                Some(',') => position = self.blank(position + 1),
                _ => return Err(self.syntax("Expecting ',' delimiter", position)),
            }
        }
    }
}

/// A document as `serde_json` holds it, or a refusal where that would change it.
pub fn document(loaded: &Loaded, label: &str) -> Result<Value> {
    let value = loaded.json.to_value().filter(|_| !loaded.replaced);
    value.ok_or_else(|| {
        GateError::Agentic(format!(
            "{label} holds a number or a character this version cannot represent"
        ))
    })
}
