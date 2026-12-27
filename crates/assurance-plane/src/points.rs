//! The points of a request, one by one. When a request says "as described in
//! `docs/x.md`", each numbered point of that document has to be shown before the work is
//! complete: with a test that passes now and did not pass on the files as they were, or by
//! saying that no test shows it, which is then told to the user.
//!
//! The verifiers of a project say that its tests pass. They do not say that there is a test
//! for what was asked, and an agent that forgot a point has no test that fails. v2 has none
//! of this.

use crate::baseline::{Baseline, Original};
use crate::gate::GateResult;
use crate::measure::{files, fingerprint};
use crate::plane::{Env, Plane, of_task, owned, workspace_root};
use crate::record::{list, malformed, record, text, texts, version, with};
use crate::start::is_document;
use crate::verification::{Gate, changed_paths, write_artifact};
use crate::work::is_test;
use crate::{Record, Result, Store};
use adk_assurance::error::require;
use adk_assurance::json::{digest, encode, py_strip, sha256_hex};
use adk_assurance::secrets::redact;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Documents that tell about a project and do not ask for anything.
const ABOUT: [&str; 4] = ["readme", "changelog", "license", "contributing"];
/// One test shows few points, or it does not say which one failed.
const SHARED: usize = 3;
/// How long one test may take, in seconds.
const TEST_SECONDS: f64 = 300.0;

/// `3. text` or `3) text`, and `- [ ] text`: the number, when there is one, and the text.
fn item(line: &str) -> Option<(Option<&str>, &str)> {
    let rest = line.trim_start();
    // Further in is a part of another point.
    if line.len() - rest.len() > 3 {
        return None;
    }
    for mark in ["- [ ] ", "* [ ] "] {
        if let Some(said) = rest.strip_prefix(mark) {
            return Some((None, said.trim()));
        }
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let said = rest[digits..].strip_prefix(['.', ')'])?;
    let said = said.strip_prefix([' ', '\t'])?;
    (digits > 0 && digits < 4).then_some((Some(&rest[..digits]), said.trim()))
}

/// The points of one document, in its order.
fn of_document(content: &str) -> Vec<(Option<String>, String)> {
    let mut found: Vec<(Option<String>, String)> = Vec::new();
    let (mut code, mut open) = (false, false);
    for line in content.lines() {
        if line.trim_start().starts_with("```") {
            code = !code;
            continue;
        }
        if code {
            continue;
        }
        if let Some((number, said)) = item(line) {
            found.push((number.map(str::to_owned), said.to_owned()));
            open = true;
        } else if line.starts_with('#') || (!line.is_empty() && !line.starts_with([' ', '\t'])) {
            // A paragraph of its own, unless it goes on with the line before.
            open = open && !line.starts_with('#');
            if let Some((_, said)) = found.last_mut().filter(|_| open) {
                said.push(' ');
                said.push_str(line.trim());
            }
        } else if line.trim().is_empty() {
            open = false;
        } else if let Some((_, said)) = found.last_mut() {
            said.push(' ');
            said.push_str(line.trim());
        }
    }
    found
}

/// The points of the documents that a request names. Their names are the numbers of the
/// document when each is used once, and `P1`, `P2`, … when it is not so.
pub fn read(root: &Path, named: &[String]) -> Vec<Value> {
    let mut found = Vec::new();
    for path in named.iter().filter(|path| is_document(path)) {
        let name = path.rsplit('/').next().unwrap_or_default().to_lowercase();
        if ABOUT.iter().any(|about| name.starts_with(about)) {
            continue;
        }
        let content = std::fs::read(root.join(path)).unwrap_or_default();
        for (number, said) in of_document(&String::from_utf8_lossy(&content)) {
            found.push((path, number, said));
        }
    }
    let numbers: BTreeSet<&Option<String>> = found.iter().map(|(_, number, _)| number).collect();
    let numbered = numbers.len() == found.len() && !numbers.contains(&None);
    let named = |index: usize, number: &Option<String>| match number {
        Some(number) if numbered => number.clone(),
        _ => format!("P{}", index + 1),
    };
    found
        .iter()
        .enumerate()
        .map(|(index, (path, number, said))| {
            record([
                ("point", named(index, number).into()),
                ("text", said.clone().into()),
                ("source", path.as_str().into()),
            ])
            .into()
        })
        .collect()
}

/// The points recorded for a task when it was derived.
pub fn of(store: &Store, task_id: &str) -> Result<Vec<Record>> {
    let mut found = Vec::new();
    for request in of_task(store, "work_request", task_id)? {
        if request.contains_key("points") {
            for point in list(&request, "points")? {
                found.push(
                    point
                        .as_object()
                        .ok_or_else(|| malformed("points"))?
                        .clone(),
                );
            }
        }
    }
    Ok(found)
}

/// What is recorded of each point: the last word on it.
fn shown(store: &Store, task_id: &str) -> Result<BTreeMap<String, Record>> {
    let mut found = BTreeMap::new();
    for proof in of_task(store, "point_proof", task_id)? {
        found.insert(text(&proof, "point")?.to_owned(), proof);
    }
    Ok(found)
}

/// What has not been said yet of the points of a task, and what was said without a test.
#[derive(Debug, Default)]
pub struct Points {
    /// The points that nothing speaks for.
    pub missing: Vec<Record>,
    /// The ones that no test shows, with the reason that was given.
    pub untested: Vec<Record>,
    /// The ones whose test passed already on the files as they were.
    pub before: Vec<Record>,
}

pub fn standing(store: &Store, task_id: &str) -> Result<Points> {
    let mut found = Points::default();
    let points = of(store, task_id)?;
    if points.is_empty() {
        return Ok(found);
    }
    let shown = shown(store, task_id)?;
    for point in points {
        match shown.get(text(&point, "point")?) {
            None => found.missing.push(point),
            Some(proof) if proof["test"].is_null() => {
                found
                    .untested
                    .push(with(&point, [("reason", proof["reason"].clone())]));
            }
            Some(proof) if proof["before"] == "PASS" => {
                found
                    .before
                    .push(with(&point, [("test", proof["test"].clone())]));
            }
            Some(_) => {}
        }
    }
    Ok(found)
}

/// The refusal of a task with these points missing.
pub fn told(missing: &[Record]) -> Result<String> {
    let names = missing
        .iter()
        .map(|point| text(point, "point"))
        .collect::<Result<Vec<_>>>()?;
    Ok(format!(
        "nothing shows yet these points of the request: {}",
        names.join(", ")
    ))
}

/// The command that runs the tests of a task: its first verifier of that kind.
fn test_command(task: &Record) -> Result<Vec<String>> {
    for wanted in ["unit", "acceptance", "integration", "regression"] {
        for verifier in list(task, "verification")? {
            let verifier = verifier
                .as_object()
                .ok_or_else(|| malformed("verification"))?;
            if text(verifier, "kind")? == wanted {
                return texts(verifier, "command");
            }
        }
    }
    Err(adk_assurance::ControlError::new(
        "NO_TEST_COMMAND",
        "The task has no verifier that runs tests, so no test can show a point",
    )
    .into())
}

/// A copy of the project to run a test in, removed at the end.
struct Copy(PathBuf);

impl Copy {
    fn new(label: &str, id: &str) -> Result<Copy> {
        let mut number = 0;
        loop {
            let folder = std::env::temp_dir().join(format!("adk-points-{id}-{number}-{label}"));
            match std::fs::create_dir(&folder) {
                Ok(()) => return Ok(Copy(folder)),
                // Never a folder that somebody else made.
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn write(&self, path: &str, content: &[u8]) -> Result<()> {
        let path = self.0.join(path);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        Ok(std::fs::write(path, content)?)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The project now and as it was, both with the tests of now. `None` when git does not have
/// what some file was.
fn copies(env: &Env, store: &Store, task: &Record, id: &str) -> Result<Option<(Copy, Copy)>> {
    let workspace = workspace_root(env, store, task)?;
    let baseline = Baseline::of(env, store, task)?;
    let changed: BTreeSet<String> = changed_paths(env, store, task)?.into_iter().collect();
    let (now, before) = (Copy::new("now", id)?, Copy::new("before", id)?);
    for path in files(&workspace, None) {
        let content = std::fs::read(workspace.join(&path))?;
        now.write(&path, &content)?;
        if !changed.contains(&path) || is_test(&path) {
            before.write(&path, &content)?;
        }
    }
    for path in changed.iter().filter(|path| !is_test(path)) {
        match baseline.original(path)? {
            Original::Absent => {}
            Original::Content(content) => before.write(path, &content)?,
            Original::Unknown => return Ok(None),
        }
    }
    Ok(Some((now, before)))
}

/// What one test said of the project: now, and as it was.
struct Verdict {
    now: GateResult,
    /// `FAIL`, `PASS`, or `UNKNOWN` when it could not be asked.
    before: &'static str,
}

fn ask(
    gate: &mut Gate,
    workspace: &Path,
    copies: Option<&(Copy, Copy)>,
    command: &[String],
) -> Verdict {
    let mut run = |folder: &Path| gate(command, folder, TEST_SECONDS);
    let now = run(workspace);
    let mut before = "UNKNOWN";
    if let Some((same, original)) = copies.filter(|_| now.status == "PASS") {
        // A test that does not run in a copy would fail there whatever the files say.
        if run(&same.0).status == "PASS" {
            before = match run(&original.0).status {
                "ERROR" => "UNKNOWN",
                status => status,
            };
        }
    }
    Verdict { now, before }
}

/// `3=TEST` for each point and its test.
pub fn pairs(points: &[String]) -> Result<Vec<(String, String)>> {
    let mut found = Vec::new();
    for pair in points {
        let (point, test) = pair.split_once('=').unwrap_or((pair, ""));
        require(
            !point.trim().is_empty() && !test.trim().is_empty(),
            "INVALID_TEST",
            &format!("Write it as <point>=<test>, and not as {pair}"),
        )?;
        found.push((point.trim().to_owned(), test.trim().to_owned()));
    }
    Ok(found)
}

/// `work prove`: a test for each point, or the reason why no test shows it.
pub fn prove(
    plane: &mut Plane,
    task_id: &str,
    session: &str,
    tests: &[(String, String)],
    without: &[String],
    reason: &str,
) -> Result<Record> {
    require(
        !tests.is_empty() || !without.is_empty(),
        "POINT_REQUIRED",
        "Say which test shows each point, with --point 3=TEST, or which points no test shows, \
         with --untested 3",
    )?;
    let reason = py_strip(reason);
    require(
        without.is_empty() || !reason.is_empty(),
        "REASON_REQUIRED",
        "Say why no test shows these points; the user will read it",
    )?;
    plane.keep(task_id, session)?;
    let (task, lease) = owned(&mut plane.store, task_id, session)?;
    let known = of(&plane.store, task_id)?;
    let ids = known
        .iter()
        .map(|point| text(point, "point"))
        .collect::<Result<BTreeSet<_>>>()?;
    let mut uses: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (point, proof) in shown(&plane.store, task_id)? {
        if let Some(test) = proof["test"].as_str() {
            uses.entry(test.to_owned()).or_default().insert(point);
        }
    }
    for (point, test) in tests {
        require(
            !test.starts_with('-'),
            "INVALID_TEST",
            "Name one test, as the test command of the project takes it",
        )?;
        for points in uses.values_mut() {
            points.remove(point);
        }
        uses.entry(test.clone()).or_default().insert(point.clone());
    }
    for point in tests.iter().map(|(point, _)| point).chain(without) {
        require(
            ids.contains(point.as_str()),
            "UNKNOWN_POINT",
            &format!("The request has no point {point}"),
        )?;
    }
    if let Some((test, points)) = uses.iter().find(|(_, points)| points.len() > SHARED) {
        let points: Vec<&str> = points.iter().map(String::as_str).collect();
        let message = format!(
            "{test} is named for {} points ({}). One test can show {SHARED} at most: name the \
             test that fails when each one is not done",
            points.len(),
            points.join(", ")
        );
        require(false, "TEST_TOO_WIDE", &message)?;
    }

    let actor = text(&lease, "agent_id")?.to_owned();
    let mut results = Vec::new();
    if !tests.is_empty() {
        let command = test_command(&task)?;
        let workspace = workspace_root(&plane.env, &plane.store, &task)?;
        let run = plane.store.uid("RUN")?;
        let copies = copies(&plane.env, &plane.store, &task, &run)?;
        let mut asked: BTreeMap<&str, Verdict> = BTreeMap::new();
        for (point, test) in tests {
            if !asked.contains_key(test.as_str()) {
                let mut line = command.clone();
                line.push(test.clone());
                let verdict = ask(plane.gate.as_mut(), &workspace, copies.as_ref(), &line);
                asked.insert(test, verdict);
            }
            let verdict = &asked[test.as_str()];
            results.push(keep(plane, &task, &actor, point, test, &command, verdict)?);
        }
    }
    for point in without {
        let proof = record([
            ("task_id", task_id.into()),
            ("point", point.as_str().into()),
            ("test", Value::Null),
            ("reason", reason.into()),
        ]);
        put(&mut plane.store, &proof, &actor)?;
        let said = [
            ("point", point.as_str().into()),
            ("status", "UNTESTED".into()),
        ];
        results.push(record(said));
    }
    let standing = standing(&plane.store, task_id)?;
    let failed = results.iter().any(|result| result["status"] == "FAIL");
    Ok(record([
        ("status", if failed { "FAIL" } else { "PASS" }.into()),
        ("points", results.into()),
        ("missing", standing.missing.into()),
    ]))
}

/// Records what a test said of a point. One that does not pass now shows nothing, so the
/// point stays as it was.
fn keep(
    plane: &mut Plane,
    task: &Record,
    actor: &str,
    point: &str,
    test: &str,
    command: &[String],
    verdict: &Verdict,
) -> Result<Record> {
    let mut answer = record([
        ("point", point.into()),
        ("test", test.into()),
        ("status", verdict.now.status.into()),
        ("before", verdict.before.into()),
    ]);
    if verdict.now.status != "PASS" {
        answer.insert("status".into(), "FAIL".into());
        let said = [&verdict.now.stdout, &verdict.now.stderr, &verdict.now.error];
        let said = redact(&said.map(String::as_str).join("\n"));
        let skipped = said.chars().count().saturating_sub(1500);
        let end: String = said.chars().skip(skipped).collect();
        answer.insert("output".into(), end.trim().into());
        return Ok(answer);
    }
    let id = plane.store.uid("EVD")?;
    let output = record([
        ("command", command.to_vec().into()),
        ("test", test.into()),
        ("result", verdict.now.status.into()),
        ("exit_code", verdict.now.exit_code.into()),
        ("before", verdict.before.into()),
        ("recorded_at", plane.store.now().into()),
        ("stdout", redact(&verdict.now.stdout).into()),
        ("stderr", redact(&verdict.now.stderr).into()),
    ]);
    let output = encode(&output.into());
    write_artifact(&plane.env, &id, &output)?;
    let proof = record([
        ("task_id", task["id"].clone()),
        ("point", point.into()),
        ("test", test.into()),
        ("before", verdict.before.into()),
        ("files", state(&plane.env, &plane.store, task)?.into()),
        ("artifact_hash", sha256_hex(output.as_bytes()).into()),
        (
            "artifact_ref",
            format!(".agentic/control/evidence/{id}.json").into(),
        ),
    ]);
    put(&mut plane.store, &proof, actor)?;
    let note = match verdict.before {
        "FAIL" => "it fails on the files as they were, so it shows the change",
        "PASS" => "it passed before the change too, so it only shows that this still holds",
        _ => "what it said before the change could not be found out",
    };
    answer.insert("note".into(), note.into());
    Ok(answer)
}

/// The last word on a point takes the place of the one before.
fn put(store: &mut Store, proof: &Record, actor: &str) -> Result<()> {
    store.transaction(|store| {
        let task = text(proof, "task_id")?;
        let known = shown(store, task)?;
        let previous = known.get(text(proof, "point")?);
        let mut proof = proof.clone();
        if let Some(previous) = previous {
            proof.insert("id".into(), previous["id"].clone());
        }
        let known = previous.map(version).transpose()?;
        store.put("point_proof", &proof, known, actor)?;
        Ok(())
    })
}

/// The identity of all the files of a project.
fn state(env: &Env, store: &Store, task: &Record) -> Result<String> {
    let workspace = workspace_root(env, store, task)?;
    Ok(digest(&fingerprint(&workspace, None)?.into()))
}

/// Runs again the tests of the points when some file changed since they passed, and answers
/// the ones that do not pass any more.
pub fn refresh(plane: &mut Plane, task_id: &str, session: &str) -> Result<Vec<Record>> {
    let (task, lease) = owned(&mut plane.store, task_id, session)?;
    let actor = text(&lease, "agent_id")?.to_owned();
    let mut broken = Vec::new();
    let proofs = shown(&plane.store, task_id)?;
    if proofs.values().all(|proof| proof["test"].is_null()) {
        return Ok(broken);
    }
    let files = state(&plane.env, &plane.store, &task)?;
    let workspace = workspace_root(&plane.env, &plane.store, &task)?;
    let command = test_command(&task)?;
    let mut passed: BTreeMap<String, bool> = BTreeMap::new();
    for (point, proof) in proofs {
        let Some(test) = proof["test"]
            .as_str()
            .filter(|_| proof["files"] != files.as_str())
        else {
            continue;
        };
        if !passed.contains_key(test) {
            let mut line = command.clone();
            line.push(test.to_owned());
            let result = (plane.gate)(&line, &workspace, TEST_SECONDS);
            passed.insert(test.to_owned(), result.status == "PASS");
        }
        if passed[test] {
            let current = with(&proof, [("files", files.as_str().into())]);
            put(&mut plane.store, &current, &actor)?;
        } else {
            let said = [("point", point.into()), ("test", test.into())];
            broken.push(record(said));
        }
    }
    Ok(broken)
}

/// Refuses completion while a point has nothing to speak for it.
pub(crate) fn settled(env: &Env, store: &Store, task: &Record) -> Result<Points> {
    let id = text(task, "id")?;
    let standing = standing(store, id)?;
    require(
        standing.missing.is_empty(),
        "POINTS_UNPROVEN",
        &told(&standing.missing)?,
    )?;
    let proofs = shown(store, id)?;
    if proofs.values().any(|proof| !proof["test"].is_null()) {
        let files = state(env, store, task)?;
        let old: Vec<&str> = proofs
            .iter()
            .filter(|(_, proof)| !proof["test"].is_null() && proof["files"] != files.as_str())
            .map(|(point, _)| point.as_str())
            .collect();
        require(
            old.is_empty(),
            "POINTS_STALE",
            &format!(
                "The project changed since the tests of these points passed: {}",
                old.join(", ")
            ),
        )?;
    }
    Ok(standing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_points_of_a_document_are_its_numbered_items() {
        let content = "# Rules\n\nSome words, with 3. inside.\n\n1. First\n   goes on\nand on.\n\n   Another paragraph.\n   - a part\n2) Second\n\nA paragraph.\n\n```\n3. code\n```\n## More\n3. Third\n1234. A year\n4.no\n    5. deep\n- [ ] Box\n";
        let found = of_document(content);
        let expected = [
            (
                Some("1"),
                "First goes on and on. Another paragraph. - a part",
            ),
            (Some("2"), "Second"),
            (Some("3"), "Third 1234. A year 4.no 5. deep"),
            (None, "Box"),
        ];
        let found: Vec<(Option<&str>, &str)> = found
            .iter()
            .map(|(number, said)| (number.as_deref(), said.as_str()))
            .collect();
        assert_eq!(found, expected);
    }

    #[test]
    fn an_item_starts_near_the_margin_and_has_a_short_number() {
        assert_eq!(item("   3. deep"), Some((Some("3"), "deep")));
        assert_eq!(item("    3. deep"), None);
        assert_eq!(item("999. last"), Some((Some("999"), "last")));
        assert_eq!(item("1000. year"), None);
        assert_eq!(item(". none"), None);
        assert_eq!(item("* [ ] box"), Some((None, "box")));
    }

    #[test]
    fn the_tests_are_run_as_the_first_verifier_that_runs_tests_does() {
        let task = |kinds: &[&str]| {
            let verifiers = kinds
                .iter()
                .map(|kind| serde_json::json!({"kind": kind, "command": ["run", kind]}));
            record([("verification", verifiers.collect::<Vec<Value>>().into())])
        };
        let both = task(&["coverage", "integration", "unit"]);
        assert_eq!(test_command(&both).unwrap(), ["run", "unit"]);
        let one = task(&["coverage", "integration"]);
        assert_eq!(test_command(&one).unwrap(), ["run", "integration"]);
        assert!(test_command(&task(&["coverage"])).is_err());
    }

    #[test]
    fn each_copy_has_a_folder_of_its_own() {
        let id = format!("own-{}", std::process::id());
        let (one, two) = (
            Copy::new("now", &id).unwrap(),
            Copy::new("now", &id).unwrap(),
        );
        assert_ne!(one.0, two.0);
        let folders = [one.0.clone(), two.0.clone()];
        assert!(folders.iter().all(|folder| folder.is_dir()));
        drop((one, two));
        assert!(!folders.iter().any(|folder| folder.exists()));
    }

    #[test]
    fn points_have_the_numbers_of_the_document_when_each_is_used_once() {
        let root = std::env::temp_dir().join(format!("adk-points-read-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for (name, content) in [
            ("a.md", "1. one\n2. two\n"),
            ("b.md", "2. other\n"),
            ("README.md", "1. install\n"),
            ("code.py", "1. no\n"),
        ] {
            std::fs::write(root.join(name), content).unwrap();
        }
        let names = |named: &[&str]| -> Vec<String> {
            let named: Vec<String> = named.iter().map(|name| (*name).to_owned()).collect();
            let found = read(&root, &named);
            let points = found.iter().map(|one| one["point"].as_str().unwrap());
            points.map(str::to_owned).collect()
        };
        assert_eq!(
            names(&["a.md", "README.md", "code.py", "missing.md"]),
            ["1", "2"]
        );
        assert_eq!(names(&["a.md", "b.md"]), ["P1", "P2", "P3"]);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
