//! From the parsed pattern to the instructions `run` follows.

use super::parse::{At, Class, Greed, Item, Node, Parsed, UNLIMITED, width};
use super::{ASCII, DOTALL, IGNORECASE, MULTILINE, UNICODE};
use crate::unicode::{case_variants, is_digit, is_word, lower};
use adk_assurance::json::py_isspace;

/// What one character has to be.
#[derive(Debug, Clone)]
pub struct Test {
    negated: bool,
    /// Compare the lowercase of the character.
    folded: bool,
    ascii: bool,
    /// Sorted and apart from each other.
    ranges: Vec<(u32, u32)>,
    classes: Vec<(Class, bool)>,
}

pub fn fold(character: char, ascii: bool) -> char {
    if ascii {
        character.to_ascii_lowercase()
    } else {
        lower(character)
    }
}

pub fn in_class(class: Class, character: char, ascii: bool) -> bool {
    if ascii && !character.is_ascii() {
        return false;
    }
    match class {
        Class::Digit => is_digit(character),
        Class::Space => {
            let separator = ('\x1c'..='\x1f').contains(&character);
            py_isspace(character) && !(ascii && separator)
        }
        Class::Word => is_word(character),
    }
}

impl Test {
    pub fn accepts(&self, character: char) -> bool {
        let character = if self.folded {
            fold(character, self.ascii)
        } else {
            character
        };
        let code = character as u32;
        let index = self.ranges.partition_point(|(_, end)| *end < code);
        let found = self.ranges.get(index).is_some_and(|(s, _)| *s <= code)
            || self
                .classes
                .iter()
                .any(|(class, negated)| in_class(*class, character, self.ascii) != *negated);
        found != self.negated
    }
}

#[derive(Debug)]
pub enum Step {
    One(Test),
    At(At, u8),
    /// Try the next step, and later this one.
    Fork(usize),
    Jump(usize),
    Save(usize),
    /// A repeated single character.
    Run {
        test: Test,
        min: usize,
        max: usize,
        greed: Greed,
    },
    /// Resets the counter of the loop that follows.
    Enter(usize),
    Loop {
        counter: usize,
        min: u32,
        max: u32,
        lazy: bool,
        exit: usize,
    },
    /// The next steps up to a `Return`, whose choices are then final; `exit` follows it.
    Atomic {
        exit: usize,
    },
    Possessive {
        min: u32,
        max: u32,
        exit: usize,
    },
    Look {
        /// How far back to begin.
        back: usize,
        negated: bool,
        exit: usize,
    },
    Reference(usize, u8),
    /// Go on if the group matched, or jump.
    IfGroup(usize, usize),
    Return,
    Done,
}

#[derive(Debug)]
pub struct Program {
    pub steps: Vec<Step>,
    pub groups: usize,
    pub counters: usize,
    /// What the first character may be, unless a match can be empty.
    first: Option<Vec<Test>>,
    /// The same for ASCII, worked out beforehand.
    ascii: [bool; 128],
}

impl Program {
    pub fn may_start(&self, character: Option<char>) -> bool {
        let Some(first) = &self.first else {
            return true;
        };
        character.is_some_and(|c| match self.ascii.get(c as usize) {
            Some(allowed) => *allowed,
            None => first.iter().any(|test| test.accepts(c)),
        })
    }
}

pub fn compile(parsed: &Parsed) -> Result<Program, String> {
    let mut compiler = Compiler {
        steps: Vec::new(),
        counters: 0,
        parsed,
    };
    let flags = parsed.flags;
    compiler.sequence(&parsed.nodes, flags)?;
    compiler.steps.push(Step::Done);
    let mut tests = Vec::new();
    let first = compiler
        .first(&parsed.nodes, flags, &mut tests)
        .then_some(tests);
    let mut ascii = [true; 128];
    if let Some(first) = &first {
        for (code, allowed) in (0u8..).zip(ascii.iter_mut()) {
            *allowed = first.iter().any(|test| test.accepts(char::from(code)));
        }
    }
    Ok(Program {
        steps: compiler.steps,
        groups: parsed.groups,
        counters: compiler.counters,
        first,
        ascii,
    })
}

struct Compiler<'a> {
    steps: Vec<Step>,
    counters: usize,
    parsed: &'a Parsed,
}

/// `_combine_flags`.
fn combine(flags: u8, add: u8, remove: u8) -> u8 {
    let kept = if add & (ASCII | UNICODE) != 0 {
        flags & !(ASCII | UNICODE)
    } else {
        flags
    };
    (kept | add) & !remove
}

/// `_optimize_charset`: under `IGNORECASE` a range holds the lowercase of its characters
/// and whatever shares their uppercase.
fn test(negated: bool, items: &[Item], flags: u8) -> Test {
    let folded = flags & IGNORECASE != 0;
    let ascii = flags & ASCII != 0;
    let mut ranges = Vec::new();
    let mut classes = Vec::new();
    for item in items {
        match *item {
            Item::Class(class, not) => classes.push((class, not)),
            Item::Range(low, high) if !folded => ranges.push((low, high)),
            Item::Range(low, high) => {
                for code in low..=high {
                    let lowered = char::from_u32(code).map_or(code, |c| fold(c, ascii) as u32);
                    ranges.push((lowered, lowered));
                    if !ascii {
                        ranges.extend(case_variants(lowered).iter().map(|c| (*c, *c)));
                    }
                }
            }
        }
    }
    ranges.sort_unstable();
    let mut apart: Vec<(u32, u32)> = Vec::new();
    for (start, end) in ranges {
        match apart.last_mut() {
            Some(last) if start <= last.1.saturating_add(1) => last.1 = last.1.max(end),
            _ => apart.push((start, end)),
        }
    }
    Test {
        negated,
        folded,
        ascii,
        ranges: apart,
        classes,
    }
}

fn any(flags: u8) -> Test {
    let newline = [Item::Range('\n' as u32, '\n' as u32)];
    let except: &[Item] = if flags & DOTALL != 0 { &[] } else { &newline };
    test(true, except, 0)
}

/// The test of a node that takes exactly one character.
fn single(nodes: &[Node], flags: u8) -> Option<Test> {
    match nodes {
        [Node::Set { negated, items }] => Some(test(*negated, items, flags)),
        [Node::Any] => Some(any(flags)),
        [
            Node::Group {
                index: None,
                add,
                remove,
                body,
            },
        ] => single(body, combine(flags, *add, *remove)),
        _ => None,
    }
}

impl Compiler<'_> {
    fn sequence(&mut self, nodes: &[Node], flags: u8) -> Result<(), String> {
        nodes.iter().try_for_each(|node| self.node(node, flags))
    }

    /// Adds a step whose target is known only later.
    fn reserve(&mut self) -> usize {
        self.steps.push(Step::Done);
        self.steps.len() - 1
    }

    fn node(&mut self, node: &Node, flags: u8) -> Result<(), String> {
        match node {
            Node::Set { negated, items } => {
                self.steps.push(Step::One(test(*negated, items, flags)));
            }
            Node::Any => self.steps.push(Step::One(any(flags))),
            Node::At(at) => {
                let at = match at {
                    At::Start if flags & MULTILINE == 0 => At::TextStart,
                    other => *other,
                };
                self.steps.push(Step::At(at, flags));
            }
            Node::Branch(branches) => {
                let mut ends = Vec::new();
                for (index, branch) in branches.iter().enumerate() {
                    if index + 1 == branches.len() {
                        self.sequence(branch, flags)?;
                    } else {
                        let fork = self.reserve();
                        self.sequence(branch, flags)?;
                        ends.push(self.reserve());
                        self.steps[fork] = Step::Fork(self.steps.len());
                    }
                }
                for end in ends {
                    self.steps[end] = Step::Jump(self.steps.len());
                }
            }
            Node::Group {
                index,
                add,
                remove,
                body,
            } => {
                let flags = combine(flags, *add, *remove);
                if let Some(index) = index {
                    self.steps.push(Step::Save(index * 2));
                    self.sequence(body, flags)?;
                    self.steps.push(Step::Save(index * 2 + 1));
                } else {
                    self.sequence(body, flags)?;
                }
            }
            Node::Repeat {
                greed,
                min,
                max,
                body,
            } => self.repeat(*greed, *min, *max, body, flags)?,
            Node::Atomic(body) => {
                let start = self.reserve();
                let exit = self.nested(body, flags)?;
                self.steps[start] = Step::Atomic { exit };
            }
            Node::Look {
                behind,
                negated,
                body,
            } => {
                let mut back = 0;
                if *behind {
                    let (low, high) = width(body, &self.parsed.widths);
                    if low != high {
                        return Err("look-behind requires fixed-width pattern".to_owned());
                    }
                    if low >= 1 << 32 {
                        return Err("looks too much behind".to_owned());
                    }
                    back = low as usize;
                }
                let start = self.reserve();
                let exit = self.nested(body, flags)?;
                self.steps[start] = Step::Look {
                    back,
                    negated: *negated,
                    exit,
                };
            }
            Node::Reference(group) => self.steps.push(Step::Reference(*group, flags)),
            Node::Conditional { group, yes, no } => {
                let test = self.reserve();
                self.sequence(yes, flags)?;
                let mut target = self.steps.len();
                if let Some(no) = no {
                    let end = self.reserve();
                    target = self.steps.len();
                    self.sequence(no, flags)?;
                    self.steps[end] = Step::Jump(self.steps.len());
                }
                self.steps[test] = Step::IfGroup(*group, target);
            }
        }
        Ok(())
    }

    /// A body run on its own; answers what follows it.
    fn nested(&mut self, body: &[Node], flags: u8) -> Result<usize, String> {
        self.sequence(body, flags)?;
        self.steps.push(Step::Return);
        Ok(self.steps.len())
    }

    fn repeat(
        &mut self,
        greed: Greed,
        min: u32,
        max: u32,
        body: &[Node],
        flags: u8,
    ) -> Result<(), String> {
        if let Some(test) = single(body, flags) {
            self.steps.push(Step::Run {
                test,
                min: min as usize,
                max: if max == UNLIMITED {
                    usize::MAX
                } else {
                    max as usize
                },
                greed,
            });
            return Ok(());
        }
        if greed == Greed::Possessive {
            let start = self.reserve();
            let exit = self.nested(body, flags)?;
            self.steps[start] = Step::Possessive { min, max, exit };
            return Ok(());
        }
        let counter = self.counters;
        self.counters += 1;
        self.steps.push(Step::Enter(counter));
        let start = self.reserve();
        self.sequence(body, flags)?;
        self.steps.push(Step::Jump(start));
        self.steps[start] = Step::Loop {
            counter,
            min,
            max,
            lazy: greed == Greed::Lazy,
            exit: self.steps.len(),
        };
        Ok(())
    }

    /// Collects what the first character may be; false if the nodes can match nothing.
    fn first(&self, nodes: &[Node], flags: u8, tests: &mut Vec<Test>) -> bool {
        nodes.iter().any(|node| match node {
            Node::Set { negated, items } => {
                tests.push(test(*negated, items, flags));
                true
            }
            Node::Any => {
                tests.push(any(flags));
                true
            }
            Node::At(_) | Node::Look { .. } | Node::Reference(_) | Node::Conditional { .. } => {
                // What a reference or a condition takes is not known: anything may start it.
                if matches!(node, Node::Reference(_) | Node::Conditional { .. }) {
                    tests.push(any(DOTALL));
                }
                false
            }
            Node::Branch(branches) => {
                // Every branch is asked, whatever the others answer.
                let empty = |branch: &&Vec<Node>| !self.first(branch, flags, tests);
                branches.iter().filter(empty).count() == 0
            }
            Node::Group {
                add, remove, body, ..
            } => self.first(body, combine(flags, *add, *remove), tests),
            Node::Atomic(body) => self.first(body, flags, tests),
            Node::Repeat { min, body, .. } => self.first(body, flags, tests) && *min > 0,
        })
    }
}
