//! The character classes of Python 3.12, which knows Unicode 15.0.

use regex_syntax::hir::{Class, HirKind};
use std::sync::OnceLock;

type Ranges = Vec<(char, char)>;

fn ranges(class: &str) -> Ranges {
    let parsed = regex_syntax::parse(class).expect("a class written here");
    match parsed.kind() {
        HirKind::Class(Class::Unicode(class)) => {
            class.iter().map(|r| (r.start(), r.end())).collect()
        }
        _ => unreachable!("a class of several characters"),
    }
}

fn position(ranges: &[(char, char)], character: char) -> Option<usize> {
    let index = ranges.partition_point(|(_, end)| *end < character);
    ranges
        .get(index)
        .filter(|(start, _)| *start <= character)
        .map(|_| index)
}

macro_rules! class {
    ($name:ident, $class:expr) => {
        fn $name() -> &'static [(char, char)] {
            static RANGES: OnceLock<Ranges> = OnceLock::new();
            RANGES.get_or_init(|| ranges($class))
        }
    };
}

class!(words, r"[[\p{L}\p{N}_]&&\p{Age:15.0}]");
class!(digits, r"[\p{Nd}&&\p{Age:15.0}]");
class!(printable, r"[\P{C}&&\P{Z}&&\p{Age:15.0}]");
class!(known, r"\p{Age:15.0}");
class!(name_start, r"[[\p{XID_Start}_]&&\p{Age:15.0}]");
class!(
    name_rest,
    r"[[\p{XID_Continue}--[\u{200c}\u{200d}\u{30fb}\u{ff65}]]&&\p{Age:15.0}]"
);

/// `\w`: `str.isalnum` or an underscore. Unlike the class of the `regex` crate it has no
/// combining marks and no other joining punctuation.
pub fn is_word(character: char) -> bool {
    if character.is_ascii() {
        return character.is_ascii_alphanumeric() || character == '_';
    }
    position(words(), character).is_some()
}

/// `\d`: `str.isdecimal`.
pub fn is_digit(character: char) -> bool {
    if character.is_ascii() {
        return character.is_ascii_digit();
    }
    position(digits(), character).is_some()
}

/// The value of a decimal digit of any script. Unicode keeps each ten together, from zero.
pub fn digit_value(character: char) -> Option<u32> {
    if character.is_ascii() {
        return character.to_digit(10);
    }
    let index = position(digits(), character)?;
    Some((character as u32 - digits()[index].0 as u32) % 10)
}

/// `str.isprintable`.
pub fn is_printable(character: char) -> bool {
    character == ' ' || position(printable(), character).is_some()
}

/// `str.isidentifier`.
pub fn is_identifier(text: &str) -> bool {
    let mut characters = text.chars();
    characters
        .next()
        .is_some_and(|c| position(name_start(), c).is_some())
        && characters.all(|c| position(name_rest(), c).is_some())
}

/// `_PyUnicode_ToLowercase`: one character to one character.
pub fn lower(character: char) -> char {
    if character.is_ascii() {
        return character.to_ascii_lowercase();
    }
    if position(known(), character).is_none() {
        return character;
    }
    character.to_lowercase().next().unwrap_or(character)
}

/// `re._casefix`: lowercase characters that share an uppercase one.
const SAME_UPPERCASE: [&[u32]; 24] = [
    &[0x69, 0x131],
    &[0x73, 0x17f],
    &[0xb5, 0x3bc],
    &[0x345, 0x3b9, 0x1fbe],
    &[0x390, 0x1fd3],
    &[0x3b0, 0x1fe3],
    &[0x3b2, 0x3d0],
    &[0x3b5, 0x3f5],
    &[0x3b8, 0x3d1],
    &[0x3ba, 0x3f0],
    &[0x3c0, 0x3d6],
    &[0x3c1, 0x3f1],
    &[0x3c2, 0x3c3],
    &[0x3c6, 0x3d5],
    &[0x432, 0x1c80],
    &[0x434, 0x1c81],
    &[0x43e, 0x1c82],
    &[0x441, 0x1c83],
    &[0x442, 0x1c84, 0x1c85],
    &[0x44a, 0x1c86],
    &[0x463, 0x1c87],
    &[0x1c88, 0xa64b],
    &[0x1e61, 0x1e9b],
    &[0xfb05, 0xfb06],
];

/// A lowercase character and the others `re.IGNORECASE` takes for it.
pub fn case_variants(lowered: u32) -> &'static [u32] {
    SAME_UPPERCASE
        .iter()
        .find(|group| group.contains(&lowered))
        .copied()
        .unwrap_or(&[])
}
