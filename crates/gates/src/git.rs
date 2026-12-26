//! `common.run_git` and `common.changed_files`.

use crate::error::{GateError, Result, refuse};
use crate::files;
use crate::process::start_failure;
use crate::text::{strip, translate};
use std::path::Path;
use std::process::Command;

pub const GIT_UNAVAILABLE: &str =
    "git is not installed or not on PATH; install git and run the command again";

/// The answers are read by the gates, so the person's settings must not change their form: a
/// quoted name such as `"specs/\303\261.md"` would not be recognised as a protected path.
const FORM: [&str; 3] = [
    "core.quotePath=false",
    "diff.noprefix=false",
    "diff.mnemonicPrefix=false",
];

fn output(arguments: &[&str], folder: Option<&Path>) -> Result<std::process::Output> {
    let mut command = Command::new("git");
    for form in FORM {
        command.args(["-c", form]);
    }
    command.args(arguments);
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    command.output().map_err(|error| {
        // A missing working folder gives the same error; only a missing git is this one.
        if error.kind() == std::io::ErrorKind::NotFound && files::which("git").is_none() {
            GateError::Agentic(GIT_UNAVAILABLE.to_owned())
        } else {
            GateError::Other(start_failure(&error, "git", folder))
        }
    })
}

/// The output of git, or what it said when it failed.
pub fn run_git(arguments: &[&str], folder: Option<&Path>) -> Result<String> {
    let output = output(arguments, folder)?;
    let text = |bytes: &[u8]| translate(&String::from_utf8_lossy(bytes));
    if output.status.success() {
        return Ok(text(&output.stdout));
    }
    let said = text(&output.stderr);
    match strip(&said) {
        "" => refuse("git command failed"),
        said => refuse(said),
    }
}

/// Git would read a base that starts with a dash as an option, such as one that writes a file.
fn is_a_revision(base_ref: &str) -> Result<()> {
    if base_ref.starts_with('-') {
        return refuse(format!("{base_ref} is not a revision"));
    }
    Ok(())
}

pub fn changed_files(base_ref: &str, folder: Option<&Path>) -> Result<Vec<String>> {
    is_a_revision(base_ref)?;
    // A renamed file changed in both places: the old one may be protected.
    let listing = ["diff", "--name-only", "-z", "--no-renames", base_ref, "--"];
    let output = run_git(&listing, folder)?;
    let names = output.split('\0').filter(|name| !name.is_empty());
    Ok(names.map(str::to_owned).collect())
}

/// The diff every gate reads.
pub fn diff(base_ref: &str, folder: Option<&Path>) -> Result<String> {
    is_a_revision(base_ref)?;
    run_git(&["diff", "--unified=0", base_ref, "--"], folder)
}

/// `cli._defined_in_repository`: whether a tracked file still defines `name`. What git
/// cannot answer counts as defined, which only makes the audit stricter.
pub fn defined_in_repository(name: &str) -> Result<bool> {
    let pattern =
        format!("(^|[^A-Za-z0-9_])(def|class|function)[[:space:]]+{name}([^A-Za-z0-9_]|$)");
    // Several threads of `git grep` crash now and then on some builds of git.
    let arguments = ["grep", "--threads=1", "--quiet", "-E", &pattern, "--", ":/"];
    Ok(output(&arguments, None)?.status.code() != Some(1))
}
