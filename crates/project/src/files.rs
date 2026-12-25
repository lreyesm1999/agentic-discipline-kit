//! `pathlib`, `shutil` and `open` as the Python modules use them, with the text of their
//! errors. Files are replaced whole, so a stop in the middle never leaves half of one.

use crate::error::{Error, Result};
use crate::text::{decode, str_repr, universal_newlines};
use adk_assurance_plane::measure;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Component, Path, PathBuf};

/// `str(OSError)`.
pub fn os_text(error: &io::Error, path: Option<&Path>) -> String {
    let Some(code) = error.raw_os_error() else {
        return error.to_string();
    };
    let text = error.to_string();
    let text = text
        .strip_suffix(&format!(" (os error {code})"))
        .unwrap_or(&text);
    let (kind, text) = if cfg!(windows) {
        ("WinError", text.trim_end_matches(['.', ' ', '\r', '\n']))
    } else {
        ("Errno", text)
    };
    let place = path.map_or_else(String::new, |path| format!(": {}", str_repr(&show(path))));
    format!("[{kind} {code}] {text}{place}")
}

/// Turns the failure of a call on `path` into the exception that Python raises.
pub fn os(path: &Path) -> impl FnOnce(io::Error) -> Error {
    move |error| Error::Os(os_text(&error, Some(path)))
}

/// The same for `open`, which on Windows reports the errors of the C library.
pub fn opened(path: &Path) -> impl FnOnce(io::Error) -> Error {
    move |error| {
        let known = match error.kind() {
            ErrorKind::NotFound => "[Errno 2] No such file or directory",
            // 5 is access denied, 32 a file in use.
            _ if matches!(error.raw_os_error(), Some(5 | 32)) => "[Errno 13] Permission denied",
            _ => return os(path)(error),
        };
        if cfg!(windows) {
            Error::Os(format!("{known}: {}", str_repr(&show(path))))
        } else {
            os(path)(error)
        }
    }
}

/// `str(path)`. A name that is not Unicode is shown with replacement characters.
pub fn show(path: &Path) -> String {
    let kept: PathBuf = path
        .components()
        .filter(|part| *part != Component::CurDir)
        .collect();
    if kept.as_os_str().is_empty() {
        ".".into()
    } else {
        kept.to_string_lossy().into_owned()
    }
}

/// `path.as_posix()` of a relative path.
pub fn posix(path: &Path) -> String {
    let parts: Vec<_> = path
        .components()
        .filter(|part| *part != Component::CurDir)
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

/// `path.name`.
pub fn name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// `path.resolve()`: links are followed as far as the path exists.
pub fn resolve(path: &Path) -> Result<PathBuf> {
    if let Ok(resolved) = measure::resolve(path) {
        return Ok(resolved);
    }
    let split = |path: &Path| -> (PathBuf, Vec<OsString>) {
        let anchored = |part: &Component| matches!(part, Component::Prefix(_) | Component::RootDir);
        (
            path.components().filter(anchored).collect(),
            path.components()
                .filter(|part| !anchored(part) && *part != Component::CurDir)
                .map(|part| part.as_os_str().to_owned())
                .rev()
                .collect(),
        )
    };
    let start = std::env::current_dir().map_err(|error| Error::Os(os_text(&error, None)))?;
    let (mut done, mut rest) = split(&start.join(path));
    let mut links = 0;
    while let Some(part) = rest.pop() {
        if part == ".." {
            done.pop();
            continue;
        }
        done.push(&part);
        let Ok(target) = fs::read_link(&done) else {
            continue;
        };
        links += 1;
        if links > 40 {
            return Err(Error::Value(format!(
                "Symlink loop from {}",
                str_repr(&show(path))
            )));
        }
        done.pop();
        let (anchor, below) = split(&target);
        if !anchor.as_os_str().is_empty() {
            done = anchor;
        }
        rest.extend(below);
    }
    Ok(done)
}

/// `path.read_bytes()`.
pub fn read_bytes(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(opened(path))
}

/// `path.exists()`, which in Python fails on a path that it may not look at.
pub fn exists(path: &Path) -> Result<bool> {
    match fs::metadata(path) {
        Err(error) if error.kind() == ErrorKind::PermissionDenied => Err(os(path)(error)),
        found => Ok(found.is_ok()),
    }
}

/// What text mode makes of the bytes of a file.
pub fn decode_file(bytes: &[u8]) -> Result<String> {
    decode(bytes).map(universal_newlines)
}

/// `path.read_text(encoding="utf-8")`.
pub fn read_text(path: &Path) -> Result<String> {
    decode_file(&read_bytes(path)?)
}

/// `path.write_text(content, encoding="utf-8")`, which on Windows ends lines with CRLF.
pub fn write_text(path: &Path, content: &str) -> Result<()> {
    if cfg!(windows) {
        write_bytes(path, content.replace('\n', "\r\n").as_bytes())
    } else {
        write_bytes(path, content.as_bytes())
    }
}

/// `path.write_bytes(content)`, in one step. A link keeps pointing where it did and the file
/// behind it is replaced, as in Python. Only a file that is not an ordinary one, or whose
/// folder takes no new files, is written in place.
pub fn write_bytes(path: &Path, content: &[u8]) -> Result<()> {
    let in_place = || fs::write(path, content).map_err(opened(path));
    let known = fs::metadata(path).ok();
    let target = match &known {
        Some(_) => {
            // A file that may not be written is refused, although its folder would let us
            // replace it.
            OpenOptions::new()
                .write(true)
                .open(path)
                .map_err(opened(path))?;
            fs::canonicalize(path).map_err(os(path))?
        }
        None => path.to_path_buf(),
    };
    if known.as_ref().is_some_and(|data| !data.is_file()) || measure::is_link(&target) {
        return in_place();
    }
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|error| Error::Os(error.to_string()))?;
    let mut temporary = OsString::from(".adk-");
    temporary.push(hex(&random));
    let temporary = target.with_file_name(temporary);
    let mut file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::PermissionDenied && known.is_some() => {
            return in_place();
        }
        Err(error) => return Err(os(path)(error)),
    };
    let written = file
        .write_all(content)
        .and_then(|()| file.sync_all())
        .and_then(|()| match &known {
            Some(data) => fs::set_permissions(&temporary, data.permissions()),
            None => Ok(()),
        });
    drop(file);
    let placed = written.and_then(|()| fs::rename(&temporary, &target));
    placed.or_else(|error| {
        let _ = fs::remove_file(&temporary);
        // On Windows a file that another program has open may take new content, but no
        // replacement.
        if error.kind() == ErrorKind::PermissionDenied && known.is_some() {
            return in_place();
        }
        Err(os(path)(error))
    })
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `path.mkdir(parents=True, exist_ok=True)`.
pub fn mkdirs(path: &Path) -> Result<()> {
    let make = || match fs::create_dir(path) {
        Err(error) if path.is_dir() => {
            drop(error);
            Ok(())
        }
        other => other,
    };
    match (make(), path.parent()) {
        (Err(error), Some(parent)) if error.kind() == ErrorKind::NotFound => {
            mkdirs(parent)?;
            make().map_err(os(path))
        }
        (made, _) => made.map_err(os(path)),
    }
}

/// `shutil.rmtree(path)`.
pub fn rmtree(path: &Path) -> Result<()> {
    if measure::is_link(path) {
        let path = crate::text::str_repr(&show(path));
        return Err(Error::Os(format!(
            "Cannot call rmtree on a symbolic link: {path}"
        )));
    }
    fs::remove_dir_all(path).map_err(os(path))
}

/// The names in a directory, in order, or none when it cannot be listed.
pub fn children(directory: &Path) -> Vec<OsString> {
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();
    let mut names: Vec<OsString> = entries.map(|entry| entry.file_name()).collect();
    names.sort();
    names
}

/// `len(list(directory.glob("*/SKILL.md")))`.
pub fn count_skills(directory: &Path) -> usize {
    let holds = |name: &OsString| {
        let folder = directory.join(name);
        folder.is_dir() && children(&folder).iter().any(|file| file == "SKILL.md")
    };
    children(directory)
        .iter()
        .filter(|name| holds(name))
        .count()
}

/// Whether the owner, the group or anybody may run this file. Python also asks whether this
/// very user may.
#[cfg(unix)]
fn runnable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|data| !data.is_dir() && data.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runnable(path: &Path) -> bool {
    path.is_file()
}

/// `shutil.which(command) is not None`.
pub fn which(command: &str) -> bool {
    let separators: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    let mut names = vec![command.to_owned()];
    if cfg!(windows) {
        let extensions = std::env::var("PATHEXT")
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD;.VBS;.JS;.WS;.MSC".into());
        let extensions: Vec<&str> = extensions
            .split(';')
            .filter(|extension| !extension.is_empty())
            .map(|extension| extension.trim_end_matches('.'))
            .collect();
        let upper = command.to_uppercase();
        if !extensions
            .iter()
            .any(|e| upper.ends_with(&e.to_uppercase()))
        {
            names.clear();
        }
        names.extend(extensions.iter().map(|e| format!("{command}{e}")));
    }
    if command.contains(separators) {
        return names.iter().any(|name| runnable(Path::new(name)));
    }
    let path = std::env::var_os("PATH").unwrap_or_else(|| "/bin:/usr/bin".into());
    if path.is_empty() || command.is_empty() {
        return false;
    }
    let mut folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if cfg!(windows) {
        folders.insert(0, PathBuf::from("."));
    }
    let found = |folder: &PathBuf| names.iter().any(|name| runnable(&folder.join(name)));
    folders.iter().any(found)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn scratch(label: &str) -> PathBuf {
        let folder = format!("adk-project-files-{label}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        measure::resolve(&folder).unwrap()
    }

    #[test]
    fn a_link_stays_and_the_file_behind_it_keeps_its_mode() {
        let root = scratch("link");
        fs::write(root.join("real"), "old").unwrap();
        fs::set_permissions(root.join("real"), fs::Permissions::from_mode(0o640)).unwrap();
        symlink("real", root.join("link")).unwrap();
        write_bytes(&root.join("link"), b"new").unwrap();
        assert!(measure::is_link(&root.join("link")));
        assert_eq!(fs::read(root.join("real")).unwrap(), b"new");
        let mode = fs::metadata(root.join("real"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o640);
        symlink("later", root.join("dangling")).unwrap();
        write_bytes(&root.join("dangling"), b"made").unwrap();
        assert_eq!(fs::read(root.join("later")).unwrap(), b"made");
        assert_eq!(children(&root), ["dangling", "later", "link", "real"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_failed_write_leaves_the_file_and_nothing_else() {
        let root = scratch("failed");
        fs::create_dir(root.join("folder")).unwrap();
        let folder = write_bytes(&root.join("folder"), b"x").unwrap_err();
        assert!(
            folder
                .to_string()
                .starts_with("[Errno 21] Is a directory: '")
        );
        let missing = write_bytes(&root.join("no/such"), b"x").unwrap_err();
        assert!(missing.to_string().ends_with("/no/such'"), "{missing}");
        assert_eq!(children(&root), ["folder"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn paths_that_do_not_exist_yet_resolve_through_links() {
        let root = scratch("resolve");
        symlink("target/deep", root.join("link")).unwrap();
        let resolved = resolve(&root.join("link/../x/./y")).unwrap();
        assert_eq!(resolved, root.join("target/x/y"));
        symlink("loop", root.join("loop")).unwrap();
        assert!(resolve(&root.join("loop")).is_err());
        assert_eq!(show(Path::new("./a//b/.")), "a/b");
        assert_eq!(show(Path::new("./")), ".");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_program_has_to_be_runnable() {
        let root = scratch("which");
        let tool = root.join("tool");
        fs::write(&tool, "").unwrap();
        let tool = tool.to_str().unwrap();
        assert!(!which(tool));
        fs::set_permissions(tool, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(which(tool) && which("sh") && !which("") && !which(root.to_str().unwrap()));
        fs::remove_dir_all(root).unwrap();
    }
}
