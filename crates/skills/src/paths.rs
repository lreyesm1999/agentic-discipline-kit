//! Which ids and paths a skill, a preset, a lockfile or a project may use.
//!
//! The rules are the same on every system: a package accepted on Linux must install on
//! Windows, where `a.` and `a` are one file and `nul.md` is a device.

use crate::error::SkillError;
use std::collections::BTreeMap;

/// `adapters.py` deletes generated skills by this prefix, so an installed one would vanish.
pub const RESERVED_PREFIX: &str = "agentic-";

const MAX_ID: usize = 64;

/// Refuse anything but `^[a-z0-9]+(-[a-z0-9]+)*$` that is also a usable directory name.
pub fn check_id(id: &str) -> Result<&str, SkillError> {
    let well_formed = id.len() <= MAX_ID
        && id.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        });
    if !well_formed || is_device(id) {
        return Err(SkillError::new(
            "INVALID_ID",
            format!("Invalid registry id: {}", id.escape_debug()),
        ));
    }
    if id.starts_with(RESERVED_PREFIX) {
        return Err(SkillError::new(
            "RESERVED_ID",
            format!("The {RESERVED_PREFIX} prefix belongs to generated skills: {id}"),
        ));
    }
    Ok(id)
}

/// Normalise a relative POSIX path (`./a//b/` is `a/b`) or refuse it.
///
/// Only printable ASCII that every file system keeps as written is accepted. That rules
/// out drives, UNC paths, alternate streams, 8.3 names and names that differ only in
/// Unicode normalisation.
pub fn relative_path(value: &str) -> Result<String, SkillError> {
    let refuse = |reason: &str| {
        Err(SkillError::new(
            "UNSAFE_PATH",
            format!("Unsafe path: {} ({reason})", value.escape_debug()),
        ))
    };
    if value.starts_with('/') {
        return refuse("absolute");
    }
    if !value.chars().all(is_portable) {
        return refuse("character not portable");
    }
    let parts: Vec<&str> = value
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if parts.is_empty() {
        return refuse("empty");
    }
    for part in &parts {
        // This also covers "..", and ".. ", which Windows reads as "..".
        if part.ends_with(['.', ' ']) {
            return refuse("component ends in a dot or a space");
        }
        if is_device(part) {
            return refuse("reserved device name");
        }
    }
    Ok(parts.join("/"))
}

/// A path inside a package. It is also a key in the lockfile, so it must be written in its
/// normal form, and with the characters that `registry/skill.schema.json` allows.
pub fn package_path(value: &str) -> Result<String, SkillError> {
    let normal = relative_path(value)?;
    if normal != value || value.contains([' ', '+', '@', '(', ')', '[', ']']) {
        return Err(SkillError::new(
            "UNSAFE_PATH",
            format!("Unsafe path: {value} (not in the form packages use)"),
        ));
    }
    Ok(normal)
}

/// A project directory that receives skills. Git and control-plane state are off limits.
pub fn destination_path(value: &str) -> Result<String, SkillError> {
    let normal = relative_path(value)?;
    for part in normal.split('/') {
        let part = part.to_ascii_lowercase();
        if part == ".git" || part == ".agentic" || part.starts_with(RESERVED_PREFIX) {
            return Err(SkillError::new(
                "PROTECTED_PATH",
                format!("Skills cannot be installed in {normal}"),
            ));
        }
    }
    Ok(normal)
}

/// Refuse a set of files that a case-insensitive file system could not hold: two
/// spellings of one name, or one name used both as a file and as a directory.
pub fn check_collisions<'a>(paths: impl IntoIterator<Item = &'a str>) -> Result<(), SkillError> {
    let mut seen: BTreeMap<String, (&str, bool)> = BTreeMap::new();
    for path in paths {
        let ends = path
            .match_indices('/')
            .map(|(index, _)| (index, false))
            .chain([(path.len(), true)]);
        for (end, is_file) in ends {
            let name = &path[..end];
            if let Some(&(other, other_is_file)) = seen.get(&name.to_ascii_lowercase()) {
                if other != name || is_file || other_is_file {
                    return Err(SkillError::new(
                        "PATH_COLLISION",
                        format!("{path} collides with {other}"),
                    ));
                }
            } else {
                seen.insert(name.to_ascii_lowercase(), (name, is_file));
            }
        }
    }
    Ok(())
}

fn is_portable(character: char) -> bool {
    character.is_ascii_alphanumeric() || "/._- +@()[]".contains(character)
}

fn is_device(component: &str) -> bool {
    let stem = component.split('.').next().unwrap_or("");
    let stem = stem.trim_end_matches(' ').to_ascii_lowercase();
    if matches!(stem.as_str(), "con" | "prn" | "aux" | "nul") {
        return true;
    }
    let digit = stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"));
    digit.is_some_and(|d| d.len() == 1 && d.as_bytes()[0].is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        for id in ["a", "a-b", "0", "a1-2b", "agentic", "com", "com10"] {
            assert_eq!(check_id(id).unwrap(), id);
        }
        let long = "a".repeat(65);
        for id in [
            "", "-a", "a-", "a--b", "A", "a_b", "a/b", "..", "a\n", "é", "nul", "com1", &long,
        ] {
            assert_eq!(check_id(id).unwrap_err().code, "INVALID_ID", "{id}");
        }
        assert!(check_id(&long[..64]).is_ok());
        assert_eq!(check_id("agentic-x").unwrap_err().code, "RESERVED_ID");
    }

    #[test]
    fn accepted_paths_are_normalised() {
        for (value, normal) in [
            ("a", "a"),
            ("./a//b/./c/", "a/b/c"),
            (".x/skills", ".x/skills"),
            ("a..b/c.d", "a..b/c.d"),
            ("null.md", "null.md"),
            ("com10", "com10"),
        ] {
            assert_eq!(relative_path(value).unwrap(), normal, "{value}");
        }
        assert!(package_path("a/b.md").is_ok());
        for value in ["./a", "a//b", "a/", "a b", "a+b", "[a]"] {
            assert_eq!(package_path(value).unwrap_err().code, "UNSAFE_PATH");
        }
    }

    #[test]
    fn refused_paths() {
        for value in [
            "",
            ".",
            "./",
            "..",
            "../a",
            "a/../b",
            "a/..",
            "/a",
            "//server/share",
            "\\\\server\\share\\a",
            "\\a",
            "a\\..\\b",
            "C:",
            "C:/a",
            "c:a",
            "a.md:stream",
            "a\0b",
            "a\nb",
            "a.",
            "a /b",
            ".. /a",
            "...",
            "nul",
            "NUL.md",
            "a/Con",
            "aux .txt",
            "COM1",
            "lpt9.log",
            "com0",
            "git~1",
            "a*",
            "caf\u{e9}",
            "com\u{b9}",
        ] {
            assert_eq!(
                relative_path(value).unwrap_err().code,
                "UNSAFE_PATH",
                "{value:?}"
            );
        }
    }

    #[test]
    fn destinations_leave_control_state_alone() {
        assert_eq!(destination_path("./.x/skills/").unwrap(), ".x/skills");
        for value in [".git/hooks", "a/.GIT", ".agentic", ".x/Agentic-y"] {
            assert_eq!(destination_path(value).unwrap_err().code, "PROTECTED_PATH");
        }
        assert_eq!(destination_path("../x").unwrap_err().code, "UNSAFE_PATH");
    }

    #[test]
    fn collisions() {
        assert!(check_collisions(["a/b", "a/c", "ab", "b/a"]).is_ok());
        for paths in [
            ["a/b", "a/B"],
            ["Docs/a", "docs/b"],
            ["a", "a/b"],
            ["a/b", "A"],
            ["a", "a"],
        ] {
            let refusal = check_collisions(paths).unwrap_err();
            assert_eq!(refusal.code, "PATH_COLLISION", "{paths:?}");
        }
    }
}
