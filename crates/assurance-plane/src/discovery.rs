//! `discovery.scan` and `plane._index`: a bounded, read-only look at the repository, and the
//! code graph that follows it. Nothing found is ever executed.

use crate::assurance::service::area;
use crate::measure::{fingerprint, git};
use crate::plane::Env;
use crate::record::{field, list, record, text, version, with};
use crate::symbols::python_symbols;
use crate::{Record, Result, Store};
use adk_assurance::error::require;
use adk_assurance::json::{digest, object};
use adk_assurance::paths::suffix;
use adk_assurance::secrets::redact;
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

/// Larger files are counted and hashed, not read.
const MAX_BYTES: usize = 262_144;
const EXCERPT: usize = 4_000;
const AREAS: [&str; 7] = [
    "source",
    "tests",
    "docs",
    "ci",
    "config",
    "persistence",
    "agent_instructions",
];

/// The profiles of the kit (`config/profiles`), with the names each one is detected by.
static PROFILES: LazyLock<Vec<(String, Vec<String>)>> = LazyLock::new(|| {
    [
        include_str!("../../../config/profiles/dotnet.json"),
        include_str!("../../../config/profiles/generic.json"),
        include_str!("../../../config/profiles/python.json"),
        include_str!("../../../config/profiles/typescript.json"),
    ]
    .iter()
    .map(|text| {
        let profile: Value = serde_json::from_str(text).expect("a profile is JSON");
        let detectors = profile["detectors"].as_array().expect("detectors");
        let pattern = |d: &Value| d["pattern"].as_str().expect("a pattern").to_owned();
        let id = profile["id"].as_str().expect("an id").to_owned();
        (id, detectors.iter().map(pattern).collect())
    })
    .collect()
});

/// `profiles.IGNORED_DIRECTORIES`.
const IGNORED: [&str; 14] = [
    ".git",
    ".idea",
    ".tox",
    ".venv",
    ".vscode",
    "__pycache__",
    "artifacts",
    "bin",
    "build",
    "dist",
    "node_modules",
    "obj",
    "target",
    "venv",
];

/// A name against a pattern with at most one `*`, as the profiles use them.
fn matches(pattern: &str, name: &str) -> bool {
    let (pattern, name) = if cfg!(windows) {
        (pattern.to_lowercase(), name.to_lowercase())
    } else {
        (pattern.to_owned(), name.to_owned())
    };
    match pattern.split_once('*') {
        None => name == pattern,
        Some((head, tail)) => {
            name.len() >= head.len() + tail.len() && name.starts_with(head) && name.ends_with(tail)
        }
    }
}

/// `profiles.detect_projects`: the shallowest folder of each ecosystem, up to four deep.
fn stacks(root: &Path) -> Vec<Value> {
    // Folder parts, profile and evidence.
    let mut found: Vec<(Vec<String>, &str, Vec<String>)> = Vec::new();
    let mut pending = vec![Vec::<String>::new()];
    while let Some(folder) = pending.pop() {
        let path = folder
            .iter()
            .fold(root.to_path_buf(), |p, part| p.join(part));
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        let mut names = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_file() {
                names.push(name);
            } else if folder.len() < 4
                && entry.file_type().is_ok_and(|kind| kind.is_dir())
                && !IGNORED.contains(&name.as_str())
            {
                let mut below = folder.clone();
                below.push(name);
                pending.push(below);
            }
        }
        names.sort();
        for (id, patterns) in PROFILES.iter() {
            let hit = |name: &&String| patterns.iter().any(|pattern| matches(pattern, name));
            let evidence: Vec<String> = names.iter().filter(hit).cloned().collect();
            if !evidence.is_empty() {
                found.push((folder.clone(), id, evidence));
            }
        }
    }
    found.sort_by(|a, b| (a.0.len(), a.1).cmp(&(b.0.len(), b.1)));
    let mut selected: Vec<(Vec<String>, &str, Vec<String>)> = Vec::new();
    for one in found {
        let covered =
            |s: &(Vec<String>, &str, Vec<String>)| s.1 == one.1 && one.0.starts_with(&s.0);
        if !selected.iter().any(covered) {
            selected.push(one);
        }
    }
    let shown = |parts: &[String]| parts.join(std::path::MAIN_SEPARATOR_STR);
    selected.sort_by_key(|(folder, id, _)| (shown(folder), id.to_owned()));
    let stack = |(folder, id, evidence): (Vec<String>, &str, Vec<String>)| {
        let folder = if folder.is_empty() {
            ".".to_owned()
        } else {
            shown(&folder)
        };
        object([
            ("profile", id.into()),
            ("root", folder.into()),
            ("evidence", evidence.into()),
        ])
    };
    selected.into_iter().map(stack).collect()
}

/// `Path.read_text`: UTF-8 with every line ending turned into `\n`.
fn decode(bytes: Vec<u8>) -> Option<String> {
    let text = String::from_utf8(bytes).ok()?;
    Some(if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    })
}

/// What one file holds: why it was not inspected, an excerpt and its symbols.
fn inspect(name: &str, path: &Path) -> Result<(&'static str, String, Vec<Value>)> {
    let skipped = |reason| Ok((reason, String::new(), Vec::new()));
    if std::fs::metadata(path)?.len() > MAX_BYTES as u64 {
        return skipped("size limit");
    }
    let Some(text) = decode(std::fs::read(path)?).filter(|text| !text.contains('\0')) else {
        return skipped("binary");
    };
    let mut symbols = Vec::new();
    if suffix(name.rsplit('/').next().unwrap_or(name)) == ".py" {
        match python_symbols(&text) {
            Some(found) => symbols = found,
            None => return skipped("invalid Python syntax"),
        }
    }
    let excerpt: String = text.chars().take(EXCERPT).collect();
    Ok(("", redact(&excerpt), symbols))
}

/// Paths in the order Python sorts them: folder by folder, without case on Windows.
fn path_order(name: &str) -> Vec<String> {
    let part = |part: &str| {
        if cfg!(windows) {
            part.to_lowercase()
        } else {
            part.to_owned()
        }
    };
    name.split('/').map(part).collect()
}

fn observe(root: &Path) -> Result<Record> {
    require(
        root.is_dir() && root.parent().is_some(),
        "INVALID_ROOT",
        "Choose a repository directory",
    )?;
    let hashes = fingerprint(root, None)?;
    let mut names: Vec<&String> = hashes.keys().collect();
    names.sort_by_cached_key(|name| path_order(name));
    let mut totals = [[0u64; 2]; AREAS.len()];
    let mut files = Vec::new();
    for name in names {
        let category = area(name);
        let (reason, excerpt, symbols) = inspect(name, &root.join(name))?;
        let at = AREAS.iter().position(|area| *area == category);
        totals[at.unwrap_or_default()][usize::from(!reason.is_empty())] += 1;
        files.push(object([
            ("path", name.as_str().into()),
            ("content_hash", hashes[name].clone()),
            ("area", category.into()),
            ("inspected", reason.is_empty().into()),
            ("reason", reason.into()),
            ("excerpt", excerpt.into()),
            ("symbols", symbols.into()),
        ]));
    }
    let mut coverage = Record::new();
    for (area, [inspected, unknown]) in AREAS.iter().zip(totals) {
        let status = match (inspected, unknown) {
            (0, 0) => "NOT_APPLICABLE",
            (_, 0) => "EXHAUSTIVE",
            _ => "PARTIAL",
        };
        let meaning = "bounded static inspection, not verified runtime understanding";
        let data = object([
            ("total", (inspected + unknown).into()),
            ("inspected", inspected.into()),
            ("unknown", unknown.into()),
            ("status", status.into()),
            ("meaning", meaning.into()),
        ]);
        coverage.insert((*area).into(), data);
    }
    let runtime = object([
        ("status", "NOT_STARTED".into()),
        ("total", Value::Null),
        ("inspected", 0.into()),
        ("unknown", Value::Null),
    ]);
    coverage.insert("runtime".into(), runtime);
    let dirty = !git(root, &["status", "--porcelain"])?.is_empty();
    Ok(record([
        ("root", root.to_string_lossy().into_owned().into()),
        ("commit", git(root, &["rev-parse", "HEAD"])?.into()),
        ("dirty", dirty.into()),
        ("fingerprint", digest(&hashes.into()).into()),
        ("files", files.into()),
        ("coverage", coverage.into()),
        ("stacks", stacks(root).into()),
    ]))
}

/// `discovery.scan`. Code can nest as deep as its file is long, so the parser gets twice the
/// stack that the worst file within the size limit takes in a release build.
pub fn scan(root: &Path) -> Result<Record> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(1 << 30)
            .spawn_scoped(scope, || observe(root))?
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

fn is(entity: &Record, key: &str, value: &str) -> bool {
    entity.get(key).and_then(Value::as_str) == Some(value)
}

fn retired(entity: &Record, reason: &str) -> Record {
    with(
        entity,
        [
            ("lifecycle", "HISTORICAL".into()),
            ("stale", true.into()),
            ("lifecycle_reason", reason.into()),
        ],
    )
}

/// `_index`: brings the code graph to what `report` observed. Entities keep their identity
/// through edits and unambiguous renames, and what disappears stays as history.
pub(crate) fn index(store: &mut Store, report: &Record) -> Result<Record> {
    // Both keep the order in which v2's dictionaries would hold them.
    let (mut old, mut declared) = (Record::new(), Record::new());
    for entity in store.list("entity")? {
        if is(&entity, "type", "file") {
            old.insert(text(&entity, "source_ref")?.into(), entity.into());
        } else if is(&entity, "type", "symbol") {
            let file = text(&entity, "file_id")?.to_owned();
            let list = declared
                .entry(file)
                .or_insert_with(|| Vec::<Value>::new().into());
            list.as_array_mut().expect("a list").push(entity.into());
        }
    }
    let symbols_of = |id: &str| -> Vec<Record> {
        let symbols = declared.get(id).and_then(Value::as_array);
        let symbols = symbols.into_iter().flatten();
        symbols.filter_map(|s| s.as_object().cloned()).collect()
    };
    let files = list(report, "files")?;
    let present: HashSet<&str> = files.iter().filter_map(|f| f["path"].as_str()).collect();
    let entity = |value: &Value| value.as_object().cloned().unwrap_or_default();
    let mut removed: Vec<(String, Record)> = old
        .iter()
        .map(|(name, value)| (name.clone(), entity(value)))
        .filter(|(name, e)| !present.contains(name.as_str()) && is(e, "lifecycle", "ACTIVE"))
        .collect();
    let mut changed: Vec<Value> = Vec::new();
    store.transaction(|store| {
        store.bump()?;
        for item in files {
            let item = entity(item);
            let (path, hash) = (field(&item, "path")?, field(&item, "content_hash")?);
            let mut previous = old.get(text(&item, "path")?).map(entity);
            if previous.is_none() {
                let same = |e: &Record| e.get("content_hash") == Some(hash);
                let mut renamed = removed.iter().enumerate().filter(|(_, (_, e))| same(e));
                if let (Some((at, _)), None) = (renamed.next(), renamed.next()) {
                    previous = Some(removed.remove(at).1);
                }
            }
            if previous.as_ref().is_some_and(|previous| {
                previous.get("content_hash") == Some(hash)
                    && previous.get("source_ref") == Some(path)
            }) {
                continue;
            }
            changed.push(path.clone());
            let lifecycle = match &previous {
                Some(previous) => field(previous, "lifecycle")?.clone(),
                None => "ACTIVE".into(),
            };
            let mut payload = record([
                ("graph", "code".into()),
                ("type", "file".into()),
                ("name", path.clone()),
                ("source_ref", path.clone()),
                ("authority", "code".into()),
                ("confidence", 1.into()),
                ("observation", "OBSERVED".into()),
                ("lifecycle", lifecycle),
                ("stale", false.into()),
            ]);
            payload.extend(item.clone());
            let mut expected = None;
            if let Some(previous) = &previous {
                payload.insert("id".into(), previous["id"].clone());
                expected = Some(version(previous)?);
            }
            let indexed = store.put("entity", &payload, expected, "local")?;
            let known = symbols_of(text(&indexed, "id")?);
            index_symbols(store, &indexed, known)?;
        }
        for (name, previous) in &removed {
            changed.push(name.as_str().into());
            let history = retired(previous, "source removed; preserved for history");
            store.put("entity", &history, Some(version(previous)?), "local")?;
            let emptied = with(previous, [("symbols", Vec::<Value>::new().into())]);
            index_symbols(store, &emptied, symbols_of(text(previous, "id")?))?;
        }
        let project = project(store)?;
        let now = store.now();
        let updated = with(
            &project,
            [
                ("coverage", report["coverage"].clone()),
                ("last_fingerprint", report["fingerprint"].clone()),
                ("last_commit", report["commit"].clone()),
                ("last_reconcile", now.into()),
            ],
        );
        store.put("project", &updated, Some(version(&project)?), "local")?;
        let event = record([
            ("changed_paths", changed.clone().into()),
            ("fingerprint", report["fingerprint"].clone()),
        ]);
        store.event("local", "discovery.index", &event)
    })?;
    Ok(record([
        ("changed_paths", changed.into()),
        ("knowledge_version", store.knowledge_version()?.into()),
        ("coverage", report["coverage"].clone()),
    ]))
}

/// What tells one declaration from another in a file: name, type and occurrence.
type Key = (String, String, u64);

fn index_symbols(store: &mut Store, source: &Record, previous: Vec<Record>) -> Result<()> {
    let mut old: Vec<(Key, Record)> = Vec::new();
    for symbol in previous {
        let occurrence = field(&symbol, "occurrence")?.as_u64().unwrap_or_default();
        let (name, kind) = (text(&symbol, "name")?, text(&symbol, "symbol_type")?);
        old.push(((name.into(), kind.into(), occurrence), symbol));
    }
    let mut present: HashSet<Key> = HashSet::new();
    for symbol in list(source, "symbols")? {
        let (name, kind) = (&symbol["name"], &symbol["type"]);
        if kind == "Import" {
            continue;
        }
        let owned = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let mut key: Key = (owned(name), owned(kind), 0);
        while !present.insert(key.clone()) {
            key.2 += 1;
        }
        let prior = old.iter().find(|(known, _)| *known == key).map(|(_, s)| s);
        let mut node = record([
            ("graph", "code".into()),
            ("type", "symbol".into()),
            ("name", name.clone()),
            ("symbol_type", kind.clone()),
            ("occurrence", key.2.into()),
            ("file_id", source["id"].clone()),
            ("line", symbol["line"].clone()),
            ("source_ref", source["source_ref"].clone()),
            ("content_hash", source["content_hash"].clone()),
            ("authority", "code".into()),
            ("observation", "OBSERVED".into()),
            ("confidence", 1.into()),
            (
                "lifecycle",
                field(prior.unwrap_or(source), "lifecycle")?.clone(),
            ),
            ("stale", false.into()),
        ]);
        let mut expected = None;
        if let Some(prior) = prior {
            node.insert("id".into(), prior["id"].clone());
            expected = Some(version(prior)?);
        }
        let node = store.put("entity", &node, expected, "local")?;
        let edge = store.uid("EDGE")?;
        store.connection().execute(
            "INSERT OR IGNORE INTO edges VALUES (?,?,?,?)",
            [&edge, text(source, "id")?, text(&node, "id")?, "contains"],
        )?;
    }
    for (key, prior) in &old {
        if !present.contains(key) && is(prior, "lifecycle", "ACTIVE") {
            let history = retired(prior, "symbol absent from observed source");
            store.put("entity", &history, Some(version(prior)?), "local")?;
        }
    }
    Ok(())
}

fn project(store: &Store) -> Result<Record> {
    let first = store.list("project")?.into_iter().next();
    first.ok_or_else(|| crate::record::malformed("project"))
}

/// `Plane.reconcile`: a new look at the repository, and proof checked against it.
pub fn reconcile(env: &Env, store: &mut Store) -> Result<Record> {
    let report = scan(&env.root)?;
    let mut answer = if project(store)?.get("last_fingerprint") == report.get("fingerprint") {
        record([
            ("changed_paths", Vec::<Value>::new().into()),
            ("knowledge_version", store.knowledge_version()?.into()),
        ])
    } else {
        index(store, &report)?
    };
    answer.extend(crate::verification::invalidate(env, store)?);
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_folder_below_the_root_is_scanned() {
        match scan(Path::new("no/such/folder")) {
            Err(adk_assurance_store::StoreError::Control(refusal)) => {
                assert_eq!(refusal.code, "INVALID_ROOT");
            }
            other => panic!("{other:?}"),
        }
    }
}
