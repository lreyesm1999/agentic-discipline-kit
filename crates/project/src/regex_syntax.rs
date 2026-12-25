//! Whether Python's `re.compile` accepts a pattern, and what it says when it does not.
//!
//! This is `re/_parser.py` of Python 3.12 without the program that it builds: only what an
//! error or the width of a look-behind depends on is kept. The names of `\N{...}` are not
//! checked, because Rust has no table of them.

use crate::text::str_repr;
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

const MAX_REPEAT: u64 = 4_294_967_295;
const MAX_WIDTH: u64 = u64::MAX;
const MAX_GROUPS: usize = 1_073_741_823;
/// Python has no such limit but stops with a `RecursionError` somewhat later.
const MAX_DEPTH: usize = 200;

type Checked<T> = Result<T, String>;
type Width = (u64, u64);
type Sequence = Vec<Node>;

enum Node {
    /// `^`, `$`, `\b` and the like.
    At,
    /// Anything that matches exactly one character.
    Unit,
    Repeat(u64, u64, Sequence),
    /// A group, whatever it does besides.
    Group(Sequence),
    /// The width of what the group matched, known when the reference is read.
    Reference(Width),
    Conditional(Sequence, Option<Sequence>),
    Branch(Vec<Sequence>),
    Look(bool, Sequence),
}

/// `re.compile(pattern)`: the text of the `re.error`, if any.
pub fn check(pattern: &str) -> Checked<()> {
    let text: Vec<char> = pattern.chars().collect();
    let mut parser = Parser {
        text: &text,
        index: 0,
        next: String::new(),
        verbose: false,
        names: HashMap::new(),
        widths: vec![None],
        behind: None,
        references: BTreeMap::new(),
        order: Vec::new(),
    };
    parser.advance()?;
    let sequence = parser.alternatives(false, 0)?;
    if !parser.next.is_empty() {
        return Err(parser.error("unbalanced parenthesis", 0));
    }
    for group in &parser.order {
        if *group >= parser.widths.len() {
            let message = format!("invalid group reference {group}");
            return Err(parser.error_at(&message, parser.references[group]));
        }
    }
    look_behinds(&sequence)
}

fn add(total: Width, one: Width) -> Width {
    (total.0.saturating_add(one.0), total.1.saturating_add(one.1))
}

/// `SubPattern.getwidth`.
fn width(sequence: &[Node]) -> Width {
    let either = |a: Width, b: Width| (a.0.min(b.0), a.1.max(b.1));
    sequence.iter().fold((0, 0), |total, node| {
        let one = match node {
            Node::At | Node::Look(..) => (0, 0),
            Node::Unit => (1, 1),
            Node::Group(inner) => width(inner),
            Node::Reference(width) => *width,
            Node::Repeat(least, most, inner) => {
                let (low, high) = width(inner);
                let high = if *most == MAX_REPEAT && high > 0 {
                    MAX_WIDTH
                } else {
                    high.saturating_mul(*most)
                };
                (low.saturating_mul(*least), high)
            }
            Node::Conditional(yes, no) => {
                either(width(yes), no.as_ref().map_or((0, 0), |no| width(no)))
            }
            Node::Branch(items) => items
                .iter()
                .map(|item| width(item))
                .reduce(either)
                .unwrap_or_default(),
        };
        add(total, one)
    })
}

/// What `_compiler.py` refuses, in the order in which it visits the pattern.
fn look_behinds(sequence: &[Node]) -> Checked<()> {
    for node in sequence {
        match node {
            Node::Look(behind, inner) => {
                if *behind {
                    let (low, high) = width(inner);
                    if low > MAX_REPEAT {
                        return Err("looks too much behind".into());
                    }
                    if low != high {
                        return Err("look-behind requires fixed-width pattern".into());
                    }
                }
                look_behinds(inner)?;
            }
            Node::Repeat(_, _, inner) | Node::Group(inner) => look_behinds(inner)?,
            Node::Conditional(yes, no) => {
                look_behinds(yes)?;
                look_behinds(no.as_deref().unwrap_or_default())?;
            }
            Node::Branch(items) => items.iter().try_for_each(|item| look_behinds(item))?,
            Node::At | Node::Unit | Node::Reference(_) => {}
        }
    }
    Ok(())
}

static IDENTIFIER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[_\p{XID_Start}]\p{XID_Continue}*$").expect("a constant pattern")
});

/// `len(text)`.
fn length(text: &str) -> usize {
    text.chars().count()
}

fn one_of(token: &str, set: &str) -> bool {
    length(token) == 1 && set.contains(token)
}

const DIGITS: &str = "0123456789";
const OCTAL: &str = "01234567";
const HEX: &str = "0123456789abcdefABCDEF";

struct Parser<'a> {
    text: &'a [char],
    index: usize,
    /// The next character, or two when the first is a backslash; empty at the end.
    next: String,
    /// The global flag `x`.
    verbose: bool,
    names: HashMap<String, usize>,
    /// The width of each group, once it is closed.
    widths: Vec<Option<Width>>,
    /// How many groups there were when the outermost look-behind began.
    behind: Option<usize>,
    /// Where `(?(n)...)` first asked for a group, and the order of asking.
    references: BTreeMap<usize, usize>,
    order: Vec<usize>,
}

/// A member of a character set: its code, or nothing for a class such as `\d`.
type Member = Option<u32>;

impl Parser<'_> {
    fn error_at(&self, message: &str, position: usize) -> String {
        let place = format!("{message} at position {position}");
        if !self.text.contains(&'\n') {
            return place;
        }
        let before = &self.text[..position.min(self.text.len())];
        let line = before.iter().filter(|c| **c == '\n').count() + 1;
        let start = before
            .iter()
            .rposition(|c| *c == '\n')
            .map_or(0, |at| at + 1);
        format!("{place} (line {line}, column {})", position - start + 1)
    }

    fn error(&self, message: &str, offset: usize) -> String {
        self.error_at(message, self.tell().saturating_sub(offset))
    }

    fn tell(&self) -> usize {
        self.index - length(&self.next)
    }

    fn advance(&mut self) -> Checked<()> {
        self.next.clear();
        let Some(character) = self.text.get(self.index) else {
            return Ok(());
        };
        if *character == '\\' {
            let Some(escaped) = self.text.get(self.index + 1) else {
                let end = self.text.len() - 1;
                return Err(self.error_at("bad escape (end of pattern)", end));
            };
            self.next.extend([character, escaped]);
            self.index += 2;
        } else {
            self.next.push(*character);
            self.index += 1;
        }
        Ok(())
    }

    fn take(&mut self) -> Checked<String> {
        let this = std::mem::take(&mut self.next);
        self.advance()?;
        Ok(this)
    }

    fn matched(&mut self, token: &str) -> Checked<bool> {
        let same = self.next == token;
        if same {
            self.advance()?;
        }
        Ok(same)
    }

    fn take_while(&mut self, most: usize, set: &str) -> Checked<String> {
        let mut taken = String::new();
        for _ in 0..most {
            if !one_of(&self.next, set) {
                break;
            }
            taken += &self.take()?;
        }
        Ok(taken)
    }

    fn until(&mut self, terminator: &str, name: &str) -> Checked<String> {
        let mut taken = String::new();
        loop {
            let token = self.take()?;
            if token.is_empty() {
                return Err(if taken.is_empty() {
                    self.error(&format!("missing {name}"), 0)
                } else {
                    let message = format!("missing {terminator}, unterminated name");
                    self.error(&message, length(&taken))
                });
            }
            if token == terminator {
                if taken.is_empty() {
                    return Err(self.error(&format!("missing {name}"), 1));
                }
                return Ok(taken);
            }
            taken += &token;
        }
    }

    fn check_name(&self, name: &str) -> Checked<()> {
        if IDENTIFIER.is_match(name) {
            return Ok(());
        }
        let message = format!("bad character in group name {}", str_repr(name));
        Err(self.error(&message, length(name) + 1))
    }

    fn known_group(&self, name: &str) -> Checked<usize> {
        self.names.get(name).copied().ok_or_else(|| {
            let message = format!("unknown group name {}", str_repr(name));
            self.error(&message, length(name) + 1)
        })
    }

    fn check_behind(&self, group: usize) -> Checked<()> {
        let Some(groups) = self.behind else {
            return Ok(());
        };
        if self.widths.get(group).copied().flatten().is_none() {
            return Err(self.error("cannot refer to an open group", 0));
        }
        if group >= groups {
            let message = "cannot refer to group defined in the same lookbehind subpattern";
            return Err(self.error(message, 0));
        }
        Ok(())
    }

    /// The escapes that a set and an expression read alike.
    fn common_escape(&mut self, mut escape: String) -> Checked<u32> {
        let kind = escape.chars().nth(1).unwrap_or_default();
        let digits = match kind {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => 0,
        };
        if digits > 0 {
            escape += &self.take_while(digits, HEX)?;
            if escape.len() != digits + 2 {
                let message = format!("incomplete escape {escape}");
                return Err(self.error(&message, escape.len()));
            }
            let code = u32::from_str_radix(&escape[2..], 16).unwrap_or(u32::MAX);
            if code <= 0x0010_ffff {
                return Ok(code);
            }
        } else if kind == 'N' {
            if !self.matched("{")? {
                return Err(self.error("missing {", 0));
            }
            self.until("}", "character name")?;
            return Ok(0);
        } else if !kind.is_ascii_alphanumeric() {
            return Ok(kind as u32);
        }
        Err(self.error(&format!("bad escape {escape}"), length(&escape)))
    }

    fn octal(&self, escape: &str) -> Checked<u32> {
        let code = u32::from_str_radix(&escape[1..], 8).unwrap_or(u32::MAX);
        if code <= 0o377 {
            return Ok(code);
        }
        let message = format!("octal escape value {escape} outside of range 0-0o377");
        Err(self.error(&message, escape.len()))
    }

    fn set_escape(&mut self, mut escape: String) -> Checked<Member> {
        let kind = &escape[1..];
        if let Some(at) = "abfnrtv".find(kind) {
            return Ok(Some([7, 8, 12, 10, 13, 9, 11][at]));
        }
        if one_of(kind, "dDsSwW") {
            return Ok(None);
        }
        if one_of(kind, OCTAL) {
            escape += &self.take_while(2, OCTAL)?;
            return self.octal(&escape).map(Some);
        }
        self.common_escape(escape).map(Some)
    }

    fn escape(&mut self, mut escape: String) -> Checked<Node> {
        let kind = escape[1..].to_owned();
        if one_of(&kind, "AbBZ") {
            return Ok(Node::At);
        }
        if one_of(&kind, "dDsSwWafnrtv") {
            return Ok(Node::Unit);
        }
        if kind == "0" {
            self.take_while(2, OCTAL)?;
            return Ok(Node::Unit);
        }
        if !one_of(&kind, DIGITS) {
            return self.common_escape(escape).map(|_| Node::Unit);
        }
        if one_of(&self.next, DIGITS) {
            escape += &self.take()?;
            let octal = escape[1..].chars().all(|c| OCTAL.contains(c));
            if octal && one_of(&self.next, OCTAL) {
                escape += &self.take()?;
                return self.octal(&escape).map(|_| Node::Unit);
            }
        }
        let group: usize = escape[1..].parse().unwrap_or(usize::MAX);
        let Some(known) = self.widths.get(group) else {
            let message = format!("invalid group reference {group}");
            return Err(self.error(&message, escape.len() - 1));
        };
        let Some(width) = *known else {
            return Err(self.error("cannot refer to an open group", escape.len()));
        };
        self.check_behind(group)?;
        Ok(Node::Reference(width))
    }

    /// `_parse_sub`.
    fn alternatives(&mut self, mut verbose: bool, depth: usize) -> Checked<Sequence> {
        if depth > MAX_DEPTH {
            return Err(self.error("too many nested groups", 0));
        }
        let mut items = Vec::new();
        loop {
            let first = depth == 0 && items.is_empty();
            items.push(self.sequence(verbose, depth, first)?);
            if !self.matched("|")? {
                break;
            }
            if depth == 0 {
                verbose = self.verbose;
            }
        }
        if items.len() == 1 {
            return Ok(items.remove(0));
        }
        Ok(vec![Node::Branch(items)])
    }

    /// `_parse`.
    fn sequence(&mut self, mut verbose: bool, depth: usize, first: bool) -> Checked<Sequence> {
        let mut nodes = Sequence::new();
        while !self.next.is_empty() && self.next != "|" && self.next != ")" {
            let this = self.take()?;
            if verbose {
                if one_of(&this, " \t\n\r\u{b}\u{c}") {
                    continue;
                }
                if this == "#" {
                    while !matches!(self.take()?.as_str(), "" | "\n") {}
                    continue;
                }
            }
            match this.as_str() {
                "[" => {
                    self.set()?;
                    nodes.push(Node::Unit);
                }
                "?" | "*" | "+" | "{" => self.repeat(&this, &mut nodes)?,
                "(" => {
                    let start = self.tell() - 1;
                    match self.group(start, verbose, depth)? {
                        Opened::Nothing => {}
                        Opened::Node(node) => nodes.push(node),
                        Opened::Flags => {
                            if !first || !nodes.is_empty() {
                                let message = "global flags not at the start of the expression";
                                return Err(self.error(message, self.tell() - start));
                            }
                            verbose = self.verbose;
                        }
                    }
                }
                "^" | "$" => nodes.push(Node::At),
                escape if escape.starts_with('\\') => nodes.push(self.escape(this)?),
                _ => nodes.push(Node::Unit),
            }
        }
        Ok(nodes)
    }

    /// A character set, after its opening bracket.
    fn set(&mut self) -> Checked<()> {
        let here = self.tell() - 1;
        self.matched("^")?;
        let mut empty = true;
        loop {
            let this = self.take()?;
            if this.is_empty() {
                return Err(self.error("unterminated character set", self.tell() - here));
            }
            if this == "]" && !empty {
                return Ok(());
            }
            empty = false;
            let low = self.member(&this)?;
            if !self.matched("-")? {
                continue;
            }
            let that = self.take()?;
            if that.is_empty() {
                return Err(self.error("unterminated character set", self.tell() - here));
            }
            if that == "]" {
                return Ok(());
            }
            let high = self.member(&that)?;
            if low.is_none() || high.is_none() || high < low {
                let message = format!("bad character range {this}-{that}");
                return Err(self.error(&message, length(&this) + 1 + length(&that)));
            }
        }
    }

    fn member(&mut self, token: &str) -> Checked<Member> {
        if token.starts_with('\\') {
            self.set_escape(token.to_owned())
        } else {
            Ok(token.chars().next().map(u32::from))
        }
    }

    fn repeat(&mut self, this: &str, nodes: &mut Sequence) -> Checked<()> {
        let here = self.tell();
        let (mut least, mut most) = match this {
            "?" => (0, 1),
            "*" => (0, MAX_REPEAT),
            "+" => (1, MAX_REPEAT),
            _ => (0, MAX_REPEAT),
        };
        if this == "{" {
            if self.next == "}" {
                nodes.push(Node::Unit);
                return Ok(());
            }
            let low = self.take_while(usize::MAX, DIGITS)?;
            let high = if self.matched(",")? {
                self.take_while(usize::MAX, DIGITS)?
            } else {
                low.clone()
            };
            if !self.matched("}")? {
                nodes.push(Node::Unit);
                self.index = here;
                return self.advance();
            }
            for (digits, bound) in [(&low, &mut least), (&high, &mut most)] {
                if !digits.is_empty() {
                    *bound = digits.parse().unwrap_or(MAX_REPEAT);
                    if *bound >= MAX_REPEAT {
                        return Err("the repetition number is too large".into());
                    }
                }
            }
            if most < least {
                let message = "min repeat greater than max repeat";
                return Err(self.error(message, self.tell() - here));
            }
        }
        let offset = self.tell() - here + 1;
        let item = match nodes.pop() {
            None | Some(Node::At) => return Err(self.error("nothing to repeat", offset)),
            Some(Node::Repeat(..)) => return Err(self.error("multiple repeat", offset)),
            Some(item) => item,
        };
        if !self.matched("?")? {
            self.matched("+")?;
        }
        nodes.push(Node::Repeat(least, most, vec![item]));
        Ok(())
    }

    fn close(&mut self, start: usize) -> Checked<()> {
        if self.matched(")")? {
            return Ok(());
        }
        let message = "missing ), unterminated subpattern";
        Err(self.error(message, self.tell() - start))
    }

    /// What follows an opening parenthesis.
    fn group(&mut self, start: usize, verbose: bool, depth: usize) -> Checked<Opened> {
        let mut inner_verbose = verbose;
        let mut capture = true;
        let mut name = None;
        if self.matched("?")? {
            let kind = self.take()?;
            match kind.as_str() {
                "" => return Err(self.error("unexpected end of pattern", 0)),
                "P" => {
                    if self.matched("<")? {
                        let given = self.until(">", "group name")?;
                        self.check_name(&given)?;
                        name = Some(given);
                    } else if self.matched("=")? {
                        let given = self.until(")", "group name")?;
                        self.check_name(&given)?;
                        let group = self.known_group(&given)?;
                        let Some(width) = self.widths[group] else {
                            let offset = length(&given) + 1;
                            return Err(self.error("cannot refer to an open group", offset));
                        };
                        self.check_behind(group)?;
                        return Ok(Opened::Node(Node::Reference(width)));
                    } else {
                        let other = self.take()?;
                        if other.is_empty() {
                            return Err(self.error("unexpected end of pattern", 0));
                        }
                        let message = format!("unknown extension ?P{other}");
                        return Err(self.error(&message, length(&other) + 2));
                    }
                }
                ":" | ">" => capture = false,
                "#" => loop {
                    if self.next.is_empty() {
                        let message = "missing ), unterminated comment";
                        return Err(self.error(message, self.tell() - start));
                    }
                    if self.take()? == ")" {
                        return Ok(Opened::Nothing);
                    }
                },
                "=" | "!" | "<" => return self.look(&kind, start, verbose, depth),
                "(" => return self.conditional(start, verbose, depth),
                flags if one_of(flags, "iLmsxatu-") => match self.flags(kind)? {
                    None => return Ok(Opened::Flags),
                    Some((on, off)) => {
                        capture = false;
                        inner_verbose = (verbose || on.contains('x')) && !off.contains('x');
                    }
                },
                other => {
                    let message = format!("unknown extension ?{other}");
                    return Err(self.error(&message, length(other) + 1));
                }
            }
        }
        let group = self.widths.len();
        if capture {
            self.widths.push(None);
            if let Some(name) = name {
                if let Some(earlier) = self.names.get(&name) {
                    let message = format!(
                        "redefinition of group name {} as group {group}; was group {earlier}",
                        str_repr(&name)
                    );
                    return Err(self.error(&message, length(&name) + 1));
                }
                self.names.insert(name, group);
            }
        }
        let inner = self.alternatives(inner_verbose, depth + 1)?;
        self.close(start)?;
        if capture {
            self.widths[group] = Some(width(&inner));
        }
        Ok(Opened::Node(Node::Group(inner)))
    }

    fn look(&mut self, kind: &str, start: usize, verbose: bool, depth: usize) -> Checked<Opened> {
        let behind = kind == "<";
        let outer = self.behind;
        if behind {
            let kind = self.take()?;
            if kind.is_empty() {
                return Err(self.error("unexpected end of pattern", 0));
            }
            if kind != "=" && kind != "!" {
                let message = format!("unknown extension ?<{kind}");
                return Err(self.error(&message, length(&kind) + 2));
            }
            self.behind = outer.or(Some(self.widths.len()));
        }
        let inner = self.alternatives(verbose, depth + 1)?;
        if behind {
            self.behind = outer;
        }
        self.close(start)?;
        Ok(Opened::Node(Node::Look(behind, inner)))
    }

    fn conditional(&mut self, start: usize, verbose: bool, depth: usize) -> Checked<Opened> {
        let name = self.until(")", "group name")?;
        let offset = length(&name) + 1;
        let group = if name.bytes().all(|byte| byte.is_ascii_digit()) {
            let group = name.parse().unwrap_or(usize::MAX);
            if group == 0 {
                return Err(self.error("bad group number", offset));
            }
            if group >= MAX_GROUPS {
                let digits = name.trim_start_matches('0');
                let message = format!("invalid group reference {digits}");
                return Err(self.error(&message, offset));
            }
            if !self.references.contains_key(&group) {
                self.references.insert(group, self.tell() - offset);
                self.order.push(group);
            }
            group
        } else {
            self.check_name(&name)?;
            self.known_group(&name)?
        };
        self.check_behind(group)?;
        if depth > MAX_DEPTH {
            return Err(self.error("too many nested groups", 0));
        }
        let yes = self.sequence(verbose, depth + 1, false)?;
        let mut no = None;
        if self.matched("|")? {
            no = Some(self.sequence(verbose, depth + 1, false)?);
            if self.next == "|" {
                let message = "conditional backref with more than two branches";
                return Err(self.error(message, 0));
            }
        }
        self.close(start)?;
        Ok(Opened::Node(Node::Conditional(yes, no)))
    }

    /// `_parse_flags`: the flags turned on and off, or nothing when they are global.
    fn flags(&mut self, mut flag: String) -> Checked<Option<(String, String)>> {
        const FLAGS: &str = "iLmsxatu";
        let (mut on, mut off) = (String::new(), String::new());
        let unknown = |parser: &Self, flag: &str, otherwise: &str| {
            let letter = flag.chars().all(char::is_alphabetic);
            let message = if letter { "unknown flag" } else { otherwise };
            parser.error(message, length(flag))
        };
        while flag != "-" {
            if flag == "L" {
                let message = "bad inline flags: cannot use 'L' flag with a str pattern";
                return Err(self.error(message, 0));
            }
            on += &flag;
            if on.contains('a') && on.contains('u') {
                let message = "bad inline flags: flags 'a', 'u' and 'L' are incompatible";
                return Err(self.error(message, 0));
            }
            flag = self.take()?;
            match flag.as_str() {
                "" => return Err(self.error("missing -, : or )", 0)),
                ")" | "-" | ":" => break,
                other if one_of(other, FLAGS) => {}
                other => return Err(unknown(self, other, "missing -, : or )")),
            }
        }
        if flag == ")" {
            self.verbose |= on.contains('x');
            return Ok(None);
        }
        if on.contains('t') {
            let message = "bad inline flags: cannot turn on global flag";
            return Err(self.error(message, 1));
        }
        if flag == "-" {
            flag = self.take()?;
            if flag.is_empty() {
                return Err(self.error("missing flag", 0));
            }
            if !one_of(&flag, FLAGS) {
                return Err(unknown(self, &flag, "missing flag"));
            }
            loop {
                if one_of(&flag, "aLu") {
                    let message = "bad inline flags: cannot turn off flags 'a', 'u' and 'L'";
                    return Err(self.error(message, 0));
                }
                off += &flag;
                flag = self.take()?;
                match flag.as_str() {
                    "" => return Err(self.error("missing :", 0)),
                    ":" => break,
                    other if one_of(other, FLAGS) => {}
                    other => return Err(unknown(self, other, "missing :")),
                }
            }
        }
        if off.contains('t') {
            let message = "bad inline flags: cannot turn off global flag";
            return Err(self.error(message, 1));
        }
        if on.chars().any(|flag| off.contains(flag)) {
            let message = "bad inline flags: flag turned on and off";
            return Err(self.error(message, 1));
        }
        Ok(Some((on, off)))
    }
}

enum Opened {
    Nothing,
    Flags,
    Node(Node),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nest_that_would_exhaust_the_stack_is_refused() {
        let deep = format!("{}{}", "(".repeat(100_000), ")".repeat(100_000));
        assert!(
            check(&deep)
                .unwrap_err()
                .starts_with("too many nested groups")
        );
        let deep = "(?(1)".repeat(100_000);
        assert!(
            check(&deep)
                .unwrap_err()
                .starts_with("too many nested groups")
        );
        assert_eq!(check(r"TOTAL\s+\d+\s+([0-9.]+)%"), Ok(()));
        assert_eq!(check(r"\N{EM DASH}[\N{EM DASH}]"), Ok(()));
    }
}
