//! `plane.adopt`: the control state of a project, built beside its place and then renamed,
//! so that an interrupted adoption leaves none.

use crate::discovery::{index, scan};
use crate::plane::{Env, Plane};
use crate::record::{field, list, record};
use crate::session_file::named;
use crate::{Record, Result, Store};
use adk_assurance::error::require;
use adk_assurance::paths::DEFAULT_PROTECTED_PATHS;
use adk_assurance_store::{Clock, Ids};
use std::path::Path;

/// `adopt(root, dry_run)`.
pub fn adopt(root: &Path, dry_run: bool) -> Result<Record> {
    adopt_with(root, dry_run, None, None)
}

/// [`adopt`] with an injected clock and identifier generator.
pub fn adopt_with(
    root: &Path,
    dry_run: bool,
    clock: Option<Clock>,
    ids: Option<Ids>,
) -> Result<Record> {
    let env = Env::new(root)?;
    let mut report = scan(&env.root)?;
    let writes = vec![".agentic/control/state.db"];
    if dry_run {
        report.insert("dry_run".into(), true.into());
        report.insert("writes".into(), writes.into());
        return Ok(report);
    }
    if env.directory.join("state.db").exists() {
        let mut answer = record([("already_adopted", true.into())]);
        answer.extend(Plane::open_with(&env.root, clock, ids, None)?.status()?);
        return Ok(answer);
    }
    require(
        !env.directory.exists(),
        "UNMANAGED_STATE",
        "Control directory already exists; inspect it before adoption",
    )?;
    let parent = env.root.join(".agentic");
    std::fs::create_dir_all(&parent).map_err(named(&parent))?;
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|error| std::io::Error::other(error.to_string()))?;
    let name: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let staging = parent.join(format!("adopt-{name}"));
    private_folder(&staging).map_err(named(&staging))?;
    let built = build(&env, &staging, &report, clock, ids)
        .and_then(|()| Ok(std::fs::rename(&staging, &env.directory)?));
    if let Err(error) = built {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error);
    }
    Ok(record([
        ("adopted", true.into()),
        ("coverage", field(&report, "coverage")?.clone()),
        ("stacks", field(&report, "stacks")?.clone()),
        ("files", list(&report, "files")?.len().into()),
        ("runtime", "UNKNOWN".into()),
        ("writes", writes.into()),
    ]))
}

fn build(
    env: &Env,
    staging: &Path,
    report: &Record,
    clock: Option<Clock>,
    ids: Option<Ids>,
) -> Result<()> {
    let database = staging.join("state.db");
    let mut store = Store::open_with(&database, true, clock, ids)?;
    let name = env.root.file_name().unwrap_or_default().to_string_lossy();
    store.transaction(|store| {
        let project = record([
            ("name", name.into_owned().into()),
            ("root", env.root.to_string_lossy().into_owned().into()),
            ("baseline_commit", field(report, "commit")?.clone()),
            (
                "baseline_fingerprint",
                field(report, "fingerprint")?.clone(),
            ),
            ("stacks", field(report, "stacks")?.clone()),
        ]);
        store.put("project", &project, None, "local")?;
        let policy = record([
            ("allowed_commands", Vec::<String>::new().into()),
            ("protected_paths", DEFAULT_PROTECTED_PATHS.to_vec().into()),
            ("max_lease_seconds", 3600.into()),
            ("network", false.into()),
            ("production", false.into()),
        ]);
        store.put("policy", &policy, None, "local")
    })?;
    index(&mut store, report)?;
    // The statement answers with a row, which `execute` would refuse.
    store
        .connection()
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    // An open file could not be renamed on Windows.
    store.close()?;
    owner_only(&database)?;
    Ok(())
}

#[cfg(unix)]
fn private_folder(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(not(unix))]
fn private_folder(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir(path)
}

#[cfg(unix)]
fn owner_only(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn owner_only(_path: &Path) -> std::io::Result<()> {
    Ok(())
}
