//! `manifest.json`: what a skill declares about itself.
//!
//! Two forms are read, as in `registry/skill.schema.json`: a plain SkillMesh 1.1.0
//! manifest, and one that adds all the catalogue fields. Everything in either is a claim
//! made by the package; nothing in it can make a skill trusted or turn it on.

use crate::error::SkillError;
use crate::fields::{Fields, is_version};
use crate::hash::is_hash;
use crate::paths::{check_collisions, check_id, package_path};
use serde_json::Value;
use std::collections::BTreeMap;

const CODE: &str = "INVALID_MANIFEST";

/// Cannot hold its own hash, so it is the one file a package does not vouch for.
const MANIFEST_FILE: &str = "manifest.json";

const PLAIN_FIELDS: [&str; 14] = [
    "$schema",
    "id",
    "name",
    "version",
    "description",
    "category",
    "entrypoint",
    "compatibility",
    "technologies",
    "dependencies",
    "conflicts",
    "files",
    "sourceRepositories",
    "tags",
];

const CATALOGUE_FIELDS: [&str; 9] = [
    "default_enabled",
    "file_hashes",
    "applicable_tasks",
    "supported_agents",
    "risk_levels",
    "estimated_context_size",
    "mandatory_conditions",
    "provenance",
    "evaluation_results",
];

const CATEGORIES: [&str; 10] = [
    "backend",
    "delivery",
    "documentation",
    "engineering",
    "frontend",
    "performance",
    "planning",
    "quality",
    "security",
    "workflow",
];

const RISK_LEVELS: [&str; 4] = ["LOW", "STANDARD", "HIGH", "CRITICAL"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub category: String,
    /// The file an agent reads first. Always one of `files`.
    pub entrypoint: String,
    pub dependencies: Vec<String>,
    pub conflicts: Vec<String>,
    /// Everything the skill ships, sorted. Other files in its directory are ignored.
    pub files: Vec<String>,
    /// As declared by the author, not tested.
    pub agents: Vec<String>,
    pub platforms: Vec<String>,
    pub technologies: Vec<String>,
    pub tags: Vec<String>,
    pub source_repositories: Vec<String>,
    pub catalogue: Option<Catalogue>,
}

/// The fields that ADK's catalogue adds; all of them or none.
///
/// `default_enabled` and `evaluation_results` are checked but not kept: today the only
/// values allowed are `false` and an empty list, so no manifest can ask to be active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalogue {
    /// Content hash of every file but the manifest, by path.
    pub file_hashes: BTreeMap<String, String>,
    pub applicable_tasks: Vec<String>,
    pub risk_levels: Vec<String>,
    pub estimated_context_size: ContextSize,
    pub mandatory_conditions: Vec<String>,
    pub provenance: Provenance,
}

/// Bytes of UTF-8 text with LF line endings, as claimed. The audit measures the real size,
/// in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextSize {
    pub entrypoint: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    pub origin: String,
    pub commit: String,
    pub path: String,
    pub license: String,
    pub modifications: Vec<String>,
    pub lineage: Vec<Ancestor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ancestor {
    pub repository: String,
    pub relation: String,
    pub release: Option<String>,
    pub commit: String,
    pub license: String,
}

impl Manifest {
    pub fn parse(value: &Value) -> Result<Self, SkillError> {
        let id = value.get("id").and_then(Value::as_str).unwrap_or("?");
        let fields = Fields::new(value, CODE, format!("Skill {}", id.escape_debug()))?;
        fields.only(&[PLAIN_FIELDS.as_slice(), &CATALOGUE_FIELDS].concat())?;
        let id = check_id(&fields.text("id")?)?.to_string();

        let version = fields.text("version")?;
        if !is_version(&version) {
            return Err(fields.error("version", "must be major.minor.patch"));
        }
        let description = fields.text("description")?;
        if description.chars().count() > 1024 {
            return Err(fields.error("description", "is longer than 1024 characters"));
        }
        let category = fields.text("category")?;
        if !CATEGORIES.contains(&category.as_str()) {
            return Err(fields.error("category", "is not a known category"));
        }

        let mut files = fields.list("files")?;
        for file in &files {
            package_path(file)?;
        }
        check_collisions(files.iter().map(String::as_str))?;
        files.sort();
        let entrypoint = fields.text("entrypoint")?;
        if files.len() < 2 || !files.contains(&entrypoint) {
            return Err(fields.error("files", "must hold the entrypoint and one more file"));
        }

        let (agents, platforms) = compatibility(&fields)?;
        let catalogue = Catalogue::parse(&fields, &files, &agents)?;
        Ok(Self {
            id,
            name: fields.text("name")?,
            version,
            description,
            category,
            entrypoint,
            dependencies: ids(&fields, "dependencies")?,
            conflicts: ids(&fields, "conflicts")?,
            files,
            agents,
            platforms,
            technologies: fields.optional_list("technologies")?,
            tags: fields.optional_list("tags")?,
            source_repositories: fields.optional_list("sourceRepositories")?,
            catalogue,
        })
    }

    /// The hash the package promises for one of its files, if it promises any.
    pub fn promised_hash(&self, file: &str) -> Option<&str> {
        let hashes = &self.catalogue.as_ref()?.file_hashes;
        hashes.get(file).map(String::as_str)
    }
}

impl Catalogue {
    fn parse(
        fields: &Fields,
        files: &[String],
        agents: &[String],
    ) -> Result<Option<Self>, SkillError> {
        if CATALOGUE_FIELDS.iter().all(|f| fields.get(f).is_none()) {
            return Ok(None);
        }
        for field in CATALOGUE_FIELDS {
            fields.required(field)?;
        }
        if fields.get("default_enabled") != Some(&Value::Bool(false)) {
            return Err(fields.error("default_enabled", "must be false"));
        }
        if fields.get("evaluation_results") != Some(&Value::Array(Vec::new())) {
            return Err(fields.error(
                "evaluation_results",
                "must be empty until a format for results exists",
            ));
        }
        let supported_agents = filled_list(fields, "supported_agents")?;
        if supported_agents != agents {
            return Err(fields.error("supported_agents", "must equal compatibility.agents"));
        }
        let risk_levels = filled_list(fields, "risk_levels")?;
        if risk_levels
            .iter()
            .any(|level| !RISK_LEVELS.contains(&level.as_str()))
        {
            return Err(fields.error("risk_levels", "holds an unknown level"));
        }
        Ok(Some(Self {
            file_hashes: file_hashes(fields, files)?,
            applicable_tasks: filled_list(fields, "applicable_tasks")?,
            risk_levels,
            estimated_context_size: context_size(fields)?,
            mandatory_conditions: fields.list("mandatory_conditions")?,
            provenance: Provenance::parse(fields.required("provenance")?)?,
        }))
    }
}

impl Provenance {
    fn parse(value: &Value) -> Result<Self, SkillError> {
        let fields = Fields::new(value, CODE, "provenance")?;
        fields.only(&[
            "origin",
            "commit",
            "path",
            "license",
            "modifications",
            "lineage",
        ])?;
        let lineage = fields
            .required("lineage")?
            .as_array()
            .ok_or_else(|| fields.error("lineage", "must be a list"))?;
        Ok(Self {
            origin: fields.text("origin")?,
            commit: commit(&fields)?,
            path: package_path(&fields.text("path")?)?,
            license: fields.text("license")?,
            modifications: fields.list("modifications")?,
            lineage: lineage
                .iter()
                .map(Ancestor::parse)
                .collect::<Result<_, _>>()?,
        })
    }
}

impl Ancestor {
    fn parse(value: &Value) -> Result<Self, SkillError> {
        let fields = Fields::new(value, CODE, "lineage")?;
        fields.only(&["repository", "relation", "release", "commit", "license"])?;
        let repository = fields.text("repository")?;
        if !repository.starts_with("https://") {
            return Err(fields.error("repository", "must be an https address"));
        }
        let relation = fields.text("relation")?;
        if !matches!(relation.as_str(), "rewritten-from" | "reference") {
            return Err(fields.error("relation", "is not a known relation"));
        }
        Ok(Self {
            repository,
            relation,
            release: fields.optional_text("release")?,
            commit: commit(&fields)?,
            license: fields.text("license")?,
        })
    }
}

fn ids(fields: &Fields, field: &str) -> Result<Vec<String>, SkillError> {
    let ids = fields.list(field)?;
    for id in &ids {
        check_id(id)?;
    }
    Ok(ids)
}

fn filled_list(fields: &Fields, field: &str) -> Result<Vec<String>, SkillError> {
    let items = fields.list(field)?;
    if items.is_empty() {
        return Err(fields.error(field, "must not be empty"));
    }
    Ok(items)
}

fn commit(fields: &Fields) -> Result<String, SkillError> {
    let commit = fields.text("commit")?;
    let is_hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    if commit.len() != 40 || !commit.bytes().all(is_hex) {
        return Err(fields.error("commit", "must be a full commit hash"));
    }
    Ok(commit)
}

fn compatibility(fields: &Fields) -> Result<(Vec<String>, Vec<String>), SkillError> {
    let Some(value) = fields.get("compatibility") else {
        return Ok((Vec::new(), Vec::new()));
    };
    let inner = Fields::new(value, CODE, "compatibility")?;
    inner.only(&["agents", "platforms"])?;
    Ok((inner.list("agents")?, inner.list("platforms")?))
}

fn file_hashes(fields: &Fields, files: &[String]) -> Result<BTreeMap<String, String>, SkillError> {
    let hashes: BTreeMap<String, String> = fields
        .required("file_hashes")?
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(file, hash)| Some((file.clone(), hash.as_str()?.to_string())))
        .filter(|(_, hash)| is_hash(hash))
        .collect();
    // A file without a hash would be installed unchecked, so the two lists must agree.
    let expected = files.iter().filter(|file| *file != MANIFEST_FILE);
    let declared = fields.required("file_hashes")?.as_object();
    if !hashes.keys().eq(expected) || declared.map(|map| map.len()) != Some(hashes.len()) {
        return Err(fields.error(
            "file_hashes",
            "must give the sha256 of every file except manifest.json",
        ));
    }
    Ok(hashes)
}

fn context_size(fields: &Fields) -> Result<ContextSize, SkillError> {
    let value = fields.required("estimated_context_size")?;
    let inner = Fields::new(value, CODE, "estimated_context_size")?;
    inner.only(&["unit", "entrypoint", "total"])?;
    if inner.text("unit")? != "utf8-bytes-lf" {
        return Err(inner.error("unit", "must be utf8-bytes-lf"));
    }
    let size = |field: &str| {
        inner
            .required(field)?
            .as_u64()
            .filter(|size| *size > 0)
            .ok_or_else(|| inner.error(field, "must be a positive whole number"))
    };
    Ok(ContextSize {
        entrypoint: size("entrypoint")?,
        total: size("total")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::raw_hash;
    use serde_json::json;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn plain() -> Value {
        json!({
            "id": "demo", "name": "Demo", "version": "1.0.0", "description": "A demo.",
            "category": "quality", "entrypoint": "SKILL.md", "dependencies": [],
            "conflicts": [], "files": ["manifest.json", "SKILL.md"],
        })
    }

    fn full() -> Value {
        let mut value = plain();
        for (field, content) in [
            ("$schema", json!("x")),
            (
                "compatibility",
                json!({"agents": ["x", "y"], "platforms": ["linux"]}),
            ),
            ("technologies", json!(["t"])),
            ("tags", json!(["g"])),
            ("sourceRepositories", json!(["r"])),
            ("default_enabled", json!(false)),
            ("file_hashes", json!({"SKILL.md": raw_hash(b"x")})),
            ("applicable_tasks", json!(["review"])),
            ("supported_agents", json!(["x", "y"])),
            ("risk_levels", json!(["LOW", "CRITICAL"])),
            (
                "estimated_context_size",
                json!({"unit": "utf8-bytes-lf", "entrypoint": 1, "total": 2}),
            ),
            ("mandatory_conditions", json!([])),
            (
                "provenance",
                json!({
                    "origin": "Here", "commit": COMMIT, "path": "skills/demo", "license": "MIT",
                    "modifications": ["one"],
                    "lineage": [{
                        "repository": "https://example.com/a", "relation": "reference",
                        "release": "v1", "commit": COMMIT, "license": "MIT",
                    }],
                }),
            ),
            ("evaluation_results", json!([])),
        ] {
            value[field] = content;
        }
        value
    }

    fn refusal(mut manifest: Value, pointer: &str, value: &Value) -> &'static str {
        let (parent, field) = pointer.rsplit_once('/').unwrap();
        manifest.pointer_mut(parent).unwrap()[field] = value.clone();
        Manifest::parse(&manifest).unwrap_err().code
    }

    #[test]
    fn a_description_may_have_1024_characters() {
        let mut value = plain();
        // Characters, not bytes.
        value["description"] = json!("é".repeat(1024));
        assert!(Manifest::parse(&value).is_ok());
    }

    #[test]
    fn the_original_format_is_enough() {
        let manifest = Manifest::parse(&plain()).unwrap();
        assert_eq!(manifest.files, ["SKILL.md", "manifest.json"]);
        assert!(manifest.catalogue.is_none() && manifest.agents.is_empty());
        assert_eq!(manifest.promised_hash("SKILL.md"), None);
    }

    #[test]
    fn every_declared_field_is_kept() {
        let manifest = Manifest::parse(&full()).unwrap();
        assert_eq!(manifest.agents, ["x", "y"]);
        assert_eq!(manifest.platforms, ["linux"]);
        assert_eq!(manifest.technologies, ["t"]);
        assert_eq!(manifest.tags, ["g"]);
        assert_eq!(manifest.source_repositories, ["r"]);
        assert_eq!(
            manifest.promised_hash("SKILL.md"),
            Some(raw_hash(b"x").as_str())
        );
        assert_eq!(manifest.promised_hash("manifest.json"), None);
        let catalogue = manifest.catalogue.unwrap();
        assert_eq!(catalogue.applicable_tasks, ["review"]);
        assert_eq!(catalogue.risk_levels, ["LOW", "CRITICAL"]);
        let size = catalogue.estimated_context_size;
        assert_eq!((size.entrypoint, size.total), (1, 2));
        assert!(catalogue.mandatory_conditions.is_empty());
        assert_eq!(catalogue.provenance.modifications, ["one"]);
        assert_eq!(
            catalogue.provenance.lineage[0].release.as_deref(),
            Some("v1")
        );
    }

    #[test]
    fn catalogue_fields_come_all_or_none() {
        for field in CATALOGUE_FIELDS {
            let mut one_missing = full();
            one_missing.as_object_mut().unwrap().remove(field);
            assert!(Manifest::parse(&one_missing).is_err(), "{field}");
            let mut only_one = plain();
            only_one[field] = full()[field].clone();
            assert!(Manifest::parse(&only_one).is_err(), "{field}");
        }
    }

    #[test]
    fn a_package_cannot_turn_itself_on() {
        for (pointer, value) in [
            ("/default_enabled", json!(true)),
            ("/evaluation_results", json!([{"outcome": "improved"}])),
        ] {
            assert_eq!(refusal(full(), pointer, &value), CODE, "{pointer}");
        }
    }

    #[test]
    fn malformed_manifests_are_refused() {
        for (pointer, value) in [
            ("/unexpected", json!(1)),
            ("/name", json!(" ")),
            ("/version", json!("1.0")),
            ("/version", json!("1.0.x")),
            ("/version", json!("1..0")),
            ("/description", json!("x".repeat(1025))),
            ("/category", json!("other")),
            ("/entrypoint", json!("OTHER.md")),
            ("/files", json!("SKILL.md")),
            ("/files", json!(["SKILL.md"])),
            ("/files", json!(["SKILL.md", "SKILL.md"])),
            ("/files", json!(["SKILL.md", 1])),
            ("/dependencies", json!([""])),
            ("/compatibility/agents", json!(["x"])),
            ("/compatibility/extra", json!(1)),
            ("/risk_levels", json!(["low"])),
            ("/risk_levels", json!([])),
            ("/estimated_context_size/unit", json!("tokens")),
            ("/estimated_context_size/total", json!(0)),
            ("/file_hashes", json!([])),
            ("/file_hashes", json!({})),
            ("/file_hashes/SKILL.md", json!("abc")),
            ("/file_hashes/other.md", json!(raw_hash(b""))),
            ("/file_hashes/manifest.json", json!("abc")),
            ("/provenance/commit", json!("abc")),
            ("/provenance/extra", json!(1)),
            ("/provenance/lineage", json!({})),
            ("/provenance/lineage/0/repository", json!("http://x")),
            ("/provenance/lineage/0/relation", json!("copy")),
            ("/provenance/lineage/0/commit", json!("A".repeat(40))),
        ] {
            assert_eq!(refusal(full(), pointer, &value), CODE, "{pointer} {value}");
        }
        for field in ["id", "name", "dependencies", "files"] {
            let mut value = plain();
            value.as_object_mut().unwrap().remove(field);
            assert_eq!(Manifest::parse(&value).unwrap_err().code, CODE);
        }
        assert_eq!(Manifest::parse(&json!([])).unwrap_err().code, CODE);
    }

    #[test]
    fn hostile_names_are_refused() {
        for (pointer, value, code) in [
            ("/id", json!("agentic-x"), "RESERVED_ID"),
            ("/id", json!("Demo"), "INVALID_ID"),
            ("/dependencies", json!(["../x"]), "INVALID_ID"),
            ("/conflicts", json!(["agentic-x"]), "RESERVED_ID"),
            ("/files", json!(["SKILL.md", "../x"]), "UNSAFE_PATH"),
            ("/files", json!(["SKILL.md", "./x"]), "UNSAFE_PATH"),
            ("/files", json!(["SKILL.md", "skill.MD"]), "PATH_COLLISION"),
        ] {
            assert_eq!(refusal(plain(), pointer, &value), code, "{value}");
        }
    }
}
