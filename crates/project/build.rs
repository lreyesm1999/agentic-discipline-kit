//! Embeds the payload that `init` installs, so that nothing but the executable is needed.
//! It is the list of data files in `pyproject.toml`, and the result depends only on the
//! names and contents of the files.

use std::fmt::Write;
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::{env, fs};

const FILES: [&str; 4] = [
    "AGENTS.md",
    "MASTER_PROMPT.md",
    "agentic/constitution/CORE.md",
    "config/risk-weights.json",
];
/// Directories and the ending that a file directly in them needs.
const DIRECTORIES: [(&str, &str); 5] = [
    ("config/examples", ".json"),
    ("config/profiles", ".json"),
    ("policies", ".md"),
    ("schemas", ".json"),
    ("templates", ""),
];
/// Directories that hold one `SKILL.md` in each of their folders.
const SKILLS: [&str; 2] = ["disciplines", "skills"];

fn main() -> Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let mut files: Vec<String> = FILES.map(str::to_owned).to_vec();
    for (directory, ending) in DIRECTORIES {
        for name in names(&root, directory)? {
            if name.ends_with(ending) && root.join(directory).join(&name).is_file() {
                files.push(format!("{directory}/{name}"));
            }
        }
    }
    for directory in SKILLS {
        for name in names(&root, directory)? {
            let skill = format!("{directory}/{name}/SKILL.md");
            if root.join(&skill).is_file() {
                files.push(skill);
            }
        }
    }
    files.sort();
    let mut code = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
    for name in files {
        println!("cargo::rerun-if-changed={}", root.join(&name).display());
        let path = fs::canonicalize(root.join(&name)).map_err(|error| {
            Error::other(format!(
                "{name} is missing ({error}). Build from a complete checkout of the repository"
            ))
        })?;
        writeln!(code, "    ({name:?}, include_bytes!({path:?})),").unwrap();
    }
    code.push_str("];\n");
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("payload.rs"),
        code,
    )
}

/// What a directory holds, without what a file manager or an editor leaves there.
fn names(root: &Path, directory: &str) -> Result<Vec<String>> {
    println!("cargo::rerun-if-changed={}", root.join(directory).display());
    let entries = fs::read_dir(root.join(directory)).map_err(|error| {
        Error::other(format!(
            "{directory} is missing ({error}). Build from a complete checkout of the repository"
        ))
    })?;
    let mut names = Vec::new();
    for entry in entries {
        let name = entry?.file_name();
        let name = name.to_str().ok_or(Error::other("a name is not UTF-8"))?;
        if !name.starts_with('.') {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}
