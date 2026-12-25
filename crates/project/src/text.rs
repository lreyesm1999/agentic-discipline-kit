//! Python's `str`: where lines end, what is blank, how `repr` shows text, and what decoding
//! says about bytes that are not UTF-8.

use crate::error::{Result, value};
use adk_assurance::json::py_isspace;
use regex::Regex;
use std::sync::LazyLock;

/// `str.strip()`.
pub fn strip(text: &str) -> &str {
    text.trim_matches(py_isspace)
}

/// `str.rstrip()`.
pub fn rstrip(text: &str) -> &str {
    text.trim_end_matches(py_isspace)
}

/// `str.splitlines()`.
pub fn splitlines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut characters = text.char_indices().peekable();
    while let Some((at, character)) = characters.next() {
        let ends = matches!(
            character,
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}'
                ..='\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        );
        if !ends {
            continue;
        }
        lines.push(&text[start..at]);
        start = at + character.len_utf8();
        if character == '\r' && characters.next_if(|(_, next)| *next == '\n').is_some() {
            start += 1;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// `str.title()`: a letter after something that is not a letter is a capital.
pub fn title(text: &str) -> String {
    let mut inside = false;
    let mut out = String::new();
    for character in text.chars() {
        if inside {
            out.extend(character.to_lowercase());
        } else {
            out.extend(character.to_uppercase());
        }
        inside = character.is_lowercase() || character.is_uppercase();
    }
    out
}

/// What `str.isprintable` refuses.
static HIDDEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\p{C}\p{Z}]$").expect("a constant pattern"));

/// `repr(text)`.
pub fn str_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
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
            ' '..='~' => out.push(character),
            c if HIDDEN.is_match(c.encode_utf8(&mut [0; 4])) => {
                let code = c as u32;
                out.push_str(&match code {
                    0..=0xff => format!("\\x{code:02x}"),
                    0x100..=0xffff => format!("\\u{code:04x}"),
                    _ => format!("\\U{code:08x}"),
                });
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// `bytes.decode("utf-8")`, with the message of `UnicodeDecodeError`.
pub fn decode(bytes: &[u8]) -> Result<String> {
    let error = match std::str::from_utf8(bytes) {
        Ok(text) => return Ok(text.to_owned()),
        Err(error) => error,
    };
    let start = error.valid_up_to();
    let (end, reason) = match error.error_len() {
        None => (bytes.len(), "unexpected end of data"),
        Some(length) if matches!(bytes[start], 0xc2..=0xf4) => {
            (start + length, "invalid continuation byte")
        }
        Some(length) => (start + length, "invalid start byte"),
    };
    let place = if end - start == 1 {
        format!("byte 0x{:02x} in position {start}", bytes[start])
    } else {
        format!("bytes in position {start}-{}", end - 1)
    };
    value(format!("'utf-8' codec can't decode {place}: {reason}"))
}

/// Text mode: every line ending becomes `\n`.
pub fn universal_newlines(text: String) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    }
}

/// `shlex.split(command)[0]`, and nothing for a command without words. The whole command is
/// read, because an open quotation anywhere in it is an error.
pub fn first_word(command: &str) -> Result<Option<String>> {
    let mut words: Vec<String> = Vec::new();
    let mut word: Option<String> = None;
    let mut characters = command.chars();
    while let Some(character) = characters.next() {
        match character {
            ' ' | '\t' | '\r' | '\n' => words.extend(word.take()),
            '\\' => match characters.next() {
                Some(next) => word.get_or_insert_default().push(next),
                None => return value("No escaped character"),
            },
            '\'' | '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match characters.next() {
                        None => return value("No closing quotation"),
                        Some(end) if end == character => break,
                        Some('\\') if character == '"' => match characters.next() {
                            None => return value("No escaped character"),
                            Some(next) => {
                                if next != '\\' && next != '"' {
                                    word.push('\\');
                                }
                                word.push(next);
                            }
                        },
                        Some(next) => word.push(next),
                    }
                }
            }
            other => word.get_or_insert_default().push(other),
        }
    }
    words.extend(word);
    Ok(words.into_iter().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_lines() {
        assert_eq!(title("qa of the_coding x2y"), "Qa Of The_Coding X2Y");
        assert_eq!(splitlines("a\r\nb\rc\u{85}\n"), ["a", "b", "c", ""]);
        assert!(splitlines("").is_empty());
    }

    #[test]
    fn the_first_word_of_a_command() {
        let first = |command| first_word(command).unwrap().unwrap_or_default();
        assert_eq!(first("  'a b'c\\ d e"), "a bc d");
        assert_eq!(first(r#""a\"\x" b"#), "a\"\\x");
        assert_eq!(first_word(" \n").unwrap(), None);
        assert_eq!(first_word("'' x").unwrap(), Some(String::new()));
        assert!(first_word("ok 'open").is_err() && first_word("ok \\").is_err());
    }
}
