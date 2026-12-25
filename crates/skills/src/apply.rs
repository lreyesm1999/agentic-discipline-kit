//! Carrying out a plan, recovering from an interruption, and going one step back.
//!
//! Every operation is a transaction on the project:
//!
//! 1. take the project's lock, and check that nothing changed since planning;
//! 2. copy every file that will change and write a journal, before the first change;
//! 3. make the changes, each file in one rename, the lockfile last;
//! 4. mark the operation as applied and keep it as the previous one.
//!
//! Until the mark exists, [`recover`] undoes what was done; after it, it only tidies up.
//! Either way the project ends in the old state or the new one. Undoing touches only files
//! that hold exactly the old or the new bytes: anything else was edited by someone.
//!
//! Nothing that comes from a skill is ever run.

use crate::activation::warnings_of;
use crate::disk::{Found, read_below, read_optional};
use crate::error::SkillError;
use crate::hash::{content_hash, raw_hash};
use crate::journal::{
    DISCARDED, Journal, New, Old, PENDING, PREVIOUS, STATE, Step, copy_path, journal_path,
    marker_path, refuse_interrupted, temporary,
};
use crate::lock::{LOCK_PATH, Lockfile};
use crate::plan::{Action, Conflict, ConflictKind, InstallPlan};
use crate::write::{
    Content, changed, confirm, create, create_directory, ensure_directory, is_directory, mode,
    open_guard, parents, remove, remove_if_empty, remove_tree, rename_directory, replace,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, TryLockError};
use std::path::Path;

/// What [`recover`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    /// Nothing was interrupted.
    Nothing,
    /// The interrupted operation was undone: the project is as before it.
    Undone,
    /// The interrupted operation had made all its changes: the project is as after it.
    Completed,
}

/// Carry out an install, update or uninstall plan.
///
/// If this fails, the project is as it was, except when the code is `RECOVERY_NEEDED`:
/// then the cause also prevented undoing the changes, and [`recover`] must be called.
pub fn apply(project: &Path, plan: &InstallPlan) -> Result<(), SkillError> {
    refuse_conflicts(&plan.conflicts)?;
    if plan.needs_approval() && plan.approval.as_deref() != Some(&plan.approval_digest()) {
        return Err(SkillError::new(
            "NOT_APPROVED",
            "This content comes from outside ADK. Review it, then plan again with its \
             approval digest",
        ));
    }
    let mut changes = Changes {
        create: plan.create_directories.clone(),
        remove: plan.remove_directories.clone(),
        ..Changes::default()
    };
    for write in &plan.writes {
        let before = write.before.as_ref().map(|before| before.raw_hash.clone());
        let after = match write.action {
            Action::Add | Action::Update => Some(Content {
                bytes: write.content.clone(),
                mode: None,
            }),
            _ => {
                changes.watch.push((write.path.clone(), before));
                continue;
            }
        };
        changes.files.push(Change {
            path: write.path.clone(),
            before,
            after,
        });
    }
    for removal in &plan.removals {
        let before = removal.before.as_ref().map(|b| b.raw_hash.clone());
        match removal.action {
            Action::Remove => changes.files.push(Change {
                path: removal.path.clone(),
                before,
                after: None,
            }),
            Action::Missing => changes.watch.push((removal.path.clone(), None)),
            // An adopted file is let go of, whatever became of it.
            _ => {}
        }
    }
    changes.lock(plan.prior_lock.as_deref(), plan.lock_after());
    commit(project, &changes)
}

/// Finish or undo an operation that was interrupted. Safe to call at any time, any number
/// of times.
///
/// `RECOVERY_BLOCKED` names files that someone changed after the interruption. Nothing is
/// touched then. Move them elsewhere and call this again: a missing file can be restored
/// without overwriting anything.
pub fn recover(project: &Path) -> Result<Recovery, SkillError> {
    if !is_directory(project, STATE)? {
        return Ok(Recovery::Nothing);
    }
    let state = State::open(project)?;
    let Some(journal) = Journal::load(project, PENDING)? else {
        state.tidy()?;
        return Ok(Recovery::Nothing);
    };
    if read_optional(project, &marker_path(PENDING))?.is_some() {
        state.finish()?;
        return Ok(Recovery::Completed);
    }
    state.undo(&journal, None)?;
    Ok(Recovery::Undone)
}

/// The agents that could start an installed skill unasked, as its files are now.
///
/// [`recover`] cannot say it beforehand: it has to return the project to one state or the
/// other, whatever is in it. So this is for after it.
pub fn activation_warnings(project: &Path) -> Result<Vec<String>, SkillError> {
    match read_optional(project, LOCK_PATH)? {
        Some(bytes) => warnings_of(project, &Lockfile::parse(&bytes)?, &BTreeMap::new()),
        None => Ok(Vec::new()),
    }
}

/// What going back to the state before the last operation would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackPlan {
    pub files: Vec<(String, Action)>,
    /// As in an install: a plan with any cannot be applied.
    pub conflicts: Vec<Conflict>,
    /// As in an install: the files that come back may lack what stops an agent.
    pub warnings: Vec<String>,
    /// The lockfile to return to, if there was one.
    pub lock: Option<Lockfile>,
    changes: Changes,
}

impl RollbackPlan {
    pub fn is_clean(&self) -> bool {
        self.conflicts.is_empty()
    }

    /// The dry-run report.
    pub fn to_value(&self) -> Value {
        let files: Vec<Value> = self
            .files
            .iter()
            .map(|(path, action)| json!({"path": path, "action": action.name()}))
            .collect();
        let conflicts: Vec<Value> = self.conflicts.iter().map(Conflict::to_value).collect();
        json!({
            "clean": self.is_clean(),
            "files": files,
            "conflicts": conflicts,
            "warnings": self.warnings,
            "lock": self.lock.as_ref().map(Lockfile::to_value),
        })
    }
}

/// Plan the way back to the state before the last operation. Writes nothing.
///
/// One operation is kept, so there is one step back; going back is itself an operation,
/// so doing it twice returns to where it began. Files that were adopted or left alone are
/// not part of it. External content needs no new approval: it had one when installed.
pub fn plan_rollback(project: &Path) -> Result<RollbackPlan, SkillError> {
    refuse_interrupted(project)?;
    let journal = Journal::load(project, PREVIOUS)?
        .ok_or_else(|| SkillError::new("NO_HISTORY", "There is no previous state to return to"))?;
    let current = read_optional(project, LOCK_PATH)?;
    if current.as_deref().map(content_hash) != journal.lock {
        return Err(SkillError::new(
            "HISTORY_STALE",
            "The lockfile was changed by something else since the last operation",
        ));
    }
    let mut lock_after = current.clone();
    let mut contents = Vec::new();
    for (index, step) in journal.steps.iter().enumerate() {
        let copy = journal.copy(project, PREVIOUS, index)?;
        if step.path == LOCK_PATH {
            lock_after = copy.map(|copy| copy.bytes);
        } else {
            contents.push((step, copy));
        }
    }
    let parse = |bytes: &Option<Vec<u8>>| bytes.as_deref().map(Lockfile::parse).transpose();
    let (lock, newer) = (parse(&lock_after)?, parse(&current)?);
    let owner = |path: &str| {
        let locks = lock.iter().chain(&newer);
        let mut managed = locks.flat_map(|lock| lock.managed_files());
        let file = managed.find(|file| file.path == path);
        file.map_or(String::new(), |file| file.skill.to_string())
    };

    let restored = contents.iter().filter_map(|(step, copy)| {
        let copy = copy.as_ref()?;
        Some((step.path.clone(), copy.bytes.clone()))
    });
    let restored: BTreeMap<String, Vec<u8>> = restored.collect();
    let warnings = match &lock {
        Some(lock) => warnings_of(project, lock, &restored)?,
        None => Vec::new(),
    };

    let mut changes = Changes::default();
    let (mut files, mut conflicts) = (Vec::new(), Vec::new());
    for (step, copy) in contents {
        let (before, kind) = match read_below(project, &step.path)? {
            Found::Blocked(obstacle) => (None, Some(ConflictKind::Obstacle(obstacle))),
            Found::Missing => (None, None),
            Found::File(bytes) => {
                let hash = content_hash(&bytes);
                let restored = |copy: &Content| content_hash(&copy.bytes) == hash;
                let kind = match &step.new {
                    None => Some(ConflictKind::Unmanaged),
                    Some(new) if new.content_hash == hash => None,
                    Some(_) if copy.as_ref().is_some_and(restored) => {
                        files.push((step.path.clone(), Action::Unchanged));
                        let seen = (step.path.clone(), Some(raw_hash(&bytes)));
                        changes.watch.push(seen);
                        continue;
                    }
                    Some(_) => Some(ConflictKind::LocalEdit),
                };
                (Some(raw_hash(&bytes)), kind)
            }
        };
        if let Some(kind) = kind {
            conflicts.push(Conflict {
                kind,
                skill: owner(&step.path),
                path: step.path.clone(),
            });
            continue;
        }
        let action = match (&before, &copy) {
            (None, Some(_)) => Action::Add,
            (Some(_), Some(_)) => Action::Update,
            (Some(_), None) => Action::Remove,
            (None, None) => Action::Missing,
        };
        files.push((step.path.clone(), action));
        if action == Action::Missing {
            changes.watch.push((step.path.clone(), None));
            continue;
        }
        changes.files.push(Change {
            path: step.path.clone(),
            before,
            after: copy,
        });
    }
    let written = changes.files.iter().filter(|file| file.after.is_some());
    changes.create = missing_directories(project, written.map(|file| file.path.as_str()))?;
    changes.remove = journal.create.iter().rev().cloned().collect();
    changes.lock(current.as_deref(), lock_after);
    Ok(RollbackPlan {
        files,
        conflicts,
        warnings,
        lock,
        changes,
    })
}

/// Carry out a rollback plan, with the guarantees of [`apply`].
pub fn apply_rollback(project: &Path, plan: &RollbackPlan) -> Result<(), SkillError> {
    refuse_conflicts(&plan.conflicts)?;
    commit(project, &plan.changes)
}

/// Delete the kept state. There is no step back after this.
pub fn forget_history(project: &Path) -> Result<(), SkillError> {
    if !is_directory(project, STATE)? {
        return Ok(());
    }
    let state = State::open(project)?;
    refuse_interrupted(project)?;
    state.tidy()?;
    if is_directory(project, PREVIOUS)? {
        rename_directory(project, PREVIOUS, DISCARDED)?;
    }
    state.tidy()
}

/// The directories above `paths` that do not exist, outermost first.
pub(crate) fn missing_directories<'a>(
    project: &Path,
    paths: impl Iterator<Item = &'a str>,
) -> Result<Vec<String>, SkillError> {
    let needed: BTreeSet<&str> = paths.flat_map(parents).collect();
    let mut missing = Vec::new();
    for directory in needed {
        if read_below(project, directory)? == Found::Missing {
            missing.push(directory.to_string());
        }
    }
    Ok(missing)
}

fn refuse_conflicts(conflicts: &[Conflict]) -> Result<(), SkillError> {
    match conflicts.first() {
        None => Ok(()),
        Some(first) => Err(SkillError::new(
            "PLAN_HAS_CONFLICTS",
            format!(
                "{} conflicts; the first: {}",
                conflicts.len(),
                first.message()
            ),
        )),
    }
}

/// What a transaction does to the project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Changes {
    files: Vec<Change>,
    create: Vec<String>,
    remove: Vec<String>,
    /// Files left alone that must still be as they were when planning.
    watch: Vec<(String, Option<String>)>,
    lock_after: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Change {
    path: String,
    /// Raw hash of the file that is there; `None` if there must be none.
    before: Option<String>,
    after: Option<Content>,
}

impl Changes {
    /// Set the lockfile as the last change, or watch it if it stays the same.
    fn lock(&mut self, before: Option<&[u8]>, after: Option<Vec<u8>>) {
        let hash = before.map(raw_hash);
        if before == after.as_deref() {
            self.watch.push((LOCK_PATH.into(), hash));
        } else {
            self.files.push(Change {
                path: LOCK_PATH.into(),
                before: hash,
                after: after.clone().map(|bytes| Content { bytes, mode: None }),
            });
        }
        self.lock_after = after;
    }

    fn check(&self, project: &Path) -> Result<(), SkillError> {
        for (path, expected) in &self.watch {
            confirm(project, path, expected.as_deref())?;
        }
        for (index, file) in self.files.iter().enumerate() {
            confirm(project, &file.path, file.before.as_deref())?;
            confirm(project, &temporary(&file.path, index), None)?;
        }
        for directory in &self.create {
            confirm(project, directory, None)?;
        }
        Ok(())
    }

    /// Make the changes, counting in `done` the files that are finished.
    fn run(&self, project: &Path, done: &mut usize) -> Result<(), SkillError> {
        for directory in &self.create {
            create_directory(project, directory)?;
        }
        for (index, file) in self.files.iter().enumerate() {
            if file.path == LOCK_PATH {
                self.remove_directories(project)?;
            }
            let before = file.before.as_deref();
            match (&file.after, before) {
                (Some(after), _) => {
                    let temporary = temporary(&file.path, index);
                    replace(project, &file.path, &temporary, after, before)?;
                }
                (None, Some(before)) => remove(project, &file.path, before)?,
                (None, None) => {}
            }
            *done += 1;
        }
        Ok(())
    }

    fn remove_directories(&self, project: &Path) -> Result<(), SkillError> {
        for directory in &self.remove {
            remove_if_empty(project, directory)?;
        }
        Ok(())
    }
}

fn commit(project: &Path, changes: &Changes) -> Result<(), SkillError> {
    if changes.files.is_empty() {
        refuse_interrupted(project)?;
        return changes.check(project);
    }
    let state = State::open(project)?;
    refuse_interrupted(project)?;
    state.tidy()?;
    changes.check(project)?;

    let mut done = 0;
    let result = state
        .prepare(changes)
        .and_then(|()| changes.run(project, &mut done))
        .and_then(|()| state.mark_applied());
    if let Err(cause) = result {
        return Err(match state.abort(done) {
            Ok(()) => cause,
            Err(second) => SkillError::new(
                "RECOVERY_NEEDED",
                format!("{cause}. Undoing it failed too: {second}"),
            ),
        });
    }
    state.finish().map_err(|cause| {
        SkillError::new(
            "RECOVERY_NEEDED",
            format!("All changes were made, but tidying up failed: {cause}"),
        )
    })
}

/// The state directory, held by this process until dropped.
struct State<'a> {
    project: &'a Path,
    /// The operating system releases the lock when the process ends, however it ends, so
    /// there is no stale lock to judge or to delete.
    guard: File,
}

impl Drop for State<'_> {
    /// Closing the file is not enough: a process that another thread is just starting
    /// shares it for a moment, and the lock with it.
    fn drop(&mut self) {
        self.guard.unlock().ok();
    }
}

impl<'a> State<'a> {
    fn open(project: &'a Path) -> Result<Self, SkillError> {
        ensure_directory(project, STATE)?;
        let path = format!("{STATE}/guard");
        let guard = open_guard(project, &path)?;
        guard.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => SkillError::new(
                "BUSY",
                "Another process is changing the skills of this project",
            ),
            TryLockError::Error(error) => {
                SkillError::new("WRITE_FAILED", format!("Cannot lock {path}: {error}"))
            }
        })?;
        Ok(Self { project, guard })
    }

    /// Remove what no journal refers to. Only call this when nothing is pending.
    fn tidy(&self) -> Result<(), SkillError> {
        remove_tree(self.project, PENDING)?;
        remove_tree(self.project, DISCARDED)
    }

    /// Copy what will change, then write the journal. The project is still untouched.
    fn prepare(&self, changes: &Changes) -> Result<(), SkillError> {
        let project = self.project;
        create_directory(project, PENDING)?;
        // Copies of a project's files do not belong in its repository.
        let ignore = format!("{STATE}/.gitignore");
        if read_optional(project, &ignore)?.is_none() {
            let content = Content {
                bytes: b"*\n".into(),
                mode: None,
            };
            let temporary = format!("{PENDING}/ignore.tmp");
            replace(project, &ignore, &temporary, &content, None)?;
        }
        let mut steps = Vec::new();
        for (index, file) in changes.files.iter().enumerate() {
            let mut old = None;
            if let Some(before) = &file.before {
                let bytes = read_optional(project, &file.path)?
                    .filter(|bytes| raw_hash(bytes) == *before)
                    .ok_or_else(|| changed(&file.path))?;
                let mode = mode(&project.join(&file.path));
                let copy = Content { bytes, mode: None };
                create(project, &copy_path(PENDING, index), &copy)?;
                old = Some(Old {
                    raw_hash: before.clone(),
                    mode,
                });
            }
            steps.push(Step {
                path: file.path.clone(),
                old,
                new: file.after.as_ref().map(|after| New {
                    raw_hash: raw_hash(&after.bytes),
                    content_hash: content_hash(&after.bytes),
                }),
            });
        }
        let mut remove = Vec::new();
        for directory in &changes.remove {
            if is_directory(project, directory)? {
                remove.push(directory.clone());
            }
        }
        let journal = Journal {
            steps,
            create: changes.create.clone(),
            remove,
            lock: changes.lock_after.as_deref().map(content_hash),
        };
        let content = Content {
            bytes: journal.to_bytes(),
            mode: None,
        };
        let temporary = format!("{PENDING}/journal.tmp");
        replace(project, &journal_path(PENDING), &temporary, &content, None)
    }

    fn mark_applied(&self) -> Result<(), SkillError> {
        let empty = Content {
            bytes: Vec::new(),
            mode: None,
        };
        create(self.project, &marker_path(PENDING), &empty)
    }

    /// Turn the pending operation into the previous one.
    fn finish(&self) -> Result<(), SkillError> {
        remove_tree(self.project, DISCARDED)?;
        if is_directory(self.project, PREVIOUS)? {
            rename_directory(self.project, PREVIOUS, DISCARDED)?;
        }
        rename_directory(self.project, PENDING, PREVIOUS)?;
        // Already unreachable: a failure here is not worth reporting, the next call retries.
        remove_tree(self.project, DISCARDED).ok();
        Ok(())
    }

    /// Undo a failed operation of this same process, which knows how far it got.
    fn abort(&self, done: usize) -> Result<(), SkillError> {
        let marker = marker_path(PENDING);
        if let Some(bytes) = read_optional(self.project, &marker)? {
            remove(self.project, &marker, &raw_hash(&bytes))?;
        }
        match Journal::load(self.project, PENDING)? {
            Some(journal) => self.undo(&journal, Some(done)),
            None => {
                self.tidy().ok();
                Ok(())
            }
        }
    }

    /// Return to the old state, then forget the operation.
    ///
    /// `done` is the number of files known to be finished. The one after them may or may
    /// not be; if it holds something else, it was changed before we got to it.
    fn undo(&self, journal: &Journal, done: Option<usize>) -> Result<(), SkillError> {
        let project = self.project;
        let reached = done.map_or(journal.steps.len(), |done| {
            (done + 1).min(journal.steps.len())
        });
        // Look at everything first: either all of it can be undone or nothing is touched.
        let mut pending = Vec::new();
        let mut foreign = Vec::new();
        for (index, step) in journal.steps.iter().enumerate().take(reached) {
            let current = match read_below(project, &step.path)? {
                Found::Missing => None,
                Found::File(bytes) => Some(raw_hash(&bytes)),
                // Even if we never got to this file, one of ours may be behind the obstacle.
                Found::Blocked(_) => {
                    foreign.push(step.path.as_str());
                    continue;
                }
            };
            let old = step.old.as_ref().map(|old| &old.raw_hash);
            let new = step.new.as_ref().map(|new| &new.raw_hash);
            if current.as_ref() == old {
                continue;
            }
            if current.is_some() && current.as_ref() != new {
                if done != Some(index) {
                    foreign.push(step.path.as_str());
                }
                continue;
            }
            pending.push((index, step, current, journal.copy(project, PENDING, index)?));
        }
        if !foreign.is_empty() {
            return Err(SkillError::new(
                "RECOVERY_BLOCKED",
                format!(
                    "Changed since the interruption, move them elsewhere: {}",
                    foreign.join(", ")
                ),
            ));
        }
        for (index, step) in journal.steps.iter().enumerate().take(reached) {
            let path = temporary(&step.path, index);
            if let Found::File(bytes) = read_below(project, &path)? {
                remove(project, &path, &raw_hash(&bytes))?;
            }
        }
        for directory in journal.remove.iter().rev() {
            ensure_directory(project, directory)?;
        }
        for (index, step, current, copy) in pending.into_iter().rev() {
            match (copy, current) {
                (Some(copy), current) => {
                    if let Some(parent) = parents(&step.path).last() {
                        ensure_directory(project, parent)?;
                    }
                    let temporary = temporary(&step.path, index);
                    replace(project, &step.path, &temporary, &copy, current.as_deref())?;
                }
                (None, Some(current)) => remove(project, &step.path, &current)?,
                (None, None) => {}
            }
        }
        for directory in journal.create.iter().rev() {
            remove_if_empty(project, directory)?;
        }
        let path = journal_path(PENDING);
        if let Some(bytes) = read_optional(project, &path)? {
            remove(project, &path, &raw_hash(&bytes))?;
        }
        // The old state is back and nothing refers to the copies: the next call retries.
        self.tidy().ok();
        Ok(())
    }
}
