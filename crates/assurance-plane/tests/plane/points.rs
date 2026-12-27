//! The points of a request, each shown by a test. v2 has none of this. A test here is
//! `FILE::TEXT`, and passes where that file says that text.

use crate::common::{Scratch, World, open, open_in};
use crate::engine::PASSES;
use crate::faults::ready;
use crate::host::OracleHost;
use adk_assurance_plane::api::call;
use adk_assurance_plane::assurance::content;
use adk_assurance_plane::baseline::Baseline;
use adk_assurance_plane::commands::{self, Command as Words, Shell};
use adk_assurance_plane::gate::GateResult;
use adk_assurance_plane::{Plane, Record, Result, StoreError};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

struct Work {
    _scratch: Scratch,
    plane: Plane,
    world: Arc<World>,
    task: String,
    session: String,
}

fn git(root: &Path, arguments: &[&str]) {
    let done = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("git runs");
    assert!(done.status.success(), "git {arguments:?}: {done:?}");
}

/// `alone::` passes only in the project itself, and `slow::` never answers.
fn judge(root: &Path, command: &[String], folder: &Path) -> &'static str {
    let Some((file, wanted)) = command.last().and_then(|last| last.split_once("::")) else {
        return "PASS";
    };
    let said = match file {
        "alone" => folder == root,
        "slow" => return "ERROR",
        "first" if folder == root || folder.to_string_lossy().ends_with("-now") => true,
        "first" => return "ERROR",
        _ => std::fs::read_to_string(folder.join(file)).is_ok_and(|text| text.contains(wanted)),
    };
    if said { "PASS" } else { "FAIL" }
}

impl Work {
    /// A claimed task whose request has the points 1 to `count`, in a project of git.
    fn claimed(label: &str, count: usize, committed: bool) -> Work {
        let scratch = Scratch::new(label);
        let (root, task) = ready(&scratch, json!(PASSES));
        if committed {
            git(&root, &["init", "-q"]);
            git(&root, &["add", "-A"]);
            git(&root, &["commit", "-qm", "start", "--allow-empty"]);
        } else {
            std::fs::remove_dir_all(root.join(".git")).expect("no history");
        }
        let (mut plane, world) = open(&root, &json!({"now": 1_700_000_100.5, "ids": 1_000}));
        let agent = plane.join("Ada", &["code".into()]).expect("an agent");
        let session = agent["session"].as_str().expect("a session").to_owned();
        plane.claim(&task, &session, 300).expect("a claim");
        let points: Vec<Value> = (1..=count)
            .map(|n| json!({"point": n.to_string(), "text": format!("rule {n}"), "source": "d.md"}))
            .collect();
        let request = json!({"task_id": task, "points": points});
        plane
            .store
            .transaction(|store| {
                store.put("work_request", request.as_object().unwrap(), None, "local")
            })
            .expect("a request");
        let here = root.clone();
        plane.gate = Box::new(move |command, folder, _| {
            let status = judge(&here, command, folder);
            GateResult {
                exit_code: i64::from(status != "PASS"),
                status,
                duration_seconds: 0.1,
                stdout: format!("said {status}"),
                stderr: String::new(),
                error: String::new(),
            }
        });
        Work {
            _scratch: scratch,
            plane,
            world,
            task,
            session,
        }
    }

    fn work(&mut self, name: &str, extra: Value) -> Result<Record> {
        let mut arguments = json!({"task_id": self.task, "session": self.session});
        for (key, value) in extra.as_object().expect("arguments") {
            arguments[key] = value.clone();
        }
        let arguments = arguments.as_object().expect("arguments");
        let answer = call(&mut self.plane, name, arguments, false)?;
        Ok(answer["data"].as_object().expect("data").clone())
    }

    fn prove(&mut self, points: &[&str]) -> Record {
        self.work("work_prove", json!({"points": points}))
            .expect("an answer")
    }

    fn refused(&mut self, arguments: Value) -> &'static str {
        match self.work("work_prove", arguments) {
            Err(StoreError::Control(refusal)) => refusal.code,
            other => panic!("{other:?}"),
        }
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.plane.env.root.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("written");
    }
}

fn names(points: &Value) -> Vec<&str> {
    let points = points.as_array().expect("points").iter();
    points.map(|one| one["point"].as_str().unwrap()).collect()
}

#[test]
fn a_task_is_complete_when_each_point_is_shown() {
    let mut work = Work::claimed("shown", 3, true);
    let refused = work.work("work_finish", json!({})).expect("an answer");
    assert_eq!(refused["code"], "POINTS_UNPROVEN", "{refused:?}");
    assert_eq!(names(&refused["points"]), ["1", "2", "3"]);
    let reason = "nothing shows yet these points of the request: 1, 2, 3";
    assert_eq!(refused["reason"], reason);
    assert!(refused["next"].as_str().unwrap().contains("work prove"));

    work.write("app.py", "value = 1\nnew = 2\n");
    let answer = work.prove(&["1=app.py::new = 2", "2=app.py::value"]);
    assert_eq!(answer["status"], "PASS", "{answer:?}");
    let before: Vec<&Value> = answer["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| &one["before"])
        .collect();
    assert_eq!(before, ["FAIL", "PASS"]);
    let note = |index: usize| answer["points"][index]["note"].as_str().unwrap();
    assert!(note(0).contains("it shows the change"), "{}", note(0));
    assert!(note(1).contains("only shows that this still holds"));
    assert_eq!(names(&answer["missing"]), ["3"]);
    let refused = work.work("work_finish", json!({})).expect("an answer");
    assert_eq!(names(&refused["points"]), ["3"]);

    let without = json!({"untested": ["3"], "reason": "it is about words"});
    let answer = work.work("work_prove", without).expect("an answer");
    assert_eq!(answer["missing"], json!([]));
    let done = work.work("work_finish", json!({})).expect("an answer");
    assert_eq!(done["status"], "PASS", "{done:?}");
    let completed = &done["completion"];
    assert_eq!(names(&completed["untested_points"]), ["3"]);
    assert_eq!(
        completed["untested_points"][0]["reason"],
        "it is about words"
    );
    assert_eq!(names(&completed["points_true_before"]), ["2"]);
    let reason = done["reason"].as_str().unwrap();
    assert!(reason.contains("no test shows these points of the request: 3"));
    assert!(
        reason.contains("passed before the change too: 2"),
        "{reason}"
    );
}

#[test]
fn a_test_that_does_not_pass_shows_nothing() {
    let mut work = Work::claimed("failed", 1, true);
    let answer = work.prove(&["1=app.py::missing"]);
    assert_eq!(answer["status"], "FAIL");
    assert_eq!(answer["points"][0]["status"], "FAIL");
    assert_eq!(answer["points"][0]["output"], "said FAIL");
    assert_eq!(names(&answer["missing"]), ["1"]);
    let answer = work.prove(&["1=slow::x"]);
    assert_eq!(
        answer["points"][0]["status"], "FAIL",
        "no verdict is no pass"
    );
}

/// The first content is unknown without git, and so is what a test says where it cannot run.
#[test]
fn what_cannot_be_asked_of_the_first_files_is_unknown() {
    let before = |work: &mut Work, test: &str| {
        work.write("app.py", "value = 1\nnew = 2\n");
        work.prove(&[test])["points"][0]["before"].clone()
    };
    let mut work = Work::claimed("no-git", 1, false);
    assert_eq!(before(&mut work, "1=app.py::new"), "UNKNOWN");
    let mut work = Work::claimed("alone", 1, true);
    assert_eq!(before(&mut work, "1=alone::x"), "UNKNOWN");
    assert_eq!(before(&mut work, "1=first::x"), "UNKNOWN");
    assert_eq!(before(&mut work, "1=app.py::new"), "FAIL");
}

/// The work may be in a commit by now, new files are absent before, and new tests are not.
#[test]
fn the_first_files_come_from_the_history() {
    let mut work = Work::claimed("history", 3, true);
    work.write("app.py", "value = 1\nnew = 2\n");
    work.write("more.py", "more = 1\n");
    work.write("tests/test_more.py", "checks more\n");
    let root = work.plane.env.root.clone();
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-qm", "the work"]);
    let answer = work.prove(&[
        "1=app.py::new",
        "2=more.py::more",
        "3=tests/test_more.py::checks",
    ]);
    let points = answer["points"].as_array().unwrap();
    let before: Vec<&Value> = points.iter().map(|one| &one["before"]).collect();
    assert_eq!(before, ["FAIL", "FAIL", "PASS"]);
}

#[test]
fn a_change_after_the_test_runs_it_again() {
    let mut work = Work::claimed("again", 1, true);
    work.write("app.py", "value = 1\nnew = 2\n");
    work.prove(&["1=app.py::new = 2"]);
    work.write("app.py", "value = 1\nnew = 3\n");
    let refused = work.work("work_finish", json!({})).expect("an answer");
    assert_eq!(refused["code"], "POINTS_FAILED", "{refused:?}");
    assert_eq!(names(&refused["points"]), ["1"]);
    let session = work.session.clone();
    match work.plane.complete(&work.task.clone(), &session) {
        Err(StoreError::Control(refusal)) => assert_eq!(refusal.code, "POINTS_STALE"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_change_that_keeps_the_test_passing_is_fine() {
    let mut work = Work::claimed("kept", 1, true);
    work.write("app.py", "value = 1\nnew = 2\n");
    work.prove(&["1=app.py::new = 2"]);
    work.write("app.py", "value = 1\nnew = 2\nother = 3\n");
    let done = work.work("work_finish", json!({})).expect("an answer");
    assert_eq!(done["status"], "PASS", "{done:?}");
    assert!(done["completion"]["points_true_before"].is_null());
}

#[test]
fn what_does_not_say_which_test_shows_which_point_is_refused() {
    let mut work = Work::claimed("refused", 5, true);
    for (arguments, code) in [
        (json!({}), "POINT_REQUIRED"),
        (json!({"untested": ["1"]}), "REASON_REQUIRED"),
        (json!({"untested": ["9"], "reason": "x"}), "UNKNOWN_POINT"),
        (json!({"points": ["9=app.py::value"]}), "UNKNOWN_POINT"),
        (json!({"points": ["1"]}), "INVALID_TEST"),
        (json!({"points": ["1= "]}), "INVALID_TEST"),
        (json!({"points": ["1=-x"]}), "INVALID_TEST"),
    ] {
        assert_eq!(work.refused(arguments.clone()), code, "{arguments}");
    }
    let three = ["1=app.py::value", "2=app.py::value", "3=app.py::value"];
    assert_eq!(work.prove(&three)["status"], "PASS");
    let fourth = json!({"points": ["4=app.py::value"]});
    assert_eq!(work.refused(fourth), "TEST_TOO_WIDE");
    // A point that has another test now leaves its place.
    let moved = work.prove(&["1=app.py::1", "4=app.py::value"]);
    assert_eq!(names(&moved["missing"]), ["5"]);
}

/// What a change says is counted in the lines it adds to the code, in all its files.
#[test]
fn a_change_raises_a_signal_when_it_says_it_enough() {
    let mut work = Work::claimed("said", 1, true);
    let paths = [
        "app.py",
        "more.py",
        "tests/test_app.py",
        "docs/a.md",
        "gone.py",
        "calm.py",
    ];
    let said = |work: &mut Work| {
        let task = work.plane.store.get(&work.task, None).expect("the task");
        let baseline = Baseline::of(&work.plane.env, &work.plane.store, &task).expect("it");
        let paths = paths.map(str::to_owned);
        let root = work.plane.env.root.clone();
        content::signals(&baseline, &root, &paths).expect("signals")
    };
    let first = std::fs::read_to_string(work.plane.env.root.join("app.py")).unwrap();
    work.write("tests/test_app.py", &"grant\n".repeat(20));
    work.write("docs/a.md", &"grant\n".repeat(20));
    work.write("calm.py", "quiet = 1\n");
    work.write("app.py", &format!("{first}{}", "grant\n".repeat(5)));
    work.write("more.py", &"deny\n".repeat(4));
    assert!(said(&mut work).is_empty(), "nine times is a mention");
    work.write("more.py", &"deny\n".repeat(5));
    let found = said(&mut work);
    assert_eq!(found.keys().collect::<Vec<_>>(), [&"auth"]);
    assert_eq!(found["auth"], ["app.py", "more.py"]);
}

#[test]
fn the_command_records_the_test_of_a_point() {
    let work = Work::claimed("command", 1, true);
    let root = work.plane.env.root.clone();
    std::fs::write(
        root.join(".agentic/control/session"),
        json!({"session": work.session}).to_string(),
    )
    .expect("a session");
    let job = commands::Work {
        action: "prove".into(),
        task: Some(work.task.clone()),
        session_file: Some(root.join(".agentic/control/session")),
        points: vec!["1=app.py::value".into()],
        ..commands::Work::default()
    };
    let mut shell = Shell::new(root, OracleHost::new(work.world.clone()));
    let world = work.world.clone();
    shell.open = Box::new(move |root| open_in(root, &world));
    let answer = shell.run(&Words::Work(job)).expect("an answer");
    assert_eq!(answer["data"]["points"][0]["before"], "PASS", "{answer:?}");
}
