//! `Path.glob` of Python 3.12, for the detectors of a profile.

use crate::error::{Result, value};
use crate::files::children;
use crate::text::str_repr;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

enum Token {
    /// Any run of characters.
    Run,
    Any,
    Literal(char),
    /// Ranges, and whether the character must be outside all of them.
    Set(bool, Vec<(char, char)>),
}

/// `fnmatch.translate`.
fn tokens(pattern: &str) -> Vec<Token> {
    let text: Vec<char> = pattern.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(&character) = text.get(at) {
        at += 1;
        match character {
            '*' => tokens.push(Token::Run),
            '?' => tokens.push(Token::Any),
            '[' => {
                let from = at + usize::from(text.get(at) == Some(&'!'));
                // A bracket that comes first is an ordinary member.
                let first = from + usize::from(text.get(from) == Some(&']'));
                match text.iter().skip(first).position(|c| *c == ']') {
                    Some(length) => {
                        let end = first + length;
                        tokens.push(set(&text[at..end]));
                        at = end + 1;
                    }
                    None => tokens.push(Token::Literal('[')),
                }
            }
            other => tokens.push(Token::Literal(other)),
        }
    }
    tokens
}

fn set(inside: &[char]) -> Token {
    let negated = inside.first() == Some(&'!');
    let members = &inside[usize::from(negated)..];
    let mut ranges = Vec::new();
    let mut at = 0;
    while at < members.len() {
        let low = members[at];
        if members.get(at + 1) == Some(&'-') && at + 2 < members.len() {
            // An empty range matches nothing, which is also what (low, high) says then.
            ranges.push((low, members[at + 2]));
            at += 3;
        } else {
            ranges.push((low, low));
            at += 1;
        }
    }
    Token::Set(negated, ranges)
}

fn matches(tokens: &[Token], name: &[char]) -> bool {
    let Some(token) = tokens.first() else {
        return name.is_empty();
    };
    if let Token::Run = token {
        return (0..=name.len()).any(|skip| matches(&tokens[1..], &name[skip..]));
    }
    let Some(&character) = name.first() else {
        return false;
    };
    let fits = match token {
        Token::Run | Token::Any => true,
        Token::Literal(expected) => *expected == character,
        Token::Set(negated, ranges) => {
            ranges
                .iter()
                .any(|(low, high)| (*low..=*high).contains(&character))
                != *negated
        }
    };
    fits && matches(&tokens[1..], &name[1..])
}

fn fold(text: &str) -> String {
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.to_owned()
    }
}

/// The names of the files that `directory.glob(pattern)` finds.
pub fn files(directory: &Path, pattern: &str) -> Result<BTreeSet<String>> {
    if Path::new(pattern).has_root() {
        return value("Non-relative patterns are unsupported");
    }
    let separators: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    let parts: Vec<&str> = pattern
        .split(separators)
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if parts
        .iter()
        .any(|part| part.contains("**") && *part != "**")
    {
        return value("Invalid pattern: '**' can only be an entire path component");
    }
    if parts.is_empty() {
        return value(format!("Unacceptable pattern: {}", str_repr(pattern)));
    }
    let mut found = vec![directory.to_path_buf()];
    for (index, part) in parts.iter().enumerate() {
        let last = index + 1 == parts.len() && !pattern.ends_with(separators);
        let mut next = Vec::new();
        for folder in &found {
            match *part {
                ".." => next.push(folder.join("..")),
                "**" => below(folder, &mut next),
                _ => {
                    let tokens = tokens(&fold(part));
                    for child in children(folder) {
                        let name: Vec<char> = fold(&child.to_string_lossy()).chars().collect();
                        let path = folder.join(&child);
                        if matches(&tokens, &name) && (last || path.is_dir()) {
                            next.push(path);
                        }
                    }
                }
            }
        }
        found = next;
    }
    let files = found.iter().filter(|path| path.is_file());
    Ok(files.map(|path| crate::files::name(path)).collect())
}

/// A folder and every folder below it, without following links.
fn below(folder: &Path, found: &mut Vec<PathBuf>) {
    found.push(folder.to_path_buf());
    for child in children(folder) {
        let path = folder.join(child);
        if path.is_dir() && !adk_assurance_plane::measure::is_link(&path) {
            below(&path, found);
        }
    }
}

/// `fnmatch.fnmatchcase(name, pattern)`.
pub fn fits(name: &str, pattern: &str) -> bool {
    matches(&tokens(pattern), &name.chars().collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_against_patterns() {
        for (pattern, name) in [
            ("*.sln", ".sln"),
            ("requirements*.txt", "requirements-dev.txt"),
            ("[!a-c]?", "dx"),
            ("[]x]", "]"),
            ("[a-]", "-"),
            ("[", "["),
            ("a[b", "a[b"),
        ] {
            assert!(fits(name, pattern), "{pattern} {name}");
        }
        for (pattern, name) in [
            ("*.sln", "a.slnx"),
            ("[!a-c]", "b"),
            ("[z-a]", "b"),
            ("?", ""),
        ] {
            assert!(!fits(name, pattern), "{pattern} {name}");
        }
    }
}
