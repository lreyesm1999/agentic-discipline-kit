//! `contracts.redact` detection and `contracts.safe_data`.
//!
//! The v2 patterns are Python `re` patterns with `(?i)`. Three details differ from the
//! Rust `regex` crate and are reproduced by hand: Python's `\s` also matches
//! U+001C..U+001F; under IGNORECASE Python's `i` also matches `İ` (U+0130) and `ı`
//! (U+0131); and `SECRET_RE` opens with a lookbehind, which `regex` does not support.

use crate::error::{ControlError, require};
use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

/// Python's `\s`.
const WS: &str = r"[\s\x1c-\x1f]";
/// Python's case-insensitive `i`.
const I: &str = "[iİı]";

fn keywords() -> String {
    format!("(?:password|ap{I}[_-]?key|secret|access[_-]?token)")
}

fn quoted() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        let pattern = format!(
            r#"(?i){keys}["']?{WS}*[=:]{WS}*(?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')"#,
            keys = keywords()
        );
        Regex::new(&pattern).expect("QUOTED_SECRET_RE port compiles")
    })
}

fn anchored_secret() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        let pattern = format!(
            r#"(?i)^(?:-----BEG{I}N [A-Z İı]*PR{I}VATE KEY-----|(?:sk-|ghp_|g{I}thub_pat_|AK{I}A)[A-Za-z0-9_İı-]{{16,}}|{keys}["']?{WS}*[=:]{WS}*["']?[^\s\x1c-\x1f,;"']+)"#,
            keys = keywords()
        );
        Regex::new(&pattern).expect("SECRET_RE port compiles")
    })
}

/// `(?i)[a-z0-9]` in Python: ASCII letters and digits plus the four non-ASCII letters
/// that case-fold onto ASCII ones.
fn lookbehind_blocks(previous: char) -> bool {
    previous.is_ascii_alphanumeric() || matches!(previous, 'İ' | 'ı' | 'ſ' | 'K')
}

/// True when `redact(text) != text`, i.e. either v2 pattern matches somewhere.
pub fn looks_secret(text: &str) -> bool {
    if quoted().is_match(text) {
        return true;
    }
    let mut previous: Option<char> = None;
    for (offset, character) in text.char_indices() {
        if !previous.is_some_and(lookbehind_blocks) && anchored_secret().is_match(&text[offset..]) {
            return true;
        }
        previous = Some(character);
    }
    false
}

/// `contracts.redact`: every match of either v2 pattern becomes `[REDACTED]`.
pub fn redact(text: &str) -> String {
    let text = quoted().replace_all(text, "[REDACTED]");
    let mut out = String::with_capacity(text.len());
    let mut previous: Option<char> = None;
    let mut offset = 0;
    while let Some(character) = text[offset..].chars().next() {
        let found = match previous {
            Some(previous) if lookbehind_blocks(previous) => None,
            _ => anchored_secret().find(&text[offset..]),
        };
        match found {
            Some(secret) => {
                out.push_str("[REDACTED]");
                previous = secret.as_str().chars().next_back();
                offset += secret.end();
            }
            None => {
                out.push(character);
                previous = Some(character);
                offset += character.len_utf8();
            }
        }
    }
    out
}

const SECRET_KEYS: [&str; 6] = [
    "password",
    "api_key",
    "apikey",
    "secret",
    "access_token",
    "private_key",
];

/// `contracts.safe_data`: no secret-named key and no credential-shaped text anywhere.
pub fn safe_data(value: &Value) -> Result<(), ControlError> {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                require(
                    !SECRET_KEYS.contains(&key.to_lowercase().as_str()),
                    "SECRET_REJECTED",
                    "Store secret references, not values",
                )?;
                safe_data(child)?;
            }
            Ok(())
        }
        Value::Array(items) => items.iter().try_for_each(safe_data),
        Value::String(text) => require(
            !looks_secret(text),
            "SECRET_REJECTED",
            "Possible credential in persistent input",
        ),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_each_match_and_nothing_else() {
        assert_eq!(redact("a password=x, b"), "a [REDACTED], b");
        assert_eq!(redact("mypassword=x é"), "mypassword=x é");
        assert_eq!(
            redact("ghp_abcdefghijklmnop1234\napi_key: 'abc def'"),
            "[REDACTED]\n[REDACTED]"
        );
    }

    #[test]
    fn detects_the_v2_shapes() {
        assert!(looks_secret("password=hunter2"));
        assert!(looks_secret("API-KEY: 'abc def'"));
        assert!(looks_secret("ghp_abcdefghijklmnop1234"));
        assert!(looks_secret("-----BEGIN RSA PRIVATE KEY-----"));
        assert!(looks_secret("x password\u{1c}=v"));
        assert!(looks_secret("apİ_key=v"));
        assert!(!looks_secret("mypassword=x"));
        assert!(!looks_secret("password"));
        assert!(!looks_secret("retention_days"));
    }
}
