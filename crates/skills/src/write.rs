//! Changing files below a root, one durable step at a time and never through a link.
//!
//! Each function looks at the path again just before changing it. Between that look and
//! the change there is still an instant in which another program could swap a directory;
//! the standard library offers no way to close it.

use crate::disk::{Found, Obstacle, examine, read_below};
use crate::error::SkillError;
use crate::faults::point;
use crate::hash::raw_hash;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Content {
    pub bytes: Vec<u8>,
    /// Unix permission bits. `None` keeps those of the file that is replaced.
    pub mode: Option<u32>,
}

fn failed(path: &str, error: &io::Error) -> SkillError {
    SkillError::new("WRITE_FAILED", format!("Cannot change {path}: {error}"))
}

pub(crate) fn changed(path: &str) -> SkillError {
    SkillError::new(
        "STALE_PLAN",
        format!("{path} is not as it was when planning"),
    )
}

/// Refuse unless `path` holds exactly the bytes with this raw hash, or nothing for `None`.
pub(crate) fn confirm(root: &Path, path: &str, expected: Option<&str>) -> Result<(), SkillError> {
    let same = match read_below(root, path)? {
        Found::Missing => expected.is_none(),
        Found::File(bytes) => expected == Some(raw_hash(&bytes).as_str()),
        Found::Blocked(_) => false,
    };
    if same { Ok(()) } else { Err(changed(path)) }
}

/// Whether `path` is a directory reached without links.
pub(crate) fn is_directory(root: &Path, path: &str) -> Result<bool, SkillError> {
    point().map_err(|error| failed(path, &error))?;
    let mut full = root.to_path_buf();
    for part in path.split('/') {
        full.push(part);
        match fs::symlink_metadata(&full) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(failed(path, &error)),
        }
    }
    Ok(true)
}

/// Every directory above `path`, outermost first.
pub(crate) fn parents(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(index, _)| &path[..index])
}

/// Create one directory. Fails if anything has that name already.
pub(crate) fn create_directory(root: &Path, path: &str) -> Result<(), SkillError> {
    point().map_err(|error| failed(path, &error))?;
    if let Some(parent) = parents(path).last()
        && !is_directory(root, parent)?
    {
        return Err(changed(parent));
    }
    fs::create_dir(root.join(path))
        .and_then(|()| settle(&root.join(path)))
        .map_err(|error| failed(path, &error))
}

/// Create `path` and the directories above it, unless they exist.
pub(crate) fn ensure_directory(root: &Path, path: &str) -> Result<(), SkillError> {
    for directory in parents(path).chain([path]) {
        if !is_directory(root, directory)? {
            create_directory(root, directory)?;
        }
    }
    Ok(())
}

/// Remove a directory if it is there and empty.
pub(crate) fn remove_if_empty(root: &Path, path: &str) -> Result<(), SkillError> {
    point().map_err(|error| failed(path, &error))?;
    match read_below(root, path)? {
        Found::Blocked(Obstacle::NotAFile) => {}
        // Ours may be behind the link. Besides, on Windows this would remove a junction.
        Found::Blocked(Obstacle::Link) => return Err(changed(path)),
        _ => return Ok(()),
    }
    match fs::remove_dir(root.join(path)) {
        Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => Ok(()),
        Err(error) => Err(error),
        Ok(()) => settle(&root.join(path)),
    }
    .map_err(|error| failed(path, &error))
}

/// Create a file that must not exist yet, and wait until it is on the disk.
pub(crate) fn create(root: &Path, path: &str, content: &Content) -> Result<(), SkillError> {
    point().map_err(|error| failed(path, &error))?;
    confirm(root, path, None)?;
    let run = || {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(path))?;
        point()?;
        let (first, second) = content.bytes.split_at(content.bytes.len() / 2);
        file.write_all(first)?;
        point()?;
        file.write_all(second)?;
        if let Some(mode) = content.mode {
            point()?;
            set_mode(&file, mode)?;
        }
        point()?;
        file.sync_all()?;
        settle(&root.join(path))
    };
    run().map_err(|error| failed(path, &error))
}

/// Put `content` at `path` in one step, by way of `temporary` in the same directory.
/// Readers see the old file or the new one, never a part.
pub(crate) fn replace(
    root: &Path,
    path: &str,
    temporary: &str,
    content: &Content,
    expected: Option<&str>,
) -> Result<(), SkillError> {
    let mut content = content.clone();
    if content.mode.is_none() && expected.is_some() {
        content.mode = mode(&root.join(path));
    }
    create(root, temporary, &content)?;
    point().map_err(|error| failed(path, &error))?;
    confirm(root, temporary, Some(&raw_hash(&content.bytes)))?;
    confirm(root, path, expected)?;
    fs::rename(root.join(temporary), root.join(path))
        .and_then(|()| settle(&root.join(path)))
        .map_err(|error| failed(path, &error))
}

/// Rename one of the directories in which we keep our own state.
pub(crate) fn rename_directory(root: &Path, from: &str, to: &str) -> Result<(), SkillError> {
    point().map_err(|error| failed(to, &error))?;
    if !is_directory(root, from)? {
        return Err(changed(from));
    }
    fs::rename(root.join(from), root.join(to))
        .and_then(|()| settle(&root.join(to)))
        .map_err(|error| failed(to, &error))
}

/// Remove a file that must still hold the bytes with this raw hash.
pub(crate) fn remove(root: &Path, path: &str, expected: &str) -> Result<(), SkillError> {
    point().map_err(|error| failed(path, &error))?;
    confirm(root, path, Some(expected))?;
    fs::remove_file(root.join(path))
        .and_then(|()| settle(&root.join(path)))
        .map_err(|error| failed(path, &error))
}

/// Remove a directory of ours with all its contents. Links inside are not followed.
pub(crate) fn remove_tree(root: &Path, path: &str) -> Result<(), SkillError> {
    point().map_err(|error| failed(path, &error))?;
    if !is_directory(root, path)? {
        return Ok(());
    }
    fs::remove_dir_all(root.join(path)).map_err(|error| failed(path, &error))
}

/// Open, creating it if needed, the file that serves as the project's lock.
pub(crate) fn open_guard(root: &Path, path: &str) -> Result<File, SkillError> {
    point().map_err(|error| failed(path, &error))?;
    // Reading it would fail on Windows while another process holds the lock.
    if examine(root, path)?.is_err() {
        return Err(changed(path));
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(path))
        .map_err(|error| failed(path, &error))
}

#[cfg(unix)]
pub(crate) fn mode(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = fs::symlink_metadata(path).ok()?;
    Some(metadata.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
pub(crate) fn mode(_path: &Path) -> Option<u32> {
    None
}

#[cfg(unix)]
fn set_mode(file: &File, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_file: &File, _mode: u32) -> io::Result<()> {
    Ok(())
}

/// Make the change of a name last. It is already visible when this begins.
fn settle(path: &Path) -> io::Result<()> {
    point()?;
    sync_parent(path)
}

/// A new, changed or removed name lasts only once its directory is written.
#[cfg(unix)]
fn sync_parent(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(parent) => File::open(parent)?.sync_all(),
        None => Ok(()),
    }
}

/// Windows gives no such handle through the standard library; NTFS journals the names.
#[cfg(not(unix))]
fn sync_parent(_path: &Path) -> io::Result<()> {
    Ok(())
}
