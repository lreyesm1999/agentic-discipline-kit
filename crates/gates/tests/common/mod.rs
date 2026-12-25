//! Shared by the differential tests: the seeded generator and the Python oracle.
//!
//!   ADK_ORACLE_PYTHON  interpreter (default `python3`)
//!   ADK_ORACLE_ROOT    folder of v2, from `xtask oracle` (default `.oracle`)
//!   ADK_DIFF_SEED      generator seed (default 210)
//!   ADK_DIFF_CASES     cases per kind (default 300)
//! A missing interpreter fails the test: an unavailable oracle is not a pass.

use serde_json::Value;
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// SplitMix64: small, seeded and identical on every platform.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// True once in `n` times.
    pub fn once_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    pub fn text(&mut self, fragments: &[&str], max: usize) -> String {
        let count = self.below(max + 1);
        (0..count).map(|_| *self.pick(fragments)).collect()
    }
}

pub fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

pub fn cases() -> usize {
    setting("ADK_DIFF_CASES", 300) as usize
}

pub fn rng() -> Rng {
    Rng(setting("ADK_DIFF_SEED", 210))
}

struct Pipes {
    child: Child,
    requests: ChildStdin,
    answers: BufReader<ChildStdout>,
}

/// `scripts/gates_oracle.py`, kept running.
pub struct Oracle(RefCell<Pipes>);

impl Oracle {
    pub fn start() -> Oracle {
        let python = std::env::var("ADK_ORACLE_PYTHON").unwrap_or_else(|_| "python3".into());
        let root = std::env::var("ADK_ORACLE_ROOT")
            .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../.oracle").into());
        let mut child = Command::new(&python)
            .arg(format!("{root}/scripts/gates_oracle.py"))
            .env("PYTHONPATH", format!("{root}/src"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("cannot start the oracle with `{python}`: {e}"));
        let requests = child.stdin.take().expect("stdin");
        let answers = BufReader::new(child.stdout.take().expect("stdout"));
        Oracle(RefCell::new(Pipes {
            child,
            requests,
            answers,
        }))
    }

    pub fn ask(&self, request: &Value) -> Value {
        let mut pipes = self.0.borrow_mut();
        writeln!(pipes.requests, "{request}").expect("the oracle reads");
        let mut line = String::new();
        pipes
            .answers
            .read_line(&mut line)
            .expect("the oracle answers");
        serde_json::from_str(&line)
            .unwrap_or_else(|e| panic!("the oracle failed ({e}) on {request}"))
    }
}

impl Drop for Oracle {
    fn drop(&mut self) {
        let pipes = self.0.get_mut();
        let _ = pipes.child.kill();
        let _ = pipes.child.wait();
    }
}

/// Collects what differs, and fails at the end with the first of it.
#[derive(Default)]
pub struct Differences {
    pub compared: usize,
    found: Vec<String>,
}

impl Differences {
    pub fn compare<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, python: &T, rust: &T) {
        self.compared += 1;
        if python != rust {
            let (python, rust) = (format!("{python:?}"), format!("{rust:?}"));
            let same = python.chars().zip(rust.chars()).take_while(|(a, b)| a == b);
            let from = same.count().saturating_sub(150);
            let around = |text: &str| text.chars().skip(from).take(400).collect::<String>();
            self.found.push(format!(
                "{what}\n  python {}\n  rust   {}",
                around(&python),
                around(&rust)
            ));
        }
    }

    pub fn finish(self, name: &str) {
        eprintln!(
            "{name}: {} comparisons, {} differences",
            self.compared,
            self.found.len()
        );
        let shown: Vec<String> = self.found.iter().take(12).cloned().collect();
        assert!(
            self.found.is_empty(),
            "{} of {} differ:\n{}",
            self.found.len(),
            self.compared,
            shown.join("\n")
        );
    }
}
