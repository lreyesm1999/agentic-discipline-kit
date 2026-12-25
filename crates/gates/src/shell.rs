//! `shlex`: splitting and joining command lines.

use crate::error::{GateError, Result};

/// `shlex.split`. Python splits a gate's command by the rules of POSIX everywhere, and a
/// verifier's by those of the system: without them, quotes stay and a backslash is one.
pub fn split(line: &str, posix: bool) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut characters = line.chars();
    let refused = |reason: &str| Err(GateError::Other(reason.to_owned()));
    'word: loop {
        let mut word = String::new();
        let mut quoted = false;
        let mut inside = false;
        loop {
            let Some(character) = characters.next() else {
                if quoted && posix || !word.is_empty() {
                    words.push(word);
                }
                return Ok(words);
            };
            match character {
                ' ' | '\t' | '\r' | '\n' => {
                    if quoted && posix || !word.is_empty() {
                        words.push(word);
                        continue 'word;
                    }
                    inside = false;
                }
                '\\' if posix => {
                    match characters.next() {
                        Some(escaped) => word.push(escaped),
                        None => return refused("No escaped character"),
                    }
                    inside = true;
                }
                '"' | '\'' if posix => {
                    quoted = true;
                    inside = true;
                    loop {
                        match characters.next() {
                            None => return refused("No closing quotation"),
                            Some(end) if end == character => break,
                            Some('\\') if character == '"' => match characters.next() {
                                None => return refused("No escaped character"),
                                Some(escaped @ ('"' | '\\')) => word.push(escaped),
                                Some(other) => word.extend(['\\', other]),
                            },
                            Some(other) => word.push(other),
                        }
                    }
                }
                // A quote only opens at the start of a word, and its end ends the word.
                '"' | '\'' if !inside => {
                    word.push(character);
                    loop {
                        match characters.next() {
                            None => return refused("No closing quotation"),
                            Some(other) => word.push(other),
                        }
                        if word.ends_with(character) {
                            words.push(word);
                            continue 'word;
                        }
                    }
                }
                other => {
                    word.push(other);
                    inside = true;
                }
            }
        }
    }
}

/// `shlex.join`.
pub fn join(words: &[String]) -> String {
    let words: Vec<String> = words.iter().map(|word| quote(word)).collect();
    words.join(" ")
}

fn quote(word: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if !word.is_empty() && word.chars().all(safe) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\"'\"'"))
    }
}
