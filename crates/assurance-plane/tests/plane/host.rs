//! The `Host` of the tests: every question goes to v2 (`scripts/assurance_host_oracle.py`).

use crate::common::{World, oracle_path, oracle_root};
use adk_assurance::ControlError;
use adk_assurance_plane::host::{Host, Risk};
use adk_assurance_plane::{Record, Result};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

/// v2 waiting for the next question.
struct Oracle {
    child: Child,
    questions: ChildStdin,
    answers: BufReader<ChildStdout>,
}

impl Oracle {
    fn start() -> Oracle {
        let python = std::env::var("ADK_ORACLE_PYTHON").unwrap_or_else(|_| "python3".into());
        let script = format!("{}/scripts/assurance_host_oracle.py", oracle_root());
        let mut child = Command::new(&python)
            .arg(script)
            .env("PYTHONPATH", oracle_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("cannot start the v2 host `{python}`: {error}"));
        Oracle {
            questions: child.stdin.take().expect("stdin"),
            answers: BufReader::new(child.stdout.take().expect("stdout")),
            child,
        }
    }
}

impl Drop for Oracle {
    fn drop(&mut self) {
        // It waits for a question that will not come.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct OracleHost {
    world: Arc<World>,
    oracle: Mutex<Option<Oracle>>,
}

impl OracleHost {
    pub fn new(world: Arc<World>) -> Arc<OracleHost> {
        let oracle = Mutex::new(None);
        Arc::new(OracleHost { world, oracle })
    }

    fn ask(&self, question: &Value) -> Result<Value> {
        let mut oracle = self.oracle.lock().expect("one question at a time");
        let oracle = oracle.get_or_insert_with(Oracle::start);
        writeln!(oracle.questions, "{question}").expect("v2 reads");
        let mut line = String::new();
        oracle.answers.read_line(&mut line).expect("v2 answers");
        let mut answer: Value = serde_json::from_str(&line)
            .unwrap_or_else(|_| panic!("v2 stopped at {question}: {line}"));
        if let Some(message) = answer["message"].as_str() {
            let code = match answer["error"].as_str() {
                None => "HOST",
                Some("NOT_READY") => "NOT_READY",
                Some("DEGRADED_MODE") => "DEGRADED_MODE",
                Some(other) => panic!("a new code: {other}"),
            };
            return Err(ControlError::new(code, message).into());
        }
        Ok(answer["ok"].take())
    }
}

fn object(value: &Value) -> Record {
    value.as_object().expect("an object").clone()
}

impl Host for OracleHost {
    fn quality_config(&self, path: &Path) -> Result<Record> {
        let answer = self.ask(&json!({"op": "quality_config", "path": path}))?;
        Ok(object(&answer))
    }

    fn assess_risk(&self, files: &[String], _: &[String]) -> Result<Risk> {
        let answer = self.ask(&json!({"op": "assess_risk", "files": files}))?;
        let signals = answer["signals"].as_array().expect("signals").iter();
        Ok(Risk {
            level: answer["level"].as_str().expect("a level").to_owned(),
            signals: signals
                .map(|one| one.as_str().expect("a name").to_owned())
                .collect(),
        })
    }

    fn is_installed(&self, path: &str) -> bool {
        let answer = self.ask(&json!({"op": "is_installed", "path": path}));
        answer.expect("an answer") == true
    }

    fn preflight(&self, root: &Path, repair: bool, deep: bool) -> Result<Record> {
        if let Some(mut flight) = self.world.flight() {
            flight.insert("asked".into(), json!({"repair": repair, "deep": deep}));
            return Ok(flight);
        }
        let mut question = self.world.advanced(0.0);
        question["op"] = "preflight".into();
        question["root"] = json!(root);
        question["repair"] = repair.into();
        question["deep"] = deep.into();
        let answer = self.ask(&question)?;
        self.world.counted(answer["ids"].as_u64().expect("ids"));
        Ok(object(&answer["flight"]))
    }

    fn requires(&self, flight: &Record) -> Result<()> {
        self.ask(&json!({"op": "requires", "flight": flight}))?;
        Ok(())
    }

    fn render_preflight(&self, flight: &Record) -> Result<String> {
        let answer = self.ask(&json!({"op": "render_preflight", "flight": flight}))?;
        Ok(answer.as_str().expect("text").to_owned())
    }

    fn installation(&self, root: &Path) -> Result<(bool, Value)> {
        let mut answer = self.ask(&json!({"op": "installation", "root": root}))?;
        Ok((answer[0] == true, answer[1].take()))
    }
}
