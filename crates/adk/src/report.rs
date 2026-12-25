//! What the commands that work on a project have in common: their options, their exit codes
//! and how they print. What they print may come from anyone, so nothing gets to a terminal
//! without passing through [`printable`] or [`printable_json`].

use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use adk_assurance_plane::StoreError;
use adk_skills::SkillError;
use clap::Args;
use serde_json::{Value, json};

const FAILED: u8 = 1;
/// Files or skills conflict, or installed files are not as they were left.
pub const CONFLICT: u8 = 3;
const NOT_APPROVED: u8 = 4;
const RECOVERY_NEEDED: u8 = 5;

#[derive(Args)]
pub struct Common {
    /// The project to work on.
    #[arg(long, global = true, value_name = "DIR", default_value = ".")]
    project: PathBuf,
    /// Print one JSON object instead of text.
    #[arg(long, global = true)]
    json: bool,
}

impl Common {
    /// Runs a command on the project and prints its report.
    pub fn answer<E: Into<Failure>>(
        &self,
        command: &str,
        work: impl FnOnce(&mut Report, &Path) -> Result<(), E>,
    ) -> ExitCode {
        let mut report = Report::new(command);
        let done = directory(&self.project)
            .and_then(|project| work(&mut report, &project).map_err(Into::into));
        if let Err(error) = done {
            report = Report::new(command);
            report.fail(error);
        }
        match print(&report, self.json) {
            Ok(()) => ExitCode::from(report.code),
            Err(error) => {
                eprintln!("adk: {error}");
                ExitCode::FAILURE
            }
        }
    }
}

fn directory(project: &Path) -> Result<PathBuf, Failure> {
    let unreadable = |message| Failure {
        code: "UNREADABLE",
        message,
    };
    if !project.is_dir() {
        let message = format!("{} is not a directory", project.display());
        return Err(unreadable(message));
    }
    std::path::absolute(project).map_err(|error| unreadable(error.to_string()))
}

/// The refusal of an engine, or a failure under it.
pub struct Failure {
    pub code: &'static str,
    pub message: String,
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl From<SkillError> for Failure {
    fn from(error: SkillError) -> Self {
        Self {
            code: error.code,
            message: error.message,
        }
    }
}

impl From<StoreError> for Failure {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Control(refusal) => Self {
                code: refusal.code,
                message: refusal.message,
            },
            // The name the MCP server gives to the same failures.
            other => Self {
                code: "OPERATION_FAILED",
                message: other.to_string(),
            },
        }
    }
}

/// What a command prints: a JSON object, or lines that may hold untrusted text.
#[derive(Default)]
pub struct Report {
    pub value: Value,
    pub lines: Vec<String>,
    /// Why the plan was not carried out, or cannot be.
    error: Option<Failure>,
    pub code: u8,
}

impl Report {
    fn new(command: &str) -> Self {
        Self {
            value: json!({"format": 1, "command": command}),
            ..Self::default()
        }
    }

    pub fn line(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
    }

    pub fn list(&mut self, title: &str, items: &[String]) {
        if !items.is_empty() {
            self.line(format!("{title}: {}", items.join(", ")));
        }
    }

    pub fn fail(&mut self, error: impl Into<Failure>) {
        let error = error.into();
        self.code = code(&error);
        self.value["error"] = json!({
            "code": error.code, "message": error.message, "hint": hint(error.code),
        });
        self.error = Some(error);
    }
}

/// Text as it is, and anything else as JSON.
pub fn plain(value: &Value) -> String {
    value.as_str().map_or(value.to_string(), String::from)
}

/// A name of something, as an id or a type. Agents and exports choose some of them, so one that
/// could pass for a sentence of ADK is quoted.
pub fn word(value: &Value) -> String {
    let is_plain = |text: &str| {
        let part = |c: char| c.is_ascii_alphanumeric() || "-_.:/@#+".contains(c);
        !text.is_empty() && text.chars().all(part)
    };
    match value.as_str() {
        Some(text) if is_plain(text) => text.to_owned(),
        _ => value.to_string(),
    }
}

pub fn entries(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub fn joined(value: &Value) -> String {
    let words: Vec<String> = entries(value).iter().map(plain).collect();
    words.join(", ")
}

fn print(report: &Report, json: bool) -> io::Result<()> {
    let mut output = io::stdout().lock();
    if json {
        return writeln!(output, "{}", printable_json(&report.value));
    }
    for line in &report.lines {
        writeln!(output, "{}", printable(line))?;
    }
    if let Some(error) = &report.error {
        eprintln!("adk: {}", printable(&error.to_string()));
        if let Some(hint) = hint(error.code) {
            eprintln!("{hint}");
        }
    }
    Ok(())
}

/// Characters that move the cursor, change colours, hide text or reorder it.
fn is_unprintable(character: char) -> bool {
    character.is_control()
        || matches!(character,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// `text` on one line, with every unprintable character spelled out.
fn printable(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    for character in text.chars() {
        if is_unprintable(character) {
            clean.extend(character.escape_unicode());
        } else {
            clean.push(character);
        }
    }
    clean
}

/// JSON may go to a terminal too. Outside ASCII, characters only occur inside strings.
fn printable_json(value: &Value) -> String {
    let mut clean = String::new();
    for character in value.to_string().chars() {
        if is_unprintable(character) {
            for unit in character.encode_utf16(&mut [0; 2]) {
                clean.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            clean.push(character);
        }
    }
    clean
}

fn code(error: &Failure) -> u8 {
    match error.code {
        "PLAN_HAS_CONFLICTS" | "SKILL_CONFLICT" | "RECOVERY_BLOCKED" => CONFLICT,
        "NOT_APPROVED" => NOT_APPROVED,
        "RECOVERY_NEEDED" => RECOVERY_NEEDED,
        _ => FAILED,
    }
}

fn hint(code: &str) -> Option<&'static str> {
    Some(match code {
        "RECOVERY_NEEDED" => {
            "An operation on this project is still running or was cut short, so its files may be \
             half changed. If no other adk is running, run `adk skills recover`: it goes back to \
             the state before that operation or, if all its changes were made, completes it."
        }
        "RECOVERY_BLOCKED" => {
            "Someone changed those files after the interruption, and nothing was touched. Move \
             them out of the project and run `adk skills recover` again."
        }
        "NOT_APPROVED" => {
            "Read the files of the skills, then repeat the command with --approve and the \
             approval digest of the plan. If a file changes, so does the digest."
        }
        "NO_DESTINATION" => "Say where with --agent or --destination.",
        "PLAN_HAS_CONFLICTS" => {
            "Those files are not adk's to replace. Move, delete or restore them and try again."
        }
        "STALE_PLAN" => "The project changed while planning. Try again.",
        "INVALID_SOURCE" => "Say where the export was made with --repo and --commit.",
        "CONTEXT_BUDGET" => {
            "What is mandatory is never cut. Repeat with a --budget of at least that size, or \
             have the owner retire rules that no longer hold."
        }
        "INVALID_ANSWER" => "`adk questions` has the options, and says which take a --text.",
        "STALE_ANSWER" => {
            "Read it again with `adk questions --question QUESTION` and use the fingerprint it has \
             now. If no question has that id, it is settled or no \
             longer applies."
        }
        "ANSWER_NOT_SHOWN" => "To say the same yourself, choose it with --option.",
        "BUSY" => "Wait until it ends and try again.",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unprintable_characters_are_spelled_out() {
        let hostile = "a\u{1b}[2J\r\n\t\u{7f}\u{9b}\u{202e}\u{200b}\u{e0041}é漢";
        let clean = r"a\u{1b}[2J\u{d}\u{a}\u{9}\u{7f}\u{9b}\u{202e}\u{200b}\u{e0041}é漢";
        assert_eq!(printable(hostile), clean);
        let value = json!({ hostile: [hostile] });
        let printed = printable_json(&value);
        assert!(!printed.chars().any(is_unprintable), "{printed}");
        assert_eq!(serde_json::from_str::<Value>(&printed).unwrap(), value);
    }
}
