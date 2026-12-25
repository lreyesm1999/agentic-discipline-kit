//! Chores of this repository. From its root:
//!
//! - `cargo run --manifest-path crates/xtask/Cargo.toml -- check` verifies that the files a
//!   release needs are there, that its versions agree and that `MANIFEST.json` is current.
//! - `... -- manifest` writes `MANIFEST.json` again.
//! - `... -- test [CRATE...]` checks the format, the lints and the tests of every crate, or of
//!   the ones named.
//! - `... -- release v1.2.3` verifies that everything a release of that tag contains has its
//!   version.
//! - `... -- oracle` takes the last version in Python from the history into `.oracle/`, where
//!   the tests that compare with it look for it.
//!
//! The manifest is of the files as Git has them staged, so neither the line ends of a checkout
//! nor files that Git ignores can change it.

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::error::Error;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, ExitCode, Stdio};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const MANIFEST: &str = "MANIFEST.json";
/// The last commit with the implementation in Python.
const PYTHON: &str = "dc1056b2b298c8e75501b9fc0e03d8b72ec3f936";
const ORACLE: &str = ".oracle";
const DISCIPLINE_SKILLS: usize = 20;
const REQUIRED: [&str; 20] = [
    "README.md",
    "LICENSE",
    "CONTRIBUTING.md",
    "CODE_OF_CONDUCT.md",
    "SECURITY.md",
    "SUPPORT.md",
    "GOVERNANCE.md",
    "CHANGELOG.md",
    "AGENTS.md",
    "MASTER_PROMPT.md",
    "GITHUB_SETUP.md",
    ".github/pull_request_template.md",
    ".github/dependabot.yml",
    ".github/CODEOWNERS",
    ".github/workflows/ci.yml",
    ".github/workflows/security.yml",
    "schemas/agentic-config.schema.json",
    "config/self-quality.json",
    "specs/PROD-001.md",
    "acceptance/production-hardening.feature",
];

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["check"] => check(),
        ["manifest"] => write_manifest(),
        ["release", tag] => release(tag),
        ["oracle"] => oracle(),
        ["test", ref crates @ ..] => test(crates),
        _ => Err("usage: xtask check | manifest | test [CRATE...] | release TAG | oracle".into()),
    };
    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("xtask: {error}");
            ExitCode::from(2)
        }
    }
}

fn git(arguments: &[&str]) -> Result<bool> {
    // With its own index, what is staged does not change.
    let index = std::env::current_dir()?.join(ORACLE).join(".index");
    let mut command = Command::new("git");
    let command = command.args(arguments).env("GIT_INDEX_FILE", index);
    Ok(command.status()?.success())
}

fn oracle() -> Result<bool> {
    fs::create_dir_all(ORACLE)?;
    let known = Command::new("git")
        .args(["cat-file", "-e", &format!("{PYTHON}^{{commit}}")])
        .stderr(Stdio::null())
        .status()?
        .success();
    // A shallow checkout does not have it.
    let done = (known || git(&["fetch", "--quiet", "--depth=1", "origin", PYTHON])?)
        && git(&["read-tree", PYTHON])?
        && git(&[
            "checkout-index",
            "--all",
            "--force",
            &format!("--prefix={ORACLE}/"),
        ])?;
    if done {
        println!("{ORACLE}: {PYTHON}");
    }
    Ok(done)
}

/// The folders of `crates/`, in order. Each one is a project of its own.
fn crates() -> Result<Vec<String>> {
    let mut names = Vec::new();
    for folder in fs::read_dir("crates")? {
        let folder = folder?;
        if folder.path().join("Cargo.toml").is_file() {
            names.push(folder.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// Every crate is checked to the end, whatever failed before.
fn test(named: &[&str]) -> Result<bool> {
    let all = crates()?;
    if let Some(unknown) = named
        .iter()
        .find(|name| !all.iter().any(|one| one == *name))
    {
        return Err(format!("there is no crate {unknown}").into());
    }
    let mut failed = Vec::new();
    for name in &all {
        if !named.is_empty() && !named.contains(&name.as_str()) {
            continue;
        }
        let manifest = format!("crates/{name}/Cargo.toml");
        for (what, arguments) in [
            ("format", &["fmt", "--check"][..]),
            ("lint", &["clippy", "--locked", "--all-targets"]),
            ("test", &["test", "--locked", "--no-fail-fast"]),
        ] {
            println!("== {name}: {what}");
            let mut cargo = Command::new("cargo");
            cargo.args(arguments).args(["--manifest-path", &manifest]);
            if what == "lint" {
                cargo.args(["--", "-D", "warnings"]);
            }
            if !cargo.status()?.success() {
                failed.push(format!("{name}: {what}"));
            }
        }
    }
    for failure in &failed {
        println!("FAILED {failure}");
    }
    println!("{}", if failed.is_empty() { "PASS" } else { "FAIL" });
    Ok(failed.is_empty())
}

/// Every staged file with its content, in the order of the paths' bytes.
fn staged() -> Result<Vec<(String, Vec<u8>)>> {
    let listed = Command::new("git")
        .args(["ls-files", "-z", "--stage"])
        .output()?;
    if !listed.status.success() {
        return Err(String::from_utf8_lossy(&listed.stderr).into());
    }
    let mut entries = Vec::new();
    for line in String::from_utf8(listed.stdout)?.split_terminator('\0') {
        let (head, path) = line.split_once('\t').ok_or("git answered something else")?;
        let object = head
            .split(' ')
            .nth(1)
            .ok_or("git answered something else")?;
        entries.push((path.to_owned(), object.to_owned()));
    }
    entries.sort();
    let mut reader = Command::new("git")
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut ask = reader.stdin.take().ok_or("git has no input")?;
    let mut answers = BufReader::new(reader.stdout.take().ok_or("git has no output")?);
    let mut files = Vec::new();
    for (path, object) in entries {
        writeln!(ask, "{object}")?;
        ask.flush()?;
        let mut head = String::new();
        answers.read_line(&mut head)?;
        let size: usize = head
            .trim_end()
            .rsplit(' ')
            .next()
            .and_then(|size| size.parse().ok())
            .ok_or_else(|| format!("{path}: {head}"))?;
        // The content is followed by one line end.
        let mut content = vec![0; size + 1];
        answers.read_exact(&mut content)?;
        content.pop();
        files.push((path, content));
    }
    drop(ask);
    reader.wait()?;
    Ok(files)
}

fn version() -> Result<String> {
    Ok(fs::read_to_string("VERSION")?.trim().to_owned())
}

fn manifest() -> Result<Value> {
    let files = staged()?.into_iter().filter(|(path, _)| path != MANIFEST);
    let files: Vec<Value> = files
        .map(|(path, content)| {
            let hash = Sha256::digest(&content);
            let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
            json!({"path": path, "sha256": hash, "bytes": content.len()})
        })
        .collect();
    Ok(json!({"name": "agentic-discipline-kit", "version": version()?, "files": files}))
}

fn write_manifest() -> Result<bool> {
    let manifest = manifest()?;
    let text = serde_json::to_string_pretty(&manifest)? + "\n";
    fs::write(MANIFEST, text)?;
    let count = manifest["files"].as_array().map_or(0, Vec::len);
    println!("{MANIFEST}: {count} files");
    Ok(true)
}

/// The paths whose entries differ between two manifests.
fn differences(recorded: &Value, current: &Value) -> Vec<String> {
    let by_path = |manifest: &Value| -> Map<String, Value> {
        let files = manifest["files"].as_array().into_iter().flatten();
        files
            .map(|entry| {
                let path = entry["path"].as_str().unwrap_or_default();
                (path.to_owned(), entry.clone())
            })
            .collect()
    };
    let (recorded, current) = (by_path(recorded), by_path(current));
    let mut found: Vec<String> = Vec::new();
    for (path, entry) in &current {
        match recorded.get(path) {
            None => found.push(format!("not recorded: {path}")),
            Some(known) if known != entry => found.push(format!("changed: {path}")),
            Some(_) => {}
        }
    }
    let gone = recorded.keys().filter(|path| !current.contains_key(*path));
    found.extend(gone.map(|path| format!("missing: {path}")));
    found
}

/// The version that a JSON document has at `pointer`.
fn version_in(path: &'static str, pointer: &str) -> Result<(&'static str, String)> {
    let document: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let version = document.pointer(pointer).and_then(Value::as_str);
    let version = version.ok_or_else(|| format!("{path} has no version at {pointer}"))?;
    Ok((path, version.to_owned()))
}

/// The versions of what is published, which always agree. The npm launcher downloads the
/// release of its own version.
fn versions() -> Result<Vec<(&'static str, String)>> {
    Ok(vec![
        ("VERSION", version()?),
        version_in("packaging/npm/package.json", "/version")?,
        version_in(
            "packaging/claude-plugin/.claude-plugin/plugin.json",
            "/version",
        )?,
        version_in(".claude-plugin/marketplace.json", "/plugins/0/version")?,
    ])
}

/// The program prints the version of its crate, which may be ahead until it is released.
fn release(tag: &str) -> Result<bool> {
    let mut versions = versions()?;
    for path in ["crates/cli/Cargo.toml", "crates/project/Cargo.toml"] {
        let cargo = fs::read_to_string(path)?;
        let version = cargo
            .lines()
            .find_map(|line| line.strip_prefix("version = \""))
            .and_then(|rest| rest.strip_suffix('"'))
            .ok_or_else(|| format!("{path} has no version"))?;
        versions.push((path, version.to_owned()));
    }
    let expected = tag.strip_prefix('v').ok_or("a tag starts with v")?;
    versions.retain(|(_, version)| version != expected);
    for (path, version) in &versions {
        println!("{path} is {version}, and the tag is {tag}");
    }
    println!("{}", if versions.is_empty() { "PASS" } else { "FAIL" });
    Ok(versions.is_empty())
}

fn check() -> Result<bool> {
    let mut problems: Vec<String> = REQUIRED
        .iter()
        .filter(|path| !fs::exists(path).unwrap_or(false))
        .map(|path| format!("a required file is missing: {path}"))
        .collect();
    let skills = fs::read_dir("skills")?
        .filter_map(std::result::Result::ok)
        .filter(|folder| folder.path().join("SKILL.md").is_file())
        .count();
    if skills != DISCIPLINE_SKILLS {
        problems.push(format!("skills/ has {skills} and not {DISCIPLINE_SKILLS}"));
    }
    let versions = versions()?;
    if versions
        .iter()
        .any(|(_, version)| *version != versions[0].1)
    {
        problems.push(format!("the versions differ: {versions:?}"));
    }
    let workflow = fs::read_to_string(".github/workflows/agentic-integrity.yml")?;
    if !workflow.contains("agentic-discipline protected") {
        problems.push("agentic-integrity.yml does not check the protected paths".into());
    }
    let recorded: Value = serde_json::from_str(&fs::read_to_string(MANIFEST)?)?;
    let stale = differences(&recorded, &manifest()?);
    if !stale.is_empty() {
        problems.push(format!("{MANIFEST} is out of date (run xtask manifest)"));
        problems.extend(stale);
    }
    for problem in &problems {
        println!("{problem}");
    }
    println!("{}", if problems.is_empty() { "PASS" } else { "FAIL" });
    Ok(problems.is_empty())
}

#[cfg(test)]
mod tests {
    use super::differences;
    use serde_json::json;

    #[test]
    fn a_manifest_differs_in_what_was_added_changed_or_removed() {
        let entry = |path: &str, hash: &str| json!({"path": path, "sha256": hash, "bytes": 1});
        let old = json!({"files": [entry("a", "1"), entry("b", "1"), entry("c", "1")]});
        let new = json!({"files": [entry("a", "1"), entry("b", "2"), entry("d", "1")]});
        assert!(differences(&old, &old).is_empty());
        assert_eq!(
            differences(&old, &new),
            ["changed: b", "not recorded: d", "missing: c"]
        );
    }
}
