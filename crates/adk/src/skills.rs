//! `adk skills`: the command line of the skill engine.
//!
//! A command that would change a project prints its plan, and carries it out only with
//! `--apply`. Text from a manifest may come from anyone, so nothing is printed without
//! passing through [`printable`] or [`printable_json`].

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use adk_skills::apply::{Recovery, apply, apply_rollback, forget_history, plan_rollback, recover};
use adk_skills::audit::{AuditOptions, audit_context};
use adk_skills::disk::read_optional;
use adk_skills::lock::{LOCK_PATH, Source};
use adk_skills::plan::{AGENT_DESTINATIONS, Action, ConflictKind, destination_roots};
use adk_skills::{
    Catalog, InstallPlan, InstallRequest, Lockfile, Manifest, SkillError, plan_install,
    plan_uninstall,
};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use tempfile::TempDir;

include!(concat!(env!("OUT_DIR"), "/registry.rs"));

const LICENSE: &str = include_str!("../../../LICENSE");

const FAILED: u8 = 1;
/// Files or skills conflict, or installed files are not as they were left.
const CONFLICT: u8 = 3;
const NOT_APPROVED: u8 = 4;
const RECOVERY_NEEDED: u8 = 5;

#[derive(Args)]
#[command(after_help = "\
Exit codes: 0 done, or a plan that can be applied; 1 error; 2 wrong arguments; 3 conflicts, \
or installed files that were edited or are missing; 4 external content not approved; \
5 an interrupted operation, run `adk skills recover`.")]
pub struct Skills {
    /// The project to work on.
    #[arg(long, global = true, value_name = "DIR", default_value = ".")]
    project: PathBuf,
    /// Print one JSON object instead of text.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct From {
    /// Use the catalogue in this directory instead of the one included in adk. Its content
    /// is not trusted.
    #[arg(long, value_name = "DIR")]
    registry: Option<PathBuf>,
}

#[derive(Args)]
struct Apply {
    /// Carry out the plan. Without this, nothing is written.
    #[arg(long)]
    apply: bool,
    /// Approve external content: the digest shown in the plan, once you have read the files.
    #[arg(long, value_name = "DIGEST")]
    approve: Option<String>,
}

#[derive(Subcommand)]
enum Command {
    /// List the skills of the catalogue, or those that match every word.
    List {
        words: Vec<String>,
        #[command(flatten)]
        from: From,
    },
    /// Show what a skill declares about itself.
    Show {
        skill: String,
        #[command(flatten)]
        from: From,
    },
    /// Plan the installation of skills and what they depend on; with --apply, do it.
    Install {
        /// Ids from `adk skills list`.
        #[arg(required = true, value_name = "SKILL")]
        skills: Vec<String>,
        /// Install where this agent looks for skills. Can be repeated.
        #[arg(long = "agent", value_name = "AGENT", value_parser = AGENT_DESTINATIONS.map(|(name, _)| name))]
        agents: Vec<String>,
        /// Install in this directory of the project. Can be repeated.
        #[arg(long = "destination", value_name = "DIR")]
        destinations: Vec<String>,
        #[command(flatten)]
        from: From,
        #[command(flatten)]
        apply: Apply,
    },
    /// Plan the update of all installed skills to the catalogue; with --apply, do it.
    Update {
        #[command(flatten)]
        from: From,
        #[command(flatten)]
        apply: Apply,
    },
    /// Plan the removal of some skills or of all; with --apply, do it.
    Uninstall {
        /// Ids of installed skills.
        #[arg(
            required_unless_present = "all",
            conflicts_with = "all",
            value_name = "SKILL"
        )]
        skills: Vec<String>,
        /// Remove every skill. This needs no catalogue.
        #[arg(long)]
        all: bool,
        #[command(flatten)]
        from: From,
        #[command(flatten)]
        apply: Apply,
    },
    /// Check the installed files and measure how much context the skills use.
    Status {
        #[command(flatten)]
        from: From,
    },
    /// Plan the return to the state before the last operation; with --apply, do it.
    Rollback {
        /// Carry out the plan. Without this, nothing is written.
        #[arg(long)]
        apply: bool,
    },
    /// Undo or complete an interrupted operation.
    Recover,
    /// Delete the state kept for `rollback`.
    ForgetHistory,
    /// Print the licences and notices of the catalogue.
    Licenses {
        #[command(flatten)]
        from: From,
    },
}

/// What a command prints: a JSON object, or lines that may hold untrusted text.
#[derive(Default)]
struct Report {
    value: Value,
    lines: Vec<String>,
    /// Why the plan was not carried out, or cannot be.
    error: Option<SkillError>,
    code: u8,
}

impl Report {
    fn new(command: &str) -> Self {
        Self {
            value: json!({"format": 1, "command": command}),
            ..Self::default()
        }
    }

    fn line(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
    }

    fn list(&mut self, title: &str, items: &[String]) {
        if !items.is_empty() {
            self.line(format!("{title}: {}", items.join(", ")));
        }
    }

    fn fail(&mut self, error: SkillError) {
        self.code = code(&error);
        self.value["error"] = json!({
            "code": error.code, "message": error.message, "hint": hint(error.code),
        });
        self.error = Some(error);
    }
}

pub fn run(skills: &Skills) -> ExitCode {
    let report = execute(&skills.command, &skills.project).unwrap_or_else(|error| {
        let mut report = Report::new(name(&skills.command));
        report.fail(error);
        report
    });
    match print(&report, skills.json) {
        Ok(()) => ExitCode::from(report.code),
        Err(error) => {
            eprintln!("adk: {error}");
            ExitCode::FAILURE
        }
    }
}

fn print(report: &Report, json: bool) -> io::Result<()> {
    let mut output = io::stdout().lock();
    if json {
        return writeln!(output, "{}", printable_json(&report.value));
    }
    for line in &report.lines {
        writeln!(output, "{}", printable(line))?;
    }
    if let Some(error) = &report.error {
        eprintln!("adk: {}", printable(&error.to_string()));
        if let Some(hint) = hint(error.code) {
            eprintln!("{hint}");
        }
    }
    Ok(())
}

/// Characters that move the cursor, change colours, hide text or reorder it.
fn is_unprintable(character: char) -> bool {
    character.is_control()
        || matches!(character,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// `text` on one line, with every unprintable character spelled out.
fn printable(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    for character in text.chars() {
        if is_unprintable(character) {
            clean.extend(character.escape_unicode());
        } else {
            clean.push(character);
        }
    }
    clean
}

/// JSON may go to a terminal too. Outside ASCII, characters only occur inside strings.
fn printable_json(value: &Value) -> String {
    let mut clean = String::new();
    for character in value.to_string().chars() {
        if is_unprintable(character) {
            for unit in character.encode_utf16(&mut [0; 2]) {
                clean.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            clean.push(character);
        }
    }
    clean
}

fn code(error: &SkillError) -> u8 {
    match error.code {
        "PLAN_HAS_CONFLICTS" | "SKILL_CONFLICT" | "RECOVERY_BLOCKED" => CONFLICT,
        "NOT_APPROVED" => NOT_APPROVED,
        "RECOVERY_NEEDED" => RECOVERY_NEEDED,
        _ => FAILED,
    }
}

fn hint(code: &str) -> Option<&'static str> {
    Some(match code {
        "RECOVERY_NEEDED" => {
            "An operation on this project is still running or was cut short, so its files may be \
             half changed. If no other adk is running, run `adk skills recover`: it goes back to \
             the state before that operation or, if all its changes were made, completes it."
        }
        "RECOVERY_BLOCKED" => {
            "Someone changed those files after the interruption, and nothing was touched. Move \
             them out of the project and run `adk skills recover` again."
        }
        "NOT_APPROVED" => {
            "Read the files of the skills, then repeat the command with --approve and the \
             approval digest of the plan. If a file changes, so does the digest."
        }
        "NO_DESTINATION" => "Say where with --agent or --destination.",
        "PLAN_HAS_CONFLICTS" => {
            "Those files are not adk's to replace. Move, delete or restore them and try again."
        }
        "STALE_PLAN" => "The project changed while planning. Try again.",
        "BUSY" => "Wait until it ends and try again.",
        _ => return None,
    })
}

fn name(command: &Command) -> &'static str {
    match command {
        Command::List { .. } => "list",
        Command::Show { .. } => "show",
        Command::Install { .. } => "install",
        Command::Update { .. } => "update",
        Command::Uninstall { .. } => "uninstall",
        Command::Status { .. } => "status",
        Command::Rollback { .. } => "rollback",
        Command::Recover => "recover",
        Command::ForgetHistory => "forget-history",
        Command::Licenses { .. } => "licenses",
    }
}

fn execute(command: &Command, project: &Path) -> Result<Report, SkillError> {
    if !project.is_dir() {
        return Err(SkillError::new(
            "UNREADABLE",
            format!("{} is not a directory", project.display()),
        ));
    }
    let project = &std::path::absolute(project)
        .map_err(|error| SkillError::new("UNREADABLE", error.to_string()))?;
    let mut report = Report::new(name(command));
    match command {
        Command::List { words, from } => list(&mut report, project, words, &Registry::open(from)?)?,
        Command::Show { skill, from } => show(&mut report, project, skill, &Registry::open(from)?)?,
        Command::Install {
            skills,
            agents,
            destinations,
            from,
            apply,
        } => {
            let registry = Registry::open(from)?;
            let installed = installed(project)?;
            let mut named = BTreeSet::new();
            for skill in skills {
                named.insert(registry.id(skill)?);
            }
            let mut wanted = Wanted::of(installed.as_ref());
            wanted.skills.extend(named.iter().cloned());
            let explicit = destination_roots(destinations, agents, None)?;
            wanted.destinations.extend(explicit);
            let plan = wanted.plan(project, &registry, installed.as_ref(), apply)?;
            describe(
                &mut report,
                project,
                Some(&registry),
                &plan,
                installed.as_ref(),
                &named,
            );
            carry_out(&mut report, project, &plan, apply.apply);
        }
        Command::Update { from, apply } => {
            let registry = Registry::open(from)?;
            let installed = Some(installed(project)?.ok_or_else(not_installed)?);
            let wanted = Wanted::of(installed.as_ref());
            let plan = wanted.plan(project, &registry, installed.as_ref(), apply)?;
            let named = wanted.skills;
            describe(
                &mut report,
                project,
                Some(&registry),
                &plan,
                installed.as_ref(),
                &named,
            );
            carry_out(&mut report, project, &plan, apply.apply);
        }
        Command::Uninstall {
            skills,
            all: _,
            from,
            apply,
        } => uninstall(&mut report, project, skills, from, apply)?,
        Command::Status { from } => status(&mut report, project, from)?,
        Command::Rollback { apply } => rollback(&mut report, project, *apply)?,
        Command::Recover => {
            let (result, line) = match recover(project)? {
                Recovery::Nothing => ("nothing", "Nothing was interrupted."),
                Recovery::Undone => (
                    "undone",
                    "The interrupted operation was undone: the project is as before it.",
                ),
                Recovery::Completed => (
                    "completed",
                    "The interrupted operation had made all its changes and is now complete.",
                ),
            };
            report.value["result"] = json!(result);
            report.line(line);
        }
        Command::ForgetHistory => {
            forget_history(project)?;
            report.line("There is no previous state to return to now.");
        }
        Command::Licenses { from } => licenses(&mut report, &Registry::open(from)?)?,
    }
    Ok(report)
}

/// A catalogue on disk.
struct Registry {
    path: PathBuf,
    catalog: Catalog,
    external: bool,
    /// The included catalogue is written here for as long as the command runs.
    _files: Option<TempDir>,
}

impl Registry {
    fn open(from: &From) -> Result<Self, SkillError> {
        if let Some(path) = &from.registry {
            // Without this, a wrong path would be an empty catalogue.
            if !path.join("skills").is_dir() {
                return Err(SkillError::new(
                    "UNREADABLE",
                    format!("{} has no skills directory", path.display()),
                ));
            }
            return Ok(Self {
                catalog: Catalog::load(path)?,
                path: path.clone(),
                external: true,
                _files: None,
            });
        }
        let extract = || -> io::Result<TempDir> {
            let directory = tempfile::Builder::new().prefix("adk-skills-").tempdir()?;
            for (name, content) in FILES {
                let path = directory.path().join(name);
                fs::create_dir_all(path.parent().unwrap_or(directory.path()))?;
                fs::write(path, content)?;
            }
            Ok(directory)
        };
        let files = extract().map_err(|error| {
            SkillError::new(
                "WRITE_FAILED",
                format!("Cannot unpack the catalogue in the temporary directory: {error}"),
            )
        })?;
        Ok(Self {
            path: files.path().into(),
            catalog: Catalog::load(files.path())?,
            external: false,
            _files: Some(files),
        })
    }

    fn source(&self) -> Source {
        if self.external {
            Source::folder()
        } else {
            Source::bundled()
        }
    }

    fn describe(&self) -> String {
        if self.external {
            format!(
                "external directory {}, not reviewed by ADK",
                self.path.display()
            )
        } else {
            "the catalogue included in adk".into()
        }
    }

    /// The canonical id of a skill named by a person.
    fn id(&self, raw: &str) -> Result<String, SkillError> {
        if raw.contains('@') {
            return Err(SkillError::new(
                "VERSION_NOT_SUPPORTED",
                format!("{raw}: a catalogue holds one version of each skill; write only the id"),
            ));
        }
        let id = self.catalog.canonical_skill(raw)?;
        match self.catalog.skill(&id) {
            Some(_) => Ok(id),
            None => Err(SkillError::new(
                "UNKNOWN_SKILL",
                format!("Unknown skill: {id}"),
            )),
        }
    }
}

fn not_installed() -> SkillError {
    SkillError::new("NOT_INSTALLED", "No skills are installed in this project")
}

/// The lockfile as it is, for commands that must work during an operation.
fn locked(project: &Path) -> Result<Option<Lockfile>, SkillError> {
    let bytes = read_optional(project, LOCK_PATH)?;
    bytes.as_deref().map(Lockfile::parse).transpose()
}

/// The lockfile, unless an operation was interrupted.
fn installed(project: &Path) -> Result<Option<Lockfile>, SkillError> {
    let bytes = plan_uninstall(project)?.prior_lock;
    bytes.as_deref().map(Lockfile::parse).transpose()
}

/// The complete set of skills to have, and where. One catalogue serves a whole project,
/// so every installed skill is planned again with the ones asked for.
struct Wanted {
    skills: BTreeSet<String>,
    destinations: BTreeSet<String>,
}

impl Wanted {
    fn of(installed: Option<&Lockfile>) -> Self {
        let skills = || installed.iter().flat_map(|lock| &lock.skills);
        let roots = skills().flat_map(|(id, skill)| {
            let root =
                move |path: &String| Some(path.strip_suffix(id)?.trim_end_matches('/').into());
            skill.destinations.iter().filter_map(root)
        });
        Self {
            skills: skills().map(|(id, _)| id.clone()).collect(),
            destinations: roots.collect(),
        }
    }

    fn plan(
        &self,
        project: &Path,
        registry: &Registry,
        installed: Option<&Lockfile>,
        apply: &Apply,
    ) -> Result<InstallPlan, SkillError> {
        if let Some(lock) = installed
            && lock.source.is_bundled() == registry.external
        {
            let message = if registry.external {
                "The installed skills come from the catalogue included in adk. Uninstall them \
                 before using another one"
            } else {
                "The installed skills come from an external catalogue. Name it with --registry, \
                 or uninstall them with `adk skills uninstall --all`"
            };
            return Err(SkillError::new("SOURCE_MISMATCH", message));
        }
        let request = InstallRequest {
            skills: self.skills.iter().cloned().collect(),
            preset: None,
            destinations: self.destinations.iter().cloned().collect(),
            overrides: None,
            source: registry.source(),
            approval: apply.approve.clone(),
        };
        let plan = plan_install(project, &registry.path, &registry.catalog, &request)?;
        // Otherwise a skill installed in between would be taken for one to remove.
        let planned_on = plan
            .prior_lock
            .as_deref()
            .map(Lockfile::parse)
            .transpose()?;
        if planned_on.as_ref() != installed {
            return Err(SkillError::new("STALE_PLAN", "The lockfile changed"));
        }
        Ok(plan)
    }
}

fn uninstall(
    report: &mut Report,
    project: &Path,
    skills: &[String],
    from: &From,
    apply: &Apply,
) -> Result<(), SkillError> {
    let lock = installed(project)?.ok_or_else(not_installed)?;
    let mut wanted = Wanted::of(Some(&lock));
    let mut registry = None;
    let mut named = BTreeSet::new();
    for skill in skills {
        // The catalogue may no longer have it, but it knows the aliases.
        let id = if wanted.skills.contains(skill) {
            skill.clone()
        } else {
            let open = match registry.take() {
                Some(open) => open,
                None => Registry::open(from)?,
            };
            registry.insert(open).id(skill)?
        };
        if !lock.skills.contains_key(&id) {
            let message = format!("{id} is not installed");
            return Err(SkillError::new("NOT_INSTALLED", message));
        }
        named.insert(id);
    }
    wanted.skills.retain(|id| !named.contains(id));
    if named.is_empty() || wanted.skills.is_empty() {
        let plan = plan_uninstall(project)?;
        describe(report, project, None, &plan, Some(&lock), &named);
        carry_out(report, project, &plan, apply.apply);
        return Ok(());
    }
    let registry = match registry {
        Some(registry) => registry,
        None => Registry::open(from)?,
    };
    let plan = wanted.plan(project, &registry, Some(&lock), apply)?;
    if let Some(needed) = plan.skills.iter().find(|skill| named.contains(&skill.id)) {
        let needs = |id: &&String| {
            let only = registry.catalog.resolve(&[id.to_string()]);
            only.is_ok_and(|found| found.skills.iter().any(|skill| skill.id == needed.id))
        };
        let by: Vec<&str> = wanted
            .skills
            .iter()
            .filter(needs)
            .map(String::as_str)
            .collect();
        return Err(SkillError::new(
            "STILL_NEEDED",
            format!("{} is needed by {}", needed.id, by.join(", ")),
        ));
    }
    describe(report, project, Some(&registry), &plan, Some(&lock), &named);
    carry_out(report, project, &plan, apply.apply);
    Ok(())
}

/// Report an install, update or uninstall plan.
fn describe(
    report: &mut Report,
    project: &Path,
    registry: Option<&Registry>,
    plan: &InstallPlan,
    installed: Option<&Lockfile>,
    named: &BTreeSet<String>,
) {
    let mut value = plan.to_value();
    let before = |id: &str| Some(installed?.skills.get(id)?.version.clone());
    let mut warnings = plan.warnings.clone();
    let mut changed: BTreeMap<&str, bool> = BTreeMap::new();
    for write in &plan.writes {
        let changes = matches!(write.action, Action::Add | Action::Update);
        *changed.entry(&write.skill).or_default() |= changes;
    }

    report.line(format!("Project: {}", project.display()));
    if let Some(registry) = registry {
        report.line(format!("Source: {}", registry.describe()));
    }
    let mut skills = Vec::new();
    for skill in &plan.skills {
        let installed_version = before(&skill.id);
        let reason = if named.contains(&skill.id) {
            "requested"
        } else if installed_version.is_some() {
            "installed"
        } else {
            "dependency"
        };
        if reason == "installed" && changed.get(skill.id.as_str()) == Some(&true) {
            warnings.push(format!(
                "{} is already installed and its files change too",
                skill.id
            ));
        }
        let from = match &installed_version {
            Some(version) if *version != skill.version => format!("{version} -> "),
            _ => String::new(),
        };
        report.line(format!(
            "Skill {} {from}{} ({reason})",
            skill.id, skill.version
        ));
        let mut entry = json!({});
        if let Some(manifest) = registry.and_then(|registry| registry.catalog.skill(&skill.id)) {
            entry = details(manifest);
            terms(report, manifest);
            warnings.extend(unsupported(manifest, plan));
        }
        entry["reason"] = json!(reason);
        entry["installed_version"] = json!(installed_version);
        skills.push(entry);
    }
    for (_, action, path) in file_actions(plan) {
        if action != Action::Unchanged {
            report.line(format!("  {:<8} {path}", action.name()));
        }
    }
    let unchanged = &value["summary"]["unchanged"];
    if *unchanged != json!(0) {
        report.line(format!("  {unchanged} files unchanged"));
    }
    for conflict in &plan.conflicts {
        report.line(format!("Conflict: {}", conflict.message()));
    }
    for warning in &warnings {
        report.line(format!("Warning: {warning}"));
    }
    if plan.needs_approval() {
        report.line(format!("Approval digest: {}", plan.approval_digest()));
    }
    value["skills"] = json!(skills);
    value["warnings"] = json!(warnings);
    value["project"] = json!(project.display().to_string());
    value["source"] = plan.lock.source.to_value();
    if let (Value::Object(report), Value::Object(plan)) = (&mut report.value, value) {
        report.extend(plan);
    }
}

fn file_actions(plan: &InstallPlan) -> Vec<(&str, Action, &str)> {
    let writes = plan.writes.iter();
    let writes = writes.map(|w| (w.skill.as_str(), w.action, w.path.as_str()));
    let removals = plan.removals.iter();
    let removals = removals.map(|r| (r.skill.as_str(), r.action, r.path.as_str()));
    writes.chain(removals).collect()
}

/// Agents and the system for which a skill does not claim to work.
fn unsupported(skill: &Manifest, plan: &InstallPlan) -> Vec<String> {
    let mut warnings = Vec::new();
    let destinations = plan
        .lock
        .skills
        .get(&skill.id)
        .map(|skill| &skill.destinations);
    for (agent, root) in AGENT_DESTINATIONS {
        let path = format!("{root}/{}", skill.id);
        let used = destinations.is_some_and(|paths| paths.contains(&path));
        if used && !skill.agents.iter().any(|name| name == agent) {
            warnings.push(format!("{} does not declare support for {agent}", skill.id));
        }
    }
    let system = std::env::consts::OS;
    if !skill.platforms.iter().any(|name| name == system) {
        warnings.push(format!(
            "{} does not declare support for {system}",
            skill.id
        ));
    }
    warnings
}

fn carry_out(report: &mut Report, project: &Path, plan: &InstallPlan, wanted: bool) {
    let result = wanted.then(|| apply(project, plan));
    let nothing = file_actions(plan)
        .iter()
        .all(|(_, action, _)| *action == Action::Unchanged);
    conclude(report, result, plan.is_clean(), nothing);
}

fn conclude(
    report: &mut Report,
    result: Option<Result<(), SkillError>>,
    clean: bool,
    nothing: bool,
) {
    report.value["applied"] = json!(matches!(result, Some(Ok(()))));
    match result {
        Some(Ok(())) => report.line("Done."),
        Some(Err(error)) => report.fail(error),
        None if !clean => {
            report.code = CONFLICT;
            report.line("Nothing was written. The conflicts must be solved first.");
        }
        None if nothing => report.line("Nothing to do."),
        None => report.line("Nothing was written. Repeat the command with --apply to do this."),
    }
}

fn rollback(report: &mut Report, project: &Path, wanted: bool) -> Result<(), SkillError> {
    let plan = plan_rollback(project)?;
    report.line(format!("Project: {}", project.display()));
    for (path, action) in &plan.files {
        report.line(format!("  {:<8} {path}", action.name()));
    }
    for conflict in &plan.conflicts {
        report.line(format!("Conflict: {}", conflict.message()));
    }
    let skills = plan.lock.iter().flat_map(|lock| &lock.skills);
    let skills: Vec<String> = skills
        .map(|(id, skill)| format!("{id} {}", skill.version))
        .collect();
    if skills.is_empty() {
        report.line("Skills afterwards: none");
    }
    report.list("Skills afterwards", &skills);
    if let Value::Object(value) = plan.to_value() {
        report.value.as_object_mut().unwrap().extend(value);
    }
    report.value["project"] = json!(project.display().to_string());
    let result = wanted.then(|| apply_rollback(project, &plan));
    conclude(report, result, plan.is_clean(), false);
    Ok(())
}

/// What a manifest declares. The permissions of a skill are its conditions of use: the
/// format has nothing else, and installing grants none.
fn details(skill: &Manifest) -> Value {
    let mut value = json!({
        "id": skill.id,
        "name": skill.name,
        "version": skill.version,
        "description": skill.description,
        "category": skill.category,
        "dependencies": skill.dependencies,
        "conflicts": skill.conflicts,
        "agents": skill.agents,
        "platforms": skill.platforms,
        "files": skill.files,
        "source_repositories": skill.source_repositories,
        "license": null,
        "conditions": null,
        "applicable_tasks": null,
        "risk_levels": null,
        "context_bytes": null,
        "provenance": null,
    });
    if let Some(catalogue) = &skill.catalogue {
        let provenance = &catalogue.provenance;
        let lineage: Vec<Value> = provenance
            .lineage
            .iter()
            .map(|ancestor| {
                json!({
                    "repository": ancestor.repository,
                    "relation": ancestor.relation,
                    "release": ancestor.release,
                    "commit": ancestor.commit,
                    "license": ancestor.license,
                })
            })
            .collect();
        value["license"] = json!(provenance.license);
        value["conditions"] = json!(catalogue.mandatory_conditions);
        value["applicable_tasks"] = json!(catalogue.applicable_tasks);
        value["risk_levels"] = json!(catalogue.risk_levels);
        value["context_bytes"] = json!({
            "entrypoint": catalogue.estimated_context_size.entrypoint,
            "total": catalogue.estimated_context_size.total,
        });
        value["provenance"] = json!({
            "origin": provenance.origin,
            "commit": provenance.commit,
            "path": provenance.path,
            "modifications": provenance.modifications,
            "lineage": lineage,
        });
    }
    value
}

/// What a person should know before accepting a skill.
fn terms(report: &mut Report, skill: &Manifest) {
    let catalogue = skill.catalogue.as_ref();
    match catalogue.map(|catalogue| &catalogue.provenance) {
        Some(from) => report.line(format!(
            "  Licence: {}; from {} at {}",
            from.license, from.origin, from.commit
        )),
        None => report.line("  Licence: not declared"),
    }
    report.list("  Depends on", &skill.dependencies);
    report.list("  Conflicts with", &skill.conflicts);
    for condition in catalogue.iter().flat_map(|c| &c.mandatory_conditions) {
        report.line(format!("  Condition: {condition}"));
    }
}

fn list(
    report: &mut Report,
    project: &Path,
    words: &[String],
    registry: &Registry,
) -> Result<(), SkillError> {
    let lock = locked(project)?;
    let words: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let mut skills = Vec::new();
    for id in registry.catalog.skill_ids() {
        let Some(skill) = registry.catalog.skill(id) else {
            continue;
        };
        let mut text = vec![&skill.id, &skill.name, &skill.description, &skill.category];
        text.extend(&skill.tags);
        text.extend(skill.catalogue.iter().flat_map(|c| &c.applicable_tasks));
        let matches = |word: &String| text.iter().any(|text| text.to_lowercase().contains(word));
        if !words.iter().all(matches) {
            continue;
        }
        let version = lock.as_ref().and_then(|lock| lock.skills.get(id));
        let version = version.map(|skill| &skill.version);
        let note = version.map_or(String::new(), |version| format!(" (installed: {version})"));
        report.line(format!("{id} {}{note}", skill.version));
        report.line(format!("  {}", skill.description));
        skills.push(json!({
            "id": id, "name": skill.name, "version": skill.version,
            "description": skill.description, "category": skill.category,
            "installed_version": version,
        }));
    }
    if skills.is_empty() {
        report.line("No skill matches.");
    }
    report.value["source"] = registry.source().to_value();
    report.value["skills"] = json!(skills);
    Ok(())
}

fn show(
    report: &mut Report,
    project: &Path,
    skill: &str,
    registry: &Registry,
) -> Result<(), SkillError> {
    let id = registry.id(skill)?;
    let resolved = registry.catalog.resolve(std::slice::from_ref(&id));
    let Some(skill) = registry.catalog.skill(&id) else {
        return Ok(());
    };
    let lock = locked(project)?;
    let version = lock.as_ref().and_then(|lock| lock.skills.get(&id));
    let mut value = details(skill);
    value["installed_version"] = json!(version.map(|skill| &skill.version));
    report.line(format!("{id} {} - {}", skill.version, skill.name));
    report.line(format!("  {}", skill.description));
    report.line(format!("  Source: {}", registry.describe()));
    if let Some(version) = version {
        report.line(format!("  Installed: {}", version.version));
    }
    terms(report, skill);
    if let Ok(resolved) = resolved {
        let others = resolved.skills.iter().map(|skill| skill.id.clone());
        let others: Vec<String> = others.filter(|other| *other != id).collect();
        value["installs_also"] = json!(others);
        report.list("  Installs also", &others);
    }
    report.list("  Agents declared", &skill.agents);
    report.list("  Platforms declared", &skill.platforms);
    if let Some(catalogue) = &skill.catalogue {
        report.list("  Suited to", &catalogue.applicable_tasks);
        report.list("  Risk profiles", &catalogue.risk_levels);
        let size = catalogue.estimated_context_size;
        report.line(format!(
            "  Context: {} bytes when used, {} with its references",
            size.entrypoint, size.total
        ));
        for ancestor in &catalogue.provenance.lineage {
            report.line(format!(
                "  Descends from: {} ({}, {})",
                ancestor.repository, ancestor.relation, ancestor.license
            ));
        }
    }
    report.list("  Files", &skill.files);
    report.line("  Not evaluated: nobody has measured yet whether it helps an agent.");
    report.value["source"] = registry.source().to_value();
    report.value["skill"] = value;
    Ok(())
}

fn status(report: &mut Report, project: &Path, from: &From) -> Result<(), SkillError> {
    let found = plan_uninstall(project)?;
    let history = match plan_rollback(project) {
        Ok(_) => "available",
        Err(error) if error.code == "NO_HISTORY" => "none",
        Err(_) => "unusable",
    };
    report.value["project"] = json!(project.display().to_string());
    report.value["rollback"] = json!(history);
    report.line(format!("Project: {}", project.display()));
    report.line(format!("Previous state for rollback: {history}"));
    let Some(lock) = found
        .prior_lock
        .as_deref()
        .map(Lockfile::parse)
        .transpose()?
    else {
        report.value["skills"] = json!([]);
        report.line("No skills are installed.");
        return Ok(());
    };

    // Planning to remove everything looks at every file.
    let mut files: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for removal in &found.removals {
        let state = match removal.action {
            Action::Missing => "missing",
            Action::Release => "adopted",
            _ => "intact",
        };
        let files = files.entry(&removal.skill).or_default();
        files.push((&removal.path, state));
    }
    for conflict in &found.conflicts {
        let state = match conflict.kind {
            ConflictKind::LocalEdit => "edited",
            _ => "blocked",
        };
        let files = files.entry(&conflict.skill).or_default();
        files.push((&conflict.path, state));
    }

    let registry = Registry::open(from)?;
    let same_source = lock.source.is_bundled() != registry.external;
    let catalog = same_source.then_some(&registry.catalog);
    let available = |id: &str| Some(&catalog?.skill(id)?.version);
    let mut skills = Vec::new();
    for (id, skill) in &lock.skills {
        let newer = available(id).filter(|version| **version != skill.version);
        let note = newer.map_or(String::new(), |version| format!(" (catalogue: {version})"));
        report.line(format!("Skill {id} {}{note}", skill.version));
        report.list("  Installed in", &skill.destinations);
        let files = files.remove(id.as_str()).unwrap_or_default();
        for (path, state) in &files {
            if !matches!(*state, "intact" | "adopted") {
                report.code = CONFLICT;
                report.line(format!("  {state:<8} {path}"));
            }
        }
        let files: Vec<Value> = files
            .iter()
            .map(|(path, state)| json!({"path": path, "state": state}))
            .collect();
        skills.push(json!({
            "id": id, "version": skill.version, "catalogue_version": available(id),
            "destinations": skill.destinations, "files": files,
        }));
    }
    report.value["source"] = lock.source.to_value();
    report.value["skills"] = json!(skills);
    report.value["context"] = Value::Null;
    let Some(catalog) = catalog else {
        report.line("Context: unknown; name the catalogue of these skills with --registry");
        return Ok(());
    };
    let known = lock.skills.keys().filter(|id| catalog.skill(id).is_some());
    let known: Vec<String> = known.cloned().collect();
    let audit = audit_context(&registry.path, catalog, &known, &AuditOptions::default())?;
    let audit = audit.to_value();
    let total = |field: &str| audit["totals"][field].clone();
    report.line(format!(
        "Context, by the catalogue: {} characters always, {} more if all are used, {} in references",
        total("discoveryCharacters"),
        total("entrypointCharacters"),
        total("onDemandReferenceCharacters"),
    ));
    for issue in audit["issues"].as_array().into_iter().flatten() {
        let message = issue["message"].as_str().unwrap_or_default();
        report.line(format!("Warning: {message}"));
    }
    report.value["context"] = audit;
    Ok(())
}

fn licenses(report: &mut Report, registry: &Registry) -> Result<(), SkillError> {
    let notice = read_optional(&registry.path, "NOTICE")?;
    let notice = notice.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let license = (!registry.external).then_some(LICENSE);
    for text in [license, notice.as_deref()].into_iter().flatten() {
        report.lines.extend(text.lines().map(String::from));
        report.line("");
    }
    if license.is_none() && notice.is_none() {
        report.line("This catalogue has no NOTICE file.");
    }
    report.value["license"] = json!(license);
    report.value["notice"] = json!(notice);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unprintable_characters_are_spelled_out() {
        let hostile = "a\u{1b}[2J\r\n\t\u{7f}\u{9b}\u{202e}\u{200b}\u{e0041}é漢";
        let clean = r"a\u{1b}[2J\u{d}\u{a}\u{9}\u{7f}\u{9b}\u{202e}\u{200b}\u{e0041}é漢";
        assert_eq!(printable(hostile), clean);
        let value = json!({ hostile: [hostile] });
        let printed = printable_json(&value);
        assert!(!printed.chars().any(is_unprintable), "{printed}");
        assert_eq!(serde_json::from_str::<Value>(&printed).unwrap(), value);
    }

    #[test]
    fn the_embedded_catalogue_is_sorted_and_has_its_notice() {
        assert!(FILES.is_sorted_by(|one, other| one.0 < other.0));
        assert!(FILES.iter().any(|(name, _)| *name == "NOTICE"));
    }
}
