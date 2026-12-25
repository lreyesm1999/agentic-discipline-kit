//! `re._parser`: the same syntax and the same refusals.

use super::{ASCII, DOTALL, IGNORECASE, MULTILINE, UNICODE, VERBOSE};
use crate::text::repr;
use crate::unicode::is_identifier;
use std::collections::HashMap;

pub const UNLIMITED: u32 = u32::MAX;
const WIDEST: u128 = 1 << 64;
const MOST_GROUPS: usize = 1 << 30;
/// Python stops at a depth that depends on the stack left.
const DEEPEST: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Digit,
    Space,
    Word,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Range(u32, u32),
    Class(Class, bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// `^` and `$`, which the flags decide.
    Start,
    End,
    TextStart,
    TextEnd,
    Boundary,
    NotBoundary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Greed {
    Greedy,
    Lazy,
    Possessive,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Set {
        negated: bool,
        items: Vec<Item>,
    },
    Any,
    At(At),
    Branch(Vec<Vec<Node>>),
    Group {
        index: Option<usize>,
        add: u8,
        remove: u8,
        body: Vec<Node>,
    },
    Repeat {
        greed: Greed,
        min: u32,
        max: u32,
        body: Vec<Node>,
    },
    Atomic(Vec<Node>),
    Look {
        behind: bool,
        negated: bool,
        body: Vec<Node>,
    },
    Reference(usize),
    Conditional {
        group: usize,
        yes: Vec<Node>,
        no: Option<Vec<Node>>,
    },
}

#[derive(Debug)]
pub struct Parsed {
    pub nodes: Vec<Node>,
    pub flags: u8,
    /// One more than the number of the last group.
    pub groups: usize,
    pub widths: Vec<Option<(u128, u128)>>,
}

type Parse<T> = Result<T, String>;

/// `SubPattern.getwidth`.
pub fn width(nodes: &[Node], widths: &[Option<(u128, u128)>]) -> (u128, u128) {
    let (mut low, mut high) = (0u128, 0u128);
    for node in nodes {
        let (l, h) = match node {
            Node::Set { .. } | Node::Any => (1, 1),
            Node::At(_) | Node::Look { .. } => (0, 0),
            Node::Branch(branches) => branches
                .iter()
                .map(|b| width(b, widths))
                .fold((WIDEST, 0), |a, b| (a.0.min(b.0), a.1.max(b.1))),
            Node::Group { body, .. } | Node::Atomic(body) => width(body, widths),
            Node::Repeat { min, max, body, .. } => {
                let (l, h) = width(body, widths);
                let most = if *max == UNLIMITED && h > 0 {
                    WIDEST
                } else {
                    h * u128::from(*max)
                };
                (l * u128::from(*min), most)
            }
            Node::Reference(group) => widths.get(*group).copied().flatten().unwrap_or((0, 0)),
            Node::Conditional { yes, no, .. } => {
                let (l, h) = width(yes, widths);
                match no {
                    Some(no) => {
                        let other = width(no, widths);
                        (l.min(other.0), h.max(other.1))
                    }
                    None => (0, h),
                }
            }
        };
        low = (low + l).min(WIDEST);
        high = (high + h).min(WIDEST);
    }
    (low, high)
}

/// One character, or a backslash and the character after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Token(char, Option<char>);

impl Token {
    fn len(self) -> usize {
        1 + usize::from(self.1.is_some())
    }

    fn is(self, character: char) -> bool {
        self == Token(character, None)
    }

    fn single(self) -> Option<char> {
        self.1.is_none().then_some(self.0)
    }

    fn text(self) -> String {
        [Some(self.0), self.1].into_iter().flatten().collect()
    }
}

struct Parser {
    text: Vec<char>,
    index: usize,
    next: Option<Token>,
    flags: u8,
    widths: Vec<Option<(u128, u128)>>,
    names: HashMap<String, usize>,
    behind: Option<usize>,
    /// Groups a condition named before they existed, in order.
    awaited: Vec<(usize, usize)>,
}

pub fn parse(pattern: &str, flags: u8) -> Parse<Parsed> {
    let mut parser = Parser {
        text: pattern.chars().collect(),
        index: 0,
        next: None,
        flags,
        widths: vec![None],
        names: HashMap::new(),
        behind: None,
        awaited: Vec::new(),
    };
    parser.advance()?;
    let nodes = parser.alternatives(flags & VERBOSE != 0, 0)?;
    if parser.flags & ASCII != 0 && parser.flags & UNICODE != 0 {
        return Err("ASCII and UNICODE flags are incompatible".to_owned());
    }
    if parser.next.is_some() {
        return Err(parser.error("unbalanced parenthesis", 0));
    }
    let groups = parser.widths.len();
    if let Some((group, place)) = parser.awaited.iter().find(|(g, _)| *g >= groups) {
        return Err(parser.error_at(&format!("invalid group reference {group}"), *place));
    }
    Ok(Parsed {
        nodes,
        flags: parser.flags,
        groups,
        widths: parser.widths,
    })
}

fn flag(character: char) -> Option<u8> {
    Some(match character {
        'i' => IGNORECASE,
        'm' => MULTILINE,
        's' => DOTALL,
        'x' => VERBOSE,
        'a' => ASCII,
        'u' => UNICODE,
        // Refused where it is read: it is for bytes only.
        'L' => 0,
        _ => return None,
    })
}

const KINDS: u8 = ASCII | UNICODE;

fn literal(code: u32) -> Node {
    Node::Set {
        negated: false,
        items: vec![Item::Range(code, code)],
    }
}

fn class(character: char) -> Option<Item> {
    let class = match character.to_ascii_lowercase() {
        'd' => Class::Digit,
        's' => Class::Space,
        'w' => Class::Word,
        _ => return None,
    };
    Some(Item::Class(class, character.is_ascii_uppercase()))
}

fn control(character: char) -> Option<u32> {
    Some(match character {
        'a' => 7,
        'b' => 8,
        'f' => 12,
        'n' => 10,
        'r' => 13,
        't' => 9,
        'v' => 11,
        '\\' => 0x5c,
        _ => return None,
    })
}

impl Parser {
    fn error_at(&self, message: &str, position: usize) -> String {
        let mut text = format!("{message} at position {position}");
        if self.text.contains(&'\n') {
            let before = &self.text[..position.min(self.text.len())];
            let line = before.iter().filter(|c| **c == '\n').count() + 1;
            let newline = before.iter().rposition(|c| *c == '\n');
            let column = position + 1 - newline.map_or(0, |n| n + 1);
            text.push_str(&format!(" (line {line}, column {column})"));
        }
        text
    }

    fn tell(&self) -> usize {
        self.index - self.next.map_or(0, Token::len)
    }

    fn error(&self, message: &str, offset: usize) -> String {
        self.error_at(message, self.tell().saturating_sub(offset))
    }

    fn advance(&mut self) -> Parse<()> {
        self.next = match self.text.get(self.index).copied() {
            None => None,
            Some('\\') => match self.text.get(self.index + 1).copied() {
                None => {
                    let last = self.text.len() - 1;
                    return Err(self.error_at("bad escape (end of pattern)", last));
                }
                escaped => {
                    self.index += 2;
                    Some(Token('\\', escaped))
                }
            },
            Some(character) => {
                self.index += 1;
                Some(Token(character, None))
            }
        };
        Ok(())
    }

    fn take(&mut self) -> Parse<Option<Token>> {
        let taken = self.next;
        self.advance()?;
        Ok(taken)
    }

    fn accept(&mut self, character: char) -> Parse<bool> {
        let accepted = self.next_is(character);
        if accepted {
            self.advance()?;
        }
        Ok(accepted)
    }

    fn next_is(&self, character: char) -> bool {
        self.next.is_some_and(|t| t.is(character))
    }

    fn take_while(&mut self, most: usize, allowed: fn(char) -> bool) -> Parse<String> {
        let mut taken = String::new();
        while taken.len() < most {
            match self.next.and_then(Token::single).filter(|c| allowed(*c)) {
                Some(character) => taken.push(character),
                None => break,
            }
            self.advance()?;
        }
        Ok(taken)
    }

    fn until(&mut self, terminator: char, name: &str) -> Parse<String> {
        let mut taken = String::new();
        loop {
            let token = self.take()?;
            let missing = format!("missing {name}");
            match token {
                None if taken.is_empty() => return Err(self.error(&missing, 0)),
                None => {
                    let message = format!("missing {terminator}, unterminated name");
                    return Err(self.error(&message, taken.chars().count()));
                }
                Some(token) if token.is(terminator) => {
                    if taken.is_empty() {
                        return Err(self.error(&missing, 1));
                    }
                    return Ok(taken);
                }
                Some(token) => taken.push_str(&token.text()),
            }
        }
    }

    fn check_name(&self, name: &str) -> Parse<()> {
        if is_identifier(name) {
            return Ok(());
        }
        let message = format!("bad character in group name {}", repr(name));
        Err(self.error(&message, name.chars().count() + 1))
    }

    fn check_behind(&self, group: usize) -> Parse<()> {
        let Some(first) = self.behind else {
            return Ok(());
        };
        if !self.closed(group) {
            return Err(self.error("cannot refer to an open group", 0));
        }
        if group >= first {
            let message = "cannot refer to group defined in the same lookbehind subpattern";
            return Err(self.error(message, 0));
        }
        Ok(())
    }

    fn closed(&self, group: usize) -> bool {
        self.widths.get(group).is_some_and(Option::is_some)
    }

    /// The code of `\x`, `\u`, `\U` and `\N`, which read the same everywhere.
    fn coded(&mut self, kind: char) -> Parse<Option<u32>> {
        let digits = match kind {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            'N' => {
                if !self.accept('{')? {
                    return Err(self.error("missing {", 0));
                }
                let name = self.until('}', "character name")?;
                let message = format!("character names are not supported: {}", repr(&name));
                return Err(self.error(&message, name.chars().count() + 4));
            }
            _ => return Ok(None),
        };
        let code = self.take_while(digits, |c| c.is_ascii_hexdigit())?;
        let escape = format!("\\{kind}{code}");
        if code.len() != digits {
            return Err(self.error(&format!("incomplete escape {escape}"), escape.len()));
        }
        match u32::from_str_radix(&code, 16) {
            Ok(code) if code <= 0x10ffff => Ok(Some(code)),
            _ => Err(self.error(&format!("bad escape {escape}"), escape.len())),
        }
    }

    fn octal(&self, digits: &str) -> Parse<u32> {
        let code = u32::from_str_radix(digits, 8).unwrap_or(u32::MAX);
        if code > 0o377 {
            let message = format!("octal escape value \\{digits} outside of range 0-0o377");
            return Err(self.error(&message, digits.len() + 1));
        }
        Ok(code)
    }

    fn plain_escape(&self, character: char) -> Parse<u32> {
        if character.is_ascii_alphanumeric() {
            return Err(self.error(&format!("bad escape \\{character}"), 2));
        }
        Ok(character as u32)
    }

    fn class_escape(&mut self, character: char) -> Parse<Item> {
        if let Some(code) = control(character) {
            return Ok(Item::Range(code, code));
        }
        if let Some(class) = class(character) {
            return Ok(class);
        }
        let code = if let Some(code) = self.coded(character)? {
            code
        } else if ('0'..='7').contains(&character) {
            let more = self.take_while(2, |c| ('0'..='7').contains(&c))?;
            self.octal(&format!("{character}{more}"))?
        } else {
            self.plain_escape(character)?
        };
        Ok(Item::Range(code, code))
    }

    fn escape(&mut self, character: char) -> Parse<Node> {
        if let Some(class) = class(character) {
            return Ok(Node::Set {
                negated: false,
                items: vec![class],
            });
        }
        match character {
            'A' => return Ok(Node::At(At::TextStart)),
            'Z' => return Ok(Node::At(At::TextEnd)),
            'b' => return Ok(Node::At(At::Boundary)),
            'B' => return Ok(Node::At(At::NotBoundary)),
            _ => {}
        }
        if let Some(code) = control(character) {
            return Ok(literal(code));
        }
        if let Some(code) = self.coded(character)? {
            return Ok(literal(code));
        }
        let is_octal = |c: char| ('0'..='7').contains(&c);
        if character == '0' {
            let more = self.take_while(2, is_octal)?;
            return Ok(literal(self.octal(&format!("0{more}"))?));
        }
        if !character.is_ascii_digit() {
            return Ok(literal(self.plain_escape(character)?));
        }
        let mut digits = String::from(character);
        digits.push_str(&self.take_while(1, |c| c.is_ascii_digit())?);
        let third = self.next.and_then(Token::single).is_some_and(is_octal);
        if digits.len() == 2 && digits.chars().all(is_octal) && third {
            digits.push_str(&self.take_while(1, is_octal)?);
            return Ok(literal(self.octal(&digits)?));
        }
        let group: usize = digits.parse().unwrap_or(usize::MAX);
        if group >= self.widths.len() {
            let message = format!("invalid group reference {group}");
            return Err(self.error(&message, digits.len()));
        }
        if !self.closed(group) {
            return Err(self.error("cannot refer to an open group", digits.len() + 1));
        }
        self.check_behind(group)?;
        Ok(Node::Reference(group))
    }

    /// `_parse_sub`.
    fn alternatives(&mut self, mut verbose: bool, nested: usize) -> Parse<Vec<Node>> {
        if nested > DEEPEST {
            return Err(self.error("pattern is nested too deeply", 0));
        }
        let mut branches = Vec::new();
        loop {
            let first = nested == 0 && branches.is_empty();
            branches.push(self.sequence(verbose, nested + 1, first)?);
            if !self.accept('|')? {
                break;
            }
            if nested == 0 {
                verbose = self.flags & VERBOSE != 0;
            }
        }
        Ok(if branches.len() == 1 {
            branches.remove(0)
        } else {
            vec![Node::Branch(branches)]
        })
    }

    /// `_parse`.
    fn sequence(&mut self, mut verbose: bool, nested: usize, first: bool) -> Parse<Vec<Node>> {
        let mut nodes: Vec<Node> = Vec::new();
        while let Some(token) = self.next {
            if token.is('|') || token.is(')') {
                break;
            }
            self.advance()?;
            if verbose {
                if matches!(
                    token.single(),
                    Some(' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c')
                ) {
                    continue;
                }
                if token.is('#') {
                    while !matches!(self.take()?, None | Some(Token('\n', None))) {}
                    continue;
                }
            }
            match token {
                Token(_, Some(escaped)) => {
                    let node = self.escape(escaped)?;
                    nodes.push(node);
                }
                Token('[', _) => {
                    let set = self.set()?;
                    nodes.push(set);
                }
                Token(repeat @ ('?' | '*' | '+' | '{'), _) => self.repeat(repeat, &mut nodes)?,
                Token('.', _) => nodes.push(Node::Any),
                Token('^', _) => nodes.push(Node::At(At::Start)),
                Token('$', _) => nodes.push(Node::At(At::End)),
                Token('(', _) => {
                    let leading = first && nodes.is_empty();
                    if let Some(node) = self.group(verbose, nested, leading)? {
                        nodes.push(node);
                    } else if leading {
                        // Only the global flags change this, and a comment changes no flag.
                        verbose = verbose || self.flags & VERBOSE != 0;
                    }
                }
                Token(character, None) => nodes.push(literal(character as u32)),
            }
        }
        Ok(nodes)
    }

    fn set(&mut self) -> Parse<Node> {
        let here = self.tell() - 1;
        let unterminated =
            |parser: &Parser| parser.error("unterminated character set", parser.tell() - here);
        let negated = self.accept('^')?;
        let mut items: Vec<Item> = Vec::new();
        loop {
            let Some(this) = self.take()? else {
                return Err(unterminated(self));
            };
            if this.is(']') && !items.is_empty() {
                break;
            }
            let low = self.set_item(this)?;
            if !self.accept('-')? {
                items.push(low);
                continue;
            }
            let Some(that) = self.take()? else {
                return Err(unterminated(self));
            };
            if that.is(']') {
                items.extend([low, Item::Range('-' as u32, '-' as u32)]);
                break;
            }
            match (low, self.set_item(that)?) {
                (Item::Range(low, _), Item::Range(high, _)) if low <= high => {
                    items.push(Item::Range(low, high));
                }
                _ => {
                    let range = format!("{}-{}", this.text(), that.text());
                    let message = format!("bad character range {range}");
                    return Err(self.error(&message, this.len() + 1 + that.len()));
                }
            }
        }
        Ok(Node::Set { negated, items })
    }

    fn set_item(&mut self, token: Token) -> Parse<Item> {
        match token.1 {
            Some(escaped) => self.class_escape(escaped),
            None => Ok(Item::Range(token.0 as u32, token.0 as u32)),
        }
    }

    fn repeat(&mut self, repeat: char, nodes: &mut Vec<Node>) -> Parse<()> {
        let here = self.tell();
        let (min, max) = match repeat {
            '?' => (0, 1),
            '*' => (0, UNLIMITED),
            '+' => (1, UNLIMITED),
            _ => {
                if self.next_is('}') {
                    nodes.push(literal('{' as u32));
                    return Ok(());
                }
                let low = self.take_while(usize::MAX, |c| c.is_ascii_digit())?;
                let high = if self.accept(',')? {
                    self.take_while(usize::MAX, |c| c.is_ascii_digit())?
                } else {
                    low.clone()
                };
                if !self.accept('}')? {
                    nodes.push(literal('{' as u32));
                    self.index = here;
                    return self.advance();
                }
                let count = |digits: &str, missing: u32| match digits {
                    "" => Ok(missing),
                    digits => digits
                        .parse()
                        .ok()
                        .filter(|count| *count < UNLIMITED)
                        .ok_or_else(|| "the repetition number is too large".to_owned()),
                };
                let (min, max) = (count(&low, 0)?, count(&high, UNLIMITED)?);
                if max < min {
                    let message = "min repeat greater than max repeat";
                    return Err(self.error(message, self.tell() - here));
                }
                (min, max)
            }
        };
        let offset = self.tell() - here + 1;
        let body = match nodes.pop() {
            None | Some(Node::At(_)) => return Err(self.error("nothing to repeat", offset)),
            Some(Node::Repeat { .. }) => return Err(self.error("multiple repeat", offset)),
            Some(node) => vec![node],
        };
        let greed = if self.accept('?')? {
            Greed::Lazy
        } else if self.accept('+')? {
            Greed::Possessive
        } else {
            Greed::Greedy
        };
        nodes.push(Node::Repeat {
            greed,
            min,
            max,
            body,
        });
        Ok(())
    }

    fn close(&mut self, start: usize) -> Parse<()> {
        if self.accept(')')? {
            return Ok(());
        }
        let message = "missing ), unterminated subpattern";
        Err(self.error(message, self.tell() - start))
    }

    /// What follows an opening parenthesis; `None` for a comment or global flags.
    fn group(&mut self, verbose: bool, nested: usize, leading: bool) -> Parse<Option<Node>> {
        let start = self.tell() - 1;
        let mut name = None;
        let (mut add, mut remove) = (0, 0);
        let (mut captures, mut atomic) = (true, false);
        if self.accept('?')? {
            const EARLY_END: &str = "unexpected end of pattern";
            let Some(kind) = self.take()? else {
                return Err(self.error(EARLY_END, 0));
            };
            match kind {
                Token('P', None) => {
                    if self.accept('<')? {
                        let given = self.until('>', "group name")?;
                        self.check_name(&given)?;
                        name = Some(given);
                    } else if self.accept('=')? {
                        let given = self.until(')', "group name")?;
                        self.check_name(&given)?;
                        let offset = given.chars().count() + 1;
                        let Some(group) = self.names.get(&given).copied() else {
                            let message = format!("unknown group name {}", repr(&given));
                            return Err(self.error(&message, offset));
                        };
                        if !self.closed(group) {
                            return Err(self.error("cannot refer to an open group", offset));
                        }
                        self.check_behind(group)?;
                        return Ok(Some(Node::Reference(group)));
                    } else {
                        let Some(other) = self.take()? else {
                            return Err(self.error(EARLY_END, 0));
                        };
                        let message = format!("unknown extension ?P{}", other.text());
                        return Err(self.error(&message, other.len() + 2));
                    }
                }
                Token(':', None) => captures = false,
                Token('#', None) => loop {
                    if self.next.is_none() {
                        let message = "missing ), unterminated comment";
                        return Err(self.error(message, self.tell() - start));
                    }
                    if self.take()?.is_some_and(|t| t.is(')')) {
                        return Ok(None);
                    }
                },
                Token('=' | '!' | '<', None) => {
                    return self.look(kind, start, verbose, nested).map(Some);
                }
                Token('(', None) => return self.conditional(start, verbose, nested).map(Some),
                Token('>', None) => (captures, atomic) = (false, true),
                Token(character, None) if character == '-' || flag(character).is_some() => {
                    let Some(flags) = self.inline_flags(character)? else {
                        if !leading {
                            let message = "global flags not at the start of the expression";
                            return Err(self.error(message, self.tell() - start));
                        }
                        return Ok(None);
                    };
                    (add, remove) = flags;
                    captures = false;
                }
                other => {
                    let message = format!("unknown extension ?{}", other.text());
                    return Err(self.error(&message, other.len() + 1));
                }
            }
        }
        let index = if captures {
            Some(self.open_group(name)?)
        } else {
            None
        };
        let inner_verbose = (verbose || add & VERBOSE != 0) && remove & VERBOSE == 0;
        let body = self.alternatives(inner_verbose, nested + 1)?;
        self.close(start)?;
        if let Some(index) = index {
            self.widths[index] = Some(width(&body, &self.widths));
        }
        Ok(Some(if atomic {
            Node::Atomic(body)
        } else {
            Node::Group {
                index,
                add,
                remove,
                body,
            }
        }))
    }

    fn open_group(&mut self, name: Option<String>) -> Parse<usize> {
        let index = self.widths.len();
        if index >= MOST_GROUPS {
            return Err(self.error("too many groups", 0));
        }
        self.widths.push(None);
        if let Some(name) = name {
            if let Some(other) = self.names.get(&name) {
                let message = format!(
                    "redefinition of group name {} as group {index}; was group {other}",
                    repr(&name)
                );
                return Err(self.error(&message, name.chars().count() + 1));
            }
            self.names.insert(name, index);
        }
        Ok(index)
    }

    fn look(&mut self, kind: Token, start: usize, verbose: bool, nested: usize) -> Parse<Node> {
        let behind = kind.is('<');
        let mut kind = kind;
        let outer = self.behind;
        if behind {
            let Some(next) = self.take()? else {
                return Err(self.error("unexpected end of pattern", 0));
            };
            if !next.is('=') && !next.is('!') {
                let message = format!("unknown extension ?<{}", next.text());
                return Err(self.error(&message, next.len() + 2));
            }
            kind = next;
            self.behind = outer.or(Some(self.widths.len()));
        }
        let body = self.alternatives(verbose, nested + 1)?;
        if behind {
            self.behind = outer;
        }
        self.close(start)?;
        Ok(Node::Look {
            behind,
            negated: kind.is('!'),
            body,
        })
    }

    fn conditional(&mut self, start: usize, verbose: bool, nested: usize) -> Parse<Node> {
        let name = self.until(')', "group name")?;
        let offset = name.chars().count() + 1;
        let group = if name.bytes().all(|b| b.is_ascii_digit()) {
            let group = name.parse().unwrap_or(usize::MAX);
            if group == 0 {
                return Err(self.error("bad group number", offset));
            }
            if group >= MOST_GROUPS {
                let digits = name.trim_start_matches('0');
                return Err(self.error(&format!("invalid group reference {digits}"), offset));
            }
            if !self.awaited.iter().any(|(g, _)| *g == group) {
                self.awaited.push((group, self.tell() - offset));
            }
            group
        } else {
            self.check_name(&name)?;
            match self.names.get(&name) {
                Some(group) => *group,
                None => {
                    let message = format!("unknown group name {}", repr(&name));
                    return Err(self.error(&message, offset));
                }
            }
        };
        self.check_behind(group)?;
        if nested > DEEPEST {
            return Err(self.error("pattern is nested too deeply", 0));
        }
        let yes = self.sequence(verbose, nested + 1, false)?;
        let mut no = None;
        if self.accept('|')? {
            no = Some(self.sequence(verbose, nested + 1, false)?);
            if self.next_is('|') {
                let message = "conditional backref with more than two branches";
                return Err(self.error(message, 0));
            }
        }
        self.close(start)?;
        Ok(Node::Conditional { group, yes, no })
    }

    /// `_parse_flags`; `None` once global flags have been set.
    fn inline_flags(&mut self, first: char) -> Parse<Option<(u8, u8)>> {
        let (mut add, mut remove) = (0, 0);
        let mut character = first;
        let unknown = |parser: &Parser, token: Token, missing: &str| {
            let letter = token.1.is_none() && token.0.is_alphabetic();
            let message = if letter { "unknown flag" } else { missing };
            parser.error(message, token.len())
        };
        if character != '-' {
            loop {
                if character == 'L' {
                    let message = "bad inline flags: cannot use 'L' flag with a str pattern";
                    return Err(self.error(message, 0));
                }
                let value = flag(character).unwrap_or(0);
                add |= value;
                if value & KINDS != 0 && add & KINDS != value {
                    let message = "bad inline flags: flags 'a', 'u' and 'L' are incompatible";
                    return Err(self.error(message, 0));
                }
                const MISSING: &str = "missing -, : or )";
                let Some(token) = self.take()? else {
                    return Err(self.error(MISSING, 0));
                };
                match token.single() {
                    Some(end @ (')' | '-' | ':')) => {
                        character = end;
                        break;
                    }
                    Some(next) if flag(next).is_some() => character = next,
                    _ => return Err(unknown(self, token, MISSING)),
                }
            }
        }
        if character == ')' {
            self.flags |= add;
            return Ok(None);
        }
        if character == '-' {
            let Some(token) = self.take()? else {
                return Err(self.error("missing flag", 0));
            };
            character = match token.single() {
                Some(next) if flag(next).is_some() => next,
                _ => return Err(unknown(self, token, "missing flag")),
            };
            loop {
                let value = flag(character).unwrap_or(0);
                if character == 'L' || value & KINDS != 0 {
                    let message = "bad inline flags: cannot turn off flags 'a', 'u' and 'L'";
                    return Err(self.error(message, 0));
                }
                remove |= value;
                let Some(token) = self.take()? else {
                    return Err(self.error("missing :", 0));
                };
                match token.single() {
                    Some(':') => break,
                    Some(next) if flag(next).is_some() => character = next,
                    _ => return Err(unknown(self, token, "missing :")),
                }
            }
        }
        if add & remove != 0 {
            return Err(self.error("bad inline flags: flag turned on and off", 1));
        }
        Ok(Some((add, remove)))
    }
}
