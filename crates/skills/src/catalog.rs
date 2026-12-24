//! The skills, presets and aliases of a registry, and how a request resolves to skills.

use crate::disk::{read_optional, unreadable};
use crate::error::SkillError;
use crate::fields::{Fields, is_version};
use crate::manifest::Manifest;
use crate::paths::check_id;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub type Aliases = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    pub id: String,
    pub version: String,
    pub extends: Vec<String>,
    pub skills: Vec<String>,
    pub technologies: Vec<String>,
}

impl Preset {
    pub fn parse(value: &Value) -> Result<Self, SkillError> {
        let fields = Fields::new(value, "INVALID_PRESET", "Preset")?;
        let version = fields.text("version")?;
        if !is_version(&version) {
            return Err(fields.error("version", "must be major.minor.patch"));
        }
        Ok(Self {
            id: check_id(&fields.text("id")?)?.to_string(),
            version,
            extends: fields.list("extends")?,
            skills: fields.list("skills")?,
            technologies: fields.list("technologies")?,
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    skills: BTreeMap<String, Manifest>,
    presets: BTreeMap<String, Preset>,
    skill_aliases: Aliases,
    preset_aliases: Aliases,
}

/// Skills in installation order: dependencies come before the skills that need them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution<'a> {
    pub skills: Vec<&'a Manifest>,
    /// Conflicts that only the earlier skill of the pair declares. SkillMesh checks a
    /// skill against the ones before it, so it lets these through; they are reported
    /// here instead of being decided in silence.
    pub one_sided_conflicts: Vec<(String, String)>,
}

impl Catalog {
    pub fn new(
        manifests: Vec<Manifest>,
        presets: Vec<Preset>,
        skill_aliases: Aliases,
        preset_aliases: Aliases,
    ) -> Result<Self, SkillError> {
        let mut catalog = Self {
            skill_aliases,
            preset_aliases,
            ..Self::default()
        };
        for manifest in manifests {
            let id = manifest.id.clone();
            if catalog.skills.insert(id.clone(), manifest).is_some() {
                return Err(duplicate("skill", &id));
            }
        }
        for preset in presets {
            let id = preset.id.clone();
            if catalog.presets.insert(id.clone(), preset).is_some() {
                return Err(duplicate("preset", &id));
            }
        }
        Ok(catalog)
    }

    /// Read `skills/<id>/manifest.json` and, if present, `presets/<id>.json` and
    /// `aliases.json`.
    ///
    /// The directory and file names must match the declared ids: files are later read
    /// from the directory named by the id, and must belong to the same package.
    pub fn load(registry: &Path) -> Result<Self, SkillError> {
        let mut manifests = Vec::new();
        for name in entries(registry, "skills")? {
            if !registry.join("skills").join(&name).is_dir() {
                continue;
            }
            check_id(&name)?;
            let path = format!("skills/{name}/manifest.json");
            let manifest = Manifest::parse(&read_json(registry, &path)?)?;
            same_id(&path, &name, &manifest.id)?;
            manifests.push(manifest);
        }
        let mut presets = Vec::new();
        for file in entries(registry, "presets")? {
            let Some(name) = file.strip_suffix(".json") else {
                continue;
            };
            check_id(name)?;
            let path = format!("presets/{file}");
            let preset = Preset::parse(&read_json(registry, &path)?)?;
            same_id(&path, name, &preset.id)?;
            presets.push(preset);
        }
        let (skill_aliases, preset_aliases) = match read_optional(registry, "aliases.json")? {
            Some(bytes) => parse_aliases(&parse_json("aliases.json", &bytes)?)?,
            None => Default::default(),
        };
        Self::new(manifests, presets, skill_aliases, preset_aliases)
    }

    pub fn skill(&self, id: &str) -> Option<&Manifest> {
        self.skills.get(id)
    }

    pub fn skill_ids(&self) -> impl Iterator<Item = &str> {
        self.skills.keys().map(String::as_str)
    }

    pub fn preset_ids(&self) -> impl Iterator<Item = &str> {
        self.presets.keys().map(String::as_str)
    }

    /// Resolve requested ids or aliases, with everything they depend on.
    ///
    /// As in SkillMesh, a version after `@` is ignored: a registry holds one version.
    pub fn resolve(&self, requested: &[String]) -> Result<Resolution<'_>, SkillError> {
        let mut walk = Walk {
            catalog: self,
            done: Vec::new(),
            open: Vec::new(),
        };
        for raw in requested {
            walk.add(raw)?;
        }
        let mut one_sided_conflicts = Vec::new();
        for (index, (skill, conflicts)) in walk.done.iter().enumerate() {
            for (later, _) in &walk.done[index + 1..] {
                if conflicts.contains(&later.id) {
                    one_sided_conflicts.push((skill.id.clone(), later.id.clone()));
                }
            }
        }
        Ok(Resolution {
            skills: walk.done.into_iter().map(|(skill, _)| skill).collect(),
            one_sided_conflicts,
        })
    }

    /// The canonical id of a skill selector.
    pub fn canonical_skill(&self, raw: &str) -> Result<String, SkillError> {
        let id = raw.split('@').next().unwrap_or("");
        resolve_alias(id, &self.skill_aliases, "Skill alias")
    }

    /// The canonical id of a preset.
    pub fn canonical_preset(&self, id: &str) -> Result<String, SkillError> {
        resolve_alias(id, &self.preset_aliases, "Preset alias")
    }

    /// A preset with the skills and technologies of everything it extends, bases first.
    pub fn resolve_preset(&self, id: &str) -> Result<Preset, SkillError> {
        self.expand_preset(id, &[])
    }

    fn expand_preset(&self, id: &str, open: &[String]) -> Result<Preset, SkillError> {
        let id = self.canonical_preset(id)?;
        if open.contains(&id) {
            return Err(SkillError::new(
                "PRESET_CYCLE",
                format!("Preset inheritance cycle at {id}"),
            ));
        }
        let preset = self
            .presets
            .get(&id)
            .ok_or_else(|| SkillError::new("UNKNOWN_PRESET", format!("Unknown preset: {id}")))?;
        let open = [open, &[id]].concat();
        let (mut skills, mut technologies) = (Vec::new(), Vec::new());
        for base in &preset.extends {
            let base = self.expand_preset(base, &open)?;
            skills.extend(base.skills);
            technologies.extend(base.technologies);
        }
        skills.extend(preset.skills.iter().cloned());
        technologies.extend(preset.technologies.iter().cloned());
        Ok(Preset {
            skills: distinct(skills),
            technologies: distinct(technologies),
            ..preset.clone()
        })
    }

    /// Everything wrong with the aliases. A registry should be published with none.
    pub fn alias_errors(&self) -> Vec<String> {
        let mut errors = Vec::new();
        let skills: BTreeSet<&str> = self.skill_ids().collect();
        let presets: BTreeSet<&str> = self.preset_ids().collect();
        for (kind, aliases, canonical) in [
            ("Skill", &self.skill_aliases, skills),
            ("Preset", &self.preset_aliases, presets),
        ] {
            for (from, to) in aliases {
                if check_id(from).is_err() || check_id(to).is_err() {
                    errors.push(format!("{kind} alias {from} -> {to} uses an invalid id."));
                }
                if from == to {
                    errors.push(format!("{kind} alias {from} cannot point to itself."));
                }
                if canonical.contains(from.as_str()) {
                    errors.push(format!("{kind} alias {from} shadows a canonical id."));
                }
                match resolve_alias(from, aliases, &format!("{kind} alias")) {
                    Ok(target) if !canonical.contains(target.as_str()) => {
                        errors.push(format!("{kind} alias {from} resolves to missing {target}."));
                    }
                    Ok(_) => {}
                    Err(error) => errors.push(error.message),
                }
            }
        }
        distinct(errors)
    }
}

struct Walk<'a> {
    catalog: &'a Catalog,
    /// Resolved skills with their conflicts as canonical ids.
    done: Vec<(&'a Manifest, Vec<String>)>,
    /// The chain of skills whose dependencies are being resolved.
    open: Vec<String>,
}

impl Walk<'_> {
    fn add(&mut self, raw: &str) -> Result<(), SkillError> {
        let id = self.catalog.canonical_skill(raw)?;
        let skill = self
            .catalog
            .skill(&id)
            .ok_or_else(|| SkillError::new("UNKNOWN_SKILL", format!("Unknown skill: {id}")))?;
        if self.has(&id) {
            return Ok(());
        }
        // The original recursed here until the stack ran out.
        if self.open.contains(&id) {
            return Err(SkillError::new(
                "DEPENDENCY_CYCLE",
                format!("Dependency cycle: {} -> {id}", self.open.join(" -> ")),
            ));
        }
        self.open.push(id.clone());
        for dependency in &skill.dependencies {
            self.add(dependency)?;
        }
        self.open.pop();
        let conflicts = skill
            .conflicts
            .iter()
            .map(|raw| resolve_alias(raw, &self.catalog.skill_aliases, "Skill alias"))
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(conflict) = conflicts.iter().find(|conflict| self.has(conflict)) {
            return Err(SkillError::new(
                "SKILL_CONFLICT",
                format!("Skill conflict: {id} conflicts with {conflict}"),
            ));
        }
        self.done.push((skill, conflicts));
        Ok(())
    }

    fn has(&self, id: &str) -> bool {
        self.done.iter().any(|(skill, _)| skill.id == id)
    }
}

fn resolve_alias(id: &str, aliases: &Aliases, kind: &str) -> Result<String, SkillError> {
    let mut current = check_id(id)?;
    let mut visited = BTreeSet::new();
    while let Some(target) = aliases.get(current) {
        if !visited.insert(current) {
            return Err(SkillError::new(
                "ALIAS_CYCLE",
                format!("{kind} cycle at {current}"),
            ));
        }
        current = check_id(target)?;
    }
    Ok(current.to_string())
}

fn parse_aliases(value: &Value) -> Result<(Aliases, Aliases), SkillError> {
    let fields = Fields::new(value, "INVALID_ALIASES", "aliases.json")?;
    fields.only(&["$schema", "schemaVersion", "skills", "presets"])?;
    if fields.required("schemaVersion")?.as_u64() != Some(1) {
        return Err(fields.error("schemaVersion", "must be 1"));
    }
    let read = |field: &str| {
        let problem = || fields.error(field, "must map ids to ids");
        let map = fields.required(field)?.as_object().ok_or_else(problem)?;
        map.iter()
            .map(|(from, to)| Ok((from.clone(), to.as_str().ok_or_else(problem)?.to_string())))
            .collect::<Result<Aliases, SkillError>>()
    };
    Ok((read("skills")?, read("presets")?))
}

/// Sorted names in a registry directory; none if it does not exist.
fn entries(registry: &Path, directory: &str) -> Result<Vec<String>, SkillError> {
    let path = registry.join(directory);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let read = || -> std::io::Result<Vec<String>> {
        fs::read_dir(&path)?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect()
    };
    let mut names = read().map_err(|error| unreadable(directory, &error))?;
    names.sort();
    Ok(names)
}

fn read_json(registry: &Path, path: &str) -> Result<Value, SkillError> {
    let bytes = read_optional(registry, path)?
        .ok_or_else(|| SkillError::new("MISSING_FILE", format!("{path} does not exist")))?;
    parse_json(path, &bytes)
}

fn parse_json(path: &str, bytes: &[u8]) -> Result<Value, SkillError> {
    serde_json::from_slice(bytes)
        .map_err(|error| SkillError::new("INVALID_JSON", format!("{path}: {error}")))
}

fn same_id(path: &str, name: &str, id: &str) -> Result<(), SkillError> {
    if name == id {
        return Ok(());
    }
    Err(SkillError::new(
        "ID_MISMATCH",
        format!("{path} declares the id {id}"),
    ))
}

fn duplicate(kind: &str, id: &str) -> SkillError {
    SkillError::new("DUPLICATE_ID", format!("Two {kind}s are called {id}"))
}

fn distinct(items: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(item.clone()))
        .collect()
}
