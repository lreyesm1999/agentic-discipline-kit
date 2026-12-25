//! The lockfile: which files were installed, where, and with which content.
//!
//! The format is SkillMesh's without tool versions or a timestamp, so the same inputs
//! give the same bytes. A SkillMesh 1.1.0 lockfile can be read too. The file lives in the
//! project and anyone can edit it, so its paths are checked like those of a package.
//!
//! Two optional fields are ours: the files that were adopted rather than written, and the
//! directories that were created. Without them, as in a SkillMesh lockfile, every file
//! counts as written and no directory as created.

use crate::error::SkillError;
use crate::fields::{Fields, is_version};
use crate::hash::is_hash;
use crate::paths::{check_collisions, check_id, destination_path, package_path};
use crate::write::parents;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Where the lockfile lives in a project.
pub const LOCK_PATH: &str = ".agentic/skills.lock.json";

const CODE: &str = "INVALID_LOCK";

/// Where packages came from, as recorded by the caller that fetched them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    kind: SourceKind,
    pub repository: Option<String>,
    pub reference: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceKind {
    Bundled,
    Github,
    Folder,
}

impl Source {
    /// The registry shipped with ADK.
    pub fn bundled() -> Self {
        Self {
            kind: SourceKind::Bundled,
            repository: None,
            reference: None,
        }
    }

    pub fn github(repository: &str, reference: &str) -> Self {
        Self {
            kind: SourceKind::Github,
            repository: Some(repository.into()),
            reference: Some(reference.into()),
        }
    }

    /// A directory on this computer. Its path is not recorded: the lockfile is shared.
    pub fn folder() -> Self {
        Self {
            kind: SourceKind::Folder,
            repository: None,
            reference: None,
        }
    }

    pub fn is_bundled(&self) -> bool {
        self.kind == SourceKind::Bundled
    }

    fn parse(value: &Value) -> Result<Self, SkillError> {
        let fields = Fields::new(value, CODE, "source")?;
        fields.only(&["type", "repository", "ref"])?;
        let kind = match fields.text("type")?.as_str() {
            "bundled" => SourceKind::Bundled,
            "github" => SourceKind::Github,
            "folder" => SourceKind::Folder,
            _ => return Err(fields.error("type", "must be bundled, github or folder")),
        };
        Ok(Self {
            kind,
            repository: fields.optional_text("repository")?,
            reference: fields.optional_text("ref")?,
        })
    }

    pub fn to_value(&self) -> Value {
        let kind = match self.kind {
            SourceKind::Bundled => "bundled",
            SourceKind::Github => "github",
            SourceKind::Folder => "folder",
        };
        let mut value = json!({"type": kind});
        for (field, text) in [("repository", &self.repository), ("ref", &self.reference)] {
            if let Some(text) = text {
                value[field] = json!(text);
            }
        }
        value
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockedSkill {
    pub version: String,
    /// Project directories holding a copy, each ending in the skill id.
    pub destinations: Vec<String>,
    pub dependencies: Vec<String>,
    /// Content hash of each installed file, by path inside the skill.
    pub files: BTreeMap<String, String>,
    /// Paths from the project root of the files that were already there, with the right
    /// content, when the skill was installed. They are never deleted.
    pub adopted: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lockfile {
    pub source: Source,
    pub preset: Option<String>,
    pub skills: BTreeMap<String, LockedSkill>,
    /// Directories that did not exist before, to be removed once they are empty.
    pub created_directories: BTreeSet<String>,
}

/// One file the lockfile claims for ADK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedFile<'a> {
    pub skill: &'a str,
    pub file: &'a str,
    /// Path from the project root.
    pub path: String,
    pub hash: &'a str,
    pub adopted: bool,
}

impl Lockfile {
    pub fn parse(bytes: &[u8]) -> Result<Self, SkillError> {
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|error| SkillError::new(CODE, format!("Lockfile: {error}")))?;
        let fields = Fields::new(&value, CODE, "Lockfile")?;
        fields.only(&[
            "lockfileVersion",
            "source",
            "preset",
            "skills",
            "createdDirectories",
            "skillmeshVersion",
            "cliVersion",
            "resolvedAt",
        ])?;
        if fields.required("lockfileVersion")? != &json!(1) {
            return Err(fields.error("lockfileVersion", "must be 1"));
        }
        let entries = fields
            .required("skills")?
            .as_object()
            .ok_or_else(|| fields.error("skills", "must be an object"))?;
        let mut skills = BTreeMap::new();
        for (id, value) in entries {
            check_id(id)?;
            skills.insert(id.clone(), LockedSkill::parse(id, value)?);
        }
        let lock = Self {
            source: Source::parse(fields.required("source")?)?,
            preset: fields.optional_text("preset")?,
            skills,
            created_directories: fields
                .optional_list("createdDirectories")?
                .into_iter()
                .collect(),
        };
        let managed = lock.managed_files();
        check_collisions(managed.iter().map(|file| file.path.as_str()))?;
        let above: BTreeSet<&str> = managed.iter().flat_map(|f| parents(&f.path)).collect();
        let mut created = lock.created_directories.iter();
        if !created.all(|directory| above.contains(directory.as_str())) {
            return Err(fields.error("createdDirectories", "must hold managed files"));
        }
        Ok(lock)
    }

    /// Every file under management, by skill, then destination, then file.
    pub fn managed_files(&self) -> Vec<ManagedFile<'_>> {
        let mut managed = Vec::new();
        for (id, skill) in &self.skills {
            for destination in &skill.destinations {
                for (file, hash) in &skill.files {
                    let path = format!("{destination}/{file}");
                    managed.push(ManagedFile {
                        skill: id,
                        file,
                        adopted: skill.adopted.contains(&path),
                        path,
                        hash,
                    });
                }
            }
        }
        managed
    }

    pub fn to_value(&self) -> Value {
        let mut skills = Map::new();
        for (id, skill) in &self.skills {
            let mut value = json!({
                "version": skill.version,
                "destinations": skill.destinations,
                "dependencies": skill.dependencies,
                "files": skill.files,
            });
            if !skill.adopted.is_empty() {
                value["adopted"] = json!(skill.adopted);
            }
            skills.insert(id.clone(), value);
        }
        let mut value = json!({"lockfileVersion": 1, "source": self.source.to_value()});
        if let Some(preset) = &self.preset {
            value["preset"] = json!(preset);
        }
        value["skills"] = Value::Object(skills);
        if !self.created_directories.is_empty() {
            value["createdDirectories"] = json!(self.created_directories);
        }
        value
    }

    /// The bytes to store. Equal lockfiles give equal bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        format!("{:#}\n", self.to_value()).into_bytes()
    }
}

impl LockedSkill {
    fn parse(id: &str, value: &Value) -> Result<Self, SkillError> {
        let fields = Fields::new(value, CODE, format!("Locked skill {id}"))?;
        fields.only(&[
            "version",
            "destination",
            "destinations",
            "dependencies",
            "files",
            "adopted",
        ])?;
        let version = fields.text("version")?;
        if !is_version(&version) {
            return Err(fields.error("version", "must be major.minor.patch"));
        }
        // Older SkillMesh versions wrote a single destination.
        let mut declared = fields.optional_list("destinations")?;
        if declared.is_empty() {
            declared.push(fields.text("destination")?);
        }
        let mut destinations = Vec::new();
        for destination in declared {
            let destination = destination_path(&destination)?;
            // Without this, an edited lockfile could hand over any project directory.
            if destination.rsplit('/').next() != Some(id) {
                return Err(fields.error("destinations", "must end in the skill id"));
            }
            destinations.push(destination);
        }
        let mut files = BTreeMap::new();
        let entries = fields
            .required("files")?
            .as_object()
            .ok_or_else(|| fields.error("files", "must be an object"))?;
        for (file, hash) in entries {
            let hash = hash
                .as_str()
                .filter(|hash| is_hash(hash))
                .ok_or_else(|| fields.error("files", "must map paths to sha256 hashes"))?;
            files.insert(package_path(file)?, hash.to_string());
        }
        let dependencies = fields.list("dependencies")?;
        for dependency in &dependencies {
            check_id(dependency)?;
        }
        let adopted: BTreeSet<String> = fields.optional_list("adopted")?.into_iter().collect();
        let is_ours = |path: &String| {
            destinations.iter().any(|destination| {
                let file = path.strip_prefix(destination.as_str());
                let file = file.and_then(|rest| rest.strip_prefix('/'));
                file.is_some_and(|file| files.contains_key(file))
            })
        };
        if !adopted.iter().all(is_ours) {
            return Err(fields.error("adopted", "must name files of this skill"));
        }
        Ok(Self {
            version,
            destinations,
            dependencies,
            files,
            adopted,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::raw_hash;

    fn sample() -> Value {
        json!({
            "lockfileVersion": 1,
            "source": {"type": "github", "repository": "owner/name", "ref": "v1"},
            "preset": "base",
            "skills": {"demo": {
                "version": "1.0.0",
                "destinations": [".x/skills/demo", ".y/demo"],
                "dependencies": ["other"],
                "files": {"SKILL.md": raw_hash(b"a"), "b/c.md": raw_hash(b"b")},
            }},
        })
    }

    fn parse(value: &Value) -> Result<Lockfile, SkillError> {
        Lockfile::parse(value.to_string().as_bytes())
    }

    #[test]
    fn a_lockfile_survives_a_round_trip() {
        let lock = parse(&sample()).unwrap();
        assert_eq!(lock.to_value(), sample());
        assert_eq!(Lockfile::parse(&lock.to_bytes()).unwrap(), lock);
        assert!(lock.to_bytes().ends_with(b"}\n"));
        let paths: Vec<String> = lock.managed_files().into_iter().map(|f| f.path).collect();
        assert_eq!(
            paths,
            [
                ".x/skills/demo/SKILL.md",
                ".x/skills/demo/b/c.md",
                ".y/demo/SKILL.md",
                ".y/demo/b/c.md"
            ]
        );
    }

    #[test]
    fn our_own_fields_are_kept_and_checked() {
        let mut value = sample();
        value["createdDirectories"] = json!([".x", ".x/skills/demo/b"]);
        value["skills"]["demo"]["adopted"] = json!([".y/demo/SKILL.md"]);
        let lock = parse(&value).unwrap();
        assert_eq!(lock.to_value(), value);
        let managed = lock.managed_files();
        let adopted: Vec<&str> = managed
            .iter()
            .filter(|file| file.adopted)
            .map(|file| file.path.as_str())
            .collect();
        assert_eq!(adopted, [".y/demo/SKILL.md"]);
        for (pointer, wrong) in [
            ("/createdDirectories", json!(["src"])),
            ("/skills/demo/adopted", json!(["src/main.rs"])),
            ("/skills/demo/adopted", json!([".y/demo/other.md"])),
            ("/skills/demo/adopted", json!([".y/demo"])),
        ] {
            let mut edited = value.clone();
            *edited.pointer_mut(pointer).unwrap() = wrong.clone();
            assert_eq!(parse(&edited).unwrap_err().code, "INVALID_LOCK", "{wrong}");
        }
    }

    #[test]
    fn a_folder_is_an_external_source() {
        let mut value = sample();
        value["source"] = Source::folder().to_value();
        let lock = parse(&value).unwrap();
        assert_eq!(lock.source, Source::folder());
        assert!(!lock.source.is_bundled());
        assert_eq!(lock.to_value(), value);
    }

    #[test]
    fn older_lockfiles_are_read() {
        let mut value = sample();
        value["skillmeshVersion"] = json!("0.7.0");
        value["cliVersion"] = json!("0.7.0");
        value["resolvedAt"] = json!("now");
        let skill = value["skills"]["demo"].as_object_mut().unwrap();
        skill.remove("destinations");
        skill.insert("destination".into(), json!(".x/skills/demo"));
        let lock = parse(&value).unwrap();
        assert_eq!(lock.skills["demo"].destinations, [".x/skills/demo"]);
    }

    #[test]
    fn an_edited_lockfile_cannot_reach_other_files() {
        for (field, value, code) in [
            ("destinations", json!(["../demo"]), "UNSAFE_PATH"),
            ("destinations", json!(["/demo"]), "UNSAFE_PATH"),
            ("destinations", json!(["src"]), "INVALID_LOCK"),
            ("destinations", json!([".git/demo"]), "PROTECTED_PATH"),
            (
                "destinations",
                json!([".x/demo", ".X/demo"]),
                "PATH_COLLISION",
            ),
            ("files", json!({"../x": raw_hash(b"")}), "UNSAFE_PATH"),
            ("files", json!({"x": "sha256:0"}), "INVALID_LOCK"),
            ("files", json!([]), "INVALID_LOCK"),
            ("version", json!("1"), "INVALID_LOCK"),
            ("dependencies", json!(["A"]), "INVALID_ID"),
            ("extra", json!(1), "INVALID_LOCK"),
        ] {
            let mut lock = sample();
            lock["skills"]["demo"][field] = value.clone();
            assert_eq!(parse(&lock).unwrap_err().code, code, "{field} {value}");
        }
        for (field, value, code) in [
            ("lockfileVersion", json!(2), "INVALID_LOCK"),
            ("source", json!({"type": "ftp"}), "INVALID_LOCK"),
            ("skills", json!([]), "INVALID_LOCK"),
            ("skills", json!({"agentic-x": {}}), "RESERVED_ID"),
            ("extra", json!(1), "INVALID_LOCK"),
        ] {
            let mut lock = sample();
            lock[field] = value.clone();
            assert_eq!(parse(&lock).unwrap_err().code, code, "{field} {value}");
        }
        assert_eq!(Lockfile::parse(b"{").unwrap_err().code, "INVALID_LOCK");
    }
}
