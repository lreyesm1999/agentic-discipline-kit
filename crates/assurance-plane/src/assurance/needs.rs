//! What a refused completion needs, in words: what is not proven, why it was asked, what
//! would prove it, and what only the owner can decide. The identifiers alone tell an agent
//! nothing, and it ends up telling the user nothing either.

use super::model::origin;
use super::resolver::Debt;
use crate::plane::Env;
use crate::record::{field, record, text, texts};
use crate::start::KINDS;
use adk_assurance::evidence::Resolution;
use adk_assurance_store::{Record, Result, Store};

/// What would settle a claim, and what the owner can do about it.
fn answers(obligation: &Record, resolution: &Resolution) -> Result<(String, Option<String>)> {
    let id = &resolution.obligation_id;
    let waive = format!(
        "agentic assurance waive {id} --reason \"<why>\" --authorization \"<who decided it>\""
    );
    Ok(match resolution.status {
        "STALE" | "UNRESOLVED" => (
            "the files changed since it was checked: run `agentic work verify` again".into(),
            None,
        ),
        "FAILED" => (
            "a check that speaks for it failed: correct the work and run `agentic work verify` \
             again"
                .into(),
            None,
        ),
        "CONFLICTED" => (
            "one check passed and another one failed for it: find out which one is right".into(),
            None,
        ),
        "HUMAN_REQUIRED" => (
            "a person has to look at it".into(),
            Some(format!(
                "agentic assurance resolve {id} --decision \"<what was decided>\""
            )),
        ),
        _ => {
            let acceptable = texts(obligation, "acceptable_proof_capabilities")?;
            let mut names: Vec<&str> = KINDS
                .iter()
                .filter(|(_, kind)| acceptable.iter().any(|one| one == kind))
                .map(|(name, _)| *name)
                .collect();
            names.dedup();
            let gate = if names.is_empty() {
                "a verifier that supplies ".to_owned() + &acceptable.join(" or ")
            } else {
                format!(
                    "a required gate in agentic.config.json with {} in its name",
                    names.join(" or ")
                )
            };
            (
                format!(
                    "no check of this project speaks for it. For this task the owner decides; \
                     for the next ones, {gate} would prove it"
                ),
                Some(waive),
            )
        }
    })
}

/// Everything that keeps this task from being complete.
pub fn of(env: &Env, store: &Store, task: &Record) -> Result<Vec<Record>> {
    let debt = Debt::of(env, store, task)?;
    let mut found = Vec::new();
    for (obligation, resolution) in debt.outstanding() {
        let (needed, owner) = answers(obligation, resolution)?;
        found.push(record([
            ("claim", field(obligation, "claim")?.clone()),
            ("status", resolution.status.into()),
            (
                "asked_because",
                field(origin(obligation)?, "generated_reason")?.clone(),
            ),
            ("files", field(obligation, "affected_paths")?.clone()),
            ("needed", needed.into()),
            ("owner_can", owner.into()),
            ("obligation_id", resolution.obligation_id.clone().into()),
        ]));
    }
    Ok(found)
}

/// The same in one paragraph, for the person who reads the refusal.
pub fn told(needs: &[Record]) -> Result<String> {
    let mut said = Vec::new();
    for need in needs {
        said.push(format!(
            "\"{}\" ({}): {}",
            text(need, "claim")?,
            text(need, "asked_because")?,
            text(need, "needed")?
        ));
    }
    let owner = needs.iter().any(|need| !need["owner_can"].is_null());
    let asked = if owner {
        ". Ask the owner what to do with the ones that have `owner_can`, in these words and not \
         with the identifiers. If the request itself asks for what a claim denies, say so. Do \
         not decide it yourself"
    } else {
        ""
    };
    Ok(format!(
        "the work is not complete because this is not proven: {}{asked}",
        said.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn answer(status: &'static str, acceptable: &[&str]) -> (String, Option<String>) {
        let resolution = Resolution {
            obligation_id: "PO-1".into(),
            status,
            reason: String::new(),
            current: Vec::new(),
            stale: Vec::new(),
            superseded: Vec::new(),
            missing_verifiers: Vec::new(),
            binding_digest: None,
        };
        let obligation = record([("acceptable_proof_capabilities", json!(acceptable))]);
        answers(&obligation, &resolution).expect("an answer")
    }

    #[test]
    fn each_state_says_what_it_needs_and_what_is_for_the_owner() {
        for (status, said) in [
            ("STALE", "the files changed since it was checked"),
            ("UNRESOLVED", "the files changed since it was checked"),
            ("FAILED", "a check that speaks for it failed"),
            ("CONFLICTED", "one check passed and another one failed"),
        ] {
            let (needed, owner) = answer(status, &["regression"]);
            assert!(needed.starts_with(said), "{status}: {needed}");
            assert_eq!(owner, None, "{status}");
        }
        let (needed, owner) = answer("HUMAN_REQUIRED", &["human"]);
        assert_eq!(needed, "a person has to look at it");
        assert!(
            owner
                .unwrap()
                .starts_with("agentic assurance resolve PO-1 ")
        );
    }

    #[test]
    fn a_claim_without_a_check_names_the_gates_that_would_prove_it() {
        let (needed, owner) = answer("UNKNOWN", &["regression", "integration"]);
        let gate = "a required gate in agentic.config.json with integration or regression in \
                    its name would prove it";
        assert!(needed.ends_with(gate), "{needed}");
        assert!(owner.unwrap().starts_with("agentic assurance waive PO-1 "));
        let (needed, _) = answer("UNKNOWN", &["load", "soak"]);
        assert!(needed.ends_with("a verifier that supplies load or soak would prove it"));
    }

    #[test]
    fn only_what_the_owner_can_settle_is_asked_of_the_owner() {
        let need = |owner: Option<&str>| {
            record([
                ("claim", "It holds.".into()),
                ("asked_because", "of a file".into()),
                ("needed", "a check".into()),
                ("owner_can", owner.into()),
            ])
        };
        let mine = "the work is not complete because this is not proven: \"It holds.\" (of a \
                    file): a check";
        assert_eq!(told(&[need(None)]).unwrap(), mine);
        let both = told(&[need(None), need(Some("waive"))]).unwrap();
        assert!(both.contains(". Ask the owner"), "{both}");
    }
}
