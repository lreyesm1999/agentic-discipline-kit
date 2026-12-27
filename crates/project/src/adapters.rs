//! `adapters.py`: the disciplines compiled into the format that each agent tool reads.

use crate::error::{Result, agentic, value};
use crate::files::{self, children, os, read_text, resolve, show};
use crate::skills::{Discipline, load_constitution, load_disciplines, render_frontmatter};
use crate::text::{rstrip, splitlines, strip};
use adk_assurance_plane::measure::is_link;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const MANAGED_START: &str = "<!-- agentic-discipline:managed:start -->";
const MANAGED_END: &str = "<!-- agentic-discipline:managed:end -->";
const GENERATED_PREFIX: &str = "agentic-";
/// In every document made for a discipline, and in no other.
const GENERATED_MARK: &str = "Measurable claims are proved by execution, not narration.";

/// Tools that read a file which another target already writes.
pub const ALIASES: [(&str, &str); 7] = [
    ("codex", "generic"),
    ("chatgpt-codex", "generic"),
    ("zed", "generic"),
    ("cline", "generic"),
    ("roo", "generic"),
    ("aider", "generic"),
    ("jules", "generic"),
];

/// One tool.
struct Adapter {
    id: &'static str,
    label: &'static str,
    /// One representative output, as `adapters list` shows it.
    output: &'static str,
    /// What shows that a project uses the tool.
    marker: Option<&'static str>,
    emit: fn(&mut Emission, &Source) -> Result<()>,
}

const ADAPTERS: [Adapter; 9] = [
    Adapter {
        id: "generic",
        label: "AGENTS.md (Codex, Zed, Cline, Aider, Jules)",
        output: "AGENTS.md",
        marker: None,
        emit: |emission, source| emission.index("AGENTS.md", source, ".agentic/skills/"),
    },
    Adapter {
        id: "claude",
        label: "Claude Code",
        output: ".claude/skills/",
        marker: Some(".claude"),
        emit: |emission, source| emission.skills(".claude/skills", source),
    },
    Adapter {
        id: "cursor",
        label: "Cursor",
        output: ".cursor/rules/",
        marker: Some(".cursor"),
        emit: |emission, source| {
            emission.rules(".cursor/rules", source, ".mdc", |item| {
                vec![
                    ("description", item.summary()),
                    ("globs", item.glob_list()),
                    ("alwaysApply", item.always.to_string()),
                ]
            })
        },
    },
    Adapter {
        id: "antigravity",
        label: "Antigravity",
        output: ".agents/skills/",
        marker: Some(".agents"),
        emit: |emission, source| emission.skills(".agents/skills", source),
    },
    Adapter {
        id: "windsurf",
        label: "Windsurf",
        output: ".windsurf/rules/",
        marker: Some(".windsurf"),
        emit: |emission, source| {
            emission.rules(".windsurf/rules", source, ".md", |item| {
                let trigger = if item.always { "always_on" } else { "glob" };
                vec![
                    ("trigger", trigger.to_owned()),
                    ("description", item.summary()),
                    ("globs", item.glob_list()),
                ]
            })
        },
    },
    Adapter {
        id: "copilot",
        label: "GitHub Copilot",
        output: ".github/instructions/",
        marker: Some(".github"),
        emit: |emission, source| {
            let directory = ".github/instructions";
            emission.rules(directory, source, ".instructions.md", |item| {
                vec![
                    ("description", item.summary()),
                    ("applyTo", item.glob_list()),
                ]
            })?;
            let index = ".github/copilot-instructions.md";
            emission.index(index, source, ".github/instructions/")
        },
    },
    Adapter {
        id: "gemini",
        label: "Gemini CLI",
        output: "GEMINI.md",
        marker: Some("GEMINI.md"),
        emit: |emission, source| emission.index("GEMINI.md", source, ".agentic/skills/"),
    },
    Adapter {
        id: "chatgpt",
        label: "ChatGPT (paste bundle)",
        output: ".agentic/export/chatgpt/agentic-discipline.md",
        marker: None,
        emit: emit_chatgpt,
    },
    Adapter {
        id: PACKAGING,
        label: "Claude Code plugin (packaging)",
        output: ".claude-plugin/plugin.json",
        marker: None,
        emit: emit_claude_plugin,
    },
];

/// Builds a distributable and not a project surface, so it gets no `.agentic/`.
const PACKAGING: &str = "claude-plugin";

fn adapter(id: &str) -> Option<&'static Adapter> {
    ADAPTERS.iter().find(|adapter| adapter.id == id)
}

/// What every surface is compiled from.
struct Source {
    disciplines: Vec<Discipline>,
    core: String,
}

/// `Emission`: writes, or only says what it would write.
struct Emission {
    root: PathBuf,
    dry_run: bool,
    actions: Vec<String>,
}

impl Emission {
    fn write(&mut self, relative: &str, content: &str) -> Result<()> {
        let path = self.root.join(relative);
        let exists = path.exists();
        if exists && read_text(&path)? == content {
            let action = format!("SKIP {} (already synchronized)", show(&path));
            self.actions.push(action);
            return Ok(());
        }
        if !self.dry_run {
            files::mkdirs(path.parent().unwrap_or(&self.root))?;
            files::write_text(&path, content)?;
        }
        let verb = if exists { "UPDATE" } else { "WRITE" };
        self.actions.push(format!("{verb} {}", show(&path)));
        Ok(())
    }

    /// `write_managed`: only the block between the two marks belongs to the kit.
    fn write_managed(&mut self, relative: &str, block: &str) -> Result<()> {
        let path = self.root.join(relative);
        let existing = if path.exists() {
            read_text(&path)?
        } else {
            String::new()
        };
        let body = format!("{MANAGED_START}\n\n{}\n\n{MANAGED_END}", rstrip(block));
        let updated = match existing.find(MANAGED_START) {
            Some(start) if existing.contains(MANAGED_END) => {
                let Some(length) = existing[start..].find(MANAGED_END) else {
                    return value("substring not found");
                };
                let end = start + length + MANAGED_END.len();
                format!("{}{body}{}", &existing[..start], &existing[end..])
            }
            _ if strip(&existing).is_empty() => body,
            _ => format!("{}\n\n{body}", rstrip(&existing)),
        };
        self.write(relative, &format!("{}\n", rstrip(&updated)))
    }

    /// `prune`: files made earlier for disciplines that are gone.
    fn prune(&mut self, relative: &str, keep: &[PathBuf]) -> Result<()> {
        let directory = self.root.join(relative);
        for name in children(&directory) {
            let folded = name.to_string_lossy();
            let ours = if cfg!(windows) {
                folded.to_lowercase().starts_with(GENERATED_PREFIX)
            } else {
                folded.starts_with(GENERATED_PREFIX)
            };
            let path = directory.join(&name);
            let shown = if path.is_dir() {
                path.join("SKILL.md")
            } else {
                path.clone()
            };
            // The name is not enough: a person may have an `agentic-` skill of their own.
            let ours = ours && read_text(&shown).is_ok_and(|text| text.contains(GENERATED_MARK));
            if !ours || keep.contains(&shown) {
                continue;
            }
            if !self.dry_run {
                // A link is removed, never what it leads to, and a folder only once it is
                // empty: whatever else is in it is not ours.
                if path.is_dir() && !is_link(&path) {
                    fs::remove_file(&shown).map_err(os(&shown))?;
                    let _ = fs::remove_dir(&path);
                } else {
                    fs::remove_file(&path)
                        .or_else(|error| fs::remove_dir(&path).map_err(|_| error))
                        .map_err(os(&path))?;
                }
            }
            self.actions
                .push(format!("REMOVE {} (stale)", show(&shown)));
        }
        Ok(())
    }

    fn index(&mut self, path: &str, source: &Source, location: &str) -> Result<()> {
        self.write_managed(path, &index(source, location))
    }

    /// One folder with a `SKILL.md` for each discipline.
    fn skills(&mut self, directory: &str, source: &Source) -> Result<()> {
        self.per_discipline(directory, source, "/SKILL.md", |item| {
            let mut fields = vec![
                ("name", item.name.clone()),
                ("description", item.description.clone()),
            ];
            if !item.when_to_use.is_empty() {
                fields.push(("when_to_use", item.when_to_use.clone()));
            }
            fields
        })
    }

    /// One file for each discipline.
    fn rules(&mut self, directory: &str, source: &Source, ending: &str, fields: Of) -> Result<()> {
        self.per_discipline(directory, source, ending, fields)
    }

    fn per_discipline(
        &mut self,
        directory: &str,
        source: &Source,
        ending: &str,
        fields: Of,
    ) -> Result<()> {
        let mut written = Vec::new();
        for item in &source.disciplines {
            let path = format!("{directory}/{GENERATED_PREFIX}{}{ending}", item.id);
            let front = render_frontmatter(&fields(item));
            let document = skill_document(item, &source.core);
            self.write(&path, &format!("{front}\n{document}"))?;
            written.push(self.root.join(path));
        }
        self.prune(directory, &written)
    }
}

/// The fields that a tool wants before a document.
type Of = fn(&Discipline) -> Vec<(&'static str, String)>;

/// `_rules`: the constitution without its title.
fn rules(core: &str) -> String {
    let mut lines = splitlines(strip(core));
    if lines.first().is_some_and(|line| line.starts_with('#')) {
        lines.remove(0);
    }
    strip(&lines.join("\n")).to_owned()
}

/// `_skill_document`.
fn skill_document(item: &Discipline, core: &str) -> String {
    let when = if item.when_to_use.is_empty() {
        "See the trigger conditions below."
    } else {
        &item.when_to_use
    };
    format!(
        "# {}\n\n{}\n\n**When to use.** {when}\n\n{}\n\n## Non-negotiables\n\n{}\n\n\
         ## Deterministic checks\n\n\
         {GENERATED_MARK} When the CLI is available:\n\n\
         ```bash\n\
         agentic-discipline quality --config agentic.config.json\n\
         agentic-discipline verify <VERIFIER-ID>\n\
         ```\n",
        item.title,
        item.description,
        rstrip(&item.body),
        rules(core),
    )
}

/// What an agent has to do with the kit, where it reads it first.
pub const WORKFLOW: &str = r#"When you are asked to implement or change something and the `agentic` command is available:

1. Run `agentic preflight` before the first edit. `BLOCKED` stops the work. If it says that the project has no control plane by choice, follow the disciplines below and say so.
2. Run `agentic work start "<the request>" --session-out .agentic/control/session`. It makes the task and claims it. If it asks for a decision, ask the user; do not answer it yourself. When the request names a document with numbered points, it lists them.
3. Work inside the scope of the task. If the work needs another file, add it with a true reason: `agentic work widen --task <id> --session-file .agentic/control/session --path <file> --why "<reason>"`. New tests, and new files beside the ones in scope, are added for you.
4. If the task has points, write a test for each one that fails when it is not done, and record them, several at once: `agentic work prove --task <id> --session-file .agentic/control/session --point 1=<test> --point 2=<test>`. A test is named as the test command of the project takes it, such as `tests/test_a.py::test_b`. Read the point again before you write its test. For a point that no test can show, use `--untested <number> --why "<reason>"`; the user will be told.
5. Before you say that the work is complete, go through the request point by point, and then run `agentic work finish --task <id> --session-file .agentic/control/session`. If it refuses, fix the cause, run `agentic work verify` with the same options and finish again, or report what is missing. Never claim completion that it refused. When the refusal has `owner_can`, tell the user in plain words what is not proven and what they can decide."#;

/// `_index`.
fn index(source: &Source, location: &str) -> String {
    let rows: Vec<String> = source
        .disciplines
        .iter()
        .map(|item| {
            format!(
                "- **{}** (`{}`) - {}",
                item.title,
                item.name,
                item.summary()
            )
        })
        .collect();
    format!(
        "# Agentic Discipline\n\n## How to work here\n\n{WORKFLOW}\n\n\
         ## Non-negotiables\n\n{}\n\n## Disciplines\n\n{}\n\n\
         The full text of each discipline lives in `{location}`.\n",
        rules(&source.core),
        rows.join("\n"),
    )
}

/// `_emit_canonical`: what every other surface points back to.
fn emit_canonical(emission: &mut Emission, source: &Source) -> Result<()> {
    emission.write(".agentic/constitution/CORE.md", &source.core)?;
    for item in &source.disciplines {
        let path = format!(".agentic/skills/{}/SKILL.md", item.slug);
        emission.write(&path, &skill_document(item, &source.core))?;
    }
    Ok(())
}

fn emit_chatgpt(emission: &mut Emission, source: &Source) -> Result<()> {
    let sections: Vec<String> = source
        .disciplines
        .iter()
        .map(|item| {
            let body = rstrip(&item.body);
            format!("## {}\n\n{}\n\n{body}", item.title, item.summary())
        })
        .collect();
    let document = format!(
        "# Agentic Discipline - ChatGPT bundle\n\n\
         Paste this into a ChatGPT Project instruction field or a Custom GPT's \
         instructions. Codex reads `AGENTS.md` directly and needs no bundle.\n\n\
         ## Non-negotiables\n\n{}\n\n{}\n",
        rules(&source.core),
        sections.join("\n\n---\n\n"),
    );
    emission.write(".agentic/export/chatgpt/agentic-discipline.md", &document)
}

/// Slash commands of the plugin: name, purpose, argument hint and the disciplines applied.
const COMMANDS: [(&str, &str, &str, &[&str]); 11] = [
    (
        "execute",
        "Execute an authorized plan across tasks until completion or a real blocker.",
        "[plan path or requested scope]",
        &["autonomous-project-execution"],
    ),
    (
        "spec",
        "Turn a request into observable behavior and acceptance criteria.",
        "[request or requirement id]",
        &["source", "specification"],
    ),
    (
        "plan",
        "Break approved specification into the smallest coherent slices.",
        "[spec id]",
        &["specification", "acceptance"],
    ),
    (
        "risk",
        "Classify the change as LOW, STANDARD, HIGH or CRITICAL.",
        "[base ref]",
        &["source", "verification"],
    ),
    (
        "build",
        "Implement the current slice against approved acceptance.",
        "[task id]",
        &["coding"],
    ),
    (
        "test",
        "Prove the slice with executable verification.",
        "[task or verifier id]",
        &["verification", "qa"],
    ),
    (
        "harden",
        "Apply property, mutation, security and integrity pressure.",
        "[path or area]",
        &["hardening", "architecture"],
    ),
    (
        "review",
        "Review the change independently of the implementation agent.",
        "[base ref]",
        &["cleaning", "architecture"],
    ),
    (
        "verify",
        "Execute registered verifiers and record normalized results.",
        "[verifier id]",
        &["verification", "evidence"],
    ),
    (
        "release",
        "Assemble the evidence a release decision needs.",
        "[version]",
        &["evidence", "qa"],
    ),
    (
        "retro",
        "Record what the workflow should do differently next time.",
        "[scope]",
        &["evolution"],
    ),
];

fn emit_claude_plugin(emission: &mut Emission, source: &Source) -> Result<()> {
    let manifest = json!({
        "name": "agentic-discipline",
        "description": "Evidence-backed engineering discipline for AI coding agents: \
                        requirements, acceptance, verification, hardening, and release evidence.",
        "version": crate::VERSION,
        "author": {"name": "Agentic Discipline Kit Contributors"},
        "homepage": "https://github.com/lreyesm1999/agentic-discipline-kit",
        "license": "MIT",
        "keywords": ["quality-gates", "verification", "acceptance-testing", "evidence"],
    });
    let manifest = format!("{}\n", crate::json::render(&manifest));
    emission.write(".claude-plugin/plugin.json", &manifest)?;
    emission.skills("skills", source)?;
    for (name, summary, hint, ids) in COMMANDS {
        let steps: Vec<String> = ids
            .iter()
            .filter_map(|id| source.disciplines.iter().find(|item| item.id == *id))
            .enumerate()
            .map(|(at, item)| {
                let number = at + 1;
                let (title, name) = (&item.title, &item.name);
                format!(
                    "{number}. Apply **{title}** (`{name}`): {}",
                    item.description
                )
            })
            .collect();
        let front = render_frontmatter(&[
            ("description", summary.to_owned()),
            ("argument-hint", hint.to_owned()),
        ]);
        let document = format!(
            "{front}\n# /{name}\n\n{summary}\n\n## Steps\n\n{}\n\n## Stop conditions\n\n{}\n\n\
             Report `UNKNOWN` or `BLOCKED` rather than presenting an unproven claim as `PASS`.\n",
            steps.join("\n"),
            rules(&source.core),
        );
        emission.write(&format!("commands/{name}.md"), &document)?;
    }
    Ok(())
}

/// `is_installed`: whether the kit put this file of an adopting project there.
pub fn is_installed(path: &str) -> bool {
    let (first, rest) = path.split_once('/').unwrap_or((path, ""));
    let fixed = [
        "AGENTS.md",
        "GEMINI.md",
        ".github/copilot-instructions.md",
        "agentic.config.json",
    ];
    let generated = rest
        .split('/')
        .any(|part| part.starts_with(GENERATED_PREFIX));
    let tool = ADAPTERS.iter().any(|adapter| adapter.marker == Some(first));
    fixed.contains(&path) || first == ".agentic" || tool && generated
}

/// `resolve_adapters`.
pub fn resolve_adapters(names: &[String]) -> Result<Vec<&'static str>> {
    let mut resolved = Vec::new();
    let mut unknown = Vec::new();
    for name in names {
        let alias = ALIASES.iter().find(|(alias, _)| alias == name);
        match adapter(alias.map_or(name, |(_, target)| target)) {
            None => unknown.push(name.as_str()),
            Some(known) if resolved.contains(&known.id) => {}
            Some(known) => resolved.push(known.id),
        }
    }
    if unknown.is_empty() {
        return Ok(resolved);
    }
    unknown.sort_unstable();
    let ids = ADAPTERS.iter().map(|adapter| adapter.id);
    let mut available: Vec<&str> = ids.chain(ALIASES.map(|(alias, _)| alias)).collect();
    available.sort_unstable();
    value(format!(
        "unknown adapters: {}; available: {}",
        unknown.join(", "),
        available.join(", ")
    ))
}

/// `detect_adapters`: `AGENTS.md` always, and each tool that left its mark.
pub fn detect_adapters(project_root: &Path) -> Result<Vec<String>> {
    let root = resolve(project_root)?;
    let used = |adapter: &&Adapter| match adapter.marker {
        Some(marker) => root.join(marker).exists(),
        None => adapter.id == "generic",
    };
    let detected = ADAPTERS.iter().filter(used);
    Ok(detected.map(|adapter| adapter.id.to_owned()).collect())
}

/// `sync_adapters`. Without names, the tools that the project uses.
pub fn sync_adapters(
    project_root: &Path,
    names: Option<&[String]>,
    dry_run: bool,
) -> Result<Value> {
    let root = resolve(project_root)?;
    let source = Source {
        disciplines: load_disciplines()?,
        core: load_constitution(),
    };
    let requested = match names {
        Some(names) => names.to_vec(),
        None => detect_adapters(&root)?,
    };
    if requested.is_empty() {
        return agentic("no adapters selected");
    }
    let names = resolve_adapters(&requested)?;
    let mut emission = Emission {
        root,
        dry_run,
        actions: Vec::new(),
    };
    if names.iter().any(|name| *name != PACKAGING) {
        emit_canonical(&mut emission, &source)?;
    }
    let chosen = || names.iter().filter_map(|name| adapter(name));
    for adapter in chosen() {
        (adapter.emit)(&mut emission, &source)?;
    }
    let disciplines: Vec<&str> = source.disciplines.iter().map(|d| d.name.as_str()).collect();
    Ok(json!({
        "status": "PASS",
        "adapters": names,
        "labels": chosen().map(|adapter| adapter.label).collect::<Vec<_>>(),
        "disciplines": disciplines,
        "dry_run": dry_run,
        "actions": emission.actions,
    }))
}

/// `command_adapters_sync`: no names means the ones detected.
pub fn sync(project_root: &Path, names: &[String], dry_run: bool) -> Result<Value> {
    let names = (!names.is_empty()).then_some(names);
    sync_adapters(project_root, names, dry_run)
}

/// `command_adapters_list`.
pub fn list(project_root: &Path) -> Result<Value> {
    let mut adapters: Vec<&Adapter> = ADAPTERS.iter().collect();
    adapters.sort_by_key(|adapter| adapter.id);
    let shown = |adapter: &&Adapter| json!({"id": adapter.id, "label": adapter.label, "output": adapter.output});
    let aliases: serde_json::Map<String, Value> = ALIASES
        .iter()
        .map(|(alias, target)| ((*alias).to_owned(), Value::from(*target)))
        .collect();
    Ok(json!({
        "status": "PASS",
        "adapters": adapters.iter().map(shown).collect::<Vec<_>>(),
        "aliases": aliases,
        "detected": detect_adapters(project_root)?,
    }))
}

/// `_render_adapters`: what a person reads after `adapters sync`.
pub fn render(result: &Value, project_root: &Path) -> Result<String> {
    use crate::report::{flag, texts};
    let root = resolve(project_root)?;
    let mut out = String::new();
    if flag(result, "dry_run") {
        out += "DRY RUN - nothing was written.\n\n";
    }
    let count = texts(result, "disciplines").len();
    out += &format!("Compiled {count} disciplines for:\n");
    for label in texts(result, "labels") {
        out += &format!("  - {label}\n");
    }
    let actions = texts(result, "actions");
    let changed: Vec<&str> = actions
        .into_iter()
        .filter(|action| !action.starts_with("SKIP"))
        .collect();
    out.push('\n');
    if changed.is_empty() {
        return Ok(out + "Everything already synchronized.\n");
    }
    for action in changed {
        let (verb, path) = action.split_once(' ').unwrap_or((action, ""));
        let path = path.split(" (").next().unwrap_or_default();
        let resolved = resolve(Path::new(path))?;
        let shown = match resolved.strip_prefix(&root) {
            Ok(relative) => files::posix(relative),
            Err(_) => path.to_owned(),
        };
        out += &format!("  {verb:<7}{shown}\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emission(label: &str) -> Emission {
        let folder = format!("adk-project-adapters-{label}-{}", std::process::id());
        let root = std::env::temp_dir().join(folder);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("rules")).unwrap();
        Emission {
            root,
            dry_run: false,
            actions: Vec::new(),
        }
    }

    #[test]
    fn only_what_the_kit_made_is_removed() {
        let mut emission = emission("made");
        let rules = emission.root.join("rules");
        for (name, text) in [
            ("agentic-old.md", GENERATED_MARK),
            ("agentic-new.md", GENERATED_MARK),
            ("agentic-mine.md", "my own rule"),
            ("mine.md", GENERATED_MARK),
        ] {
            fs::write(rules.join(name), text).unwrap();
        }
        let keep = [rules.join("agentic-new.md")];
        emission.prune("rules", &keep).unwrap();
        let left = children(&rules).into_iter();
        let mut left: Vec<String> = left
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["agentic-mine.md", "agentic-new.md", "mine.md"]);
        assert_eq!(emission.actions.len(), 1);
        fs::remove_dir_all(&emission.root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_skill_is_removed_and_the_skill_stays() {
        let mut emission = emission("link");
        let theirs = emission.root.join("theirs");
        fs::create_dir(&theirs).unwrap();
        fs::write(theirs.join("SKILL.md"), GENERATED_MARK).unwrap();
        let link = emission.root.join("rules/agentic-linked");
        std::os::unix::fs::symlink(&theirs, &link).unwrap();
        emission.prune("rules", &[]).unwrap();
        assert!(!is_link(&link));
        assert!(theirs.join("SKILL.md").is_file());
        fs::remove_dir_all(&emission.root).unwrap();
    }
}
