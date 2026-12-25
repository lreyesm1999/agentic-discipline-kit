//! Python's `str` methods and text decoding, where Rust's differ.

use crate::error::{GateError, Result};
use crate::unicode;
use adk_assurance::json::py_isspace;

/// `str.splitlines()`.
pub fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut characters = text.char_indices().peekable();
    while let Some((offset, character)) = characters.next() {
        if !matches!(
            character,
            '\n' | '\r' | '\x0b' | '\x0c' | '\x1c'..='\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}'
        ) {
            continue;
        }
        lines.push(&text[start..offset]);
        start = offset + character.len_utf8();
        if character == '\r' && characters.next_if(|(_, next)| *next == '\n').is_some() {
            start += 1;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// `str.strip()`.
pub fn strip(text: &str) -> &str {
    text.trim_matches(py_isspace)
}

/// `str.split()`.
pub fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(py_isspace).filter(|word| !word.is_empty())
}

/// `text[1:]`.
pub fn after_first(text: &str) -> &str {
    let mut characters = text.chars();
    characters.next();
    characters.as_str()
}

/// `text[:count]`.
pub fn head(text: &str, count: usize) -> &str {
    match text.char_indices().nth(count) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

/// `text[-count:]`.
pub fn tail(text: &str, count: usize) -> &str {
    match text.char_indices().rev().take(count).last() {
        Some((start, _)) => &text[start..],
        None => "",
    }
}

/// Line ends as Python's text mode reads them.
pub fn translate(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Line ends as Python's text mode writes them on this system.
pub fn written(text: &str) -> String {
    if cfg!(windows) {
        text.replace('\n', "\r\n")
    } else {
        text.to_owned()
    }
}

/// Strict UTF-8, refused in the words of `UnicodeDecodeError`.
pub fn decode(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes).map_err(|error| {
        let start = error.valid_up_to();
        let first = bytes[start];
        let (length, reason) = match error.error_len() {
            None => (bytes.len() - start, "unexpected end of data"),
            Some(_) if !matches!(first, 0xc2..=0xf4) => (1, "invalid start byte"),
            Some(length) => (length, "invalid continuation byte"),
        };
        let place = if length == 1 {
            format!("byte 0x{first:02x} in position {start}")
        } else {
            format!("bytes in position {start}-{}", start + length - 1)
        };
        GateError::Other(format!("'utf-8' codec can't decode {place}: {reason}"))
    })
}

/// `repr(str)`.
pub fn repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut shown = String::from(quote);
    for character in text.chars() {
        match character {
            '\\' => shown.push_str("\\\\"),
            '\n' => shown.push_str("\\n"),
            '\r' => shown.push_str("\\r"),
            '\t' => shown.push_str("\\t"),
            c if c == quote => {
                shown.push('\\');
                shown.push(c);
            }
            c if unicode::is_printable(c) => shown.push(c),
            c => shown.push_str(&match c as u32 {
                code @ 0..=0xff => format!("\\x{code:02x}"),
                code @ 0x100..=0xffff => format!("\\u{code:04x}"),
                code => format!("\\U{code:08x}"),
            }),
        }
    }
    shown.push(quote);
    shown
}

/// The ASCII digits of a number, without the underscores Python allows between digits.
fn plain_number(text: &str) -> Option<String> {
    let mut plain = String::new();
    let mut previous = ' ';
    // Of the ASCII separators that `strip` takes away, a number may not have the last four.
    let space = |c: char| py_isspace(c) && !('\x1c'..='\x1f').contains(&c);
    let mut characters = text.trim_matches(space).chars().peekable();
    while let Some(character) = characters.next() {
        let digit = unicode::digit_value(character).and_then(|v| char::from_digit(v, 10));
        match digit {
            Some(digit) => {
                plain.push(digit);
                previous = digit;
            }
            None if character == '_' => {
                let next = characters.peek().copied()?;
                if !previous.is_ascii_digit() || unicode::digit_value(next).is_none() {
                    return None;
                }
                previous = character;
            }
            None => {
                plain.push(character);
                previous = character;
            }
        }
    }
    Some(plain)
}

/// `float(str)`; `None` where Python raises `ValueError`.
pub fn float(text: &str) -> Option<f64> {
    plain_number(text)?.parse().ok()
}

/// `int(str)`, for a position in a list; `None` where Python raises `ValueError`.
/// A number too large for the type is out of any list, as it is in Python.
pub fn index(text: &str) -> Option<i64> {
    let plain = plain_number(text)?;
    let digits = plain.strip_prefix(['+', '-']).unwrap_or(&plain);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(plain.parse().unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_of_text_are_counted_in_characters() {
        assert_eq!((head("éab", 2), head("é", 5)), ("éa", "é"));
        assert_eq!(
            (tail("aéb", 2), tail("é", 5), tail("é", 0)),
            ("éb", "é", "")
        );
        assert_eq!((after_first("éa"), after_first("")), ("a", ""));
    }
}
