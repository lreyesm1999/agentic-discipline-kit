//! Work that takes longer than its lease. v2 lost it, so nothing here is compared with it.

use crate::common::{Scratch, World, open};
use crate::engine::PASSES;
use crate::faults::ready;
use adk_assurance_plane::api::call;
use adk_assurance_plane::{Plane, Record, Result, StoreError};
use serde_json::{Value, json};
use std::sync::Arc;

struct Work {
    _scratch: Scratch,
    plane: Plane,
    world: Arc<World>,
    task: String,
    session: String,
}

fn ask(plane: &mut Plane, name: &str, arguments: Value) -> Result<Record> {
    let arguments = arguments.as_object().expect("arguments");
    let mut answer = call(plane, name, arguments, true)?;
    Ok(answer["data"]
        .as_object_mut()
        .map(std::mem::take)
        .expect("data"))
}

fn code(answer: Result<Record>) -> String {
    match answer {
        Ok(_) => "OK".into(),
        Err(StoreError::Control(refusal)) => refusal.code.into(),
        Err(error) => panic!("{error}"),
    }
}

impl Work {
    /// A task claimed for five minutes.
    fn claimed(label: &str) -> Work {
        let scratch = Scratch::new(label);
        let (root, task) = ready(&scratch, json!(PASSES));
        let (mut plane, world) = open(&root, &json!({"now": 1_700_000_100.5, "ids": 1_000}));
        let session = joined(&mut plane, "Ada");
        plane.claim(&task, &session, 300).expect("a claim");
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
        ask(&mut self.plane, name, arguments)
    }

    /// State and seconds left of every lease of the task.
    fn leases(&mut self) -> Vec<(String, f64)> {
        let leases = self.plane.store.list("lease").expect("leases");
        let now = self.plane.store.now();
        leases
            .iter()
            .map(|lease| {
                let left = lease["expires_at"].as_f64().expect("a time") - now;
                (lease["state"].as_str().expect("a state").to_owned(), left)
            })
            .collect()
    }
}

fn joined(plane: &mut Plane, name: &str) -> String {
    let agent = plane.join(name, &["code".into()]).expect("an agent");
    agent["session"].as_str().expect("a session").to_owned()
}

fn lease(state: &str, left: f64) -> (String, f64) {
    (state.to_owned(), left)
}

#[test]
fn work_goes_on_after_its_lease_ran_out() {
    for (name, extra) in [
        ("work_checkpoint", json!({"reason": "slice_complete"})),
        (
            "work_widen",
            json!({"paths": ["docs/guide.md"], "reason": "it says so"}),
        ),
        ("work_verify", json!({})),
        ("work_finish", json!({})),
    ] {
        let mut work = Work::claimed("lapsed");
        work.world.pass(1_000.0);
        let answer = work.work(name, extra).expect(name);
        assert_eq!(answer["status"], "PASS", "{name}");
        let states: Vec<String> = work.leases().into_iter().map(|(state, _)| state).collect();
        let last = if name == "work_finish" {
            "RELEASED"
        } else {
            "ACTIVE"
        };
        assert_eq!(states, ["EXPIRED", last], "{name}");
        let done = work.work("work_finish", json!({}));
        let expected = if name == "work_finish" {
            "LEASE_LOST"
        } else {
            "OK"
        };
        assert_eq!(code(done), expected, "{name}");
    }
}

#[test]
fn a_lease_is_extended_when_less_than_half_is_left() {
    let mut work = Work::claimed("extended");
    let checkpoint = || json!({"reason": "slice_complete"});
    work.world.pass(150.0);
    work.work("work_checkpoint", checkpoint()).expect("held");
    assert_eq!(work.leases(), [lease("ACTIVE", 150.0)]);
    work.world.pass(1.0);
    work.work("work_checkpoint", checkpoint()).expect("held");
    assert_eq!(work.leases(), [lease("ACTIVE", 300.0)]);
}

/// The changes made before the lease ran out are still measured from the first claim.
#[test]
fn what_was_changed_before_still_has_to_be_in_the_scope() {
    let mut work = Work::claimed("measured");
    std::fs::write(work.plane.env.root.join("brief.md"), "another").expect("written");
    work.world.pass(1_000.0);
    assert_eq!(code(work.work("work_verify", json!({}))), "SCOPE_EXCEEDED");
}

#[test]
fn a_task_that_somebody_else_took_is_not_taken_back() {
    let mut work = Work::claimed("taken");
    work.world.pass(1_000.0);
    let other = joined(&mut work.plane, "Bea");
    work.plane.claim(&work.task, &other, 300).expect("offered");
    assert_eq!(code(work.work("work_verify", json!({}))), "LEASE_LOST");
    work.world.pass(1_000.0);
    // Nor when the other one stops: the last claim was not this one.
    assert_eq!(code(work.work("work_verify", json!({}))), "LEASE_LOST");
    let mine = std::mem::replace(&mut work.session, other);
    work.work("work_verify", json!({}))
        .expect("it was the last");
    work.session = mine;
    assert_eq!(code(work.work("work_finish", json!({}))), "LEASE_LOST");
}

#[test]
fn a_task_that_was_cancelled_since_is_not_taken_back() {
    let mut work = Work::claimed("cancelled");
    work.world.pass(1_000.0);
    work.plane.status().expect("a status");
    let task = work.task.clone();
    let cancelled = work.plane.transition(&task, "CANCELLED", "not wanted");
    assert_eq!(cancelled.expect("cancelled")["state"], "CANCELLED");
    assert_eq!(code(work.work("work_verify", json!({}))), "LEASE_LOST");
}

#[test]
fn a_released_task_stays_released() {
    let mut work = Work::claimed("released");
    let (task, session) = (work.task.clone(), work.session.clone());
    work.plane.release(&task, &session, None).expect("released");
    assert_eq!(code(work.work("work_verify", json!({}))), "LEASE_LOST");
}

#[test]
fn a_request_made_again_claims_what_ran_out_and_nothing_else() {
    let mut work = Work::claimed("again");
    let request = json!({"request": "Fix app.py"});
    // The task of the fixture covers the file, so the request leads to it.
    let held = ask(&mut work.plane, "work_start", request.clone()).expect("an answer");
    assert_eq!(held["task"]["id"], work.task.as_str());
    assert_eq!(held["session"], Value::Null);
    assert_eq!(
        held["reason"],
        "the task is claimed already: go on with the session of that claim"
    );
    work.world.pass(1_000.0);
    let again = ask(&mut work.plane, "work_start", request).expect("an answer");
    assert_eq!(again["lease"]["state"], "ACTIVE");
    assert_eq!(
        again["reason"],
        "the task is claimed and the work may proceed"
    );
    work.session = again["session"].as_str().expect("a session").to_owned();
    work.work("work_finish", json!({})).expect("finished");
}
