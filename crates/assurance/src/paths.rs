//! Path authority: `contracts.relative_path`, the default protected paths and the
//! change rules of `verification.check_changes`.

use crate::error::{ControlError, require};

/// The `protected_paths` a fresh `adopt` writes.
pub const DEFAULT_PROTECTED_PATHS: [&str; 13] = [
    ".agentic",
    "AGENTS.md",
    "MASTER_PROMPT.md",
    "agentic.config.json",
    "agentic.config.example.json",
    "schemas",
    "skills",
    "disciplines",
    "specs",
    "acceptance",
    "architecture",
    "policies",
    ".github/workflows",
];

/// `PurePosixPath.suffix` as Python 3.12 defines it.
pub fn suffix(name: &str) -> &str {
    match name.rfind('.') {
        Some(index) if index > 0 && index < name.len() - 1 => &name[index..],
        _ => "",
    }
}

/// `contracts.relative_path`: normalise an agent-supplied path or refuse it.
pub fn relative_path(value: &str) -> Result<String, ControlError> {
    require(
        !value.is_empty() && !value.contains('\\'),
        "INVALID_PATH",
        "Use a relative POSIX path",
    )?;
    // PurePosixPath drops empty and "." components and keeps "..".
    let parts: Vec<&str> = value
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    require(
        !value.starts_with('/') && !parts.contains(&"..") && !value.contains(':'),
        "INVALID_PATH",
        "Path escapes repository",
    )?;
    require(
        !parts.iter().any(|p| *p == ".git" || *p == ".agentic"),
        "PROTECTED_PATH",
        "Control and Git metadata are protected",
    )?;
    let name = parts.last().copied().unwrap_or("");
    require(
        !name.starts_with(".env") && !matches!(suffix(name), ".pem" | ".key" | ".p12"),
        "SECRET_PATH",
        "Secret path is excluded",
    )?;
    Ok(if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    })
}

/// Whether `path` lies under a scope entry (`s == "." or p == s or p.startswith(s.rstrip("/") + "/")`).
pub fn in_scope(path: &str, scope: &[String]) -> bool {
    scope.iter().any(|s| {
        s == "." || path == s || path.starts_with(&format!("{}/", s.trim_end_matches('/')))
    })
}

/// Whether `path` is a protected path or lies under one. A policy may write a folder as
/// `specs/`, which protected nothing in v2.
pub fn is_protected(path: &str, protected: &[String]) -> bool {
    protected
        .iter()
        .map(|s| s.trim_end_matches('/'))
        .any(|s| path == s || path.starts_with(&format!("{s}/")))
}

/// One measured change: the line count at claim time (0 if unknown) and now (0 if the
/// path is gone, is not a regular file, or is a link).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub initial_lines: u64,
    pub current_lines: u64,
}

/// `verification.check_changes` over already measured changes.
pub fn check_changes(
    changed: &[Change],
    scope: &[String],
    protected: &[String],
    max_files: u64,
    max_lines: u64,
) -> Result<(), ControlError> {
    require(
        changed.len() as u64 <= max_files,
        "BUDGET_EXCEEDED",
        "Changed-file budget exceeded",
    )?;
    let outside: Vec<&str> = changed
        .iter()
        .map(|c| c.path.as_str())
        .filter(|path| !in_scope(path, scope))
        .collect();
    require(
        outside.is_empty(),
        "SCOPE_EXCEEDED",
        &format!(
            "Changes outside task scope: {}. Undo them, or add them to the task with a reason \
             (work widen)",
            outside.join(", ")
        ),
    )?;
    require(
        !changed.iter().any(|c| is_protected(&c.path, protected)),
        "PROTECTED_CHANGE",
        "Protected changes require review",
    )?;
    let lines: u64 = changed
        .iter()
        .map(|c| c.initial_lines.max(c.current_lines))
        .sum();
    require(
        lines <= max_lines,
        "BUDGET_EXCEEDED",
        "Conservative changed-file line budget exceeded",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_like_pure_posix_path() {
        assert_eq!(relative_path("./a//b/./c/").unwrap(), "a/b/c");
        assert_eq!(relative_path("./").unwrap(), ".");
        assert_eq!(relative_path("a..key").unwrap_err().code, "SECRET_PATH");
        assert_eq!(relative_path(".key").unwrap(), ".key");
        assert_eq!(relative_path("a/..").unwrap_err().code, "INVALID_PATH");
        assert_eq!(relative_path("//x").unwrap_err().code, "INVALID_PATH");
    }

    #[test]
    fn a_protected_folder_may_end_in_a_slash() {
        for written in ["specs", "specs/"] {
            let protected = [written.to_string()];
            assert!(is_protected("specs/a.md", &protected), "{written}");
            assert!(!is_protected("specs2/a.md", &protected), "{written}");
        }
    }

    #[test]
    fn change_rules_in_v2_order() {
        let change = |path: &str, lines| Change {
            path: path.into(),
            initial_lines: 0,
            current_lines: lines,
        };
        let scope = vec!["src/".to_string()];
        let protected = vec!["specs".to_string()];
        assert!(check_changes(&[change("src/a.py", 3)], &scope, &protected, 1, 3).is_ok());
        let code = |r: Result<(), ControlError>| r.unwrap_err().code;
        assert_eq!(
            code(check_changes(
                &[change("src/a", 1), change("src/b", 1)],
                &scope,
                &protected,
                1,
                9
            )),
            "BUDGET_EXCEEDED"
        );
        assert_eq!(
            code(check_changes(
                &[change("lib/a", 1)],
                &scope,
                &protected,
                9,
                9
            )),
            "SCOPE_EXCEEDED"
        );
        let all = vec![".".to_string()];
        assert_eq!(
            code(check_changes(
                &[change("specs/x", 1)],
                &all,
                &protected,
                9,
                9
            )),
            "PROTECTED_CHANGE"
        );
        assert_eq!(
            code(check_changes(
                &[change("src/a", 10)],
                &scope,
                &protected,
                9,
                9
            )),
            "BUDGET_EXCEEDED"
        );
    }

    #[test]
    fn suffixes_follow_python() {
        for (name, expected) in [
            ("a.b", ".b"),
            ("a.tar.gz", ".gz"),
            ("a.", ""),
            (".env", ""),
            ("plain", ""),
            ("ab.c", ".c"),
        ] {
            assert_eq!(suffix(name), expected, "{name}");
        }
    }
}
