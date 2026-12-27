//! The other half of the kit, as the control plane sees it.

use adk_assurance::ControlError;
use adk_assurance_plane::host::{Host, Risk};
use adk_assurance_plane::{Record, Result, StoreError};
use adk_gates::risk::{FACTORS, WEIGHTS, assess_risk};
use adk_project::{Error, adapters, doctor, preflight, validation};
use serde_json::Value;
use std::path::Path;

/// The signals as added lines of a diff, each as a word that the risk rules read as itself.
/// `public_api` and `infra` have no such word, and only names of files raise them.
fn spoken(said: &[String]) -> String {
    let word = |signal: &str| match signal {
        "destructive" => "purge".to_owned(),
        signal => signal.to_owned(),
    };
    said.iter()
        .map(|signal| format!("+{}\n", word(signal)))
        .collect()
}

/// Project setup and gates, called directly.
pub struct Kit;

/// The error with the kind that `Host` gives it: a refusal, or a failure of the machine.
fn refused(error: Error) -> StoreError {
    match error {
        Error::Control(error) => error.into(),
        Error::Agentic(message) => ControlError::new("OPERATION_FAILED", message).into(),
        other => std::io::Error::other(other.to_string()).into(),
    }
}

fn object(value: Value) -> Result<Record> {
    match value {
        Value::Object(record) => Ok(record),
        _ => Err(ControlError::new("OPERATION_FAILED", "a report is not an object").into()),
    }
}

impl Host for Kit {
    fn quality_config(&self, path: &Path) -> Result<Record> {
        let config = validation::load_quality_config(path).map_err(refused)?;
        object(config.to_value())
    }

    fn assess_risk(&self, files: &[String], said: &[String]) -> Result<Risk> {
        let risk = assess_risk(&spoken(said), files, &WEIGHTS);
        let present = FACTORS.iter().zip(risk.factors);
        Ok(Risk {
            level: risk.level.as_str().into(),
            signals: present
                .filter(|(_, present)| *present)
                .map(|(name, _)| (*name).to_owned())
                .collect(),
        })
    }

    fn is_installed(&self, path: &str) -> bool {
        adapters::is_installed(path)
    }

    fn preflight(&self, root: &Path, repair: bool, deep: bool) -> Result<Record> {
        object(preflight::run(root, repair, deep).map_err(refused)?)
    }

    fn requires(&self, flight: &Record) -> Result<()> {
        let flight = Value::Object(flight.clone());
        Ok(preflight::requires(&flight, true, false)?)
    }

    fn render_preflight(&self, flight: &Record) -> Result<String> {
        let shown = preflight::render(&Value::Object(flight.clone()));
        // Whoever prints it ends the line.
        Ok(shown.strip_suffix('\n').unwrap_or(&shown).to_owned())
    }

    fn installation(&self, root: &Path) -> Result<(bool, Value)> {
        let report = doctor::doctor(root, &doctor::Options::default()).map_err(refused)?;
        Ok((report["status"] == "PASS", report))
    }
}
