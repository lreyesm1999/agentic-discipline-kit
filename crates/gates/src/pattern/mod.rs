//! Python's `re` for text, as Python 3.12 reads and runs it.
//!
//! The integrity patterns and the metric patterns of a project are written for Python. The
//! `regex` crate gives other answers (`\w`, `\b`, case folding) and refuses part of the
//! syntax (look-around, references), so this is a small backtracking engine of its own.

mod compile;
mod parse;
mod run;

use compile::Program;

/// `re.IGNORECASE`.
pub const IGNORECASE: u8 = 1;
/// `re.MULTILINE`.
pub const MULTILINE: u8 = 2;
pub(crate) const DOTALL: u8 = 4;
pub(crate) const VERBOSE: u8 = 8;
pub(crate) const ASCII: u8 = 16;
pub(crate) const UNICODE: u8 = 32;

#[derive(Debug)]
pub struct Pattern(Program);

/// Where a pattern and its groups matched, in characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    groups: Vec<Option<(usize, usize)>>,
}

impl Match {
    pub fn start(&self) -> usize {
        self.span(0).map_or(0, |span| span.0)
    }

    pub fn end(&self) -> usize {
        self.span(0).map_or(0, |span| span.1)
    }

    /// How many groups the pattern has, without the whole match.
    pub fn groups(&self) -> usize {
        self.groups.len() - 1
    }

    pub fn span(&self, group: usize) -> Option<(usize, usize)> {
        self.groups.get(group).copied().flatten()
    }

    /// The text of a group, or `None` if it took no part in the match.
    pub fn group(&self, text: &[char], group: usize) -> Option<String> {
        self.span(group)
            .map(|(start, end)| text[start..end].iter().collect())
    }
}

/// How a match has to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Finish {
    Anywhere,
    /// Not where it began.
    Advanced,
    /// At the end of the text.
    Whole,
}

impl Pattern {
    /// `re.compile(pattern, flags)`; the error is `str(re.error)`.
    pub fn new(pattern: &str, flags: u8) -> Result<Pattern, String> {
        let parsed = parse::parse(pattern, flags)?;
        compile::compile(&parsed).map(Pattern)
    }

    /// `re.search`.
    pub fn search(&self, text: &[char]) -> Option<Match> {
        self.search_from(text, 0, Finish::Anywhere)
    }

    fn search_from(&self, text: &[char], from: usize, first: Finish) -> Option<Match> {
        (from..=text.len())
            .filter(|start| self.0.may_start(text.get(*start).copied()))
            .find_map(|start| {
                let finish = if start == from {
                    first
                } else {
                    Finish::Anywhere
                };
                run::run(&self.0, text, start, finish)
            })
    }

    pub fn is_match(&self, text: &[char]) -> bool {
        self.search(text).is_some()
    }

    /// `re.match`.
    pub fn match_start(&self, text: &[char]) -> Option<Match> {
        run::run(&self.0, text, 0, Finish::Anywhere)
    }

    /// `re.fullmatch`.
    pub fn full_match(&self, text: &[char]) -> Option<Match> {
        run::run(&self.0, text, 0, Finish::Whole)
    }

    /// `re.finditer`.
    pub fn find_all(&self, text: &[char]) -> Vec<Match> {
        let mut found: Vec<Match> = Vec::new();
        let (mut from, mut finish) = (0, Finish::Anywhere);
        while let Some(next) = self.search_from(text, from, finish) {
            from = next.end();
            // An empty match may be followed by one that begins at the same place.
            finish = if next.start() == next.end() {
                Finish::Advanced
            } else {
                Finish::Anywhere
            };
            found.push(next);
        }
        found
    }
}

pub fn characters(text: &str) -> Vec<char> {
    text.chars().collect()
}

/// A pattern written in this crate.
macro_rules! pattern {
    ($name:ident, $text:expr, $flags:expr) => {
        fn $name() -> &'static $crate::pattern::Pattern {
            static PATTERN: std::sync::OnceLock<$crate::pattern::Pattern> =
                std::sync::OnceLock::new();
            PATTERN.get_or_init(|| {
                $crate::pattern::Pattern::new($text, $flags).expect("a pattern written here")
            })
        }
    };
}
pub(crate) use pattern;
