//! What an installation would do, computed without writing anything.
//!
//! The plan holds all that executing it needs: the bytes to write, the state each target
//! was in, and the lockfile to store at the end. Paths are relative to the project and
//! already checked, but the disk can change after planning, so [`crate::apply`] looks at
//! every target again and compares it with `before`.
//!
//! Installing a skill never turns it on. No manifest can ask for that, but a file for an
//! agent can, and then the plan says so in a warning.

use crate::apply::missing_directories;
use crate::catalog::Catalog;
use crate::disk::{Found, Obstacle, read_below, read_optional};
use crate::error::SkillError;
use crate::hash::{content_hash, raw_hash};
use crate::journal::refuse_interrupted;
use crate::lock::{LOCK_PATH, LockedSkill, Lockfile, ManagedFile, Source};
use crate::manifest::Manifest;
use crate::paths::{check_collisions, destination_path, relative_path};
use crate::write::parents;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The project directory in which each supported agent looks for skills.
pub const AGENT_DESTINATIONS: [(&str, &str); 4] = [
    ("codex", ".agents/skills"),
    ("cursor", ".cursor/skills"),
    ("antigravity", ".agent/skills"),
    ("claude-code", ".claude/skills"),
];

#[derive(Debug, Clone)]
pub struct InstallRequest {
    /// The complete set wanted: a locked skill that is not reached from here is removed.
    pub skills: Vec<String>,
    /// Only recorded in the lockfile. Expand it with [`Catalog::resolve_preset`] and put
    /// the result in `skills`.
    pub preset: Option<String>,
    /// Project directories that receive a copy of every skill.
    pub destinations: Vec<String>,
    /// Project directory with `<id>.md` or `<id>/SKILL.md`, appended to the entrypoint.
    pub overrides: Option<String>,
    pub source: Source,
    /// For a source outside ADK: the [`InstallPlan::approval_digest`] of a plan that a
    /// person reviewed. If anything in the content changes, so does the digest.
    pub approval: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPlan {
    /// In installation order.
    pub skills: Vec<PlannedSkill>,
    pub writes: Vec<PlannedWrite>,
    pub removals: Vec<PlannedRemoval>,
    /// Files that are not ours to replace or delete. A plan with any must not be executed.
    pub conflicts: Vec<Conflict>,
    pub warnings: Vec<String>,
    /// The lockfile once the plan is executed.
    pub lock: Lockfile,
    /// The exact lockfile bytes found when planning, if there were any.
    pub prior_lock: Option<Vec<u8>>,
    /// Directories to create, outermost first.
    pub create_directories: Vec<String>,
    /// Directories we created earlier, to remove if left empty, innermost first.
    pub remove_directories: Vec<String>,
    /// As given in the request.
    pub approval: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedSkill {
    pub id: String,
    pub version: String,
    /// Asked for by name, rather than brought in as a dependency.
    pub requested: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Add,
    /// Replace our own, unedited file.
    Update,
    /// Already managed, with the right content.
    Unchanged,
    /// Not managed, but its content is already the right one: only the lockfile changes.
    Adopt,
    Remove,
    /// To be removed, but already gone.
    Missing,
    /// Stop managing a file that was adopted, and leave it where it is.
    Release,
}

impl Action {
    const ALL: [Self; 7] = [
        Self::Add,
        Self::Update,
        Self::Unchanged,
        Self::Adopt,
        Self::Remove,
        Self::Missing,
        Self::Release,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Update => "update",
            Self::Unchanged => "unchanged",
            Self::Adopt => "adopt",
            Self::Remove => "remove",
            Self::Missing => "missing",
            Self::Release => "release",
        }
    }
}

/// The file that was at a target when planning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Before {
    /// Comparable with the lockfile; ignores CRLF.
    pub content_hash: String,
    /// Changes with any byte.
    pub raw_hash: String,
}

impl Before {
    fn of(bytes: &[u8]) -> Self {
        Self {
            content_hash: content_hash(bytes),
            raw_hash: raw_hash(bytes),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedWrite {
    pub skill: String,
    pub file: String,
    pub path: String,
    pub action: Action,
    pub content: Vec<u8>,
    pub content_hash: String,
    /// `None` when nothing was there.
    pub before: Option<Before>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedRemoval {
    pub skill: String,
    pub file: String,
    pub path: String,
    pub action: Action,
    /// `None` when nothing was there, or when the file is released without looking.
    pub before: Option<Before>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictKind {
    /// The lockfile does not claim this file.
    Unmanaged,
    /// Ours, but edited since it was installed.
    LocalEdit,
    Obstacle(Obstacle),
    /// To be removed and written again under another spelling. Where names ignore case,
    /// removing the old one would delete the new one.
    CaseRename,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub kind: ConflictKind,
    pub skill: String,
    pub path: String,
}

impl Conflict {
    pub fn message(&self) -> String {
        let what = match self.kind {
            ConflictKind::Unmanaged => "Unmanaged file",
            ConflictKind::LocalEdit => "Local modification",
            ConflictKind::Obstacle(Obstacle::Link) => "Link",
            ConflictKind::Obstacle(Obstacle::FileInTheWay) => "File in place of a directory",
            ConflictKind::Obstacle(Obstacle::NotAFile) => "Directory in place of a file",
            ConflictKind::CaseRename => "Rename that only changes case",
        };
        format!("{what} detected: {}", self.path)
    }

    pub(crate) fn to_value(&self) -> Value {
        json!({"skill": self.skill, "path": self.path, "message": self.message()})
    }
}

impl InstallPlan {
    /// Whether nothing stands in the way of executing the plan.
    pub fn is_clean(&self) -> bool {
        self.conflicts.is_empty()
    }

    /// Whether the plan brings in content from outside ADK.
    pub fn needs_approval(&self) -> bool {
        let brings = |write: &PlannedWrite| write.action != Action::Unchanged;
        !self.lock.source.is_bundled() && self.writes.iter().any(brings)
    }

    /// Identifies the source and the exact bytes of every file of every planned skill.
    pub fn approval_digest(&self) -> String {
        let mut lines = vec![self.lock.source.to_value().to_string()];
        let files: BTreeSet<(&str, &str, String)> = self
            .writes
            .iter()
            .map(|write| {
                let hash = raw_hash(&write.content);
                (write.skill.as_str(), write.file.as_str(), hash)
            })
            .collect();
        lines.extend(
            files
                .iter()
                .map(|(skill, file, hash)| format!("{skill}/{file} {hash}")),
        );
        raw_hash(lines.join("\n").as_bytes())
    }

    /// The lockfile bytes once the plan is carried out: none without skills, and the
    /// present ones if they already say the same.
    pub(crate) fn lock_after(&self) -> Option<Vec<u8>> {
        if self.lock.skills.is_empty() {
            return None;
        }
        let prior = self.prior_lock.as_ref();
        let same = prior.filter(|bytes| Lockfile::parse(bytes).as_ref() == Ok(&self.lock));
        Some(same.cloned().unwrap_or_else(|| self.lock.to_bytes()))
    }

    /// The dry-run report. File contents are left out.
    pub fn to_value(&self) -> Value {
        let writes = self.writes.iter().map(|w| (&w.skill, &w.path, w.action));
        let removals = self.removals.iter().map(|r| (&r.skill, &r.path, r.action));
        let files: Vec<_> = writes.chain(removals).collect();
        let mut summary = json!({"conflicts": self.conflicts.len()});
        for action in Action::ALL {
            let count = files.iter().filter(|(.., other)| *other == action).count();
            summary[action.name()] = json!(count);
        }
        let skills: Vec<Value> = self
            .skills
            .iter()
            .map(|s| json!({"id": s.id, "version": s.version, "requested": s.requested}))
            .collect();
        let files: Vec<Value> = files
            .into_iter()
            .map(|(skill, path, action)| {
                json!({"skill": skill, "path": path, "action": action.name()})
            })
            .collect();
        let conflicts: Vec<Value> = self.conflicts.iter().map(Conflict::to_value).collect();
        json!({
            "clean": self.is_clean(),
            "external": !self.lock.source.is_bundled(),
            "needs_approval": self.needs_approval(),
            "approval_digest": self.approval_digest(),
            "summary": summary,
            "skills": skills,
            "files": files,
            "conflicts": conflicts,
            "warnings": self.warnings,
            "lock": self.lock.to_value(),
        })
    }
}

/// The destinations of a project: explicit ones, then those of its agents, then `fallback`.
pub fn destination_roots(
    explicit: &[String],
    agents: &[String],
    fallback: Option<&str>,
) -> Result<Vec<String>, SkillError> {
    let mut roots = explicit.to_vec();
    for agent in agents {
        let (_, path) = AGENT_DESTINATIONS
            .iter()
            .find(|(name, _)| name == agent)
            .ok_or_else(|| {
                let name = agent.escape_debug();
                SkillError::new(
                    "UNKNOWN_AGENT",
                    format!("Unknown agent destination: {name}"),
                )
            })?;
        roots.push(path.to_string());
    }
    roots.extend(fallback.map(String::from));
    distinct_destinations(&roots)
}

/// Plan the installation of `request` from `registry` into `project`. Writes nothing.
///
/// Conflicts with files in the project are collected in the plan. An error means there is
/// no plan at all: the request, the registry or the lockfile is not acceptable.
pub fn plan_install(
    project: &Path,
    registry: &Path,
    catalog: &Catalog,
    request: &InstallRequest,
) -> Result<InstallPlan, SkillError> {
    if !project.is_dir() {
        return Err(SkillError::new(
            "UNREADABLE",
            format!("{} is not a directory", project.display()),
        ));
    }
    let roots = distinct_destinations(&request.destinations)?;
    if roots.is_empty() {
        return Err(SkillError::new(
            "NO_DESTINATION",
            "Name at least one directory to install skills in",
        ));
    }
    let overrides = request
        .overrides
        .as_deref()
        .map(relative_path)
        .transpose()?;
    let preset = match &request.preset {
        Some(id) => Some(catalog.resolve_preset(id)?.id),
        None => None,
    };
    let requested = request
        .skills
        .iter()
        .map(|raw| catalog.canonical_skill(raw))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let resolution = catalog.resolve(&request.skills)?;
    let mut planner = Planner::new(project)?;
    let mut warnings: Vec<String> = resolution
        .one_sided_conflicts
        .iter()
        .map(|(one, other)| format!("{one} declares a conflict with {other}"))
        .collect();
    let mut lock = Lockfile {
        source: request.source.clone(),
        preset,
        skills: BTreeMap::new(),
        created_directories: BTreeSet::new(),
    };
    for skill in &resolution.skills {
        let destinations: Vec<String> = roots
            .iter()
            .map(|root| format!("{root}/{}", skill.id))
            .collect();
        let mut files = BTreeMap::new();
        for file in &skill.files {
            let content = installed_content(project, registry, overrides.as_deref(), skill, file)?;
            files.insert(file.clone(), content_hash(&content));
            if starts_on_its_own(file, &content) {
                let id = &skill.id;
                warnings.push(format!(
                    "{id} asks agents to start it on their own ({file})"
                ));
            }
            for destination in &destinations {
                planner.write(&skill.id, file, format!("{destination}/{file}"), &content)?;
            }
        }
        let locked = LockedSkill {
            version: skill.version.clone(),
            destinations,
            dependencies: skill.dependencies.clone(),
            files,
            adopted: BTreeSet::new(),
        };
        lock.skills.insert(skill.id.clone(), locked);
    }
    let plan = planner.finish(lock)?;
    Ok(InstallPlan {
        skills: resolution
            .skills
            .iter()
            .map(|skill| PlannedSkill {
                id: skill.id.clone(),
                version: skill.version.clone(),
                requested: requested.contains(&skill.id),
            })
            .collect(),
        warnings,
        approval: request.approval.clone(),
        ..plan
    })
}

/// Plan the removal of every skill. Writes nothing. To remove only some, plan the
/// installation of the others.
pub fn plan_uninstall(project: &Path) -> Result<InstallPlan, SkillError> {
    let planner = Planner::new(project)?;
    let source = planner.prior.as_ref().map(|prior| prior.source.clone());
    planner.finish(Lockfile {
        source: source.unwrap_or_else(Source::bundled),
        preset: None,
        skills: BTreeMap::new(),
        created_directories: BTreeSet::new(),
    })
}

struct Planner<'a> {
    project: &'a Path,
    prior_lock: Option<Vec<u8>>,
    prior: Option<Lockfile>,
    /// Content hash of every file the current lockfile claims, by path, and whether it
    /// was adopted.
    managed: BTreeMap<String, (String, bool)>,
    writes: Vec<PlannedWrite>,
    removals: Vec<PlannedRemoval>,
    conflicts: Vec<Conflict>,
}

impl<'a> Planner<'a> {
    fn new(project: &'a Path) -> Result<Self, SkillError> {
        refuse_interrupted(project)?;
        let prior_lock = read_optional(project, LOCK_PATH)?;
        let prior = prior_lock.as_deref().map(Lockfile::parse).transpose()?;
        let managed = prior.iter().flat_map(Lockfile::managed_files);
        Ok(Self {
            project,
            managed: managed
                .map(|file| (file.path, (file.hash.to_string(), file.adopted)))
                .collect(),
            prior_lock,
            prior,
            writes: Vec::new(),
            removals: Vec::new(),
            conflicts: Vec::new(),
        })
    }

    /// Everything that follows from the writes and the skills in `lock`.
    fn finish(mut self, mut lock: Lockfile) -> Result<InstallPlan, SkillError> {
        for write in &self.writes {
            // A file stays adopted until it is gone and we write it ourselves.
            let was = self.managed.get(&write.path).is_some_and(|(_, was)| *was);
            if write.action == Action::Adopt || (was && write.action != Action::Add) {
                let skill = lock.skills.get_mut(&write.skill);
                skill.map(|skill| skill.adopted.insert(write.path.clone()));
            }
        }
        let targets = lock.managed_files();
        check_collisions(targets.iter().map(|file| file.path.as_str()))?;
        let prior = self.prior.take();
        if let Some(prior) = &prior {
            self.remove_leftovers(prior, &targets)?;
        }

        let paths = || targets.iter().map(|file| file.path.as_str());
        let needed: BTreeSet<&str> = paths().flat_map(parents).collect();
        let create_directories = missing_directories(self.project, paths())?;
        let created = prior.map(|prior| prior.created_directories);
        let (kept, unneeded): (BTreeSet<String>, BTreeSet<String>) = created
            .into_iter()
            .flatten()
            .partition(|directory| needed.contains(directory.as_str()));
        lock.created_directories = kept;
        lock.created_directories
            .extend(create_directories.iter().cloned());
        Ok(InstallPlan {
            skills: Vec::new(),
            writes: self.writes,
            removals: self.removals,
            conflicts: self.conflicts,
            warnings: Vec::new(),
            lock,
            prior_lock: self.prior_lock,
            create_directories,
            remove_directories: unneeded.into_iter().rev().collect(),
            approval: None,
        })
    }

    fn write(
        &mut self,
        skill: &str,
        file: &str,
        path: String,
        content: &[u8],
    ) -> Result<(), SkillError> {
        let wanted = content_hash(content);
        let managed = self.managed.get(&path).map(|(hash, _)| hash);
        let (action, before) = match read_below(self.project, &path)? {
            Found::Blocked(obstacle) => {
                self.conflict(ConflictKind::Obstacle(obstacle), skill, path);
                return Ok(());
            }
            Found::Missing => (Action::Add, None),
            Found::File(bytes) => {
                let before = Before::of(&bytes);
                let action = match managed {
                    Some(_) if before.content_hash == wanted => Action::Unchanged,
                    None if before.content_hash == wanted => Action::Adopt,
                    Some(hash) if before.content_hash == *hash => Action::Update,
                    Some(_) => {
                        self.conflict(ConflictKind::LocalEdit, skill, path);
                        return Ok(());
                    }
                    None => {
                        self.conflict(ConflictKind::Unmanaged, skill, path);
                        return Ok(());
                    }
                };
                (action, Some(before))
            }
        };
        self.writes.push(PlannedWrite {
            skill: skill.into(),
            file: file.into(),
            path,
            action,
            content: content.to_vec(),
            content_hash: wanted,
            before,
        });
        Ok(())
    }

    /// Remove what the old lockfile claims and the new one does not. SkillMesh did this
    /// only for skills removed whole; files dropped by a new version, and the copies in a
    /// destination no longer used, were left behind with nobody managing them.
    fn remove_leftovers(
        &mut self,
        prior: &Lockfile,
        targets: &[ManagedFile],
    ) -> Result<(), SkillError> {
        let kept: BTreeMap<String, &str> = targets
            .iter()
            .map(|file| (file.path.to_ascii_lowercase(), file.path.as_str()))
            .collect();
        for old in prior.managed_files() {
            match kept.get(&old.path.to_ascii_lowercase()) {
                Some(path) if *path == old.path => continue,
                Some(_) => {
                    self.conflict(ConflictKind::CaseRename, old.skill, old.path);
                    continue;
                }
                None => {}
            }
            if old.adopted {
                self.removals.push(PlannedRemoval {
                    skill: old.skill.into(),
                    file: old.file.into(),
                    path: old.path,
                    action: Action::Release,
                    before: None,
                });
                continue;
            }
            let (action, before) = match read_below(self.project, &old.path)? {
                Found::Missing => (Action::Missing, None),
                Found::Blocked(obstacle) => {
                    self.conflict(ConflictKind::Obstacle(obstacle), old.skill, old.path);
                    continue;
                }
                Found::File(bytes) => {
                    let before = Before::of(&bytes);
                    if before.content_hash != old.hash {
                        self.conflict(ConflictKind::LocalEdit, old.skill, old.path);
                        continue;
                    }
                    (Action::Remove, Some(before))
                }
            };
            self.removals.push(PlannedRemoval {
                skill: old.skill.into(),
                file: old.file.into(),
                path: old.path,
                action,
                before,
            });
        }
        Ok(())
    }

    fn conflict(&mut self, kind: ConflictKind, skill: &str, path: String) {
        self.conflicts.push(Conflict {
            kind,
            skill: skill.into(),
            path,
        });
    }
}

fn distinct_destinations(raw: &[String]) -> Result<Vec<String>, SkillError> {
    let mut roots: Vec<String> = Vec::new();
    for value in raw {
        let root = destination_path(value)?;
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    Ok(roots)
}

/// The bytes to install for one file: the package's, plus the project override if `file`
/// is the entrypoint. The lockfile hashes the result, so it matches what is on disk.
fn installed_content(
    project: &Path,
    registry: &Path,
    overrides: Option<&str>,
    skill: &Manifest,
    file: &str,
) -> Result<Vec<u8>, SkillError> {
    let mut content = package_file(registry, skill, file)?;
    if file != skill.entrypoint {
        return Ok(content);
    }
    if let Some((path, text)) = find_override(project, overrides, &skill.id)? {
        // Part of the hash: another wording would turn every overridden skill of a
        // SkillMesh project into an update.
        let banner = format!("\n\n---\n\n<!-- skillmesh: project override, edit {path} -->\n\n");
        content.extend(banner.into_bytes());
        content.extend(text);
    }
    Ok(content)
}

/// Whether a YAML file for an agent lets it start the skill unasked. This is a search in
/// each line, not a parser: any value but `false` counts.
fn starts_on_its_own(file: &str, content: &[u8]) -> bool {
    const KEY: &str = "allow_implicit_invocation";
    let name = file.to_ascii_lowercase();
    if !name.ends_with(".yaml") && !name.ends_with(".yml") {
        return false;
    }
    String::from_utf8_lossy(content).lines().any(|line| {
        let line = line.split('#').next().unwrap_or("");
        line.split_once(KEY).is_some_and(|(_, rest)| {
            let value = rest.trim_start_matches(['"', '\'', ' ', '\t', ':']);
            let end = value.find(|c: char| !c.is_ascii_alphanumeric());
            !value[..end.unwrap_or(value.len())].eq_ignore_ascii_case("false")
        })
    })
}

/// Read one declared file of a package and hold it to the hash the package promises.
pub(crate) fn package_file(
    registry: &Path,
    skill: &Manifest,
    file: &str,
) -> Result<Vec<u8>, SkillError> {
    let path = format!("skills/{}/{file}", skill.id);
    let content = read_optional(registry, &path)?.ok_or_else(|| {
        SkillError::new(
            "MISSING_FILE",
            format!("Skill {} declares {file}, which does not exist", skill.id),
        )
    })?;
    match skill.promised_hash(file) {
        Some(hash) if hash != content_hash(&content) => Err(SkillError::new(
            "INTEGRITY",
            format!("{path} does not match the hash in its manifest"),
        )),
        _ => Ok(content),
    }
}

/// The override of a skill: its path from the project root, and its bytes.
pub(crate) fn find_override(
    project: &Path,
    overrides: Option<&str>,
    id: &str,
) -> Result<Option<(String, Vec<u8>)>, SkillError> {
    let Some(directory) = overrides else {
        return Ok(None);
    };
    for path in [
        format!("{directory}/{id}.md"),
        format!("{directory}/{id}/SKILL.md"),
    ] {
        if let Some(bytes) = read_optional(project, &path)? {
            return Ok(Some((path, bytes)));
        }
    }
    Ok(None)
}
