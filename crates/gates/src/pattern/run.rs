//! The backtracking matcher. Choices are kept on the heap, so a long text cannot exhaust
//! the stack; only nested groups that match on their own recurse.

use super::compile::{Program, Step, Test, fold, in_class};
use super::parse::{At, Class, Greed, UNLIMITED};
use super::{ASCII, Finish, IGNORECASE, MULTILINE, Match};

#[derive(Debug, Clone, Copy)]
struct Counter {
    count: u32,
    /// Where the last round began, so that an empty one is not repeated.
    last: usize,
}

const NOWHERE: usize = usize::MAX;

enum Frame {
    Try {
        step: usize,
        position: usize,
    },
    /// A greedy run that may give characters back.
    Shorter {
        step: usize,
        least: usize,
        position: usize,
    },
    /// A lazy run that may take one more character.
    Longer {
        step: usize,
        position: usize,
        taken: usize,
    },
    /// A lazy loop that may go round again.
    Again {
        step: usize,
        position: usize,
    },
    Slot(usize, usize),
    Counter(usize, Counter),
}

struct Machine<'a> {
    program: &'a Program,
    text: &'a [char],
    start: usize,
    finish: Finish,
    slots: Vec<usize>,
    counters: Vec<Counter>,
    frames: Vec<Frame>,
}

pub fn run(program: &Program, text: &[char], start: usize, finish: Finish) -> Option<Match> {
    let unset = Counter {
        count: 0,
        last: NOWHERE,
    };
    let mut machine = Machine {
        program,
        text,
        start,
        finish,
        slots: vec![NOWHERE; program.groups * 2],
        counters: vec![unset; program.counters],
        frames: Vec::new(),
    };
    let end = machine.follow(0, start)?;
    machine.slots[0] = start;
    machine.slots[1] = end;
    let groups = machine
        .slots
        .chunks(2)
        .map(|pair| (pair[0] != NOWHERE && pair[1] != NOWHERE).then(|| (pair[0], pair[1])))
        .collect();
    Some(Match { groups })
}

impl Machine<'_> {
    fn one(&self, test: &Test, position: usize) -> bool {
        self.text.get(position).is_some_and(|c| test.accepts(*c))
    }

    fn at(&self, at: At, flags: u8, position: usize) -> bool {
        let end = self.text.len();
        let newline = |index: usize| self.text.get(index) == Some(&'\n');
        let word = |index: usize| {
            let ascii = flags & ASCII != 0;
            self.text
                .get(index)
                .is_some_and(|c| in_class(Class::Word, *c, ascii))
        };
        let boundary = || (position > 0 && word(position - 1)) != word(position);
        match at {
            At::TextStart => position == 0,
            At::TextEnd => position == end,
            At::Start => position == 0 || newline(position - 1),
            At::End if flags & MULTILINE != 0 => position == end || newline(position),
            At::End => position == end || (position + 1 == end && newline(position)),
            // Python finds neither in an empty text.
            At::Boundary => end > 0 && boundary(),
            At::NotBoundary => end > 0 && !boundary(),
        }
    }

    fn set_slot(&mut self, slot: usize, position: usize) {
        self.frames.push(Frame::Slot(slot, self.slots[slot]));
        self.slots[slot] = position;
    }

    fn set_counter(&mut self, index: usize, counter: Counter) {
        self.frames
            .push(Frame::Counter(index, self.counters[index]));
        self.counters[index] = counter;
    }

    /// The end of what a group matched, if it is also at `position`.
    fn reference(&self, group: usize, flags: u8, position: usize) -> Option<usize> {
        let (start, end) = (self.slots[group * 2], self.slots[group * 2 + 1]);
        if start == NOWHERE || end == NOWHERE {
            return None;
        }
        let there = position + end.checked_sub(start)?;
        let candidate = self.text.get(position..there)?;
        let ascii = flags & ASCII != 0;
        let same = |(a, b): (&char, &char)| {
            a == b || (flags & IGNORECASE != 0 && fold(*a, ascii) == fold(*b, ascii))
        };
        let matched = self.text[start..end].iter().zip(candidate).all(same);
        matched.then_some(there)
    }

    /// Follows the steps until `Done` or `Return`, and answers where that was.
    fn follow(&mut self, step: usize, position: usize) -> Option<usize> {
        let base = self.frames.len();
        let program = self.program;
        let mut next = Some((step, position));
        loop {
            let (step, position) = next.or_else(|| self.back(base))?;
            next = match &program.steps[step] {
                Step::One(test) => self.one(test, position).then_some((step + 1, position + 1)),
                Step::At(at, flags) => self
                    .at(*at, *flags, position)
                    .then_some((step + 1, position)),
                Step::Fork(other) => {
                    self.frames.push(Frame::Try {
                        step: *other,
                        position,
                    });
                    Some((step + 1, position))
                }
                Step::Jump(target) => Some((*target, position)),
                Step::Save(slot) => {
                    self.set_slot(*slot, position);
                    Some((step + 1, position))
                }
                Step::Run {
                    test,
                    min,
                    max,
                    greed,
                } => self
                    .run_of(step, position, test, (*min, *max), *greed)
                    .map(|end| (step + 1, end)),
                Step::Enter(counter) => {
                    let fresh = Counter {
                        count: 0,
                        last: NOWHERE,
                    };
                    self.set_counter(*counter, fresh);
                    Some((step + 1, position))
                }
                Step::Loop {
                    counter,
                    min,
                    max,
                    lazy,
                    exit,
                } => {
                    let Counter { count, last } = self.counters[*counter];
                    if count < *min {
                        let count = count + 1;
                        self.set_counter(*counter, Counter { count, last });
                        Some((step + 1, position))
                    } else if *lazy {
                        self.frames.push(Frame::Again { step, position });
                        Some((*exit, position))
                    } else if (*max == UNLIMITED || count < *max) && last != position {
                        self.frames.push(Frame::Try {
                            step: *exit,
                            position,
                        });
                        self.round(*counter, position);
                        Some((step + 1, position))
                    } else {
                        Some((*exit, position))
                    }
                }
                Step::Atomic { exit } => self.alone(step + 1, position).map(|end| (*exit, end)),
                Step::Possessive { min, max, exit } => self
                    .possessive(step + 1, position, *min, *max)
                    .map(|end| (*exit, end)),
                Step::Look {
                    back,
                    negated,
                    exit,
                } => self
                    .look(step + 1, position, *back, *negated)
                    .then_some((*exit, position)),
                Step::Reference(group, flags) => self
                    .reference(*group, *flags, position)
                    .map(|end| (step + 1, end)),
                Step::IfGroup(group, other) => {
                    let matched = self.slots[group * 2 + 1] != NOWHERE;
                    Some((if matched { step + 1 } else { *other }, position))
                }
                Step::Return => return Some(position),
                Step::Done => {
                    let accepted = match self.finish {
                        Finish::Anywhere => true,
                        Finish::Advanced => position != self.start,
                        Finish::Whole => position == self.text.len(),
                    };
                    if accepted {
                        return Some(position);
                    }
                    None
                }
            };
        }
    }

    fn round(&mut self, counter: usize, position: usize) {
        let count = self.counters[counter].count.saturating_add(1);
        let last = position;
        self.set_counter(counter, Counter { count, last });
    }

    /// Takes a run of single characters and remembers how else it could have ended.
    fn run_of(
        &mut self,
        step: usize,
        position: usize,
        test: &Test,
        (min, max): (usize, usize),
        greed: Greed,
    ) -> Option<usize> {
        let wanted = if greed == Greed::Lazy { min } else { max };
        let limit = position.saturating_add(wanted).min(self.text.len());
        let length = self.text[position..limit]
            .iter()
            .take_while(|c| test.accepts(**c))
            .count();
        if length < min {
            return None;
        }
        let end = position + length;
        match greed {
            Greed::Greedy if length > min => self.frames.push(Frame::Shorter {
                step,
                least: position + min,
                position: end - 1,
            }),
            Greed::Lazy => self.frames.push(Frame::Longer {
                step,
                position: end,
                taken: length,
            }),
            _ => {}
        }
        Some(end)
    }

    /// Follows nested steps and makes their choices final.
    fn alone(&mut self, step: usize, position: usize) -> Option<usize> {
        let base = self.frames.len();
        let end = self.follow(step, position)?;
        let made = self.frames.split_off(base);
        self.frames.extend(
            made.into_iter()
                .filter(|frame| matches!(frame, Frame::Slot(..) | Frame::Counter(..))),
        );
        Some(end)
    }

    fn possessive(&mut self, step: usize, position: usize, min: u32, max: u32) -> Option<usize> {
        let mut position = position;
        let mut count = 0;
        while count < min {
            position = self.alone(step, position)?;
            count += 1;
        }
        while max == UNLIMITED || count < max {
            match self.alone(step, position) {
                Some(end) if end != position => position = end,
                _ => break,
            }
            count = count.saturating_add(1);
        }
        Some(position)
    }

    fn look(&mut self, step: usize, position: usize, back: usize, negated: bool) -> bool {
        let base = self.frames.len();
        let found = position
            .checked_sub(back)
            .and_then(|from| self.alone(step, from))
            .is_some();
        if found && negated {
            // What the refused text captured does not count.
            while self.frames.len() > base {
                self.undo();
            }
        }
        found != negated
    }

    /// Takes the last frame back; answers it if it was a choice.
    fn undo(&mut self) -> Option<Frame> {
        match self.frames.pop()? {
            Frame::Slot(slot, old) => self.slots[slot] = old,
            Frame::Counter(index, old) => self.counters[index] = old,
            choice => return Some(choice),
        }
        None
    }

    /// Goes back to the last choice made since `base`, and makes another.
    fn back(&mut self, base: usize) -> Option<(usize, usize)> {
        while self.frames.len() > base {
            match self.undo() {
                Some(Frame::Try { step, position }) => return Some((step, position)),
                Some(Frame::Shorter {
                    step,
                    least,
                    position,
                }) => {
                    if position > least {
                        self.frames.push(Frame::Shorter {
                            step,
                            least,
                            position: position - 1,
                        });
                    }
                    return Some((step + 1, position));
                }
                Some(Frame::Longer {
                    step,
                    position,
                    taken,
                }) => {
                    if let Step::Run { test, max, .. } = &self.program.steps[step]
                        && taken < *max
                        && self.one(test, position)
                    {
                        self.frames.push(Frame::Longer {
                            step,
                            position: position + 1,
                            taken: taken + 1,
                        });
                        return Some((step + 1, position + 1));
                    }
                }
                Some(Frame::Again { step, position }) => {
                    if let Step::Loop { counter, max, .. } = &self.program.steps[step] {
                        let Counter { count, last } = self.counters[*counter];
                        if (*max == UNLIMITED || count < *max) && last != position {
                            self.round(*counter, position);
                            return Some((step + 1, position));
                        }
                    }
                }
                Some(Frame::Slot(..) | Frame::Counter(..)) | None => {}
            }
        }
        None
    }
}
