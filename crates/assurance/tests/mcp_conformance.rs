//! MCP conformance: the Rust protocol layer against v2's `mcp.serve`, line for line.
//!
//! Both sides get the v2 tool catalogue (`api.SCHEMAS`) and the same deterministic tool
//! stub (see `scripts/assurance_oracle.py`), so what is compared is the handshake,
//! request validation, size limit, error codes and result envelopes. Environment as in
//! `differential.rs`; `ADK_MCP_SESSIONS` sets the number of generated sessions.

mod common;

use adk_assurance::mcp::{MAX_MESSAGE, Session, Tool, ToolBackend, ToolError};
use common::{oracle, setting};
use serde_json::{Map, Value, json};

/// The stub the oracle installs in place of `api.call`.
struct Stub(Vec<Tool>);

impl ToolBackend for Stub {
    fn tools(&self) -> Vec<Tool> {
        self.0.clone()
    }

    fn call(&mut self, name: &str, arguments: &Map<String, Value>) -> Result<Value, ToolError> {
        let truthy = |key: &str| arguments.get(key).is_some_and(adk_assurance::json::truthy);
        if truthy("fail") {
            return Err(ToolError {
                code: "TOOL_REFUSED".into(),
                message: format!("refused {name}"),
            });
        }
        if truthy("crash") {
            // `str(KeyError("crash"))` and the code v2 gives exceptions without one.
            return Err(ToolError {
                code: "OPERATION_FAILED".into(),
                message: "'crash'".into(),
            });
        }
        Ok(json!({ "tool": name, "arguments": arguments }))
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[(self.next() % items.len() as u64) as usize].clone()
    }
}

fn initialize() -> String {
    r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t"}}}"#.into()
}

/// A ping padded so the whole line, newline included, is exactly `length` characters.
fn padded_ping(length: usize) -> String {
    let head = r#"{"jsonrpc":"2.0","id":7,"method":"ping","params":{"p":""#;
    let tail = "\"}}";
    let fill = length - head.len() - tail.len() - 1;
    format!("{head}{}{tail}", "é".repeat(fill))
}

fn message(rng: &mut Rng, names: &[String]) -> String {
    let ids = [
        json!(1),
        json!("a"),
        json!(-3),
        json!(u64::MAX),
        json!(true),
        json!(1.5),
        Value::Null,
    ];
    let id = rng.pick(&ids);
    let mut name = json!(rng.pick(names));
    if rng.next().is_multiple_of(6) {
        name = rng.pick(&[json!("nope"), json!(5), Value::Null]);
    }
    let arguments = rng.pick(&[
        Some(json!({})),
        Some(json!({ "fail": true })),
        Some(json!({ "crash": 1 })),
        Some(json!({ "fail": 0, "x": [1, "é", null, 2.5] })),
        Some(json!("text")),
        Some(Value::Null),
        None,
    ]);
    let mut params = json!({ "name": name });
    if let Some(arguments) = arguments {
        params["arguments"] = arguments;
    }
    let request = |method: &str, params: Value| {
        json!({ "jsonrpc": "2.0", "id": id.clone(), "method": method, "params": params })
            .to_string()
    };
    match rng.next() % 16 {
        0 => initialize(),
        1 => r#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{"protocolVersion":"x","capabilities":{}}}"#.into(),
        2 | 3 => r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.into(),
        4 => r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":[]}"#.into(),
        5 => request("ping", json!({})),
        6 => request("tools/list", json!({})),
        7..=9 => request("tools/call", params),
        10 => request("resources/list", json!({})),
        11 => json!({ "jsonrpc": "2.0", "id": id, "method": "ping", "params": rng.pick(&[json!([]), Value::Null, json!(3)]) }).to_string(),
        12 => json!({ "jsonrpc": "2.0", "id": id, "method": "tools/list" }).to_string(),
        13 => rng.pick(&[
            "nope", "", "[]", "5", "null", r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1}"#, r#"{"jsonrpc":"2.0","id":1,"method":7}"#,
            r#"  {"jsonrpc":"2.0","id":"x","method":"ping"}  "#, r#"{"jsonrpc":"2.0","id":1,"method":"ping""#,
        ])
        .to_string(),
        14 => padded_ping(rng.pick(&[MAX_MESSAGE, MAX_MESSAGE + 1])),
        _ => r#"{"jsonrpc":"2.0","id":9,"method":"ping","params":{"d":[[[[[[[[1]]]]]]]]}}"#.into(),
    }
}

fn sessions(seed: u64, count: usize, names: &[String]) -> Vec<Vec<String>> {
    let mut rng = Rng(seed);
    (0..count)
        .map(|_| {
            let length = 1 + (rng.next() % 8) as usize;
            let mut lines: Vec<String> = Vec::new();
            // Most sessions start with a proper handshake, so later requests are reached.
            if !rng.next().is_multiple_of(4) {
                lines.push(initialize());
                lines.push(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.into());
            }
            lines.extend((0..length).map(|_| message(&mut rng, names)));
            lines.into_iter().map(|line| line + "\n").collect()
        })
        .collect()
}

#[test]
fn protocol_layer_agrees_with_v2() {
    let catalogue = oracle(&[json!({ "op": "mcp_catalogue" })]).remove(0);
    let tools: Vec<Tool> = catalogue["tools"]
        .as_array()
        .expect("catalogue")
        .iter()
        .map(|t| Tool {
            name: t["name"].as_str().expect("name").into(),
            input_schema: t["schema"].clone(),
            read_only: t["read_only"].as_bool().expect("read_only"),
            local_only: t["local_only"].as_bool().expect("local_only"),
        })
        .collect();
    assert!(tools.iter().any(|t| t.local_only) && tools.iter().any(|t| !t.local_only));
    let names: Vec<String> = tools.iter().map(|t| t.name.clone()).collect();

    let seed = setting("ADK_DIFF_SEED", 210);
    let count = setting("ADK_MCP_SESSIONS", 120) as usize;
    let generated = sessions(seed, count, &names);
    let requests: Vec<Value> = generated
        .iter()
        .map(|lines| json!({ "op": "mcp", "lines": lines }))
        .collect();
    let answers = oracle(&requests);
    let mut mismatches = Vec::new();
    let mut responses = 0;
    for (lines, answer) in generated.iter().zip(&answers) {
        let mut session = Session::new();
        let mut backend = Stub(tools.clone());
        let observed: Vec<Value> = lines
            .iter()
            .filter_map(|line| session.handle_line(line, &mut backend))
            .map(Value::from)
            .collect();
        responses += observed.len();
        if answer["output"] != Value::from(observed.clone()) {
            let short: Vec<String> = lines
                .iter()
                .map(|l| l.chars().take(160).collect())
                .collect();
            mismatches.push(format!(
                "session {short:?}\n  v2   {}\n  rust {observed:?}",
                answer["output"]
            ));
        }
    }
    eprintln!(
        "mcp seed {seed}: {count} sessions, {responses} responses, {} mismatches",
        mismatches.len()
    );
    assert!(
        mismatches.is_empty(),
        "{} of {count} sessions differ:\n{}",
        mismatches.len(),
        mismatches
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
