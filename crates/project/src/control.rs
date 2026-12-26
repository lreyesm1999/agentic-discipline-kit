//! What this crate asks of the control plane: whether it can be opened, adopting a project
//! (`plane.adopt`) and bringing its index up to date. Every call goes through the public
//! functions of `adk-assurance-plane`.

use crate::error::{Error, Result};
use crate::files::{hex, mkdirs, os, resolve, show};
use adk_assurance::error::require;
use adk_assurance::json::object;
use adk_assurance::paths::DEFAULT_PROTECTED_PATHS;
use adk_assurance_plane::record::{list, record};
use adk_assurance_plane::{Env, Plane, Record, Store, discovery};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Where the control state of a project is, as the messages name it.
pub const CONTROL_DIRECTORY: &str = ".agentic/control";

pub fn directory(root: &Path) -> PathBuf {
    root.join(".agentic").join("control")
}

pub fn database(root: &Path) -> PathBuf {
    directory(root).join("state.db")
}

/// `adopt(root)`. A project that is already adopted only gets its state checked.
pub fn adopt(root: &Path) -> Result<()> {
    let env = Env::new(root)?;
    let report = discovery::scan(&env.root)?;
    if database(&env.root).exists() {
        Plane::open(&env.root)?.status()?;
        return Ok(());
    }
    require(
        !env.directory.exists(),
        "UNMANAGED_STATE",
        "Control directory already exists; inspect it before adoption",
    )?;
    let parent = env.root.join(".agentic");
    mkdirs(&parent)?;
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|error| Error::Os(error.to_string()))?;
    let staging = parent.join(format!("adopt-{}", hex(&random)));
    private_folder(&staging)?;
    let filled = fill(&env, &staging, &report)
        .and_then(|()| fs::rename(&staging, &env.directory).map_err(os(&env.directory)));
    if filled.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    filled
}

/// `path.mkdir(mode=0o700)`.
fn private_folder(path: &Path) -> Result<()> {
    #[cfg(unix)]
    let made = {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(path)
    };
    #[cfg(not(unix))]
    let made = fs::create_dir(path);
    made.map_err(os(path))
}

/// A complete state database in `staging`, for the project in `env`.
fn fill(env: &Env, staging: &Path, report: &Record) -> Result<()> {
    let path = staging.join("state.db");
    let mut store = Store::open(&path, true)?;
    let project = record([
        ("name", crate::files::name(&env.root).into()),
        ("root", show(&env.root).into()),
        ("baseline_commit", report["commit"].clone()),
        ("baseline_fingerprint", report["fingerprint"].clone()),
        ("stacks", report["stacks"].clone()),
    ]);
    let policy = record([
        ("allowed_commands", Vec::<Value>::new().into()),
        ("protected_paths", DEFAULT_PROTECTED_PATHS.to_vec().into()),
        ("max_lease_seconds", 3600.into()),
        ("network", false.into()),
        ("production", false.into()),
    ]);
    store.transaction(|store| {
        store.put("project", &project, None, "local")?;
        store.put("policy", &policy, None, "local")
    })?;
    // The index is only reachable through `reconcile`, which looks at the project again. A
    // project without a last fingerprint is always indexed.
    let staged = Env {
        root: env.root.clone(),
        directory: staging.to_path_buf(),
    };
    discovery::reconcile(&staged, &mut store)?;
    let checkpoint = "PRAGMA wal_checkpoint(TRUNCATE)";
    store
        .connection()
        .query_row(checkpoint, [], |_| Ok(()))
        .map_err(|error| Error::Sqlite(error.to_string()))?;
    store.close()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(os(&path))?;
    }
    Ok(())
}

/// `Plane(root).reconcile()`: how many paths had changed.
pub fn reconcile(root: &Path) -> Result<usize> {
    let mut plane = Plane::open(root)?;
    let answer = discovery::reconcile(&plane.env, &mut plane.store)?;
    Ok(list(&answer, "changed_paths")?.len())
}

/// One event in the audit chain.
pub fn event(root: &Path, action: &str, data: &Record) -> Result<()> {
    let mut plane = Plane::open(root)?;
    let store = &mut plane.store;
    Ok(store.transaction(|store| store.event("local-owner", action, data))?)
}

/// `Path(text).resolve()` of a path that the state recorded.
pub fn recorded(text: &str) -> Result<PathBuf> {
    resolve(Path::new(text))
}

/// `{"status": ..., "detail": ..., "repair": ...}`.
pub fn outcome(status: &str, detail: impl Into<String>, repair: Option<&str>) -> Value {
    object([
        ("status", status.into()),
        ("detail", detail.into().into()),
        ("repair", repair.into()),
    ])
}
