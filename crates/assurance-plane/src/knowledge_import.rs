//! Brings an Agentic Intelligence export into the store (ADK3-310, S7).
//!
//! [`Export::read`] reads the few files of the format, [`plan`] validates and maps them
//! without a store, and [`apply`] writes the result in one transaction. [`preview`] answers
//! what `apply` would. Every item that is refused, lowered or kept as it was is in the
//! [`Report`] with its reason.
//!
//! The export is hostile input. It can add knowledge, obligations and blocks. It cannot
//! remove them, prove anything, speak for the owner or touch a record it did not create:
//!
//! * nothing enters above `documentation`, whatever the export says of itself;
//! * sources and findings are `research_*` records, which no relation and no claim accepts
//!   as evidence;
//! * the blocks, obligations and relations of a record only grow; the owner clears them;
//! * a record changed or retired in ADK is no longer written by an import;
//! * what the export stops naming is reported and stays untouched.
//!
//! Statements are stored as text. None is executed, and no path or link in them is opened.

mod merge;
mod plan;

use crate::Result;
use adk_assurance::ControlError;
use adk_assurance::error::require;
use adk_assurance::json::object;
use adk_assurance::paths::relative_path;
use adk_assurance::secrets::looks_secret;
use serde_json::Value;
use std::fs::{self, File, Metadata};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

pub use merge::{apply, preview};
pub(crate) use plan::{CONTEXT_CONTRACT, RESEARCH_FINDING, RESEARCH_SOURCE, loosens};
pub use plan::{ImportPlan, plan};

/// The folder the source tool exports to.
pub const DEFAULT_DIRECTORY: &str = ".agentic-intelligence";
/// The most bytes one file may have.
pub const MAX_FILE_BYTES: u64 = 8_000_000;
/// The most bytes one node or relation may have.
pub const MAX_LINE_BYTES: usize = 262_144;
pub const MAX_NODES: usize = 10_000;
pub const MAX_RELATIONS: usize = 50_000;
pub const MAX_CONTRACTS: usize = 64;
pub const MAX_ID_BYTES: usize = 200;
/// The findings of one kind an `import_batch` keeps. The report has all of them.
pub const MAX_STORED_FINDINGS: usize = 1_000;

const MANIFEST: &str = "manifest.json";
const NODES: &str = "graph/nodes.jsonl";
const RELATIONS: &str = "graph/edges.jsonl";
const CONTRACTS: &str = "contracts";

/// The names that identify something in an export: short, printable, and no credential.
fn valid_id(text: &str) -> bool {
    (1..=MAX_ID_BYTES).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:/#@+".contains(&b))
        && !looks_secret(text)
}

/// Where an export comes from. The export does not say, so this is the caller's word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    repo: String,
    commit: String,
}

impl Source {
    /// `repo` is a name such as `owner/project`, never a path of this machine.
    pub fn new(repo: &str, commit: &str) -> Result<Source> {
        let named = valid_id(repo)
            && !repo.contains(':')
            && repo.split('/').all(|part| !matches!(part, "" | "." | ".."));
        require(
            named,
            "INVALID_SOURCE",
            "The repository must be a name such as owner/project",
        )?;
        require(
            matches!(commit.len(), 40 | 64)
                && commit
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "INVALID_SOURCE",
            "The commit must be a full lowercase hash",
        )?;
        Ok(Source {
            repo: repo.to_owned(),
            commit: commit.to_owned(),
        })
    }
}

/// The text of the files an import uses. Everything else in the folder is ignored: it is
/// derived from these, or it is the source tool's own state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Export {
    /// `manifest.json`
    pub manifest: String,
    /// `graph/nodes.jsonl`
    pub nodes: String,
    /// `graph/edges.jsonl`
    pub relations: String,
    /// `contracts/<name>.json`, by name.
    pub contracts: Vec<(String, String)>,
}

impl Export {
    /// Reads the export in `directory`, a path inside the project `root`. No link is
    /// followed, neither the folder nor anything in it.
    pub fn read(root: &Path, directory: &str) -> Result<Export> {
        let mut folder = root.to_path_buf();
        for part in relative_path(directory)?.split('/') {
            folder.push(part);
            require(is_folder(&folder)?, "INVALID_PATH", NOT_A_FOLDER)?;
        }
        let graph = folder.join("graph");
        require(is_folder(&graph)?, "INVALID_PATH", NOT_A_FOLDER)?;
        Ok(Export {
            manifest: read_text(&folder.join(MANIFEST))?,
            nodes: read_text(&folder.join(NODES))?,
            relations: read_text(&folder.join(RELATIONS))?,
            contracts: read_contracts(&folder.join(CONTRACTS))?,
        })
    }
}

const NOT_A_FOLDER: &str = "The export must be a folder of the project, not a link";

/// What there is at `path`, a link itself and not where it leads. Not being able to look is
/// not the same as finding nothing.
fn look(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Whether there is a real folder at `path`; a link to one is not.
fn is_folder(path: &Path) -> Result<bool> {
    Ok(look(path)?.is_some_and(|data| data.is_dir()))
}

fn read_text(path: &Path) -> Result<String> {
    let missing = || {
        let message = format!("The export needs {MANIFEST}, {NODES} and {RELATIONS}");
        ControlError::new("INVALID_EXPORT", message)
    };
    let data = look(path)?.ok_or_else(missing)?;
    require(
        data.is_file(),
        "INVALID_PATH",
        "The export must have regular files, not links",
    )?;
    let mut bytes = Vec::new();
    // One byte past the limit is enough to know, also when the file is growing.
    File::open(path)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    require(
        bytes.len() as u64 <= MAX_FILE_BYTES,
        "IMPORT_LIMIT",
        &format!("A file of an export has at most {MAX_FILE_BYTES} bytes"),
    )?;
    let text = String::from_utf8(bytes)
        .map_err(|_| ControlError::new("INVALID_EXPORT", "The files of an export are UTF-8"))?;
    Ok(text)
}

fn read_contracts(folder: &Path) -> Result<Vec<(String, String)>> {
    if look(folder)?.is_none() {
        return Ok(Vec::new());
    }
    require(is_folder(folder)?, "INVALID_PATH", NOT_A_FOLDER)?;
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            paths.push(path);
        }
        contracts_fit(paths.len())?;
    }
    paths.sort();
    let named = |path: &PathBuf| {
        let name = path.file_stem().unwrap_or_default();
        Ok((name.to_string_lossy().into_owned(), read_text(path)?))
    };
    paths.iter().map(named).collect()
}

fn contracts_fit(count: usize) -> std::result::Result<(), ControlError> {
    require(
        count <= MAX_CONTRACTS,
        "IMPORT_LIMIT",
        &format!("An export has at most {MAX_CONTRACTS} contracts"),
    )
}

/// What a [`Finding`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    Manifest,
    Node,
    Relation,
    Contract,
}

impl Subject {
    pub fn as_str(self) -> &'static str {
        match self {
            Subject::Manifest => "manifest",
            Subject::Node => "node",
            Subject::Relation => "relation",
            Subject::Contract => "contract",
        }
    }
}

/// One thing the import did not take as the export gives it, and why.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    pub subject: Subject,
    /// The identifier in the export, or the file and line when it has no valid one.
    pub id: String,
    pub code: &'static str,
    /// Never text of the export.
    pub detail: String,
}

impl Finding {
    fn new(subject: Subject, id: &str, code: &'static str, detail: impl Into<String>) -> Finding {
        Finding {
            subject,
            id: id.to_owned(),
            code,
            detail: detail.into(),
        }
    }

    fn refusal(subject: Subject, id: &str, refusal: ControlError) -> Finding {
        Finding::new(subject, id, refusal.code, refusal.message)
    }

    pub fn to_json(&self) -> Value {
        object([
            ("subject", self.subject.as_str().into()),
            ("id", self.id.as_str().into()),
            ("code", self.code.into()),
            ("detail", self.detail.as_str().into()),
        ])
    }
}

/// What an import did, or would do.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// Nodes, relations and contracts read, refused ones included.
    pub nodes: usize,
    pub relations: usize,
    pub contracts: usize,
    /// Ids of the records written for the first time.
    pub created: Vec<String>,
    /// Ids of the records that got a new version.
    pub updated: Vec<String>,
    /// Records the export repeats as they are.
    pub unchanged: usize,
    /// Relations added to the graph that impact and dependencies follow.
    pub linked: usize,
    /// Not imported.
    pub rejected: Vec<Finding>,
    /// Imported with less than the export claims.
    pub downgraded: Vec<Finding>,
    /// Already in ADK and kept against what the export says now.
    pub kept: Vec<Finding>,
    /// Imported before and not in this export. They stay as they are.
    pub absent: Vec<Finding>,
    /// Ids the source itself reports as unresolved.
    pub blocking_unknowns: Vec<String>,
    /// The `import_batch` and `changeset` written, if any.
    pub batch: Option<String>,
    pub changeset: Option<String>,
    pub knowledge_version: i64,
}

impl Report {
    pub fn to_json(&self) -> Value {
        let list = |findings: &[Finding]| findings.iter().map(Finding::to_json).collect::<Value>();
        object([
            ("counts", self.counts()),
            ("created", self.created.clone().into()),
            ("updated", self.updated.clone().into()),
            ("rejected", list(&self.rejected)),
            ("downgraded", list(&self.downgraded)),
            ("kept", list(&self.kept)),
            ("absent", list(&self.absent)),
            ("blocking_unknowns", self.blocking_unknowns.clone().into()),
            ("batch", self.batch.clone().into()),
            ("changeset", self.changeset.clone().into()),
            ("knowledge_version", self.knowledge_version.into()),
        ])
    }

    fn counts(&self) -> Value {
        object([
            ("nodes", self.nodes.into()),
            ("relations", self.relations.into()),
            ("contracts", self.contracts.into()),
            ("created", self.created.len().into()),
            ("updated", self.updated.len().into()),
            ("unchanged", self.unchanged.into()),
            ("linked", self.linked.into()),
            ("rejected", self.rejected.len().into()),
            ("downgraded", self.downgraded.len().into()),
            ("kept", self.kept.len().into()),
            ("absent", self.absent.len().into()),
        ])
    }
}
