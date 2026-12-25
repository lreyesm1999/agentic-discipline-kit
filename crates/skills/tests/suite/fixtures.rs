//! A registry before and after a release, and a project to install it in. Used by the
//! tests of the public interface and by the crash tests inside the crate.

use super::disk::{Tree, manifest};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const ONE: &str = ".agents/skills/one";
pub const TWO: &str = ".agents/skills/two";

/// A directory that does not exist before the first installation.
pub const FRESH: &str = "fresh/skills";

/// `one` needs `two`. The new release changes a file, drops one with its directory, adds
/// one in another directory, and leaves `two` alone.
pub fn registry(new: bool) -> Tree {
    let extra = if new { "docs/new.md" } else { "refs/old.md" };
    let one = manifest(
        "one",
        json!({
            "version": if new { "1.1.0" } else { "1.0.0" }, "dependencies": ["two"],
            "files": ["SKILL.md", "manifest.json", extra],
        }),
    );
    let mut files = json!({
        "skills/one/manifest.json": one.to_string(),
        "skills/one/SKILL.md": if new { "one, new\n" } else { "one, old\n" },
        "skills/two/manifest.json": manifest("two", json!({})).to_string(),
        "skills/two/SKILL.md": "two\n",
    });
    files[format!("skills/one/{extra}")] = json!("extra\n");
    Tree::new(&files)
}

/// A project with files of its own, one of them equal to a file of `two`.
pub fn project() -> Tree {
    Tree::new(&json!({
        "README.md": "mine\n",
        ".agents/notes.md": "mine\n",
        ".agents/skills/own/SKILL.md": "mine\n",
        ".agents/skills/two/SKILL.md": "two\n",
    }))
}

/// Everything in a project but our own state directory: content, mode and directories.
pub fn view(project: &Tree) -> BTreeMap<String, Value> {
    let mut view = BTreeMap::new();
    for (path, content) in project.snapshot() {
        let mode = mode(&path);
        let name = path.strip_prefix(project.path()).unwrap();
        let name = name.to_str().unwrap().replace('\\', "/");
        if name != ".agentic" && !name.starts_with(".agentic/skills-state") {
            let text = content.map(|bytes| String::from_utf8(bytes).unwrap());
            view.insert(name, json!([text, mode]));
        }
    }
    view
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode()
}

#[cfg(not(unix))]
fn mode(path: &Path) -> bool {
    fs::metadata(path).unwrap().permissions().readonly()
}

/// Make `at` lead to the directory `target`.
#[cfg(unix)]
pub fn link(target: &Path, at: &Path) {
    std::os::unix::fs::symlink(target, at).unwrap();
}

/// A junction: unlike a symbolic link, it needs no privilege.
#[cfg(windows)]
pub fn link(target: &Path, at: &Path) {
    let plain = |path: &Path| path.to_str().unwrap().replace('/', "\\");
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J", &plain(at), &plain(target)])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

#[cfg(unix)]
pub fn unlink(at: &Path) {
    fs::remove_file(at).unwrap();
}

#[cfg(windows)]
pub fn unlink(at: &Path) {
    fs::remove_dir(at).unwrap();
}
