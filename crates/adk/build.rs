//! Gives the Windows executable its name, version and licence. An unsigned file that says
//! nothing about itself is what antivirus heuristics distrust most.
//!
//! It also embeds the skill catalogue, so that the executable needs no checkout to install
//! skills. The result depends only on the names and contents of the files.

use std::fmt::Write;
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::{env, fs};

/// What the catalogue needs at run time. Its README and schema are for contributors.
const EMBEDDED: [&str; 4] = ["NOTICE", "aliases.json", "presets", "skills"];

fn main() -> Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    embed_registry()?;
    // The target, not the host this script runs on.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        winresource::WindowsResource::new()
            .set("ProductName", "Agentic Discipline Observer")
            .set("FileDescription", "Agentic Discipline Observer")
            .set("CompanyName", "Agentic Discipline Kit")
            .set("LegalCopyright", "MIT License")
            .set("InternalName", "adk")
            .set("OriginalFilename", "adk.exe")
            .compile()?;
    }
    Ok(())
}

fn embed_registry() -> Result<()> {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../registry");
    println!("cargo::rerun-if-changed={}", root.display());
    for needed in ["NOTICE", "skills"] {
        if !root.join(needed).exists() {
            return Err(Error::other(format!(
                "the skill catalogue is missing: {} does not exist. Build adk from a complete \
                 checkout of the repository",
                root.join(needed).display()
            )));
        }
    }
    let mut files = Vec::new();
    for name in EMBEDDED {
        if root.join(name).exists() {
            collect(&root, name.to_string(), &mut files)?;
        }
    }
    files.sort();
    let mut code = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
    for name in files {
        let path = fs::canonicalize(root.join(&name))?;
        writeln!(code, "    ({name:?}, include_bytes!({path:?})),").unwrap();
    }
    code.push_str("];\n");
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("registry.rs"),
        code,
    )
}

fn collect(root: &Path, name: String, files: &mut Vec<String>) -> Result<()> {
    let kind = fs::symlink_metadata(root.join(&name))?;
    if kind.is_file() {
        files.push(name);
        return Ok(());
    }
    if !kind.is_dir() {
        let problem = format!("registry/{name} is neither a file nor a directory");
        return Err(Error::other(problem));
    }
    for entry in fs::read_dir(root.join(&name))? {
        let entry = entry?.file_name();
        let entry = entry.to_str().ok_or(Error::other("a name is not UTF-8"))?;
        // Left by a file manager or an editor. The skills of the catalogue have none.
        if !entry.starts_with('.') {
            collect(root, format!("{name}/{entry}"), files)?;
        }
    }
    Ok(())
}
