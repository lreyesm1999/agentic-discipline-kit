//! Python-compatible JSON helpers.
//!
//! v2 compares and hashes JSON with Python semantics: `json.dumps(sort_keys=True,
//! separators=(",", ":"))` for digests, `==` on decoded values for bindings, `str.strip`
//! for blank text and `repr` inside some error messages. The port must reproduce those
//! semantics exactly, otherwise a digest written by v2 would not match one computed here.

use serde_json::{Map, Number, Value};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;

/// Hex SHA-256 of raw bytes (`hashlib.sha256(...).hexdigest()`).
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut text = String::with_capacity(64);
    for byte in digest {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

/// `contracts.encode`: sorted keys, compact separators, ASCII-only output.
pub fn encode(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value);
    out
}

/// `contracts.digest`: SHA-256 of [`encode`].
pub fn digest(value: &Value) -> String {
    sha256_hex(encode(value).as_bytes())
}

fn write_value(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => out.push_str(&number_text(number)),
        Value::String(text) => write_string(out, text),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            // Python sorts str keys by code point; UTF-8 byte order is the same order.
            keys.sort();
            out.push('{');
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_string(out, key);
                out.push(':');
                write_value(out, &map[key.as_str()]);
            }
            out.push('}');
        }
    }
}

pub(crate) fn number_text(number: &Number) -> String {
    if let Some(integer) = number.as_i64() {
        integer.to_string()
    } else if let Some(integer) = number.as_u64() {
        integer.to_string()
    } else {
        py_float_repr(number.as_f64().unwrap_or(f64::NAN))
    }
}

/// `json.dumps` with `ensure_ascii=True`: everything outside `' '..='~'` is escaped.
pub(crate) fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            ' '..='~' => out.push(character),
            other => {
                let mut units = [0u16; 2];
                for unit in other.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// `repr(float)`: shortest round-trip digits, scientific outside `1e-4 <= |x| < 1e16`.
pub fn py_float_repr(value: f64) -> String {
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.into();
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .into();
    }
    let shortest = format!("{value:e}");
    // Two texts of that length can be equally near: Python takes the even one, as does a
    // number written with a given precision.
    let places = shortest
        .chars()
        .take_while(|c| *c != 'e')
        .filter(char::is_ascii_digit)
        .count()
        - 1;
    let even = format!("{value:.places$e}");
    let scientific = if even.parse() == Ok(value) {
        even
    } else {
        shortest
    };
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let point = exponent + 1;
    let body = if !(-4 < point && point <= 16) {
        let head = &digits[..1];
        let tail = &digits[1..];
        let mantissa = if tail.is_empty() {
            head.to_string()
        } else {
            format!("{head}.{tail}")
        };
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{:02}", exponent.abs())
    } else if point <= 0 {
        format!("0.{}{}", "0".repeat(point.unsigned_abs() as usize), digits)
    } else {
        let point = point as usize;
        if point >= digits.len() {
            format!("{}{}.0", digits, "0".repeat(point - digits.len()))
        } else {
            format!("{}.{}", &digits[..point], &digits[point..])
        }
    };
    if negative { format!("-{body}") } else { body }
}

enum PyNumber {
    Int(i128),
    Float(f64),
}

fn py_number(value: &Value) -> Option<PyNumber> {
    match value {
        Value::Bool(flag) => Some(PyNumber::Int(i128::from(*flag))),
        Value::Number(number) => Some(if let Some(i) = number.as_i64() {
            PyNumber::Int(i128::from(i))
        } else if let Some(u) = number.as_u64() {
            PyNumber::Int(i128::from(u))
        } else {
            PyNumber::Float(number.as_f64().unwrap_or(f64::NAN))
        }),
        _ => None,
    }
}

fn int_float_eq(integer: i128, float: f64) -> bool {
    // Python compares int and float exactly, never through a rounded float.
    float.is_finite() && float.fract() == 0.0 && float.abs() < 1.7e38 && float as i128 == integer
}

/// Python `==` between two decoded JSON values (`True == 1 == 1.0`, dicts ignore order).
pub fn py_eq(left: &Value, right: &Value) -> bool {
    if let (Some(a), Some(b)) = (py_number(left), py_number(right)) {
        return match (a, b) {
            (PyNumber::Int(a), PyNumber::Int(b)) => a == b,
            (PyNumber::Float(a), PyNumber::Float(b)) => a == b,
            (PyNumber::Int(a), PyNumber::Float(b)) | (PyNumber::Float(b), PyNumber::Int(a)) => {
                int_float_eq(a, b)
            }
        };
    }
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::String(a), Value::String(b)) => a == b,
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| py_eq(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| py_eq(v, w)))
        }
        _ => false,
    }
}

/// Python truthiness of a decoded JSON value.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(_) => match py_number(value) {
            Some(PyNumber::Int(i)) => i != 0,
            Some(PyNumber::Float(f)) => f != 0.0,
            None => false,
        },
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// `str.isspace` for one character: Rust's `char::is_whitespace` plus the four
/// information separators U+001C..U+001F, which Python counts as whitespace.
pub fn py_isspace(character: char) -> bool {
    character.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&character)
}

/// `not text.strip()`.
pub fn py_blank(text: &str) -> bool {
    text.chars().all(py_isspace)
}

/// `text.strip()`.
pub fn py_strip(text: &str) -> &str {
    text.trim_matches(py_isspace)
}

/// Total order used by `max(..., key=...)` on numeric keys; NaN never wins.
pub fn py_number_cmp(left: &Value, right: &Value) -> Ordering {
    let as_float = |value: &Value| match py_number(value) {
        Some(PyNumber::Int(i)) => i as f64,
        Some(PyNumber::Float(f)) => f,
        None => f64::NAN,
    };
    as_float(left)
        .partial_cmp(&as_float(right))
        .unwrap_or(Ordering::Equal)
}

/// `repr()` of a decoded JSON value, as v2 error messages and `str()` of containers
/// render it. Non-ASCII printable text is kept verbatim; control characters use the
/// `\xhh` form. Other non-printable code points (format, private-use) are not escaped
/// here, where Python would escape them; v2 only renders such text in diagnostics.
pub fn py_repr(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(number) => number_text(number),
        Value::String(text) => py_str_repr(text),
        Value::Array(items) => {
            let inner: Vec<String> = items.iter().map(py_repr).collect();
            format!("[{}]", inner.join(", "))
        }
        Value::Object(map) => {
            let inner: Vec<String> = map
                .iter()
                .map(|(k, v)| format!("{}: {}", py_str_repr(k), py_repr(v)))
                .collect();
            format!("{{{}}}", inner.join(", "))
        }
    }
}

/// `str()` of a decoded JSON value: the text itself for strings, `repr` otherwise.
pub fn py_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => py_repr(other),
    }
}

fn py_str_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for character in text.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (0x7f..=0xa0).contains(&(c as u32)) => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Builds a JSON object from `(key, value)` pairs, keeping their order.
pub fn object<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(key.to_string(), value);
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BACKSLASH: char = 0x5c as char;

    #[test]
    fn encode_matches_python_dumps() {
        let value = json!({"b": [1, 2.5, true, null], "a": "é\u{1F600}\u{7f}\"\\\n"});
        let b = BACKSLASH;
        let expected = format!(
            "{{\"a\":\"{b}u00e9{b}ud83d{b}ude00{b}u007f{b}\"{b}{b}{b}n\",\"b\":[1,2.5,true,null]}}"
        );
        assert_eq!(encode(&value), expected);
    }

    #[test]
    fn float_repr_matches_python() {
        let cases = [
            (1e16, "1e+16"),
            (1e15, "1000000000000000.0"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1.5, "1.5"),
            (-2.0, "-2.0"),
            (123456789012345678.0, "1.2345678901234568e+17"),
            (5e-324, "5e-324"),
            (-0.0, "-0.0"),
            // Halfway between two texts.
            (1798221071.0 + 125.0 / 256.0, "1798221071.4882812"),
            (1798221071.0 + 123.0 / 256.0, "1798221071.4804688"),
            // The nearest text of that length is another number.
            (9007199254740992.0, "9007199254740992.0"),
            (2.0_f64.powi(-44), "5.684341886080802e-14"),
        ];
        for (value, text) in cases {
            assert_eq!(py_float_repr(value), text, "{value}");
        }
    }

    #[test]
    fn python_equality_and_truthiness() {
        assert!(py_eq(&json!(true), &json!(1)));
        assert!(py_eq(&json!(1), &json!(1.0)));
        assert!(!py_eq(&json!("1"), &json!(1)));
        assert!(py_eq(&json!({"a": 1, "b": 2}), &json!({"b": 2, "a": 1.0})));
        assert!(!truthy(&json!(0.0)) && !truthy(&json!([])) && truthy(&json!("x")));
        assert!(py_blank(" \u{1c}\t") && !py_blank("\u{200b}"));
        assert_eq!(
            py_repr(&json!({"k": ["it's", 2, null]})),
            r#"{'k': ["it's", 2, None]}"#
        );
    }

    #[test]
    fn floats_and_text_are_shown_as_python_shows_them() {
        for (value, shown) in [
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "nan"),
            (0.0001, "0.0001"),
            (0.000_012, "1.2e-05"),
            (1.0, "1.0"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (-12.5, "-12.5"),
        ] {
            assert_eq!(py_float_repr(value), shown);
        }
        let b = BACKSLASH;
        for (text, shown) in [
            ("\u{1}", format!("'{b}x01'")),
            ("\u{7f}", format!("'{b}x7f'")),
            ("\u{a0}", format!("'{b}xa0'")),
            ("a\u{a1}", "'a\u{a1}'".to_owned()),
        ] {
            assert_eq!(py_repr(&json!(text)), shown);
        }
    }

    #[test]
    fn whole_floats_equal_only_their_integer() {
        assert!(py_eq(&json!(1), &json!(1.0)) && py_eq(&json!(2.0), &json!(2)));
        for (left, right) in [
            (json!(1), json!(2.0)),
            (json!(1), json!(1.5)),
            (json!(0), json!(1e300)),
            (
                json!(9_007_199_254_740_993_i64),
                json!(9_007_199_254_740_992.0),
            ),
        ] {
            assert!(!py_eq(&left, &right), "{left} {right}");
        }
    }
}
