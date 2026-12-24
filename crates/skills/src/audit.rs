//! How much context a set of skills costs: always loaded, on activation, and on demand.
//!
//! Sizes are JavaScript string lengths (UTF-16 units) and tokens are a quarter of them,
//! as in SkillMesh, so that its budgets keep their meaning. They are estimates.

use crate::catalog::Catalog;
use crate::disk::read_optional;
use crate::error::SkillError;
use crate::paths::relative_path;
use crate::plan::{find_override, package_file};
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

const DUPLICATES_SHOWN: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budgets {
    /// Names and descriptions of all skills together.
    pub discovery: usize,
    /// The entrypoint of each skill.
    pub entrypoint: usize,
    pub project_context: usize,
}

impl Default for Budgets {
    fn default() -> Self {
        Self {
            discovery: 8_000,
            entrypoint: 12_000,
            project_context: 8_000,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AuditOptions<'a> {
    pub scope: String,
    pub budgets: Budgets,
    /// Shorter lines are not reported as duplicates.
    pub duplicate_minimum: usize,
    pub project: Option<ProjectContext<'a>>,
}

impl Default for AuditOptions<'_> {
    fn default() -> Self {
        Self {
            scope: "skills".into(),
            budgets: Budgets::default(),
            duplicate_minimum: 48,
            project: None,
        }
    }
}

/// What a project adds to the context, as paths from its root.
#[derive(Debug, Clone)]
pub struct ProjectContext<'a> {
    pub root: &'a Path,
    pub context: String,
    pub overrides: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillCost {
    pub id: String,
    pub discovery: usize,
    pub entrypoint: usize,
    pub references: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    fn name(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub skill: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Duplicate {
    pub instruction: String,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextAudit {
    pub scope: String,
    pub budgets: Budgets,
    /// Largest entrypoint first.
    pub skills: Vec<SkillCost>,
    pub project_context: usize,
    pub overrides: usize,
    pub duplicates: Vec<Duplicate>,
    pub issues: Vec<Issue>,
}

/// Measure `requested` and everything it depends on. Reads the registry and the project.
pub fn audit_context(
    registry: &Path,
    catalog: &Catalog,
    requested: &[String],
    options: &AuditOptions,
) -> Result<ContextAudit, SkillError> {
    let resolved = catalog.resolve(requested)?.skills;
    let mut skills = Vec::new();
    let mut repeated = Repeated::default();
    for skill in &resolved {
        let entrypoint = text(&package_file(registry, skill, &skill.entrypoint)?);
        let mut references = 0;
        for file in &skill.files {
            if *file != skill.entrypoint && file.to_ascii_lowercase().ends_with(".md") {
                references += length(&text(&package_file(registry, skill, file)?));
            }
        }
        let listed = format!("skills/{}/{}", skill.id, skill.entrypoint);
        skills.push(SkillCost {
            id: skill.id.clone(),
            // The 12 stands for the punctuation around the three values.
            discovery: length(&skill.id) + length(&skill.description) + length(&listed) + 12,
            entrypoint: length(&entrypoint),
            references,
        });
        repeated.add(&skill.id, &entrypoint, options.duplicate_minimum);
    }

    let (mut project_context, mut overrides) = (0, 0);
    if let Some(project) = &options.project {
        let context = relative_path(&project.context)?;
        if let Some(bytes) = read_optional(project.root, &context)? {
            project_context = length(&text(&bytes));
        }
        let directory = relative_path(&project.overrides)?;
        for skill in &resolved {
            if let Some((_, bytes)) = find_override(project.root, Some(&directory), &skill.id)? {
                overrides += length(&text(&bytes));
            }
        }
    }

    let issues = issues(&skills, project_context, &options.budgets);
    skills.sort_by_key(|skill| Reverse(skill.entrypoint));
    Ok(ContextAudit {
        scope: options.scope.clone(),
        budgets: options.budgets,
        skills,
        project_context,
        overrides,
        duplicates: repeated.finish(),
        issues,
    })
}

impl ContextAudit {
    pub fn passed(&self) -> bool {
        self.issues.is_empty()
    }

    /// The report with SkillMesh's field names.
    pub fn to_value(&self) -> Value {
        let total = |size: fn(&SkillCost) -> usize| self.skills.iter().map(size).sum::<usize>();
        let skills: Vec<Value> = self
            .skills
            .iter()
            .map(|skill| {
                json!({
                    "id": skill.id,
                    "discoveryCharacters": skill.discovery,
                    "entrypointCharacters": skill.entrypoint,
                    "onDemandReferenceCharacters": skill.references,
                    "estimatedDiscoveryTokens": tokens(skill.discovery),
                    "estimatedEntrypointTokens": tokens(skill.entrypoint),
                    "estimatedOnDemandReferenceTokens": tokens(skill.references),
                })
            })
            .collect();
        let duplicates: Vec<Value> = self
            .duplicates
            .iter()
            .map(|item| json!({"instruction": item.instruction, "skills": item.skills}))
            .collect();
        let issues: Vec<Value> = self
            .issues
            .iter()
            .map(|issue| {
                let mut value = json!({
                    "severity": issue.severity.name(),
                    "code": issue.code,
                    "message": issue.message,
                });
                if let Some(skill) = &issue.skill {
                    value["skill"] = json!(skill);
                }
                value
            })
            .collect();
        json!({
            "scope": self.scope,
            "budgets": {
                "discoveryCharacters": self.budgets.discovery,
                "skillEntrypointCharacters": self.budgets.entrypoint,
                "projectContextCharacters": self.budgets.project_context,
            },
            "totals": {
                "discoveryCharacters": total(|s| s.discovery),
                "entrypointCharacters": total(|s| s.entrypoint),
                "onDemandReferenceCharacters": total(|s| s.references),
                "projectContextCharacters": self.project_context,
                "overrideCharacters": self.overrides,
                "estimatedDiscoveryTokens": total(|s| tokens(s.discovery)),
                "estimatedEntrypointTokens": total(|s| tokens(s.entrypoint)),
                "estimatedOnDemandReferenceTokens": total(|s| tokens(s.references)),
            },
            "skills": skills,
            "duplicateInstructions": duplicates,
            "issues": issues,
            "passed": self.passed(),
        })
    }
}

/// `skills` in installation order.
fn issues(skills: &[SkillCost], project_context: usize, budgets: &Budgets) -> Vec<Issue> {
    let mut issues = Vec::new();
    let discovery: usize = skills.iter().map(|skill| skill.discovery).sum();
    if discovery > budgets.discovery {
        issues.push(Issue {
            severity: Severity::Error,
            code: "discovery-budget",
            message: format!(
                "Discovery metadata uses {discovery} characters; budget is {}.",
                budgets.discovery
            ),
            skill: None,
        });
    }
    for skill in skills {
        if skill.entrypoint > budgets.entrypoint {
            issues.push(Issue {
                severity: Severity::Warning,
                code: "skill-entrypoint-budget",
                message: format!(
                    "{} entrypoint uses {} characters; budget is {}. \
                     Move branch-specific material behind references.",
                    skill.id, skill.entrypoint, budgets.entrypoint
                ),
                skill: Some(skill.id.clone()),
            });
        }
    }
    if project_context > budgets.project_context {
        issues.push(Issue {
            severity: Severity::Warning,
            code: "project-context-budget",
            message: format!(
                "Project context uses {project_context} characters; budget is {}.",
                budgets.project_context
            ),
            skill: None,
        });
    }
    issues
}

/// Instruction lines by lower-cased text, in the order they first appear.
#[derive(Default)]
struct Repeated {
    index: HashMap<String, usize>,
    lines: Vec<(String, BTreeSet<String>)>,
}

impl Repeated {
    fn add(&mut self, skill: &str, content: &str, minimum: usize) {
        for line in content.split('\n') {
            let words: Vec<&str> = line.split(js_space).filter(|w| !w.is_empty()).collect();
            let line = words.join(" ");
            let is_markup = ["#", "```", "---", "<!--"]
                .iter()
                .any(|mark| line.starts_with(mark));
            if length(&line) < minimum || is_markup {
                continue;
            }
            let position = *self.index.entry(line.to_lowercase()).or_insert_with(|| {
                self.lines.push((line, BTreeSet::new()));
                self.lines.len() - 1
            });
            self.lines[position].1.insert(skill.to_string());
        }
    }

    fn finish(self) -> Vec<Duplicate> {
        let mut shared: Vec<Duplicate> = self
            .lines
            .into_iter()
            .filter(|(_, skills)| skills.len() > 1)
            .map(|(instruction, skills)| Duplicate {
                instruction,
                skills: skills.into_iter().collect(),
            })
            .collect();
        shared.sort_by_key(|item| Reverse((item.skills.len(), length(&item.instruction))));
        shared.truncate(DUPLICATES_SHOWN);
        shared
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

fn tokens(characters: usize) -> usize {
    characters.div_ceil(4)
}

/// `\s` in JavaScript: Unicode white space without U+0085, plus the byte order mark.
fn js_space(character: char) -> bool {
    character == '\u{feff}' || (character.is_whitespace() && character != '\u{85}')
}
