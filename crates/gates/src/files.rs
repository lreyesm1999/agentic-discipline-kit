//! Paths and files with the answers of `pathlib`: the same text for a path, the same
//! sentence for a system error, and the same files on disk.

use crate::error::{GateError, Result};
use crate::json::{Refusal, document, loads};
use crate::text::{decode, repr, translate, written};
use adk_assurance::json::sha256_hex;
use serde_json::Value;
use std::io::{Error, ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// `Path(text)`: without empty and `.` parts, and with the separators of the system.
pub fn path(text: &str) -> PathBuf {
    if cfg!(windows) {
        return windows_path(text).into();
    }
    let rooted_twice = cfg!(unix) && text.starts_with("//") && !text.starts_with("///");
    let mut path = PathBuf::from(if rooted_twice { "/" } else { "" });
    path.extend(
        Path::new(text)
            .components()
            .filter(|part| *part != Component::CurDir),
    );
    let mut shown = path.into_os_string();
    if rooted_twice {
        let mut twice = std::ffi::OsString::from("/");
        twice.push(&shown);
        shown = twice;
    }
    if shown.is_empty() {
        shown = ".".into();
    }
    PathBuf::from(shown)
}

/// `str(PureWindowsPath(text))`. The standard library does not know a share without its
/// server or without its name, which `ntpath.splitroot` keeps as they are.
fn windows_path(text: &str) -> String {
    let text = text.replace('/', "\\");
    let next = |from: usize| Some(text.get(from..)?.find('\\')? + from);
    let bytes = text.as_bytes();
    let (drive, mut root, rest) = if text.starts_with(r"\\") {
        let device = text
            .get(..8)
            .is_some_and(|start| start.eq_ignore_ascii_case(r"\\?\UNC\"));
        let share = next(if device { 8 } else { 2 }).and_then(|server| next(server + 1));
        match share {
            Some(end) => (&text[..end], r"\", &text[end + 1..]),
            None => (&text[..], "", ""),
        }
    } else if let Some(rest) = text.strip_prefix('\\') {
        ("", r"\", rest)
    } else if bytes.get(1) == Some(&b':') {
        match text[2..].strip_prefix('\\') {
            Some(rest) => (&text[..2], r"\", rest),
            None => (&text[..2], "", &text[2..]),
        }
    } else {
        ("", "", &text[..])
    };
    if root.is_empty() && drive.starts_with('\\') && !drive.ends_with('\\') {
        // `\\server\share` is the root of that share.
        let parts: Vec<&str> = drive.split('\\').collect();
        if parts.len() == 6 || parts.len() == 4 && !matches!(parts[2], "" | "?" | ".") {
            root = r"\";
        }
    }
    let parts: Vec<&str> = rest
        .split('\\')
        .filter(|part| !matches!(*part, "" | "."))
        .collect();
    let mut shown = parts.join(r"\");
    if drive.is_empty()
        && root.is_empty()
        && parts
            .first()
            .is_some_and(|part| part.as_bytes().get(1) == Some(&b':'))
    {
        // `.\c:x` is not a path in the drive `c:`.
        shown.insert_str(0, r".\");
    }
    let shown = format!("{drive}{root}{shown}");
    if shown.is_empty() { ".".into() } else { shown }
}

/// `str(path)`.
pub fn show(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `path.as_posix()`.
pub fn posix(path: &Path) -> String {
    if cfg!(windows) {
        show(path).replace('\\', "/")
    } else {
        show(path)
    }
}

/// `repr(path)`.
pub fn repr_path(path: &Path) -> String {
    let class = if cfg!(windows) {
        "WindowsPath"
    } else {
        "PosixPath"
    };
    format!("{class}({})", repr(&posix(path)))
}

/// `path.name`.
pub fn name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `path.parent`, which is never missing.
pub fn parent(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if parent.as_os_str().is_empty() => Path::new("."),
        Some(parent) => parent,
        None => path,
    }
}

/// Which of the two ways Windows names an error: Python opens files through the C
/// library and does the rest through the system. Elsewhere there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    Open,
    System,
}

/// What the system says about an error, without the code Rust appends.
fn reason(error: &Error) -> String {
    let text = error.to_string();
    let text = text.split(" (os error").next().unwrap_or_default();
    text.trim_end_matches(|c: char| cfg!(windows) && (c == '.' || c.is_whitespace()))
        .to_owned()
}

/// `str(OSError)`, up to the name of the file.
pub fn describe(error: &Error, call: Call) -> String {
    let missing = (cfg!(windows) && error.kind() == ErrorKind::NotFound).then_some(2);
    let Some(code) = error.raw_os_error().or(missing) else {
        return error.to_string();
    };
    if cfg!(unix) {
        return format!("[Errno {code}] {}", reason(error));
    }
    if call == Call::System {
        return format!(
            "[WinError {code}] {}",
            reason(&Error::from_raw_os_error(code))
        );
    }
    let (code, reason) = match code {
        2 | 3 | 15 | 18 | 53 | 67 | 161 | 206 => (2, "No such file or directory"),
        5 | 16 | 19..=36 | 65 | 82 | 83 | 108 | 132 | 158 | 167 => (13, "Permission denied"),
        80 | 183 => (17, "File exists"),
        112 => (28, "No space left on device"),
        _ => (22, "Invalid argument"),
    };
    format!("[Errno {code}] {reason}")
}

fn has_nul(path: &Path) -> bool {
    path.as_os_str().as_encoded_bytes().contains(&0)
}

const NUL: &str = if cfg!(windows) {
    "embedded null character"
} else {
    "embedded null byte"
};

pub(crate) fn nul() -> GateError {
    GateError::Other(NUL.to_owned())
}

/// The system error of a call about `path`.
pub fn failure(error: &Error, call: Call, path: &Path) -> GateError {
    if has_nul(path) {
        return nul();
    }
    let shown = repr(&show(path));
    GateError::Other(format!("{}: {shown}", describe(error, call)))
}

/// Errors `pathlib` takes for "it is not there".
fn is_absence(error: &Error) -> bool {
    #[cfg(unix)]
    let looped = error.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error());
    #[cfg(not(unix))]
    let looped = matches!(error.raw_os_error(), Some(21 | 123 | 1921));
    looped || matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn metadata(path: &Path) -> Result<Option<std::fs::Metadata>> {
    match std::fs::metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if is_absence(&error) || has_nul(path) => Ok(None),
        Err(error) => Err(failure(&error, Call::System, path)),
    }
}

/// `path.is_file()`.
pub fn is_file(path: &Path) -> Result<bool> {
    Ok(metadata(path)?.is_some_and(|m| m.is_file()))
}

/// `path.is_dir()`.
pub fn is_dir(path: &Path) -> Result<bool> {
    Ok(metadata(path)?.is_some_and(|m| m.is_dir()))
}

/// `path.exists()`.
pub fn exists(path: &Path) -> Result<bool> {
    Ok(metadata(path)?.is_some())
}

/// `Path.cwd()`.
pub fn current() -> Result<PathBuf> {
    std::env::current_dir().map_err(|error| GateError::Other(describe(&error, Call::System)))
}

/// `path.resolve()`: links followed as far as the path exists.
#[cfg(unix)]
pub fn resolve(path: &Path) -> Result<PathBuf> {
    if has_nul(path) {
        return Err(GateError::Other(
            "lstat: embedded null character in path".to_owned(),
        ));
    }
    /// More links than any system follows: they go round.
    const MOST_LINKS: usize = 1000;
    let mut resolved = if path.is_absolute() {
        PathBuf::from("/")
    } else {
        current()?
    };
    let mut links = 0;
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    let push = |rest: &mut Vec<std::ffi::OsString>, path: &Path| {
        rest.extend(path.components().rev().map(|c| c.as_os_str().to_owned()));
    };
    push(&mut rest, path);
    while let Some(part) = rest.pop() {
        if part == "/" {
            resolved = PathBuf::from("/");
        } else if part == ".." {
            resolved.pop();
        } else if part != "." {
            let next = resolved.join(&part);
            let Ok(target) = std::fs::read_link(&next) else {
                resolved = next;
                continue;
            };
            links += 1;
            if links > MOST_LINKS {
                return Err(GateError::Crash(format!(
                    "RuntimeError: Symlink loop from {}",
                    repr(&show(&next))
                )));
            }
            push(&mut rest, &target);
        }
    }
    Ok(resolved)
}

/// `path.resolve()`: links followed as far as the path exists.
#[cfg(not(unix))]
pub fn resolve(path: &Path) -> Result<PathBuf> {
    if has_nul(path) {
        return Err(nul());
    }
    let absolute =
        std::path::absolute(path).map_err(|error| failure(&error, Call::System, path))?;
    // Windows takes `..` away before it follows a link, and so does `absolute`.
    let mut missing = Vec::new();
    let mut known: &Path = &absolute;
    loop {
        if let Ok(resolved) = known.canonicalize() {
            let text = show(&resolved);
            let mut plain = match text.strip_prefix(r"\\?\UNC\") {
                Some(share) => PathBuf::from(format!(r"\\{share}")),
                None => PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text)),
            };
            plain.extend(missing.iter().rev());
            return Ok(plain);
        }
        match (known.parent(), known.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name.to_owned());
                known = parent;
            }
            _ => return Ok(absolute),
        }
    }
}

/// `path.mkdir(parents=True, exist_ok=True)`.
pub fn make_folders(path: &Path) -> Result<()> {
    let made = match std::fs::create_dir(path) {
        Err(error) if error.kind() == ErrorKind::NotFound && parent(path) != path => {
            make_folders(parent(path))?;
            std::fs::create_dir(path)
        }
        made => made,
    };
    match made {
        Err(error) if !is_dir(path)? => Err(failure(&error, Call::System, path)),
        _ => Ok(()),
    }
}

fn read(path: &Path) -> std::result::Result<Vec<u8>, Error> {
    std::fs::read(path)
}

fn unreadable(error: &Error, path: &Path) -> GateError {
    // Python refuses a folder when it opens it; here it is refused when it is read.
    failure(error, Call::Open, path)
}

/// `path.read_text(encoding="utf-8")`.
pub fn read_text(path: &Path) -> Result<String> {
    let bytes = read(path).map_err(|error| unreadable(&error, path))?;
    decode(&bytes).map(translate)
}

/// `evidence.sha256_file`.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut hash = <sha2::Sha256 as sha2::Digest>::new();
    let mut copy = || std::io::copy(&mut std::fs::File::open(path)?, &mut hash);
    copy().map_err(|error| unreadable(&error, path))?;
    let digest = sha2::Digest::finalize(hash);
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// `validation.load_json`: a JSON object, or a refusal that names the document.
pub fn load_json(path: &Path, label: &str) -> Result<Value> {
    let loaded = load_object(path, label)?;
    document(&loaded, label)
}

pub(crate) fn load_object(path: &Path, label: &str) -> Result<crate::json::Loaded> {
    let bytes = match read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(GateError::Agentic(format!(
                "{label} not found: {}",
                show(path)
            )));
        }
        read => read.map_err(|error| unreadable(&error, path))?,
    };
    let loaded = loads(&translate(decode(&bytes)?)).map_err(|refusal| match refusal {
        Refusal::Syntax {
            message,
            line,
            column,
        } => GateError::Agentic(format!(
            "{label} is invalid JSON at line {line}, column {column}: {message}"
        )),
        Refusal::Value(message) => GateError::Other(message),
    })?;
    match loaded.json {
        crate::json::Json::Dict(_) => Ok(loaded),
        _ => Err(GateError::Agentic(format!("{label} must be a JSON object"))),
    }
}

/// A name nobody uses beside `path`.
pub(crate) fn beside(path: &Path) -> PathBuf {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    parent(path).join(format!(".adk-{}-{count}.tmp", std::process::id()))
}

/// `path.write_text(text, encoding="utf-8")`, but whole or not at all.
///
/// A link is followed, as Python does: the file it names is the one replaced.
pub fn write_text(path: &Path, text: &str) -> Result<()> {
    let text = written(text);
    let attempt = || -> std::io::Result<()> {
        let target = match std::fs::canonicalize(path) {
            Ok(target) => {
                // Whether it may be written is asked of the file, not of its folder.
                let mut file = std::fs::OpenOptions::new().write(true).open(&target)?;
                if !file.metadata()?.is_file() {
                    return file.write_all(text.as_bytes());
                }
                target
            }
            // A link to a file that is not there yet: Python creates that file.
            Err(_) if path.is_symlink() => return std::fs::write(path, &text),
            Err(_) => path.to_path_buf(),
        };
        let temporary = beside(&target);
        let replace = || -> std::io::Result<()> {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            if let Ok(before) = std::fs::metadata(&target) {
                std::fs::set_permissions(&temporary, before.permissions())?;
            }
            std::fs::rename(&temporary, &target)
        };
        let Err(error) = replace() else {
            return Ok(());
        };
        // It may never have been created; what matters is that it is not there.
        let _ = std::fs::remove_file(&temporary);
        if target.exists() && error.kind() == ErrorKind::PermissionDenied {
            // A file that may change in a folder that may not.
            return std::fs::write(&target, &text);
        }
        Err(error)
    };
    attempt().map_err(|error| failure(&error, Call::Open, path))
}

/// `validation.escapes_project_root`: whether a declared path could leave the project on
/// any system. Windows' rules decide, because they accept both separators.
pub fn escapes_project_root(relative: &str) -> bool {
    let anchored = relative.starts_with(['/', '\\']) || relative.chars().nth(1) == Some(':');
    anchored || relative.split(['/', '\\']).any(|part| part == "..")
}

#[cfg(unix)]
fn may_run(path: &Path) -> bool {
    path.exists() && !path.is_dir() && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
}

/// `shutil.which`.
#[cfg(unix)]
pub fn which(command: &str) -> Option<PathBuf> {
    if has_nul(Path::new(command)) {
        return None;
    }
    if command.contains('/') {
        return Some(PathBuf::from(command)).filter(|path| may_run(path));
    }
    let folders = std::env::var_os("PATH").unwrap_or_else(|| "/bin:/usr/bin".into());
    if folders.is_empty() {
        return None;
    }
    std::env::split_paths(&folders)
        .map(|folder| folder.join(command))
        .find(|path| may_run(path))
}

/// `shutil.which`.
#[cfg(not(unix))]
pub fn which(command: &str) -> Option<PathBuf> {
    const EXTENSIONS: &str = ".COM;.EXE;.BAT;.CMD;.VBS;.JS;.WS;.MSC";
    let command = Path::new(command);
    let name = command.file_name()?.to_str()?;
    let extensions = std::env::var("PATHEXT").unwrap_or_default();
    let extensions = if extensions.is_empty() {
        EXTENSIONS
    } else {
        &extensions
    };
    let extensions: Vec<&str> = extensions.split(';').filter(|e| !e.is_empty()).collect();
    let runs = |extension: &&str| {
        let name = name.to_uppercase();
        name.ends_with(&extension.to_uppercase())
    };
    let direct = extensions.iter().any(runs);
    let mut names: Vec<String> = extensions.iter().map(|e| format!("{name}{e}")).collect();
    let at = if direct { 0 } else { names.len() };
    names.insert(at, name.to_owned());
    let folders: Vec<PathBuf> = match command.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => vec![folder.to_path_buf()],
        _ => {
            let path = std::env::var_os("PATH").filter(|path| !path.is_empty())?;
            let here = std::env::var_os("NoDefaultCurrentDirectoryInExePath").is_none();
            here.then(|| PathBuf::from("."))
                .into_iter()
                .chain(std::env::split_paths(&path))
                .collect()
        }
    };
    folders
        .iter()
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|path| path.is_file())
}

/// `shutil.copytree`: links are followed, permissions are kept, and what could not be
/// copied is reported together. Answers that report.
pub fn copy_tree(from: &Path, to: &Path) -> Result<Vec<String>> {
    let entries = std::fs::read_dir(from).map_err(|e| failure(&e, Call::System, from))?;
    let mut entries: Vec<_> = entries
        .collect::<std::io::Result<_>>()
        .map_err(|e| failure(&e, Call::System, from))?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    std::fs::create_dir(to).map_err(|e| failure(&e, Call::System, to))?;
    let mut problems = Vec::new();
    for entry in entries {
        let (source, copy) = (entry.path(), to.join(entry.file_name()));
        let copied = match std::fs::metadata(&source) {
            Ok(found) if found.is_dir() => copy_tree(&source, &copy).map(|more| {
                problems.extend(more);
            }),
            Ok(found) if found.is_file() => std::fs::copy(&source, &copy)
                .map(|_| ())
                .map_err(|error| failure(&error, Call::Open, &source)),
            Ok(_) => Err(GateError::Other(format!(
                "`{}` is not a regular file",
                show(&source)
            ))),
            Err(error) => Err(failure(&error, Call::Open, &source)),
        };
        if let Err(error) = copied {
            let parts = [&show(&source), &show(&copy), error.message()].map(repr);
            problems.push(format!("({})", parts.join(", ")));
        }
    }
    let kept = std::fs::metadata(from).and_then(|m| std::fs::set_permissions(to, m.permissions()));
    kept.map_err(|e| failure(&e, Call::System, to))?;
    Ok(problems)
}

/// The SHA-256 of bytes already read.
pub fn sha256(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}

#[cfg(test)]
mod tests {
    use super::windows_path;

    #[test]
    fn a_path_of_windows_is_cut_as_in_python() {
        for (text, shown) in [
            ("", "."),
            ("./a//b/.", r"a\b"),
            ("c:/a/", r"c:\a"),
            ("c:a", "c:a"),
            ("./c:a", r".\c:a"),
            ("/a", r"\a"),
            ("//server", r"\\server"),
            ("///server", r"\\\server"),
            ("//server/", r"\\server\"),
            ("//server/share", r"\\server\share\"),
            ("//server/share//a", r"\\server\share\a"),
            (r"\\?\UNC\server\share\a", r"\\?\UNC\server\share\a"),
            (r"\\.\device", r"\\.\device"),
        ] {
            assert_eq!(windows_path(text), shown, "{text}");
        }
    }
}
