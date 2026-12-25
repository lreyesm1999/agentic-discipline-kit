//! `workspaces.py`: one git worktree per isolated task, and its way back to the project.

use crate::measure::{fingerprint, git, is_link, line_counts, link_fingerprint, validate_inputs};
use crate::plane::{Env, owned, parallel_safety, policy, workspace_root};
use crate::record::{field, flag, malformed, record, text, texts, version, with};
use crate::verification::{binding, completion_proof};
use adk_assurance::error::require;
use adk_assurance::json::{digest, object};
use adk_assurance_store::{Record, Result, Store};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `common.run_git`: a git command that has to succeed.
fn run_git(folder: &Path, arguments: &[&str]) -> Result<()> {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(folder)
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let message = if message.is_empty() {
        "git command failed".to_owned()
    } else {
        message
    };
    Err(std::io::Error::other(message).into())
}

fn utf8(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| malformed("workspace path"))
}

fn state_is(task: &Record, states: &[&str]) -> bool {
    task.get("state")
        .and_then(Value::as_str)
        .is_some_and(|state| states.contains(&state))
}

/// The files and links of a tree, measured together.
fn tree(root: &Path) -> Result<(Value, Value)> {
    Ok((
        fingerprint(root, None)?.into(),
        link_fingerprint(root)?.into(),
    ))
}

fn has_baseline(root: &Path, workspace: &Record) -> Result<bool> {
    let (files, links) = tree(root)?;
    let recorded = workspace.get("baseline_links").cloned();
    Ok(files == *field(workspace, "baseline_files")?
        && links == recorded.unwrap_or_else(|| Record::new().into()))
}

pub fn create(env: &Env, store: &mut Store, task_id: &str) -> Result<Record> {
    let task = store.get(task_id, Some("task"))?;
    require(
        !flag(&task, "workspace_id"),
        "WORKSPACE_EXISTS",
        "Task already has a workspace",
    )?;
    require(
        state_is(&task, &["PLANNED", "READY"]),
        "INVALID_TRANSITION",
        "Allocate isolation before claiming",
    )?;
    let base = git(&env.root, &["rev-parse", "HEAD"])?;
    require(
        !base.is_empty() && git(&env.root, &["diff", "HEAD", "--name-only"])?.is_empty(),
        "DIRTY_BASELINE",
        "Commit the reviewed baseline before creating worktrees",
    )?;
    let parent = env.directory.join("worktrees");
    require(
        !is_link(&parent),
        "INVALID_PATH",
        "Workspace parent cannot be a symlink",
    )?;
    if !parent.is_dir() {
        std::fs::create_dir(&parent)?;
    }
    let folder = parent.join(task_id);
    let folder = utf8(&folder)?;
    let branch = format!("agentic/{}", task_id.to_lowercase());
    run_git(
        &env.root,
        &["worktree", "add", "-b", &branch, folder, &base],
    )?;
    let recorded = store.transaction(|store| {
        let current = store.get(task_id, Some("task"))?;
        require(
            version(&current)? == version(&task)?,
            "VERSION_CONFLICT",
            "Task changed during workspace creation",
        )?;
        let (files, links) = tree(&env.root)?;
        let workspace = record([
            ("id", store.uid("WSP")?.into()),
            ("task_id", task_id.into()),
            ("path", folder.into()),
            ("branch", branch.into()),
            ("base_commit", base.into()),
            ("baseline_files", files),
            ("baseline_links", links),
            ("status", "ACTIVE".into()),
        ]);
        let workspace = store.put("workspace", &workspace, None, "local")?;
        store.put(
            "task",
            &with(&current, [("workspace_id", workspace["id"].clone())]),
            Some(version(&current)?),
            "local",
        )?;
        Ok(workspace)
    });
    if recorded.is_err() {
        run_git(&env.root, &["worktree", "remove", folder])?;
    }
    recorded
}

fn workspace_of(store: &Store, task: &Record) -> Result<Record> {
    require(
        flag(task, "workspace_id"),
        "NO_WORKSPACE",
        "Task uses the primary repository",
    )?;
    store.get(text(task, "workspace_id")?, Some("workspace"))
}

fn protected_inputs(env: &Env, store: &Store) -> Result<()> {
    validate_inputs(&env.root, &texts(&policy(store)?, "protected_paths")?)
}

/// `integration_gate`: the proven change still fits the project it left.
pub fn integration_gate(
    env: &Env,
    store: &mut Store,
    task_id: &str,
    session: &str,
) -> Result<Record> {
    let (task, lease) = owned(store, task_id, session)?;
    let workspace = workspace_of(store, &task)?;
    protected_inputs(env, store)?;
    let base = text(&workspace, "base_commit")?;
    require(
        git(&env.root, &["rev-parse", "HEAD"])? == base,
        "BASELINE_CHANGED",
        "Refresh/rebase the workspace before integration",
    )?;
    require(
        has_baseline(&env.root, &workspace)?,
        "BASELINE_CHANGED",
        "Primary workspace changed outside the task",
    )?;
    completion_proof(env, store, &task)?;
    for other in store.list("task")? {
        if other["id"] != task_id && state_is(&other, &["CLAIMED", "RUNNING", "VERIFYING"]) {
            require(
                parallel_safety(&task, &other)?["status"] == "SAFE_PARALLEL",
                "SEMANTIC_CONFLICT",
                "Concurrent task needs serialization or explicit review",
            )?;
        }
    }
    let result = record([
        ("status", "PASS".into()),
        ("binding", digest(&binding(env, store, &task)?).into()),
        ("target_commit", base.into()),
        ("merge_performed", false.into()),
    ]);
    store.transaction(|store| {
        let (current, _) = owned(store, task_id, session)?;
        store.put(
            "task",
            &with(&current, [("integration", result.clone().into())]),
            Some(version(&current)?),
            text(&lease, "agent_id")?,
        )
    })?;
    Ok(result)
}

pub fn cleanup(env: &Env, store: &mut Store, task_id: &str) -> Result<Record> {
    let task = store.get(task_id, Some("task"))?;
    require(
        state_is(&task, &["COMPLETED", "CANCELLED", "SUPERSEDED"]) && flag(&task, "workspace_id"),
        "WORKSPACE_BUSY",
        "Preserve workspace for active work",
    )?;
    let workspace = workspace_of(store, &task)?;
    let path = PathBuf::from(text(&workspace, "path")?);
    let parent = env.directory.join("worktrees");
    require(
        path.parent() == Some(parent.as_path()) && !is_link(&path) && !is_link(&parent),
        "INVALID_PATH",
        "Unmanaged workspace",
    )?;
    // Without --force, so git itself refuses to discard work that was not committed.
    run_git(&env.root, &["worktree", "remove", utf8(&path)?])?;
    store.transaction(|store| {
        store.put(
            "workspace",
            &with(&workspace, [("status", "REMOVED".into())]),
            Some(version(&workspace)?),
            "local",
        )
    })
}

/// `refresh_workspace`: rebase clean work on the current baseline, or leave it as it was.
pub fn refresh(env: &Env, store: &mut Store, task_id: &str) -> Result<Record> {
    let task = store.get(task_id, Some("task"))?;
    require(
        flag(&task, "workspace_id")
            && !flag(&task, "active_run")
            && !state_is(&task, &["COMPLETED", "CANCELLED", "SUPERSEDED"]),
        "WORKSPACE_BUSY",
        "An idle isolated workspace is required",
    )?;
    let workspace = workspace_of(store, &task)?;
    let folder = workspace_root(env, store, &task)?;
    require(
        git(&folder, &["status", "--porcelain"])?.is_empty(),
        "DIRTY_WORKSPACE",
        "Commit or checkpoint local edits before refreshing",
    )?;
    let target = git(&env.root, &["rev-parse", "HEAD"])?;
    require(
        !target.is_empty() && git(&env.root, &["diff", "HEAD", "--name-only"])?.is_empty(),
        "DIRTY_BASELINE",
        "Primary baseline must be committed",
    )?;
    if let Err(conflict) = run_git(&folder, &["rebase", &target]) {
        if !git(&folder, &["rev-parse", "--verify", "REBASE_HEAD"])?.is_empty() {
            run_git(&folder, &["rebase", "--abort"])?;
        }
        return Err(conflict);
    }
    store.transaction(|store| {
        let current = store.get(task_id, Some("task"))?;
        require(
            version(&current)? == version(&task)?,
            "VERSION_CONFLICT",
            "Task changed while refreshing; reconcile workspace",
        )?;
        let files = fingerprint(&env.root, None)?;
        let links = Value::from(link_fingerprint(&env.root)?);
        let lines = line_counts(&env.root, files.keys())?;
        let files = Value::from(files);
        store.put(
            "task",
            &with(
                &current,
                [
                    ("integration", Value::Null),
                    ("initial_files", files.clone()),
                    ("initial_links", links.clone()),
                    ("initial_line_counts", lines.into()),
                ],
            ),
            Some(version(&current)?),
            "local",
        )?;
        store.put(
            "workspace",
            &with(
                &workspace,
                [
                    ("base_commit", target.into()),
                    ("baseline_files", files),
                    ("baseline_links", links),
                ],
            ),
            Some(version(&workspace)?),
            "local",
        )
    })
}

/// The integration record of a merge that is in the project's tree.
fn merged_record(task: &Record, target: &str, files: Value) -> Result<Record> {
    let integration = field(task, "integration")?
        .as_object()
        .ok_or_else(|| malformed("integration"))?;
    Ok(with(
        integration,
        [
            ("merge_performed", true.into()),
            ("merged_commit", target.into()),
            ("merged_files", files),
        ],
    ))
}

fn record_merge(
    store: &mut Store,
    task: &Record,
    agent: &str,
    result: &Record,
    action: &str,
) -> Result<()> {
    store.put(
        "task",
        &with(task, [("integration", result.clone().into())]),
        Some(version(task)?),
        agent,
    )?;
    let merged = record([
        ("task_id", field(task, "id")?.clone()),
        ("commit", field(result, "merged_commit")?.clone()),
    ]);
    store.event(agent, action, &merged)
}

fn with_lf(bytes: &[u8]) -> Vec<u8> {
    let next = bytes.iter().skip(1).map(Some).chain([None]);
    let kept = bytes.iter().zip(next);
    kept.filter(|(byte, next)| **byte != b'\r' || *next != Some(&b'\n'))
        .map(|(byte, _)| *byte)
        .collect()
}

/// Undoes the line endings git changed on checkout, as `core.autocrlf` does on Windows. A
/// tracked file that differs from the reviewed one only in CRLF against LF gets the
/// reviewed bytes, which git takes for the same content. Any other difference stays, for
/// the caller to refuse.
fn keep_reviewed_endings(primary: &Path, reviewed: &Path) -> Result<()> {
    let (merged, expected) = (fingerprint(primary, None)?, fingerprint(reviewed, None)?);
    let tracked = git(primary, &["ls-files", "-z"])?;
    let mut restored = Vec::new();
    for name in tracked.split('\0') {
        let (Some(ours), Some(theirs)) = (merged.get(name), expected.get(name)) else {
            continue;
        };
        if ours == theirs {
            continue;
        }
        let content = std::fs::read(reviewed.join(name))?;
        if with_lf(&std::fs::read(primary.join(name))?) == with_lf(&content) {
            std::fs::write(primary.join(name), content)?;
            restored.push(name);
        }
    }
    // The index remembers the size git wrote, and calls any other one a modification.
    for names in restored.chunks(100) {
        run_git(
            primary,
            &[&["--literal-pathspecs", "add", "--"], names].concat(),
        )?;
    }
    Ok(())
}

/// `merge_workspace`: fast-forward the project to a verified branch, and nothing else.
pub fn merge(env: &Env, store: &mut Store, task_id: &str, session: &str) -> Result<Record> {
    let (task, _) = owned(store, task_id, session)?;
    let workspace = workspace_of(store, &task)?;
    let folder = workspace_root(env, store, &task)?;
    let target = git(&folder, &["rev-parse", "HEAD"])?;
    protected_inputs(env, store)?;
    let head = git(&env.root, &["rev-parse", "HEAD"])?;
    if head != text(&workspace, "base_commit")? && head == target {
        return recover(env, store, &task, session, &folder, &target);
    }
    integration_gate(env, store, task_id, session)?;
    store.transaction(|store| {
        let (task, lease) = owned(store, task_id, session)?;
        let workspace = workspace_of(store, &task)?;
        let folder = workspace_root(env, store, &task)?;
        require(
            git(&folder, &["status", "--porcelain"])?.is_empty(),
            "DIRTY_WORKSPACE",
            "Commit verified changes before merging",
        )?;
        let target = git(&folder, &["rev-parse", "HEAD"])?;
        let head = git(&env.root, &["rev-parse", "HEAD"])?;
        require(
            head == text(&workspace, "base_commit")? && has_baseline(&env.root, &workspace)?,
            "BASELINE_CHANGED",
            "Refresh the integration baseline",
        )?;
        run_git(&env.root, &["merge-base", "--is-ancestor", &head, &target])?;
        let branch = text(&workspace, "branch")?;
        run_git(&env.root, &["merge", "--ff-only", "--", branch])?;
        keep_reviewed_endings(&env.root, &folder)?;
        let merged = tree(&env.root)?;
        require(
            merged == tree(&folder)?,
            "INTEGRATION_MISMATCH",
            "Merged files differ; task remains uncompleted",
        )?;
        let result = merged_record(&task, &target, merged.0)?;
        let agent = text(&lease, "agent_id")?;
        record_merge(store, &task, agent, &result, "workspace.merged")?;
        Ok(result)
    })
}

/// Git and SQLite cannot share a transaction: this records a merge that git finished and
/// the database missed, and only for the exact tree that was gated.
fn recover(
    env: &Env,
    store: &mut Store,
    task: &Record,
    session: &str,
    folder: &Path,
    target: &str,
) -> Result<Record> {
    completion_proof(env, store, task)?;
    let gated = object([
        ("status", "PASS".into()),
        ("binding", digest(&binding(env, store, task)?).into()),
    ]);
    let integration = task.get("integration");
    let reviewed = integration.is_some_and(|integration| {
        ["status", "binding"]
            .iter()
            .all(|key| integration.get(key) == gated.get(key))
    });
    if reviewed {
        keep_reviewed_endings(&env.root, folder)?;
    }
    let merged = tree(&env.root)?;
    require(
        reviewed && merged == tree(folder)?,
        "INTEGRATION_MISMATCH",
        "Cannot recover a merge whose reviewed contents changed",
    )?;
    store.transaction(|store| {
        let (current, lease) = owned(store, text(task, "id")?, session)?;
        require(
            version(&current)? == version(task)?,
            "VERSION_CONFLICT",
            "Task changed during merge recovery",
        )?;
        let result = merged_record(task, target, merged.0.clone())?;
        let result = with(&result, [("recovered", true.into())]);
        let agent = text(&lease, "agent_id")?;
        record_merge(store, &current, agent, &result, "workspace.merge_recovered")?;
        Ok(result)
    })
}

/// Whether a workspace task's merge is the project's current tree (`verification.complete`).
pub fn integrated(env: &Env, store: &Store, task: &Record) -> Result<bool> {
    let Some(integration) = task.get("integration").and_then(Value::as_object) else {
        return Ok(false);
    };
    let (files, links) = tree(&env.root)?;
    if integration.get("status") != Some(&"PASS".into())
        || !flag(integration, "merge_performed")
        || integration.get("merged_files") != Some(&files)
        || links != Value::from(link_fingerprint(&workspace_root(env, store, task)?)?)
    {
        return Ok(false);
    }
    let current = binding(env, store, task)?;
    // Once completed the task is measured in the project itself, so both must agree.
    let completed = with(task, [("state", "COMPLETED".into())]);
    Ok(binding(env, store, &completed)? == current
        && integration.get("binding") == Some(&digest(&current).into()))
}
