//! Seeded random scripts: services in an order nobody planned, on both runtimes.

use crate::common::{Builder, Case, Scratch, compare, entity, id, session, setting};
use crate::differential::{UNIT, claim, contract, knowledge_entity, progress, project};
use serde_json::{Value, json};
use std::collections::BTreeSet;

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

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u64) as usize].clone()
    }
}

const PATHS: [&str; 6] = [
    "app.py",
    "test_app.py",
    "docs/guide.md",
    "docs/more.md",
    "policies/quality.md",
    "notes.txt",
];

const WORKERS: usize = 6;

struct Script {
    rng: Rng,
    steps: Builder,
    tasks: Vec<Value>,
    entities: Vec<Value>,
    claims: Vec<Value>,
    evidence: Vec<Value>,
    sessions: Vec<Value>,
    /// The task and session of each claim tried, for the calls that need a lease.
    leases: Vec<(Value, Value)>,
}

impl Script {
    fn new(seed: u64) -> Script {
        let mut script = Script {
            rng: Rng(seed),
            steps: Builder::default(),
            tasks: vec!["missing".into()],
            entities: vec!["missing".into()],
            claims: vec!["missing".into()],
            evidence: vec!["missing".into()],
            sessions: vec!["nobody".into()],
            leases: Vec::new(),
        };
        script
            .steps
            .step(json!({"do": "approve_command", "command": UNIT}));
        script.join();
        script.apply();
        for _ in 0..3 {
            script.task();
        }
        script
    }

    /// Recent things are used most, so scripts go deep instead of only failing early.
    fn recent(&mut self, items: &[Value]) -> Value {
        let last = items.len() as u64 - 1;
        let back = self.rng.below(3).min(last);
        items[(last - back) as usize].clone()
    }

    fn join(&mut self) {
        let capabilities = self
            .rng
            .pick(&[json!(["code"]), json!(["testing", "code"])]);
        let step = self
            .steps
            .step(json!({"do": "join", "name": "Agent", "capabilities": capabilities}));
        self.sessions.push(session(step));
    }

    fn apply(&mut self) {
        let mut changes = Vec::new();
        for _ in 0..=self.rng.below(2) {
            let graph = self
                .rng
                .pick(&["requirement", "decision", "code", "evidence"]);
            let authority = self
                .rng
                .pick(&["human", "contract", "verified", "inference"]);
            changes.push(knowledge_entity(graph, "Node", authority));
        }
        let count = changes.len();
        let step = self
            .steps
            .step(json!({"do": "apply", "behind": 0, "reason": "grow", "changes": changes}));
        self.entities
            .extend((0..count).map(|index| entity(step, index)));
    }

    fn task(&mut self) {
        let scope = self.rng.pick(&[
            json!(["app.py"]),
            json!(["docs"]),
            json!(["."]),
            json!(["app.py", "notes.txt"]),
        ]);
        let requirements = match self.rng.below(2) {
            0 => json!([]),
            _ => json!([self.recent(&self.entities.clone())]),
        };
        let dependencies = match self.rng.below(3) {
            0 => json!([self.recent(&self.tasks.clone())]),
            _ => json!([]),
        };
        let mut data = contract(scope, requirements, dependencies);
        if self.rng.below(2) == 0 {
            data["verification"][0]["inputs"] = json!(["app.py", "docs"]);
        }
        let step = self
            .steps
            .step(json!({"do": "create_task", "contract": data}));
        self.tasks.push(id(step));
        self.steps.step(json!({"do": "ready", "task": id(step)}));
    }

    fn step(&mut self) {
        let task = self.recent(&self.tasks.clone());
        let node = self.recent(&self.entities.clone());
        let held = self.recent(&self.sessions.clone());
        let leased = match self.leases.last() {
            Some(lease) if self.rng.below(4) > 0 => lease.clone(),
            _ => (task.clone(), held.clone()),
        };
        let seconds = self.rng.pick(&[5, 60, 600]);
        let step = match self.rng.below(24) {
            0 => return self.join(),
            1 => return self.apply(),
            2 => return self.task(),
            3 | 4 => {
                self.steps.step(json!({"do": "ready", "task": task}));
                self.leases.push((task.clone(), held.clone()));
                json!({"do": "claim", "task": task, "session": held, "seconds": seconds})
            }
            5 => {
                json!({"do": "heartbeat", "task": leased.0, "session": leased.1, "seconds": seconds})
            }
            6 => {
                let blocker = self.rng.pick(&[json!(null), json!("why?")]);
                json!({"do": "release", "task": leased.0, "session": leased.1, "blocker": blocker})
            }
            7 => json!({"do": "ready", "task": task}),
            8 => json!({"do": "advance", "seconds": seconds}),
            9 | 10 => {
                let text = self
                    .rng
                    .pick(&["1\n", "1\n2\n", "value = 1\n", "a\rb\r\nc", ""]);
                json!({"do": "write", "path": self.rng.pick(&PATHS), "text": text})
            }
            11 => json!({"do": "remove", "path": self.rng.pick(&PATHS)}),
            12 | 13 => {
                let (result, exit_code) = self.rng.pick(&[("PASS", 0), ("PASS", 0), ("FAIL", 1)]);
                let step = self.steps.step(json!({
                    "do": "evidence", "task": task, "verifier": 0,
                    "result": result, "exit_code": exit_code,
                }));
                self.evidence.push(id(step));
                json!({"do": "completion_proof", "task": task})
            }
            14 => {
                let proof = self.recent(&self.evidence.clone());
                json!({"do": "put", "kind": "task", "merge": true, "data":
                    {"id": task, "state": "COMPLETED", "proof": [proof]}})
            }
            15 => {
                let value = self.rng.pick(&[json!(30), json!(30.0), json!("45")]);
                let authority = self.rng.pick(&["human", "contract", "verified"]);
                let mut data = claim(node, value, authority);
                if self.rng.below(2) == 0 {
                    data["observation"] = "VERIFIED".into();
                    data["evidence_refs"] = json!([self.recent(&self.evidence.clone())]);
                    data["acceptance_index"] = json!(0);
                }
                let step = self.steps.step(json!({"do": "record_claim", "data": data}));
                self.claims.push(id(step));
                return;
            }
            16 => {
                let claim = self.recent(&self.claims.clone());
                json!({"do": "resolve_claim", "id": claim, "reason": "decided"})
            }
            17 => {
                let target = self.recent(&self.entities.clone());
                let relation =
                    self.rng
                        .pick(&["depends_on", "depends_on", "affects", "verified_by"]);
                json!({"do": "link", "source": node, "target": target, "relation": relation})
            }
            18 => {
                let state = self.rng.pick(&["DEPRECATED", "ARCHIVED"]);
                json!({"do": "lifecycle", "id": node, "state": state, "reason": "old"})
            }
            19 => {
                json!({"do": "checkpoint", "task": leased.0, "session": leased.1, "data": progress("go")})
            }
            20 => json!({"do": "resume", "task": leased.0, "session": leased.1, "budget": 100_000}),
            21 => {
                let to = self.rng.pick(&["CANCELLED", "SUPERSEDED", "BLOCKED"]);
                json!({"do": "transition", "task": task, "to": to, "reason": "plan"})
            }
            22 => json!({"do": "resolve_blocker", "task": task, "decision": "yes"}),
            _ => json!({"do": "status"}),
        };
        self.steps.step(step);
    }
}

#[test]
fn random_scripts_agree_with_v2() {
    let seed = setting("ADK_PLANE_SEED", 210);
    let count = setting("ADK_PLANE_CASES", 12);
    let scratch = Scratch::new("random");
    let cases: Vec<Case> = (0..count)
        .map(|index| {
            let mut script = Script::new(seed.wrapping_mul(1_000_003).wrapping_add(index));
            for _ in 0..60 {
                script.step();
            }
            script.steps.step(json!({"do": "ready_tasks"}));
            script.steps.step(json!({"do": "status"}));
            Case {
                name: format!("seed {seed} case {index}"),
                root: scratch.0.join(format!("case-{index}")),
                files: project(),
                script: script.steps.0,
            }
        })
        .collect();
    // Every worker drives its own v2 process, over its own projects.
    let results: Vec<Vec<Value>> = std::thread::scope(|scope| {
        let share = cases.len().div_ceil(WORKERS).max(1);
        let workers: Vec<_> = cases
            .chunks(share)
            .map(|share| scope.spawn(|| compare(share)))
            .collect();
        let finished = workers.into_iter().map(|worker| worker.join());
        finished
            .flat_map(|results| results.expect("a worker agreed with v2"))
            .collect()
    });
    // Agreeing on refusals alone would prove little: every service has to have succeeded.
    let mut reached = BTreeSet::new();
    let mut total = 0;
    for (case, results) in cases.iter().zip(&results) {
        for (step, result) in case.script.iter().zip(results) {
            total += 1;
            if result.get("ok").is_some() {
                reached.insert(step["do"].as_str().unwrap_or_default().to_owned());
            }
        }
    }
    println!("{count} scripts, {total} calls, reached {reached:?}");
    if count >= 12 {
        for service in [
            "claim",
            "heartbeat",
            "release",
            "checkpoint",
            "resume",
            "evidence",
        ] {
            assert!(reached.contains(service), "{service} never succeeded");
        }
    }
}
