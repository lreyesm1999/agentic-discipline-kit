//! Reading below a root without following links.

use crate::error::SkillError;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// What is at a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Missing,
    File(Vec<u8>),
    /// Something that is not ours to read or replace.
    Blocked(Obstacle),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Obstacle {
    /// A symbolic link or junction, at the path or above it: it may lead out of the root.
    Link,
    /// A file where a directory is needed.
    FileInTheWay,
    /// A directory or a special file where a file is needed.
    NotAFile,
}

/// Look at `path`, a normalised relative path, below `root`. Every component is examined
/// on its own, since asking for the whole path would silently follow a linked directory.
pub fn read_below(root: &Path, path: &str) -> Result<Found, SkillError> {
    let mut full = root.to_path_buf();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        full.push(part);
        let kind = match fs::symlink_metadata(&full) {
            Ok(metadata) => metadata.file_type(),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Found::Missing),
            Err(error) => return Err(unreadable(path, &error)),
        };
        if kind.is_symlink() {
            return Ok(Found::Blocked(Obstacle::Link));
        }
        if parts.peek().is_some() {
            if !kind.is_dir() {
                return Ok(Found::Blocked(Obstacle::FileInTheWay));
            }
        } else if !kind.is_file() {
            return Ok(Found::Blocked(Obstacle::NotAFile));
        }
    }
    fs::read(&full)
        .map(Found::File)
        .map_err(|error| unreadable(path, &error))
}

/// [`read_below`] for files this crate needs: anything but a file or its absence is an error.
pub fn read_optional(root: &Path, path: &str) -> Result<Option<Vec<u8>>, SkillError> {
    match read_below(root, path)? {
        Found::Missing => Ok(None),
        Found::File(bytes) => Ok(Some(bytes)),
        Found::Blocked(obstacle) => Err(SkillError::new(
            "NOT_A_REGULAR_FILE",
            format!("{path} is not a regular file: {obstacle:?}"),
        )),
    }
}

pub(crate) fn unreadable(path: &str, error: &std::io::Error) -> SkillError {
    SkillError::new("UNREADABLE", format!("Cannot read {path}: {error}"))
}
