//! Finds session files under a directory on every scan of a follower, without listing every
//! directory and looking at every file each time.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::codex::Stamp;

/// A directory or a file unchanged for this long is dormant: a scan looks at it only once
/// every `DORMANT_SCANS` scans, about once a minute when the follower is idle.
const DORMANT: Duration = Duration::from_secs(600);
const DORMANT_SCANS: u64 = 12;
/// A modification time this recent may be shared by a change made just after it was read, so
/// a listing taken then is read again on the next scan.
const UNSETTLED: Duration = Duration::from_secs(2);

struct Listing {
    modified: SystemTime,
    directories: Vec<PathBuf>,
    files: Vec<PathBuf>,
}

pub(crate) struct Walker {
    max_depth: usize,
    keep: fn(&str) -> bool,
    listings: HashMap<PathBuf, Listing>,
    scans: u64,
}

impl Walker {
    /// Walks at most `max_depth` directories down and finds the files whose name `keep`
    /// accepts. Symbolic links are not followed.
    pub(crate) fn new(max_depth: usize, keep: fn(&str) -> bool) -> Self {
        Self {
            max_depth,
            keep,
            listings: HashMap::new(),
            scans: 0,
        }
    }

    /// The files below `root`, sorted, each with the depth of its directory. A directory is
    /// listed again only when its modification time changes, as it does when an entry is
    /// added, removed or renamed. A dormant directory two or more levels down is not looked
    /// at on every scan, so a file added there can wait up to a thorough scan to be found.
    pub(crate) fn files(&mut self, root: &Path) -> Vec<(PathBuf, usize)> {
        self.scans += 1;
        let thorough = self.thorough();
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let mut pending = vec![(root.to_path_buf(), 0)];
        while let Some((directory, depth)) = pending.pop() {
            let cached = self.listings.get(&directory);
            let skipped =
                cached.is_some_and(|listing| depth >= 2 && !thorough && dormant(listing.modified));
            if !skipped {
                let Some(modified) = fs::symlink_metadata(&directory)
                    .ok()
                    .filter(fs::Metadata::is_dir)
                    .and_then(|metadata| metadata.modified().ok())
                else {
                    continue;
                };
                let current = cached.is_some_and(|listing| {
                    listing.modified == modified && !recent(listing.modified)
                });
                if !current {
                    // The time is read before the entries, so an entry added meanwhile
                    // changes it again and is found on a later scan.
                    let listing = self.list(&directory, depth, modified);
                    self.listings.insert(directory.clone(), listing);
                }
            }
            let listing = &self.listings[&directory];
            found.extend(listing.files.iter().map(|file| (file.clone(), depth)));
            pending.extend(
                listing
                    .directories
                    .iter()
                    .map(|child| (child.clone(), depth + 1)),
            );
            seen.insert(directory);
        }
        self.listings.retain(|path, _| seen.contains(path));
        found.sort();
        found
    }

    /// Whether this scan can pass over a file already read to its end, with this stamp,
    /// without looking at it.
    pub(crate) fn passes_over(&self, settled: Option<&Stamp>) -> bool {
        !self.thorough() && settled.is_some_and(|stamp| dormant(stamp.1))
    }

    fn thorough(&self) -> bool {
        self.scans % DORMANT_SCANS == 1
    }

    fn list(&self, directory: &Path, depth: usize, modified: SystemTime) -> Listing {
        let mut listing = Listing {
            modified,
            directories: Vec::new(),
            files: Vec::new(),
        };
        let Ok(entries) = fs::read_dir(directory) else {
            return listing;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && depth < self.max_depth {
                listing.directories.push(entry.path());
            } else if kind.is_file() && (self.keep)(&entry.file_name().to_string_lossy()) {
                listing.files.push(entry.path());
            }
        }
        listing
    }
}

fn dormant(modified: SystemTime) -> bool {
    modified.elapsed().is_ok_and(|age| age >= DORMANT)
}

fn recent(modified: SystemTime) -> bool {
    modified.elapsed().map_or(true, |age| age < UNSETTLED)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(found: &[(PathBuf, usize)], root: &Path) -> Vec<String> {
        found
            .iter()
            .map(|(path, depth)| {
                let relative = path.strip_prefix(root).unwrap().to_string_lossy();
                format!("{depth}:{}", relative.replace('\\', "/"))
            })
            .collect()
    }

    #[test]
    fn files_added_anywhere_are_found_and_removed_ones_are_dropped() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("project");
        fs::create_dir_all(project.join("session/subagents")).unwrap();
        fs::write(project.join("a.jsonl"), "").unwrap();
        fs::write(project.join("notes.txt"), "").unwrap();
        let mut walker = Walker::new(3, |name| name.ends_with(".jsonl"));
        assert_eq!(
            names(&walker.files(root.path()), root.path()),
            ["1:project/a.jsonl"]
        );

        fs::write(project.join("b.jsonl"), "").unwrap();
        fs::write(project.join("session/subagents/c.jsonl"), "").unwrap();
        assert_eq!(
            names(&walker.files(root.path()), root.path()),
            [
                "1:project/a.jsonl",
                "1:project/b.jsonl",
                "3:project/session/subagents/c.jsonl"
            ]
        );
        fs::remove_file(project.join("a.jsonl")).unwrap();
        fs::remove_dir_all(project.join("session")).unwrap();
        assert_eq!(
            names(&walker.files(root.path()), root.path()),
            ["1:project/b.jsonl"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_dormant_directory_is_looked_at_on_thorough_scans_only() {
        let root = tempfile::tempdir().unwrap();
        let old = root.path().join("2026/01");
        fs::create_dir_all(&old).unwrap();
        let hour_ago = SystemTime::now() - Duration::from_secs(3600);
        fs::File::open(&old)
            .unwrap()
            .set_modified(hour_ago)
            .unwrap();
        let mut walker = Walker::new(4, |name| name.ends_with(".jsonl"));
        assert!(walker.files(root.path()).is_empty());

        // The file changes the directory's time, but the directory is not looked at again
        // until the next thorough scan.
        fs::write(old.join("late.jsonl"), "").unwrap();
        for _ in 1..DORMANT_SCANS {
            assert!(walker.files(root.path()).is_empty());
        }
        assert_eq!(
            names(&walker.files(root.path()), root.path()),
            ["2:2026/01/late.jsonl"]
        );
        let stamp = (0, hour_ago);
        assert!(!walker.passes_over(Some(&stamp)));
        walker.files(root.path());
        assert!(walker.passes_over(Some(&stamp)));
        assert!(!walker.passes_over(Some(&(0, SystemTime::now()))));
        assert!(!walker.passes_over(None));
    }
}
