//! `bootstrap.py`: what `agentic-discipline init` does.

use crate::adapters::{detect_adapters, resolve_adapters, sync_adapters};
use crate::control::{self, CONTROL_DIRECTORY, outcome};
use crate::error::{Error, Result, agentic};
use crate::files::{mkdirs, resolve, rmtree, show, write_bytes, write_text};
use crate::json::{self, Json};
use crate::profiles::{
    Detection, annotate_gate_availability, build_quality_config, detect_projects, is_required,
    load_profiles, requested_projects,
};
use crate::report::{flag, list, text, texts, usable};
use crate::text::{decode, rstrip, splitlines, strip};
use crate::{payload, readiness};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What goes from the payload into `.agentic/`: a file, or a folder when it ends in `/`.
const PAYLOAD: [(&str, &str); 6] = [
    ("MASTER_PROMPT.md", ".agentic/MASTER_PROMPT.md"),
    ("skills/", ".agentic/playbooks"),
    ("policies/", ".agentic/policies"),
    ("schemas/", ".agentic/schemas"),
    ("templates/", ".agentic/templates"),
    (
        "config/risk-weights.json",
        ".agentic/config/risk-weights.json",
    ),
];

/// The layout that this release installs. A project with a higher one belongs to a newer kit.
pub const PAYLOAD_SCHEMA: u32 = 3;

const MANAGED_MARKER: &str = "# Agentic Discipline managed outputs";
const MANAGED_ENTRIES: [&str; 5] = [
    "artifacts/",
    ".agent-memory/",
    ".agentic/verification/artifacts/",
    ".agentic/export/",
    // State and evidence belong to a checkout and not to history.
    ".agentic/control/",
];

/// The options of `init`.
#[derive(Debug, Clone)]
pub struct Options {
    /// `--profile`: these instead of the ones detected.
    pub profiles: Vec<String>,
    /// `--profile-file`.
    pub profile_files: Vec<PathBuf>,
    pub force: bool,
    pub max_depth: i64,
    /// `--adapter`: these instead of the ones detected.
    pub adapters: Option<Vec<String>>,
    pub dry_run: bool,
    /// Nothing for an ordinary run, true for `--adopt` and false for `--no-adopt`.
    pub adopt: Option<bool>,
    pub rules_only: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            profiles: Vec::new(),
            profile_files: Vec::new(),
            force: false,
            max_depth: 4,
            adapters: None,
            dry_run: false,
            adopt: None,
            rules_only: false,
        }
    }
}

/// One installation: where, how, and what it did.
struct Installation<'a> {
    root: PathBuf,
    options: &'a Options,
    actions: Vec<String>,
}

/// `_prepare_target`. The payload is inside the executable, so the kit is recognised by the
/// shape of its source tree.
fn prepare_target(target: &Path, dry_run: bool) -> Result<PathBuf> {
    let root = resolve(target)?;
    if root.parent().is_none() {
        return agentic("refusing to bootstrap into a filesystem root");
    }
    if readiness::shape(&root) == "checkout" {
        return agentic("refusing to bootstrap the kit into itself");
    }
    if !dry_run {
        mkdirs(&root)?;
    }
    Ok(root)
}

impl Installation<'_> {
    /// Whether an existing file stays as it is.
    fn keeps(&mut self, target: &Path) -> bool {
        let keeps = target.exists() && !self.options.force;
        if keeps {
            let action = format!("SKIP {} (already exists)", show(target));
            self.actions.push(action);
        }
        keeps
    }

    /// `_copy_item`.
    fn copy(&mut self, source: &str, target: &Path) -> Result<()> {
        if self.keeps(target) {
            return Ok(());
        }
        if !self.options.dry_run {
            if source.ends_with('/') {
                if target.exists() {
                    rmtree(target)?;
                }
                for name in payload::names(source) {
                    let path = target.join(&name[source.len()..]);
                    mkdirs(path.parent().unwrap_or(target))?;
                    write_bytes(&path, payload::bytes(name))?;
                }
            } else {
                mkdirs(target.parent().unwrap_or(&self.root))?;
                write_bytes(target, payload::bytes(source))?;
            }
        }
        self.actions.push(format!("COPY {}", show(target)));
        Ok(())
    }

    /// `_write_json`.
    fn write_json(&mut self, path: &Path, content: &Json) -> Result<()> {
        if self.keeps(path) {
            return Ok(());
        }
        if !self.options.dry_run {
            mkdirs(path.parent().unwrap_or(&self.root))?;
            write_text(path, &format!("{}\n", json::dumps(content)))?;
        }
        self.actions.push(format!("WRITE {}", show(path)));
        Ok(())
    }

    /// `_install_payload`.
    fn install_payload(&mut self) -> Result<()> {
        for (source, destination) in PAYLOAD {
            let target = self.root.join(destination);
            self.copy(source, &target)?;
        }
        let verification = self.root.join(".agentic").join("verification");
        if !self.options.dry_run {
            mkdirs(&verification.join("generated"))?;
            mkdirs(&verification.join("artifacts"))?;
        }
        let registry = json!({"schema_version": "1", "verifiers": []});
        self.write_json(&verification.join("registry.json"), &Json::from(&registry))?;
        let config = json!({
            "schema_version": PAYLOAD_SCHEMA.to_string(),
            "adk": {"risk_default": "STANDARD", "unknown_blocks_release": true},
            "agents": {"mode": "auto", "adapters": ["generic"]},
            "verification": {
                "root": ".agentic/verification",
                "generated_root": ".agentic/verification/generated",
                "require_sensitivity_for_generated": true,
                "protect_validated_verifiers": true,
                "default_timeout_seconds": 120,
            },
            "evidence": {"root": "artifacts/agentic", "hash": "sha256"},
        });
        let path = self.root.join(".agentic").join("config.json");
        self.write_json(&path, &Json::from(&config))
    }

    /// `_update_gitignore`. The bytes are kept, so the project keeps its line endings.
    fn update_gitignore(&mut self) -> Result<()> {
        let path = self.root.join(".gitignore");
        let existing = if path.exists() {
            decode(&crate::files::read_bytes(&path)?)?
        } else {
            String::new()
        };
        let newline = if existing.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut lines = splitlines(&existing);
        let Some(marker) = lines.iter().position(|line| line.contains(MANAGED_MARKER)) else {
            let block = MANAGED_ENTRIES.join(newline);
            let kept = rstrip(&existing);
            let content = format!("{kept}{newline}{MANAGED_MARKER}{newline}{block}{newline}");
            if !self.options.dry_run {
                write_bytes(&path, content.as_bytes())?;
            }
            self.actions.push(format!("UPDATE {}", show(&path)));
            return Ok(());
        };
        let missing: Vec<&str> = MANAGED_ENTRIES
            .into_iter()
            .filter(|entry| !lines.iter().any(|line| strip(line) == *entry))
            .collect();
        if missing.is_empty() {
            let action = format!("SKIP {} (already configured)", show(&path));
            self.actions.push(action);
            return Ok(());
        }
        // The block ends at its first blank line, or with the file.
        let after = &lines[marker + 1..];
        let length = after.iter().position(|line| strip(line).is_empty());
        let end = marker + 1 + length.unwrap_or(after.len());
        let added = missing.join(", ");
        lines.splice(end..end, missing);
        if !self.options.dry_run {
            let content = lines.join(newline) + newline;
            write_bytes(&path, content.as_bytes())?;
        }
        let action = format!("UPDATE {} (added {added})", show(&path));
        self.actions.push(action);
        Ok(())
    }

    /// `_control_mode_for`: `rules-only` is a decision that a later run does not reverse.
    fn control_mode(&self) -> Result<String> {
        Ok(if control::database(&self.root).is_file() {
            "managed".into()
        } else if self.options.rules_only {
            "rules-only".into()
        } else if self.options.adopt == Some(true) {
            "managed".into()
        } else {
            readiness::control_mode(&self.root)?
        })
    }

    /// `_set_control_mode`: the rest of the file stays as it is.
    fn set_control_mode(&mut self, mode: &str) -> Result<()> {
        let path = self.root.join(".agentic").join("config.json");
        let Ok(bytes) = std::fs::read(&path) else {
            return Ok(());
        };
        let Ok(mut config) = json::loads_bytes(&bytes) else {
            return Ok(());
        };
        if config.as_object().is_none() {
            return Err(readiness::not_an_object(&path));
        }
        let current = config
            .get("control")
            .and_then(|control| control.get("mode"));
        if current.and_then(Json::as_str) == Some(mode) {
            return Ok(());
        }
        if !self.options.dry_run {
            config.set("control", Json::from(&json!({"mode": mode})));
            write_bytes(&path, format!("{}\n", json::dumps(&config)).as_bytes())?;
        }
        let action = format!("UPDATE {} (control mode {mode})", show(&path));
        self.actions.push(action);
        Ok(())
    }

    /// `_control_phase`: the control plane is made ready, or the reason why not is said.
    fn control_phase(&mut self, mode: &str) -> Result<Value> {
        if self.options.rules_only && mode != "rules-only" {
            let detail = format!(
                "this project is already adopted, so --rules-only was not recorded: the \
                 existing tasks, leases and evidence stay, and removing {CONTROL_DIRECTORY} is \
                 yours to decide"
            );
            return Ok(outcome("REFUSED", detail, None));
        }
        if mode == "rules-only" {
            let detail = "installed rules-only, so the control plane was not initialised";
            let repair = Some("agentic-discipline init --adopt");
            return Ok(outcome("SKIPPED", detail, repair));
        }
        if self.options.adopt == Some(false) {
            let detail = "--no-adopt was given, so the control plane was left as it is";
            return Ok(outcome("SKIPPED", detail, Some("agentic adopt")));
        }
        if self.options.dry_run {
            let detail = "would adopt the repository and index the project";
            return Ok(outcome("PENDING", detail, None));
        }
        let database = control::database(&self.root);
        let already = database.is_file();
        match control::adopt(&self.root) {
            Ok(()) => {}
            // A second database beside unexplained state would split the history in two.
            Err(error) if error.is_agentic() || matches!(error, Error::Sqlite(_)) => {
                return Ok(outcome("BLOCKED", error.to_string(), None));
            }
            Err(error) => return Err(error),
        }
        if !already {
            self.actions.push(format!("ADOPT {}", show(&database)));
            let detail = "the repository was adopted and indexed";
            return Ok(json!({"status": "ADOPTED", "detail": detail}));
        }
        let changed = control::reconcile(&self.root)?;
        let action = format!("RECONCILE {} ({changed} paths)", show(&database));
        self.actions.push(action);
        let detail =
            format!("already adopted; the index was reconciled over {changed} changed path(s)");
        Ok(json!({"status": "KEPT", "detail": detail}))
    }
}

/// `initialize_project`.
pub fn initialize_project(target: &Path, options: &Options) -> Result<Value> {
    let root = prepare_target(target, options.dry_run)?;
    let profiles = load_profiles(&options.profile_files)?;
    let mut detections = if options.profiles.is_empty() {
        detect_projects(&root, &profiles, options.max_depth)?
    } else {
        requested_projects(&root, &options.profiles, &profiles)?
    };
    if detections.is_empty() {
        let generic = profiles.iter().find(|profile| profile.id == "generic");
        detections.extend(generic.map(|generic| Detection {
            profile: generic.id.clone(),
            label: generic.label.clone(),
            root: root.clone(),
            confidence: 0.0,
            evidence: vec!["no known project manifest detected".into()],
        }));
    }
    // An adapter that does not exist is refused before anything is written.
    if let Some(names) = &options.adapters {
        resolve_adapters(names)?;
    }
    let mut work = Installation {
        root: root.clone(),
        options,
        actions: Vec::new(),
    };
    work.install_payload()?;
    let mut config = build_quality_config(&root, &detections, &profiles)?;
    annotate_gate_availability(&root, &mut config)?;
    let config_path = root.join("agentic.config.json");
    work.write_json(&config_path, &config)?;
    work.update_gitignore()?;

    let selected = match &options.adapters {
        Some(names) => names.clone(),
        None => detect_adapters(&root)?,
    };
    let adapters = sync_adapters(&root, Some(&selected), options.dry_run)?;
    let synchronized = texts(&adapters, "actions");
    work.actions
        .extend(synchronized.into_iter().map(str::to_owned));

    let mode = work.control_mode()?;
    work.set_control_mode(&mode)?;
    let control = work.control_phase(&mode)?;
    work.actions.push(format!("READY {}", show(&root)));

    let gates = config.get("gates").and_then(Json::as_array);
    let gates = gates.unwrap_or_default();
    let name = |gate: &Json| gate.get("name").map_or(Value::Null, Json::to_value);
    let noted = |gate: &Json| Some((name(gate), gate.get("note")?.to_value()));
    let relaxed: Vec<Value> = gates
        .iter()
        .filter(|gate| !is_required(gate))
        .filter_map(noted)
        .map(|(name, note)| json!({"name": name, "note": note}))
        .collect();
    let added = |gate: &&Json| {
        let note = gate.get("note").and_then(Json::as_str);
        note.is_some_and(|note| note.starts_with("added by init"))
    };
    // What is reported as ready is what the checks find now that everything is written.
    let readiness = if options.dry_run {
        Value::Null
    } else {
        readiness::inspect(&root, true, None)?
    };
    let found: Vec<Value> = detections.iter().map(|item| item.report(&root)).collect();
    let ids: Vec<&str> = detections.iter().map(|d| d.profile.as_str()).collect();
    Ok(json!({
        "status": "PASS",
        "target": show(&root),
        "dry_run": options.dry_run,
        "profiles": ids,
        "detections": found,
        "config": show(&config_path),
        "adapters": adapters["adapters"],
        "adapter_labels": adapters["labels"],
        "disciplines": adapters["disciplines"],
        "gates": gates.len(),
        "relaxed_gates": relaxed,
        "baseline_gate": gates.iter().find(added).map(name),
        "control_mode": mode,
        "control": control,
        "readiness": readiness,
        "actions": work.actions,
    }))
}

/// The exit code of `init`: an install that did not reach a usable state is a failure.
pub fn exit_code(result: &Value) -> i32 {
    i32::from(!result["readiness"].is_null() && !usable(&result["readiness"]))
}

/// `_render_init`: what a person reads after `init`.
pub fn render(result: &Value) -> Result<String> {
    let mut lines: Vec<String> = Vec::new();
    let root = resolve(Path::new(text(result, "target")))?;
    lines.push(format!("Agentic Discipline -> {}", show(&root)));
    let dry_run = flag(result, "dry_run");
    let banner = "DRY RUN - nothing was written.";
    lines.push(if dry_run { banner } else { "" }.into());
    let stack = |item: &Value| format!("{} ({})", text(item, "label"), text(item, "root"));
    let stacks: Vec<String> = list(result, "detections").iter().map(stack).collect();
    lines.push(format!("  Detected stack   {}", stacks.join(", ")));
    let disciplines = list(result, "disciplines").len();
    lines.push(format!("  Disciplines      {disciplines} installed"));
    let adapters = list(result, "adapters").len();
    lines.push(format!("  Agent surfaces   {adapters}"));
    for label in texts(result, "adapter_labels") {
        lines.push(format!("                   - {label}"));
    }
    let relaxed = list(result, "relaxed_gates");
    lines.push(format!(
        "  Quality gates    {} generated, {} relaxed",
        result["gates"],
        relaxed.len()
    ));
    for gate in relaxed {
        let note = text(gate, "note");
        let reason = note.strip_prefix("disabled by init: ").unwrap_or(note);
        let name = text(gate, "name");
        lines.push(format!("                   ! {name}: {reason}"));
    }
    if let Some(baseline) = result["baseline_gate"].as_str() {
        lines.push(format!(
            "                   + {baseline}: added so the config still checks something"
        ));
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for action in texts(result, "actions") {
        let verb = action.split(' ').next().unwrap_or_default();
        *counts.entry(verb).or_default() += 1;
    }
    let count = |(verb, count): (&&str, &usize)| format!("{count} {}", verb.to_lowercase());
    let tally: Vec<String> = counts.iter().map(count).collect();
    lines.push(format!("  Files            {}", tally.join(", ")));
    let detail = result["control"]["detail"].as_str();
    let detail = detail.unwrap_or("not attempted");
    lines.push(format!("  Control plane    {detail}"));
    lines.push(String::new());
    lines.push("Visible in your repository root: AGENTS.md, agentic.config.json".into());
    lines.push("Everything else lives in .agentic/".into());
    lines.push(String::new());
    if !relaxed.is_empty() {
        let advice = "Review the relaxed gates in agentic.config.json before making CI blocking.";
        lines.push(advice.into());
    }
    let report = &result["readiness"];
    if report.is_null() {
        lines.push("Next:  agentic-discipline init        (this run wrote nothing)".into());
        return Ok(lines.join("\n") + "\n");
    }
    let state = text(report, "execution_readiness");
    lines.push(match state {
        "READY" => "Status: READY FOR AGENTIC EXECUTION".into(),
        "DEGRADED" => "Status: RULES ONLY - orchestration is not available".into(),
        other => format!("Status: {other}"),
    });
    if !usable(report) {
        lines.push(String::new());
        lines.push(format!("Reason: {}", text(report, "reason")));
        for check in list(report, "checks") {
            if text(check, "status") == "PASS" || flag(check, "advisory") {
                continue;
            }
            lines.push(format!("  - {}", readiness::finding(check)));
            if let Some(repair) = check["repair"].as_str() {
                lines.push(format!("    Repair: {repair}"));
            }
        }
    }
    lines.push(String::new());
    lines.push(
        if state == "READY" {
            "Next:  ask for the work you want done."
        } else {
            "Next:  agentic-discipline doctor --check-tools"
        }
        .into(),
    );
    Ok(lines.join("\n") + "\n")
}
