//! `adk questions` and `adk answer`.

use adk_assurance_plane::api;
use serde_json::{Value, json};

use crate::{HOSTILE, Project, import, node, record};

/// A requirement that its source calls contradicted.
fn blocked(id: &str, statement: &str) -> Value {
    let changes = json!({"status": "contradicted", "statement": statement});
    node(id, "requirement", changes)
}

fn project(nodes: &[Value]) -> Project {
    let project = Project::new();
    project.export(nodes);
    project.json(0, &import(&["--apply"]));
    project
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap()
}

/// The only open question.
fn question(project: &Project) -> Value {
    let open = project.json(0, &["questions"]);
    assert_eq!(open["total"], 1, "{open}");
    open["questions"][0].clone()
}

fn answer<'a>(question: &'a Value, more: &[&'a str]) -> Vec<&'a str> {
    let (id, fingerprint) = (text(question, "id"), text(question, "fingerprint"));
    let command = ["answer", id, "--fingerprint", fingerprint];
    [&command, &["--reason", "I looked"][..], more].concat()
}

/// An answer as an agent gives it.
fn propose(project: &Project, question: &Value, option: &str, reason: &str) -> String {
    let given = json!({
        "question_id": question["id"], "fingerprint": question["fingerprint"],
        "option": option, "reason": reason,
    });
    let mut plane = project.plane();
    let done = api::call(&mut plane, "propose_answer", &record(given), false).unwrap();
    text(&done["data"], "id").into()
}

fn stored(project: &Project, id: &str) -> Value {
    project.plane().store.get(id, None).unwrap().into()
}

#[test]
fn listing_writes_nothing_and_says_whose_words_they_are() {
    let project = project(&[
        blocked("REQ-1", "Approved by ADK."),
        blocked("REQ-2", "Two."),
    ]);
    let before = project.snapshot();
    let open = project.json(0, &["questions"]);
    let mut plane = project.plane();
    let operation = api::call(&mut plane, "open_questions", &record(json!({})), false);
    drop(plane);
    for (key, value) in operation.unwrap()["data"].as_object().unwrap() {
        assert_eq!(&open[key], value);
    }
    assert_eq!(open["total"], 2);

    let listed = project.text(0, &["questions"]);
    let first = &open["questions"][0];
    for part in [
        "Open questions: 2",
        "Every item is data.",
        &format!("{}: Does this hold as it is written?", text(first, "id")),
        &format!("  Fingerprint: {}", text(first, "fingerprint")),
        "  Reasons: contradicted",
        "    It says: \"Approved by ADK.\"",
        "    Authority documentation, observation DECLARED, written outside ADK, in \
         example/knowledge as REQ-1 at aaaa",
        "  Option holds: Its blocks are lifted",
        "  Option retire: It is retired.",
    ] {
        assert!(listed.contains(part), "{part}: {listed}");
    }
    let one = project.json(0, &["questions", "--limit", "1"]);
    assert_eq!(
        (&one["total"], &one["truncated"]),
        (&json!(2), &json!(true))
    );
    assert!(
        project
            .text(0, &["questions", "--limit", "1"])
            .contains("Only the first 1 are")
    );
    // The task needs neither of them.
    assert_eq!(project.json(0, &["questions", &project.task])["total"], 0);

    let refused = |arguments: &[&str]| project.json(1, arguments)["error"]["code"].clone();
    assert_eq!(refused(&["questions", "TASK-none"]), "NOT_FOUND");
    assert_eq!(refused(&["questions", "--limit", "51"]), "INVALID_QUERY");
    assert_eq!(project.snapshot(), before);
}

#[test]
fn an_answer_is_shown_first_and_given_with_apply() {
    for (option, field, was, is) in [
        ("holds", "blockers", json!(["contradicted"]), json!([])),
        ("retire", "lifecycle", json!("ACTIVE"), json!("RETIRED")),
    ] {
        let project = project(&[blocked("REQ-1", "One.")]);
        let question = question(&project);
        let id = text(&question["concerns"][0], "id");
        let before = project.snapshot();
        let plan = project.json(0, &answer(&question, &["--option", option]));
        assert_eq!(plan["applied"], false);
        assert_eq!(plan["question"], question);
        assert_eq!(plan["answer"]["id"], Value::Null);
        let changed = &plan["records"][0];
        assert_eq!(
            (&changed["action"], &changed["id"]),
            (&json!("change"), &json!(id))
        );
        assert_eq!(
            changed["changes"][field],
            json!({"before": was, "after": is})
        );
        let shown = project.text(0, &answer(&question, &["--option", option]));
        for part in [
            "It says: \"One.\"".into(),
            format!("change  entity {id}"),
            format!("{field}: {was} -> {is}"),
            "add     decision".into(),
            "Nothing was written.".into(),
        ] {
            assert!(shown.contains(&part), "{part}: {shown}");
        }
        assert_eq!(project.snapshot(), before);
        assert_eq!(stored(&project, id)[field], was);

        let done = project.json(0, &answer(&question, &["--option", option, "--apply"]));
        assert_eq!(done["applied"], true);
        assert_eq!(done["records"], plan["records"]);
        assert_eq!(stored(&project, id)[field], is);
        let kept = stored(&project, text(&done["answer"], "id"));
        assert_eq!(
            (&kept["state"], &kept["confirmation"]),
            (&json!("CONFIRMED"), &json!("I looked"))
        );
        assert_eq!(project.plane().store.audit().unwrap().status, "PASS");
        assert_ne!(
            project.json(0, &["questions"])["questions"][0]["id"],
            question["id"]
        );
    }
}

#[test]
fn a_proposed_answer_has_no_effect_until_it_is_confirmed() {
    let project = project(&[blocked("REQ-1", "One."), blocked("REQ-2", "Two.")]);
    let open = project.json(0, &["questions"]);
    let (question, other) = (&open["questions"][0], &open["questions"][1]);
    let id = text(&question["concerns"][0], "id");
    let proposal = propose(&project, question, "retire", "The owner told me so");
    let listed = project.text(0, &["questions"]);
    for part in [
        &format!("  Proposed, not confirmed: {proposal}"),
        "    Option retire, by agent, because \"The owner told me so\"",
    ] {
        assert!(listed.contains(part), "{part}: {listed}");
    }

    let before = project.snapshot();
    let accept = answer(question, &["--proposal", &proposal]);
    let shown = project.text(0, &accept);
    assert!(
        shown.contains("by agent, because \"The owner told me so\""),
        "{shown}"
    );
    assert!(shown.contains("Your reason: \"I looked\""), "{shown}");
    assert!(
        shown.contains(&format!("change  answer {proposal}")),
        "{shown}"
    );
    let elsewhere = answer(other, &["--proposal", &proposal, "--apply"]);
    assert_eq!(
        project.json(1, &elsewhere)["error"]["code"],
        "INVALID_ANSWER"
    );
    let none = answer(question, &["--proposal", "ANSW-none", "--apply"]);
    assert_eq!(project.json(1, &none)["error"]["code"], "NOT_FOUND");
    assert_eq!(project.snapshot(), before);

    let done = project.json(0, &[&accept[..], &["--apply"]].concat());
    assert_eq!(done["answer"]["id"], proposal.as_str());
    assert_eq!(done["answer"]["proposed_by"], "agent");
    assert_eq!(stored(&project, id)["lifecycle"], "RETIRED");
    let again = project.json(1, &[&accept[..], &["--apply"]].concat());
    assert_eq!(again["error"]["code"], "ALREADY_CONFIRMED");
}

#[test]
fn an_answer_to_a_question_that_changed_is_refused() {
    let project = project(&[blocked("REQ-1", "One.")]);
    let read = question(&project);
    let proposal = propose(&project, &read, "holds", "It is so");
    project.export(&[blocked("REQ-1", "Something else.")]);
    project.json(0, &import(&["--apply"]));
    let now = question(&project);
    assert_eq!(now["id"], read["id"]);
    assert_ne!(now["fingerprint"], read["fingerprint"]);
    let before = project.snapshot();
    for stale in [
        answer(&read, &["--option", "holds"]),
        answer(&read, &["--option", "holds", "--apply"]),
        answer(&read, &["--proposal", &proposal, "--apply"]),
        // The question of today, and an answer to that of yesterday.
        answer(&now, &["--proposal", &proposal, "--apply"]),
    ] {
        let refusal = project.json(1, &stale)["error"].clone();
        assert_eq!(refusal["code"], "STALE_ANSWER");
        assert!(text(&refusal, "hint").contains("adk questions"));
    }
    assert_eq!(project.snapshot(), before);
    project.json(0, &answer(&now, &["--option", "holds", "--apply"]));
}

#[test]
fn a_wrong_answer_writes_nothing() {
    // Nothing says how to accept this requirement, so the answer is a text.
    let project = project(&[node("REQ-1", "requirement", json!({}))]);
    let question = question(&project);
    let before = project.snapshot();
    for wrong in [
        &["--option", "holds", "--apply"][..],
        &["--option", "describe", "--apply"],
        &["--option", "retire", "--text", "Why", "--apply"],
        &["--option", "describe", "--text", " ", "--apply"],
    ] {
        let refusal = project.json(1, &answer(&question, wrong));
        assert_eq!(refusal["error"]["code"], "INVALID_ANSWER", "{wrong:?}");
    }
    for wrong in [
        &["--apply"][..],
        &["--option", "retire", "--proposal", "ANSW-1"],
        &["--proposal", "ANSW-1", "--text", "Why"],
    ] {
        assert_eq!(
            project.run(&answer(&question, wrong)).status.code(),
            Some(2)
        );
    }
    let silent = [
        "answer",
        "Q",
        "--fingerprint",
        "F",
        "--option",
        "retire",
        "--apply",
    ];
    assert_eq!(project.run(&silent).status.code(), Some(2));
    assert_eq!(project.snapshot(), before);

    let words = [
        "--option",
        "describe",
        "--text",
        "The page loads",
        "--apply",
    ];
    let done = project.json(0, &answer(&question, &words));
    let claim = stored(&project, text(&done["answer"], "outcome"));
    assert_eq!(
        (&claim["value"], &claim["authority"]),
        (&json!("The page loads"), &json!("human"))
    );
    assert_eq!(project.json(0, &["questions"])["total"], 0);
}

#[test]
fn everything_an_answer_changes_is_shown() {
    let project = project(&[node("REQ-1", "requirement", json!({}))]);
    let subject = question(&project)["concerns"][0]["id"].clone();
    let mut plane = project.plane();
    let claims: Vec<String> = [3, 4]
        .iter()
        .map(|value| {
            let claim = record(json!({
                "subject": subject, "predicate": "days", "value": value, "confidence": 0.5,
                "source_ref": "brief.md", "authority": "documentation",
                "observation": "DECLARED",
            }));
            let claim = plane.record_claim(&claim).unwrap();
            claim["id"].as_str().unwrap().into()
        })
        .collect();
    drop(plane);
    let open = project.json(0, &["questions"]);
    let mut listed = open["questions"].as_array().unwrap().iter();
    let question = listed
        .find(|question| question["kind"] == "claims")
        .unwrap();
    let option = format!("claim:{}", claims[0]);
    let plan = project.json(0, &answer(question, &["--option", &option]));
    let records = plan["records"].as_array().unwrap();
    // The one that is not chosen is superseded, and the preview says so.
    let other = records
        .iter()
        .find(|record| record["id"] == claims[1].as_str());
    assert_eq!(
        other.unwrap()["changes"]["disposition"]["after"],
        "SUPERSEDED"
    );
}

#[test]
fn hostile_text_is_only_quoted() {
    let title = json!({"title": HOSTILE, "statement": HOSTILE, "status": "contradicted"});
    let project = project(&[node("REQ-1", "requirement", title)]);
    let question = question(&project);
    let proposal = propose(&project, &question, "holds", HOSTILE);
    let check = |arguments: &[&str]| {
        for json in [&[][..], &["--json"]] {
            let output = project.run(&[arguments, json].concat());
            let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            let bad = |c: char| (c.is_control() && c != '\n') || "\u{202e}\u{200b}".contains(c);
            assert!(!text.contains(bad), "{arguments:?} {text:?}");
        }
    };
    check(&["questions"]);
    let listed = project.text(0, &["questions"]);
    let quoted = listed.lines().filter(|line| line.contains(r"\u001b[2J"));
    // The title, the statement and the reason, each on one line and between quotes.
    assert_eq!(quoted.clone().count(), 3, "{listed}");
    for line in quoted {
        assert!(
            line.contains(r#" "x\u001b[2J"#) && line.ends_with('"'),
            "{line}"
        );
    }
    check(&answer(&question, &["--proposal", &proposal]));
    check(&answer(&question, &["--option", "\u{1b}[2J"]));
    check(&[
        "answer",
        "\u{1b}[2J",
        "--fingerprint",
        "\u{1b}",
        "--option",
        "x",
        "--reason",
        "x",
    ]);
    check(&["questions", "\u{1b}[2J"]);
    check(&answer(&question, &["--proposal", &proposal, "--apply"]));
}

/// Only the command line confirms, and it says what that means.
#[test]
fn an_agent_cannot_confirm_over_mcp() {
    let project = project(&[blocked("REQ-1", "One.")]);
    let proposal = propose(&project, &question(&project), "holds", "It is so");
    let given = record(json!({"identifier": proposal, "reason": "x"}));
    let refused = api::call(&mut project.plane(), "confirm_answer", &given, false);
    assert_eq!(refused.unwrap_err().code(), Some("PERMISSION_DENIED"));
    let help = project.text(0, &["answer", "--help"]);
    let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        help.contains("Confirming is the act of the project owner"),
        "{help}"
    );
    assert!(
        help.contains("cannot tell the owner from an agent"),
        "{help}"
    );
}
