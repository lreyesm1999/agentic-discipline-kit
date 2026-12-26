//! `integrity.py`: signs in a diff that a gate was weakened, and the protected paths.

use crate::error::Result;
use crate::json::{Json, dict};
use crate::pattern::{IGNORECASE, Pattern, characters};
use crate::text::{after_first, head, split_lines};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

type Named = (&'static str, &'static str);

/// Looked for in every added line.
const PATTERNS: [Named; 7] = [
    (
        "test_skip",
        r"\b(test|describe)\.skip\b|\bxit\b|\bxdescribe\b|pytest\.skip|@Disabled",
    ),
    ("coverage_ignore", r"pragma:\s*no cover|istanbul ignore"),
    ("mutation_disable", r"stryker\s+disable|mutation.*exclude"),
    ("lint_disable", r"eslint-disable"),
    ("type_ignore", r"type:\s*ignore|@ts-ignore"),
    (
        "broad_swallow",
        r"except\s+Exception\s*:\s*(pass|\.\.\.)|catch\s*\([^)]*\)\s*\{\s*\}",
    ),
    (
        "gate_noop",
        concat!(
            r#"["']command["']\s*:\s*(?:["']\s*(true|echo|exit\s+0)|"#,
            r#"\[\s*["']\s*(true|echo))"#
        ),
    ),
];

const GATE_CONFIGURATION_FILES: [&str; 4] =
    ["pyproject.toml", "pytest.ini", "tox.ini", ".coveragerc"];
const GATE_CONFIGURATION_PREFIXES: [&str; 2] = [".github/workflows/", ".agentic/"];
const GENERATED_EVIDENCE_PREFIX: &str = "docs/v2/evidence/";

/// Looked for in the lines added to a gate's configuration.
const GATE_PATTERNS: [Named; 2] = [
    (
        "threshold_change",
        r"(coverage|mutation|threshold|fail-under).{0,40}\d+",
    ),
    (
        "workflow_disable",
        r"\bif\s*:\s*(false|\$\{\{\s*false\s*\}\})|continue-on-error\s*:\s*true",
    ),
];

const ASSERTION: &str = r"\bassert\b|expect\s*\(|Assert\.";
const TEST: &str = r"\bdef\s+test_|\b(test|it)\s*\(";
const GATE: &str = r"\b(run|command|threshold|coverage|mutation|security|protected)\b";

/// A removed test is evidence of weakened verification only while the code it exercised
/// still exists. When the same change deletes that code, the test is retired with it.
const DEFINITION: &str = r"^\s*(?:export\s+)?(?:async\s+)?(?:def|class|function)\s+([A-Za-z_]\w*)";
const CALL: &str = r"([A-Za-z_]\w*)\s*\(";

struct Patterns {
    added: Vec<(&'static str, Pattern)>,
    gate_added: Vec<(&'static str, Pattern)>,
    assertion: Pattern,
    /// The same, but only as it is written in code.
    exact_assertion: Pattern,
    test: Pattern,
    gate: Pattern,
    definition: Pattern,
    call: Pattern,
}

fn patterns() -> &'static Patterns {
    static ALL: OnceLock<Patterns> = OnceLock::new();
    let new = |text, flags| Pattern::new(text, flags).expect("a pattern written here");
    let named = |all: &[Named]| {
        all.iter()
            .map(|(name, text)| (*name, new(text, IGNORECASE)))
            .collect()
    };
    ALL.get_or_init(|| Patterns {
        added: named(&PATTERNS),
        gate_added: named(&GATE_PATTERNS),
        assertion: new(ASSERTION, IGNORECASE),
        exact_assertion: new(ASSERTION, 0),
        test: new(TEST, IGNORECASE),
        gate: new(GATE, IGNORECASE),
        definition: new(DEFINITION, 0),
        call: new(CALL, 0),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrityFinding {
    pub file: Option<String>,
    pub pattern: &'static str,
    pub line: String,
}

impl From<&IntegrityFinding> for Json {
    fn from(finding: &IntegrityFinding) -> Json {
        dict([
            ("file", finding.file.as_ref().map_or(Json::Null, Json::from)),
            ("pattern", finding.pattern.into()),
            ("line", (&finding.line).into()),
        ])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrityAudit {
    pub findings: Vec<IntegrityFinding>,
    pub retired: Vec<IntegrityFinding>,
}

pub fn is_gate_configuration(path: Option<&str>) -> bool {
    path.is_some_and(|path| {
        GATE_CONFIGURATION_FILES.contains(&path)
            || GATE_CONFIGURATION_PREFIXES
                .iter()
                .any(|p| path.starts_with(p))
    })
}

pub fn is_generated_evidence(path: Option<&str>) -> bool {
    path.is_some_and(|path| path.starts_with(GENERATED_EVIDENCE_PREFIX))
}

pub fn is_test_file(path: Option<&str>) -> bool {
    path.is_some_and(|path| path.starts_with("tests/") || path.contains("/tests/"))
}

/// The file of a header: git quotes odd names, and ends one that has spaces with a tab.
fn named<'a>(line: &'a str, mark: &str, side: &str) -> Option<&'a str> {
    let name = line.strip_prefix(mark)?;
    let name = name.strip_suffix('\t').unwrap_or(name);
    match name.strip_prefix('"') {
        Some(quoted) => {
            let inside = quoted.strip_prefix(side)?;
            Some(inside.strip_suffix('"').unwrap_or(inside))
        }
        None => name.strip_prefix(side),
    }
}

/// Pairs each line with the file it belongs to; a deleted file keeps its old path.
fn file_changes(diff: &str) -> Vec<(Option<&str>, &str)> {
    let mut file = None;
    let mut previous = "";
    split_lines(diff)
        .into_iter()
        .map(|line| {
            if let Some(path) = named(line, "+++ ", "b/") {
                file = Some(path);
            } else if line == "+++ /dev/null"
                && let Some(path) = named(previous, "--- ", "a/")
            {
                file = Some(path);
            }
            previous = line;
            (file, line)
        })
        .collect()
}

pub(crate) fn is_added(line: &str) -> bool {
    line.starts_with('+') && !line.starts_with("+++")
}

fn is_removed(line: &str) -> bool {
    line.starts_with('-') && !line.starts_with("---")
}

/// `audit_diff`: without looking at the repository, so no test counts as retired.
pub fn audit_diff(diff: &str) -> Vec<IntegrityFinding> {
    match audit_changes(diff, |_| Ok(true)) {
        Ok(audit) => audit.findings,
        Err(_) => unreachable!("the answer above is never an error"),
    }
}

struct Removal {
    text: Vec<char>,
    position: usize,
}

/// Which calls lead to code that this change deleted.
struct Deleted<'a, F> {
    removed: HashSet<String>,
    added: HashSet<String>,
    gone: HashMap<String, bool>,
    still_defined: F,
    call: &'a Pattern,
}

impl<F: FnMut(&str) -> Result<bool>> Deleted<'_, F> {
    fn is_called_in(&mut self, line: &[char]) -> Result<bool> {
        for call in self.call.find_all(line) {
            let name = call.group(line, 1).unwrap_or_default();
            if !self.removed.contains(&name) || self.added.contains(&name) {
                continue;
            }
            let gone = match self.gone.get(&name) {
                Some(gone) => *gone,
                None => {
                    let gone = !(self.still_defined)(&name)?;
                    self.gone.insert(name, gone);
                    gone
                }
            };
            if gone {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `_test_is_retired`: every assertion the test lost calls deleted code. Its body is
    /// the removed lines that directly follow it, up to the next removed test.
    fn retires_test(&mut self, start: usize, removals: &[Removal]) -> Result<bool> {
        let patterns = patterns();
        let mut end = start + 1;
        while removals.get(end).is_some_and(|next| {
            next.position == removals[end - 1].position + 1 && !patterns.test.is_match(&next.text)
        }) {
            end += 1;
        }
        let mut asserted = false;
        for removal in &removals[start..end] {
            if patterns.assertion.is_match(&removal.text) {
                asserted = true;
                if !self.is_called_in(&removal.text)? {
                    return Ok(false);
                }
            }
        }
        Ok(asserted)
    }
}

/// `audit_changes`; `still_defined` answers whether the repository defines a name.
pub fn audit_changes(
    diff: &str,
    still_defined: impl FnMut(&str) -> Result<bool>,
) -> Result<IntegrityAudit> {
    let patterns = patterns();
    let changes = file_changes(diff);
    let mut updated_assertions = HashSet::new();
    let mut deleted = Deleted {
        removed: HashSet::new(),
        added: HashSet::new(),
        gone: HashMap::new(),
        still_defined,
        call: &patterns.call,
    };
    for (file, line) in &changes {
        if !is_added(line) && !is_removed(line) {
            continue;
        }
        let text = characters(after_first(line));
        let definition = patterns.definition.match_start(&text);
        let name = definition.and_then(|found| found.group(&text, 1));
        if is_added(line) {
            deleted.added.extend(name);
            if is_test_file(*file) && patterns.exact_assertion.is_match(&text) {
                updated_assertions.insert(*file);
            }
        } else if !is_test_file(*file) {
            deleted.removed.extend(name);
        }
    }

    let mut findings = Vec::new();
    // The findings that a deletion may excuse: which one, and which removed line.
    let mut candidates = Vec::new();
    let mut removals = Vec::new();
    for (position, (file, line)) in changes.iter().enumerate() {
        let content = after_first(line);
        let finding = |pattern| IntegrityFinding {
            file: file.map(str::to_owned),
            pattern,
            line: head(content, 500).to_owned(),
        };
        if is_added(line) {
            let text = characters(content);
            let gate: &[_] = if is_gate_configuration(*file) {
                &patterns.gate_added
            } else {
                &[]
            };
            for (name, pattern) in patterns.added.iter().chain(gate) {
                if pattern.is_match(&text) {
                    findings.push(finding(name));
                }
            }
        } else if !is_removed(line) || is_generated_evidence(*file) {
            continue;
        } else if is_test_file(*file) {
            let text = characters(content);
            if !updated_assertions.contains(file) && patterns.assertion.is_match(&text) {
                candidates.push((findings.len(), removals.len()));
                findings.push(finding("assertion_removed"));
            }
            if patterns.test.is_match(&text) {
                candidates.push((findings.len(), removals.len()));
                findings.push(finding("test_removed"));
            }
            removals.push(Removal { text, position });
        } else if is_gate_configuration(*file) && patterns.gate.is_match(&characters(content)) {
            findings.push(finding("gate_removed"));
        }
    }

    let mut excused = HashSet::new();
    for (finding, removal) in candidates {
        let retired = if findings[finding].pattern == "assertion_removed" {
            deleted.is_called_in(&removals[removal].text)?
        } else {
            deleted.retires_test(removal, &removals)?
        };
        if retired {
            excused.insert(finding);
        }
    }
    let (retired, findings): (Vec<_>, Vec<_>) = findings
        .into_iter()
        .enumerate()
        .partition(|(index, _)| excused.contains(index));
    let plain = |found: Vec<(usize, IntegrityFinding)>| found.into_iter().map(|f| f.1).collect();
    Ok(IntegrityAudit {
        findings: plain(findings),
        retired: plain(retired),
    })
}

const PROTECTED_PREFIXES: [&str; 8] = [
    ".agentic/",
    "specs/",
    "acceptance/",
    "architecture/",
    "policies/",
    "schemas/",
    "skills/",
    ".github/workflows/",
];
const PROTECTED_FILES: [&str; 3] = ["AGENTS.md", "MASTER_PROMPT.md", "agentic.config.json"];

/// The check of `cli.command_protected`: which changed files are contracts.
pub fn protected_changes(files: &[String]) -> Vec<String> {
    files
        .iter()
        .map(|path| path.replace('\\', "/"))
        .filter(|path| {
            PROTECTED_FILES.contains(&path.as_str())
                || PROTECTED_PREFIXES.iter().any(|p| path.starts_with(p))
        })
        .collect()
}
