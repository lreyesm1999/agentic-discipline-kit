//! `risk.py`: how much a change can break.

use crate::error::{GateError, Result};
use crate::files::load_object;
use crate::integrity::is_added;
use crate::json::{Json, dict};
use crate::text::{after_first, repr, split_lines};
use std::path::Path;

pub const FACTORS: [&str; 10] = [
    "auth",
    "money",
    "migration",
    "public_api",
    "concurrency",
    "security",
    "architecture",
    "infra",
    "destructive",
    "crypto",
];

/// The weight of each factor, in that order.
pub type Weights = [i128; 10];

pub const WEIGHTS: Weights = [25, 30, 22, 18, 18, 22, 14, 12, 25, 25];

/// What names each factor, in lowercase text.
const WORDS: [&[&str]; 10] = [
    &[
        "auth",
        "permission",
        "role",
        "policy",
        "jwt",
        "oauth",
        "session",
    ],
    &[
        "payment", "billing", "invoice", "balance", "ledger", "pnl", "price", "money", "wallet",
    ],
    &[
        "migration",
        "schema",
        "prisma",
        "alembic",
        "ef migrations",
        "ddl",
    ],
    &[
        "api/",
        "controller",
        "route",
        "endpoint",
        "openapi",
        "graphql",
    ],
    &[
        "lock",
        "mutex",
        "semaphore",
        "transaction",
        "concurr",
        "race",
        "async",
    ],
    &[
        "security", "secret", "token", "password", "sanitize", "encrypt", "decrypt",
    ],
    &["domain/", "core/", "infrastructure/", "architecture"],
    &[
        "docker",
        "kubernetes",
        "terraform",
        "deploy",
        "ci/",
        "github/workflows",
    ],
    &["delete", "drop", "truncate", "purge", "destroy"],
    &["crypto", "cipher", "hash", "signature", "rsa", "aes"],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Low,
    Standard,
    High,
    Critical,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Low, Level::Standard, Level::High, Level::Critical];

    pub fn as_str(self) -> &'static str {
        match self {
            Level::Low => "LOW",
            Level::Standard => "STANDARD",
            Level::High => "HIGH",
            Level::Critical => "CRITICAL",
        }
    }

    pub fn parse(name: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|level| level.as_str() == name)
    }
}

pub fn level_at_least(level: Level, threshold: Level) -> bool {
    level >= threshold
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RiskAssessment {
    pub score: i128,
    pub level: Level,
    pub files_changed: usize,
    pub factors: [bool; 10],
}

impl From<&RiskAssessment> for Json {
    fn from(risk: &RiskAssessment) -> Json {
        let factors = FACTORS.iter().zip(risk.factors);
        let factors = factors.map(|(name, hit)| ((*name).to_owned(), Json::Bool(hit)));
        dict([
            ("score", Json::Int(risk.score)),
            ("level", risk.level.as_str().into()),
            ("files_changed", Json::Int(risk.files_changed as i128)),
            ("factors", Json::Dict(factors.collect())),
        ])
    }
}

pub fn load_risk_weights(path: &Path) -> Result<Weights> {
    let raw = load_object(path, "risk weights")?.json;
    let mut weights = WEIGHTS;
    for (name, weight) in FACTORS.iter().zip(weights.iter_mut()) {
        *weight = match raw.get(name) {
            Some(Json::Int(value @ 0..)) => *value,
            // `True` and `False` are integers in Python.
            Some(Json::Bool(value)) => i128::from(*value),
            // Far more than the highest score there is.
            Some(Json::Big(digits)) if !digits.starts_with('-') => i128::MAX,
            _ => {
                return Err(GateError::Other(format!(
                    "risk weight {} must be a non-negative integer",
                    repr(name)
                )));
            }
        };
    }
    Ok(weights)
}

pub fn assess_risk(diff: &str, files: &[String], weights: &Weights) -> RiskAssessment {
    let added = split_lines(diff).into_iter().filter(|line| is_added(line));
    let text: Vec<&str> = files
        .iter()
        .map(String::as_str)
        .chain(added.map(after_first))
        .collect();
    let text = text.join("\n").to_lowercase();
    let factors = WORDS.map(|words| words.iter().any(|word| text.contains(word)));
    let score = factors
        .iter()
        .zip(weights)
        .filter(|(hit, _)| **hit)
        .fold((files.len() as i128 * 2).min(20), |score, (_, weight)| {
            score.saturating_add(*weight)
        })
        .min(100);
    let level = match score {
        ..15 => Level::Low,
        15..40 => Level::Standard,
        40..75 => Level::High,
        _ => Level::Critical,
    };
    RiskAssessment {
        score,
        level,
        files_changed: files.len(),
        factors,
    }
}
