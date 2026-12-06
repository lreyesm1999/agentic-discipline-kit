//! Differential test: the Rust core against the v2 Python runtime on generated inputs.
//!
//! Requests are generated from a seeded generator, answered once by
//! `scripts/assurance_oracle.py` (which calls v2) and once by the port, and compared.
//!
//! The oracle needs a Python 3.11+ that can import the repository's `src/` and its
//! `jsonschema` dependency. Configure it with:
//!   ADK_ORACLE_PYTHON  interpreter (default `python3`; `python.exe` from WSL works)
//!   ADK_ORACLE_SCRIPT  script path as that interpreter sees it (default: this repo's)
//!   ADK_DIFF_SEED      generator seed (default 210)
//!   ADK_DIFF_CASES     cases per operation (default 150)
//! A missing interpreter fails the test: an unavailable oracle is not a pass.

use adk_assurance::ControlError;
use adk_assurance::authority::{Authority, Disposition, StoredClaim, apply_claim, decide_claim};
use adk_assurance::json::encode;
use adk_assurance::paths::relative_path;
use adk_assurance::readiness::{ReadinessFacts, ReadinessStatus, Requirement, readiness};
use adk_assurance::secrets::safe_data;
use adk_assurance::transitions::{TaskState, dispose, ready};
use serde_json::{Map, Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// SplitMix64: small, seeded and identical on every platform.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    fn flip(&mut self) -> bool {
        self.next() & 1 == 1
    }

    fn text(&mut self, fragments: &[&str], max: usize) -> String {
        let count = self.below(max + 1);
        (0..count).map(|_| *self.pick(fragments)).collect()
    }
}

const PATH_FRAGMENTS: [&str; 22] = [
    "a",
    "src",
    "/",
    "/",
    "./",
    "../",
    "..",
    ".",
    "\\",
    ":",
    ".git",
    ".agentic",
    ".env",
    ".env.local",
    "x.key",
    "y.KEY",
    "z.pem",
    "w.p12",
    ".key",
    "a.",
    "é",
    " ",
];

const SECRET_FRAGMENTS: [&str; 36] = [
    "password",
    "PASSWORD",
    "Password",
    "api_key",
    "api-key",
    "apikey",
    "ApİKey",
    "apıkey",
    "secret",
    "ſecret",
    "access_token",
    "access-token",
    "token",
    "=",
    ":",
    " ",
    "\t",
    "\u{1c}",
    "\u{a0}",
    "'",
    "\"",
    "x",
    "1",
    "_",
    "sk-",
    "ghp_",
    "github_pat_",
    "AKIA",
    "akıa",
    "abcdefghij0123456789",
    "-----BEGIN RSA PRIVATE KEY-----",
    "-----BEGİN KEY-----",
    "K",
    ",",
    ";",
    "\n",
];

const STRING_FRAGMENTS: [&str; 14] = [
    "a", "Z", "\"", "\\", "\n", "\u{1}", "\u{7f}", "é", "\u{2028}", "😀", "\u{ffff}", " ", "~", "/",
];

const REASONS: [&str; 9] = [
    "owner decision",
    "",
    " ",
    "\t",
    "\u{1c}",
    "\u{1f}",
    "\u{a0}",
    "\u{200b}",
    "\u{85} x",
];

fn json_value(rng: &mut Rng, depth: u32) -> Value {
    let leaf = depth == 0 || rng.below(3) > 0;
    if leaf {
        return match rng.below(9) {
            0 => Value::Null,
            1 => Value::Bool(rng.flip()),
            2 => json!(rng.next() as i64),
            3 => json!(*rng.pick(&[0i64, 1, -1, i64::MAX, i64::MIN])),
            4 => json!(u64::MAX),
            5 => json!(*rng.pick(&[0.0, -0.0, 0.1, 1e16, 1e15, 1e-5, 1e-4, 1.5e300, 5e-324, 2.5])),
            6 => {
                let f = f64::from_bits(rng.next());
                if f.is_finite() { json!(f) } else { json!(1.0) }
            }
            _ => json!(rng.text(&STRING_FRAGMENTS, 6)),
        };
    }
    if rng.flip() {
        Value::Array(
            (0..rng.below(4))
                .map(|_| json_value(rng, depth - 1))
                .collect(),
        )
    } else {
        let mut map = Map::new();
        for _ in 0..rng.below(4) {
            map.insert(rng.text(&STRING_FRAGMENTS, 3), json_value(rng, depth - 1));
        }
        Value::Object(map)
    }
}

fn secret_value(rng: &mut Rng, depth: u32) -> Value {
    if depth == 0 || rng.below(3) > 0 {
        return json!(rng.text(&SECRET_FRAGMENTS, 6));
    }
    let keys = [
        "password",
        "Password",
        "API_KEY",
        "apikey",
        "name",
        "secret_x",
        "private_key",
        "PRİVATE_KEY",
    ];
    if rng.flip() {
        Value::Array(
            (0..rng.below(3))
                .map(|_| secret_value(rng, depth - 1))
                .collect(),
        )
    } else {
        let mut map = Map::new();
        for _ in 0..rng.below(3) {
            map.insert(rng.pick(&keys).to_string(), secret_value(rng, depth - 1));
        }
        Value::Object(map)
    }
}

fn state_names() -> Vec<&'static str> {
    TaskState::ALL.iter().map(|s| s.as_str()).collect()
}

fn claim_data(rng: &mut Rng) -> Value {
    let mut claim = Map::new();
    claim.insert(
        "predicate".into(),
        json!(*rng.pick(&["retention_days", "retention_days", "other", " "])),
    );
    claim.insert(
        "value".into(),
        rng.pick(&[
            json!(30),
            json!(45),
            json!(30.0),
            json!("30"),
            json!(true),
            json!(1),
            Value::Null,
            json!([30]),
        ])
        .clone(),
    );
    claim.insert(
        "source_ref".into(),
        json!(*rng.pick(&["brief.md", "brief.md", "", " \u{1c}"])),
    );
    claim.insert(
        "authority".into(),
        json!(*rng.pick(&[
            "inference",
            "historical",
            "documentation",
            "code",
            "verified",
            "contract",
            "human",
            "human",
            "admin"
        ])),
    );
    claim.insert(
        "confidence".into(),
        rng.pick(&[
            json!(1),
            json!(1),
            json!(0),
            json!(0.5),
            json!(2),
            json!(true),
            json!("1"),
        ])
        .clone(),
    );
    claim.insert(
        "observation".into(),
        json!(*rng.pick(&[
            "DECLARED", "DECLARED", "INFERRED", "OBSERVED", "VERIFIED", "bogus"
        ])),
    );
    if rng.below(8) == 0 {
        let key = *rng.pick(&["source_ref", "value", "confidence"]);
        claim.remove(key);
    }
    if rng.below(10) == 0 {
        claim.insert(
            "lifecycle".into(),
            json!(*rng.pick(&["ACTIVE", "RETIRED", "bogus"])),
        );
    }
    if rng.below(10) == 0 {
        claim.insert(
            "note".into(),
            json!(*rng.pick(&["password=x", "plain", "my_password: 1"])),
        );
    }
    Value::Object(claim)
}

fn requests(seed: u64, cases: usize) -> Vec<Value> {
    let mut rng = Rng(seed);
    let mut out = vec![json!({ "op": "tables" })];
    let states = state_names();
    let mut targets = states.clone();
    targets.extend(["cancelled", "BOGUS", ""]);
    for _ in 0..cases {
        let mut path = rng.text(&PATH_FRAGMENTS, 6);
        if rng.below(6) == 0 {
            path = format!("/{path}");
        }
        out.push(json!({ "op": "relative_path", "value": path }));
        out.push(json!({ "op": "encode", "value": json_value(&mut rng, 3) }));
        out.push(json!({ "op": "safe_data", "value": secret_value(&mut rng, 2) }));
        out.push(json!({
            "op": "transition",
            "from": *rng.pick(&states),
            "to": *rng.pick(&targets),
            "reason": *rng.pick(&REASONS),
            "active_run": rng.below(4) == 0,
        }));
        out.push(json!({
            "op": "ready",
            "from": *rng.pick(&states),
            "blocker": rng.pick(&[Value::Null, json!(""), json!("Which period?"), json!(0), json!([]), json!(["x"])]).clone(),
            "approved": rng.below(4) > 0,
        }));
        let claims: Vec<Value> = (0..1 + rng.below(4))
            .map(|_| claim_data(&mut rng))
            .collect();
        let lifecycle = *rng.pick(&["ACTIVE", "ACTIVE", "RETIRED", "DEPRECATED"]);
        out.push(json!({
            "op": "claims",
            "subject_lifecycle": lifecycle,
            "claims": claims,
            // v2 refuses to create a task whose requirement is not ACTIVE, so readiness
            // is only asked of an ACTIVE subject, as in the ADK3-003 vectors.
            "readiness": lifecycle == "ACTIVE" && rng.flip(),
        }));
    }
    out
}

fn refusal(error: &ControlError) -> Value {
    json!({ "error": error.code })
}

fn unit() -> Vec<String> {
    vec!["python".into(), "-B".into(), "test_app.py".into()]
}

fn no_evidence(_: &Map<String, Value>) -> Result<(), ControlError> {
    panic!("generated claims carry no evidence references")
}

fn port(request: &Value) -> Value {
    match request["op"].as_str().expect("op") {
        "tables" => {
            let authorities: Map<String, Value> = Authority::ALL
                .iter()
                .map(|a| (a.as_str().into(), json!(a.rank())))
                .collect();
            let transitions: Map<String, Value> = TaskState::ALL
                .iter()
                .map(|s| {
                    let mut next: Vec<&str> = s.successors().iter().map(|n| n.as_str()).collect();
                    next.sort();
                    (s.as_str().into(), json!(next))
                })
                .collect();
            json!({ "authorities": authorities, "transitions": transitions })
        }
        "relative_path" => match relative_path(request["value"].as_str().expect("path")) {
            Ok(path) => json!({ "path": path }),
            Err(error) => refusal(&error),
        },
        "encode" => json!({ "encoded": encode(&request["value"]) }),
        "safe_data" => match safe_data(&request["value"]) {
            Ok(()) => json!({ "ok": true }),
            Err(error) => refusal(&error),
        },
        "transition" => {
            let from = TaskState::parse(request["from"].as_str().expect("from")).expect("state");
            match dispose(
                from,
                request["to"].as_str().expect("to"),
                request["reason"].as_str().expect("reason"),
                request["active_run"].as_bool().expect("active_run"),
            ) {
                Ok(state) => json!({ "state": state.as_str() }),
                Err(error) => refusal(&error),
            }
        }
        "ready" => {
            let from = TaskState::parse(request["from"].as_str().expect("from")).expect("state");
            let approved = request["approved"].as_bool().expect("approved");
            let facts = ReadinessFacts {
                verifier_commands: vec![if approved {
                    unit()
                } else {
                    vec!["python".into(), "-B".into(), "unapproved.py".into()]
                }],
                allowed_commands: vec![unit()],
                blocker: Some(request["blocker"].clone()),
                ..ReadinessFacts::default()
            };
            match ready(from, readiness(&facts).status == ReadinessStatus::Blocked) {
                Ok(state) => json!({ "state": state.as_str() }),
                Err(error) => refusal(&error),
            }
        }
        "claims" => {
            let lifecycle = request["subject_lifecycle"].as_str().expect("lifecycle");
            let mut stored: Vec<StoredClaim> = Vec::new();
            let mut created = Vec::new();
            let mut steps = Vec::new();
            for (index, claim) in request["claims"]
                .as_array()
                .expect("claims")
                .iter()
                .enumerate()
            {
                let mut data = Map::new();
                data.insert("subject".into(), json!("ENT-subject"));
                data.extend(claim.as_object().expect("claim").clone());
                match decide_claim(&data, Some(lifecycle), &stored, &no_evidence) {
                    Ok(decision) => {
                        let id = format!("CLM-{index:04}");
                        steps.push(json!({ "disposition": decision.disposition.as_str() }));
                        apply_claim(&mut stored, id.clone(), &data, &decision);
                        created.push(id);
                    }
                    Err(error) => steps.push(refusal(&error)),
                }
            }
            let finals: Vec<&str> = created
                .iter()
                .map(|id| {
                    stored
                        .iter()
                        .find(|c| &c.id == id)
                        .expect("stored")
                        .disposition
                        .as_str()
                })
                .collect();
            let mut answer = json!({ "steps": steps, "final": finals });
            if request["readiness"].as_bool().expect("readiness") {
                let facts = ReadinessFacts {
                    requirements: vec![Requirement {
                        id: "ENT-subject".into(),
                        lifecycle: lifecycle.into(),
                        stale: false,
                    }],
                    verifier_commands: vec![unit()],
                    allowed_commands: vec![unit()],
                    conflicting_claims: stored
                        .iter()
                        .filter(|c| c.disposition == Disposition::Conflicting)
                        .map(|c| c.id.clone())
                        .collect(),
                    ..ReadinessFacts::default()
                };
                answer["readiness"] = json!(readiness(&facts).status.as_str());
            }
            answer
        }
        other => panic!("unknown op {other}"),
    }
}

fn oracle(requests: &[Value]) -> Vec<Value> {
    let python = std::env::var("ADK_ORACLE_PYTHON").unwrap_or_else(|_| "python3".into());
    let script = std::env::var("ADK_ORACLE_SCRIPT").unwrap_or_else(|_| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/assurance_oracle.py")
            .to_string_lossy()
            .into_owned()
    });
    let mut child = Command::new(&python)
        .arg(&script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("cannot start the v2 oracle `{python} {script}`: {e}"));
    let input = serde_json::to_vec(requests).expect("requests serialise");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(&input)
        .expect("send requests");
    let output = child.wait_with_output().expect("oracle finishes");
    assert!(
        output.status.success(),
        "oracle failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let answers: Vec<Value> = serde_json::from_slice(&output.stdout).expect("oracle answers JSON");
    assert_eq!(answers.len(), requests.len(), "one answer per request");
    answers
}

fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

#[test]
fn rust_core_agrees_with_v2() {
    let seed = setting("ADK_DIFF_SEED", 210);
    let cases = setting("ADK_DIFF_CASES", 150) as usize;
    let requests = requests(seed, cases);
    let expected = oracle(&requests);
    let mut mismatches = Vec::new();
    let mut per_op: std::collections::BTreeMap<String, usize> = Default::default();
    for (request, answer) in requests.iter().zip(&expected) {
        *per_op
            .entry(request["op"].as_str().unwrap_or("?").into())
            .or_default() += 1;
        let observed = port(request);
        if &observed != answer {
            mismatches.push(format!(
                "request  {request}\n  v2     {answer}\n  rust   {observed}"
            ));
        }
    }
    eprintln!(
        "differential seed {seed}: {} requests {per_op:?}, {} mismatches",
        requests.len(),
        mismatches.len()
    );
    assert!(
        mismatches.is_empty(),
        "{} of {} requests differ (seed {seed}):\n{}",
        mismatches.len(),
        requests.len(),
        mismatches
            .iter()
            .take(25)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
