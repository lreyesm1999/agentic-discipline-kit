//! What `discovery.py` measures: which files count as project content, their hashes, the
//! links among them and their line counts. Nothing found is executed or followed.

use adk_assurance::error::require;
use adk_assurance::json::{digest, object};
use adk_assurance::paths::{in_scope, suffix};
use adk_assurance_store::{Record, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// `discovery.EXCLUDED`: folders that are never project content.
pub const EXCLUDED: [&str; 12] = [
    ".git",
    ".venv",
    "venv",
    "node_modules",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".hypothesis",
    "artifacts",
    ".agent-memory",
    "htmlcov",
];
/// `discovery.RUN_ARTIFACTS`: files a test run leaves behind.
pub const RUN_ARTIFACTS: [&str; 4] = [".coverage", "coverage.xml", "coverage.json", ".junit.xml"];
/// `discovery.SECRET_NAMES`.
pub const SECRET_NAMES: [&str; 8] = [
    "credentials",
    "credentials.json",
    "secrets.json",
    "secrets.yaml",
    ".npmrc",
    ".pypirc",
    "id_rsa",
    "id_ed25519",
];

/// The components `pathlib` keeps: no empty ones and no `.`.
fn parts(relative: &str) -> Vec<&str> {
    relative
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect()
}

/// `discovery.allowed`: whether a relative POSIX path is measured at all.
pub fn allowed(relative: &str) -> bool {
    let parts = parts(relative);
    let name = parts.last().copied().unwrap_or("");
    let run_artifact = RUN_ARTIFACTS.iter().any(|artifact| {
        name.strip_prefix(artifact)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    });
    let control = parts.contains(&".agentic")
        && parts
            .iter()
            .any(|part| *part == "control" || part.starts_with("adopt-"));
    !(parts.iter().any(|part| EXCLUDED.contains(part))
        || run_artifact
        || control
        || name.starts_with(".env")
        || SECRET_NAMES.contains(&name.to_lowercase().as_str())
        || matches!(suffix(name), ".pem" | ".key" | ".p12" | ".pyc")
        || parts.iter().any(|part| part.ends_with(".egg-info")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    File,
    Link,
    Other,
}

/// Every allowed entry below `root`, links included but never followed. Like `os.walk`, a
/// folder that cannot be listed contributes nothing.
fn walk(root: &Path) -> Vec<(String, Kind)> {
    let mut found = Vec::new();
    let mut pending = vec![(root.to_path_buf(), String::new())];
    while let Some((folder, prefix)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let relative = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if !allowed(&relative) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                found.push((relative, Kind::Link));
            } else if kind.is_dir() {
                pending.push((entry.path(), format!("{relative}/")));
                found.push((relative, Kind::Other));
            } else if kind.is_file() {
                found.push((relative, Kind::File));
            } else {
                found.push((relative, Kind::Other));
            }
        }
    }
    found.sort();
    found
}

/// `discovery.files(root, include_ignored=True, scope=scope)`, as POSIX names.
pub fn files(root: &Path, scope: Option<&[String]>) -> Vec<String> {
    walk(root)
        .into_iter()
        .filter(|(name, kind)| {
            *kind == Kind::File && scope.is_none_or(|scope| in_scope(name, scope))
        })
        .map(|(name, _)| name)
        .collect()
}

fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut source = File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut source, &mut hasher)?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// `discovery.fingerprint`: the SHA-256 of every measured file, by name.
pub fn fingerprint(root: &Path, scope: Option<&[String]>) -> Result<Record> {
    let mut result = Record::new();
    for name in files(root, scope) {
        let hash = hash_file(&root.join(&name))?;
        result.insert(name, Value::from(hash));
    }
    Ok(result)
}

/// How many lines iterating over a binary file yields: `\n` ends a line, and a last line
/// without one still counts.
fn iterated_lines(bytes: &[u8]) -> u64 {
    let ended = bytes.iter().filter(|b| **b == b'\n').count() as u64;
    ended + u64::from(bytes.last().is_some_and(|last| *last != b'\n'))
}

/// `len(bytes.splitlines())`: `\n`, `\r` and `\r\n` each end one line.
pub fn split_lines(bytes: &[u8]) -> u64 {
    let mut lines = 0;
    let mut open = false;
    let mut previous = 0u8;
    for byte in bytes {
        match byte {
            b'\n' if previous == b'\r' => {}
            b'\n' | b'\r' => {
                lines += 1;
                open = false;
            }
            _ => open = true,
        }
        previous = *byte;
    }
    lines + u64::from(open)
}

/// `discovery.line_counts`.
pub fn line_counts<'a>(root: &Path, names: impl Iterator<Item = &'a String>) -> Result<Record> {
    let mut result = Record::new();
    for name in names {
        let bytes = std::fs::read(root.join(name))?;
        result.insert(name.clone(), Value::from(iterated_lines(&bytes)));
    }
    Ok(result)
}

/// `discovery.link_fingerprint`: the identity of every link, without following it.
pub fn link_fingerprint(root: &Path) -> Result<Record> {
    let mut result = Record::new();
    for (name, kind) in walk(root) {
        if kind == Kind::Link {
            let target = std::fs::read_link(root.join(&name))?;
            let link = object([("link", Value::from(target.to_string_lossy().into_owned()))]);
            result.insert(name, Value::from(digest(&link)));
        }
    }
    Ok(result)
}

pub fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|data| data.file_type().is_symlink())
}

/// `discovery.validate_inputs`: a verifier cannot claim freshness for data that is not
/// measured.
pub fn validate_inputs(root: &Path, scope: &[String]) -> Result<()> {
    for value in scope {
        require(
            allowed(value),
            "UNTRACKED_INPUT",
            "Verifier input is excluded from measurement",
        )?;
        let mut path = root.to_path_buf();
        for part in parts(value) {
            path.push(part);
            require(
                !is_link(&path),
                "UNTRACKED_INPUT",
                "Verifier inputs cannot follow symlinks",
            )?;
        }
    }
    for (name, kind) in walk(root) {
        require(
            kind != Kind::Link || !in_scope(&name, scope),
            "UNTRACKED_INPUT",
            "Symlink in verifier inputs; use contained, measured files",
        )?;
    }
    Ok(())
}

/// `discovery.git`: git's trimmed output, or nothing when git has no answer.
pub fn git(root: &Path, arguments: &[&str]) -> Result<String> {
    let bytes = git_bytes(root, arguments)?.unwrap_or_default();
    let output = String::from_utf8_lossy(&bytes);
    Ok(output
        .trim_matches(adk_assurance::json::py_isspace)
        .to_owned())
}

/// Git's output as it is, and `None` when git has no answer.
pub fn git_bytes(root: &Path, arguments: &[&str]) -> Result<Option<Vec<u8>>> {
    let spawned = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        // Git is not installed. A missing working directory raises the same error, and
        // that one is a failure.
        Err(error) if error.kind() == ErrorKind::NotFound && root.is_dir() => {
            return Ok(None);
        }
        Err(error) => return Err(error.into()),
    };
    let mut pipe = child.stdout.take().expect("stdout is piped");
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).map(|_| bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Err(std::io::Error::new(ErrorKind::TimedOut, "git timed out").into());
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let bytes = reader
        .join()
        .map_err(|_| std::io::Error::other("the git output reader failed"))??;
    Ok(status.success().then_some(bytes))
}

/// The path as v2 records it. Windows' canonical form carries a `\\?\` prefix that
/// Python's `resolve()` does not.
pub fn resolve(path: &Path) -> std::io::Result<PathBuf> {
    let resolved = path.canonicalize()?;
    let text = resolved.to_string_lossy();
    Ok(match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => resolved,
    })
}

/// `Path.resolve()` for a path of which the end may not exist yet: links are followed as
/// far as there is something to follow.
pub fn resolve_loosely(path: &Path) -> std::io::Result<PathBuf> {
    if let Ok(resolved) = resolve(path) {
        return Ok(resolved);
    }
    let mut pending: Vec<PathBuf> = vec![std::path::absolute(path)?];
    let mut resolved = PathBuf::new();
    // As many links as Linux follows; a longer chain is a loop.
    let mut links = 0;
    while let Some(next) = pending.pop() {
        let mut parts = next.components();
        let Some(part) = parts.next() else { continue };
        let rest = parts.as_path().to_path_buf();
        pending.push(rest);
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Prefix(_) | Component::RootDir => resolved.push(part),
            Component::Normal(name) => {
                resolved.push(name);
                if let Ok(found) = resolve(&resolved) {
                    resolved = found;
                } else if let Ok(target) = resolved.read_link() {
                    links += 1;
                    if links > 40 {
                        return Err(std::io::Error::other("too many links"));
                    }
                    resolved.pop();
                    pending.push(target);
                }
            }
        }
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_and_excluded_names() {
        for name in [
            "src/a.py",
            ".",
            "coverage.xmlx",
            ".agentic/intelligence/readiness.json",
            "control/x",
            ".key",
            "id_rsa.pub",
            "docs/artifact.md",
        ] {
            assert!(allowed(name), "{name}");
        }
        for name in [
            "a/.git/config",
            "x/artifacts/y",
            ".coverage",
            ".coverage.host.1",
            "a/coverage.json.bak",
            ".agentic/control/state.db",
            ".agentic/adopt-1/x",
            ".environment",
            "deep/ID_RSA",
            "a.pem",
            "b.pyc",
            "kit.egg-info/PKG-INFO",
            "a/.env/.",
        ] {
            assert!(!allowed(name), "{name}");
        }
    }

    #[test]
    fn git_in_a_missing_folder_is_a_failure() {
        assert!(git(Path::new("no/such/folder"), &["--version"]).is_err());
    }

    #[test]
    fn line_counts_follow_python() {
        for (bytes, iterated, split) in [
            (&b""[..], 0, 0),
            (b"a", 1, 1),
            (b"a\n", 1, 1),
            (b"a\nb", 2, 2),
            (b"a\r\nb\r\n", 2, 2),
            (b"a\rb", 1, 2),
            (b"\r\r\n\n", 2, 3),
            (b"\n\r", 2, 2),
        ] {
            assert_eq!(iterated_lines(bytes), iterated, "{bytes:?}");
            assert_eq!(split_lines(bytes), split, "{bytes:?}");
        }
    }
}
