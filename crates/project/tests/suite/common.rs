//! The oracle, and a small seeded generator.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub struct Oracle {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Oracle {
    pub fn start() -> Oracle {
        let python = std::env::var("ADK_ORACLE_PYTHON").unwrap_or_else(|_| "python3".into());
        let root = std::env::var("ADK_ORACLE_ROOT")
            .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../.oracle").into());
        let corrected = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corrected").to_owned();
        let path = std::env::join_paths([corrected, format!("{root}/src")]).expect("a path");
        let mut child = Command::new(&python)
            .arg(format!("{root}/scripts/project_oracle.py"))
            .env("PYTHONPATH", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("cannot start the oracle with `{python}`: {error}"));
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().expect("a pipe"));
        let mut oracle = Oracle {
            child,
            input,
            output,
        };
        oracle.ask(&json!({"op": "version", "version": adk_project::VERSION}));
        oracle
    }

    pub fn ask(&mut self, request: &Value) -> Value {
        let input = self.input.as_mut().expect("a pipe");
        writeln!(input, "{request}").expect("the oracle listens");
        let mut line = String::new();
        self.output
            .read_line(&mut line)
            .expect("the oracle answers");
        serde_json::from_str(&line).unwrap_or_else(|error| panic!("{error} for {request}"))
    }
}

impl Drop for Oracle {
    fn drop(&mut self) {
        drop(self.input.take());
        let _ = self.child.wait();
    }
}

pub fn setting(name: &str, default: u64) -> u64 {
    let given = std::env::var(name).ok();
    given.map_or(default, |value| value.parse().expect("a number"))
}

/// SplitMix64: small, seeded and the same everywhere.
pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % limit as u64) as usize
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    /// Up to `most` pieces, one after the other.
    pub fn text(&mut self, pieces: &[&str], most: usize) -> String {
        let count = self.below(most + 1);
        (0..count).map(|_| *self.pick(pieces)).collect()
    }
}

/// Equal texts, or the first line that differs and not two whole reports.
#[track_caller]
pub fn same(ours: &str, theirs: &str, context: &str) {
    if ours == theirs {
        return;
    }
    if ours.len() < 5000 {
        eprintln!("--- Rust\n{ours}\n--- Python\n{theirs}");
    }
    let (mut mine, mut other) = (ours.lines(), theirs.lines());
    for number in 1.. {
        let (a, b) = (mine.next(), other.next());
        let pairs = a
            .unwrap_or_default()
            .chars()
            .zip(b.unwrap_or_default().chars());
        let equal = pairs.take_while(|(a, b)| a == b).count();
        let short = |line: Option<&str>| -> Option<String> {
            Some(
                line?
                    .chars()
                    .skip(equal.saturating_sub(60))
                    .take(300)
                    .collect(),
            )
        };
        assert!(
            a == b && a.is_some(),
            "{context}\nline {number}\n  Rust   {:?}\n  Python {:?}\n  then {:?}",
            short(a),
            short(b),
            short(other.next())
        );
    }
}
