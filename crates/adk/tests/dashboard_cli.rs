use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use serde_json::Value;
use tempfile::TempDir;

struct Dashboard {
    child: Child,
    host: String,
    token: String,
}

impl Dashboard {
    fn start(directory: &Path, demo: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_adk"));
        command
            .arg("--data-dir")
            .arg(directory)
            .args(["ui", "--no-open"]);
        if demo {
            command.arg("--demo");
        }
        let child = command.stdout(Stdio::piped()).spawn().unwrap();
        let mut dashboard = Self {
            child,
            host: String::new(),
            token: String::new(),
        };
        let mut address = String::new();
        BufReader::new(dashboard.child.stdout.as_mut().unwrap())
            .read_line(&mut address)
            .unwrap();
        let (host, token) = address
            .trim()
            .strip_prefix("http://")
            .unwrap()
            .split_once("/#")
            .unwrap();
        dashboard.host = host.to_string();
        dashboard.token = token.to_string();
        dashboard
    }

    fn request(&self, method: &str, path: &str, host: &str, headers: &str) -> (String, String) {
        let mut stream = TcpStream::connect(&self.host).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(8)))
            .unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{headers}\r\n"
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        (head.to_string(), body.to_string())
    }

    fn get_data(&self, url: &str) -> Value {
        let (head, body) = self.request("GET", url, &self.host, &self.authorization());
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        serde_json::from_str(&body).unwrap()
    }

    fn authorization(&self) -> String {
        format!("Authorization: Bearer {}\r\n", self.token)
    }
}

impl Drop for Dashboard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn success(output: Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn embedded_demo_is_isolated_and_api_requires_local_authenticated_requests() {
    let temp = TempDir::new().unwrap();
    let data = temp.path().join("user-store");
    let dashboard = Dashboard::start(&data, true);
    assert!(dashboard.host.starts_with("127.0.0.1:"));
    assert_eq!(dashboard.token.len(), 64);
    assert!(!data.exists());

    let (head, html) = dashboard.request("GET", "/", &dashboard.host, "");
    assert!(head.starts_with("HTTP/1.1 200"));
    assert!(head.contains("content-security-policy:"));
    assert!(head.contains("cache-control: no-store"));
    assert!(html.contains("Registro de eventos"));

    let (head, _) = dashboard.request("GET", "/app.js", &dashboard.host, "");
    assert!(head.starts_with("HTTP/1.1 200"));
    for (method, host, headers, expected) in [
        ("GET", dashboard.host.as_str(), String::new(), "401"),
        ("GET", "other.invalid", dashboard.authorization(), "403"),
        (
            "GET",
            dashboard.host.as_str(),
            format!(
                "{}Origin: https://other.invalid\r\n",
                dashboard.authorization()
            ),
            "403",
        ),
        (
            "POST",
            dashboard.host.as_str(),
            dashboard.authorization(),
            "405",
        ),
    ] {
        let (head, _) = dashboard.request(method, "/api/dashboard", host, &headers);
        assert!(head.starts_with(&format!("HTTP/1.1 {expected}")), "{head}");
    }

    let overview = dashboard.get_data("/api/dashboard");
    assert_eq!(overview["demo"], true);
    assert_eq!(overview["sessions"].as_array().unwrap().len(), 3);
    assert_eq!(overview["totals"]["events"], 18);
    assert_eq!(overview["totals"]["input_tokens"], "4285");
    assert_eq!(overview["totals"]["output_tokens"], "1327");

    let selected = dashboard.get_data("/api/dashboard?adapter=demo&session=observer-dashboard");
    assert_eq!(selected["totals"]["events"], 6);
    assert_eq!(selected["totals"]["input_tokens"], "2180");
    assert_eq!(selected["events"].as_array().unwrap().len(), 6);
    assert_eq!(
        selected["events"][0]["event"]["session_id"],
        "observer-dashboard"
    );
}

#[test]
fn local_store_timeline_has_stable_pages_and_preserves_exact_large_counts() {
    let temp = TempDir::new().unwrap();
    let input = temp.path().join("events.jsonl");
    let sample_line = include_str!("../dashboard/demo.jsonl")
        .lines()
        .nth(1)
        .unwrap();
    let mut sample: Value = serde_json::from_str(sample_line).unwrap();
    sample["measurement"]["value"] = Value::from(9_007_199_254_740_993_u64);
    let mut events = String::new();
    for index in 1..=25 {
        sample["event_id"] = Value::from(format!("event-{index}"));
        events.push_str(&format!("{sample}\n"));
    }
    fs::write(&input, events).unwrap();
    let bin = env!("CARGO_BIN_EXE_adk");
    success(
        Command::new(bin)
            .arg("--data-dir")
            .arg(temp.path())
            .arg("setup")
            .output()
            .unwrap(),
    );
    success(
        Command::new(bin)
            .arg("--data-dir")
            .arg(temp.path())
            .args(["observe", "--input"])
            .arg(input)
            .output()
            .unwrap(),
    );

    let dashboard = Dashboard::start(temp.path(), false);
    let page = dashboard.get_data("/api/dashboard");
    assert_eq!(page["demo"], false);
    assert_eq!(page["totals"]["input_tokens"], "225179981368524825");
    assert_eq!(page["totals"]["output_tokens"], Value::Null);
    assert_eq!(page["events"].as_array().unwrap().len(), 20);
    assert_eq!(page["events"][0]["measurement_value"], "9007199254740993");

    let before = page["next_before"].as_i64().unwrap();
    let more = dashboard.get_data(&format!("/api/dashboard?before={before}"));
    assert_eq!(more["events"].as_array().unwrap().len(), 5);
    assert!(more["events"][0]["sequence"].as_i64().unwrap() < before);
    assert_eq!(more["next_before"], Value::Null);
}

#[test]
fn filters_and_session_search_reach_events_beyond_the_newest_pages() {
    let temp = TempDir::new().unwrap();
    let input = temp.path().join("history.jsonl");
    let source = include_str!("../dashboard/demo.jsonl")
        .lines()
        .nth(1)
        .unwrap();
    let mut sample: Value = serde_json::from_str(source).unwrap();
    let mut content = String::new();
    for index in 0..105 {
        sample["event_id"] = Value::from(format!("row-{index}"));
        sample["session_id"] = Value::from(format!("session-{index:03}"));
        sample["timestamp"] = Value::from(if index == 0 {
            "2026-12-03T23:15:00-05:00"
        } else {
            "2026-12-03T12:00:00Z"
        });
        content.push_str(&format!("{sample}\n"));
    }
    fs::write(&input, content).unwrap();
    let bin = env!("CARGO_BIN_EXE_adk");
    success(
        Command::new(bin)
            .arg("--data-dir")
            .arg(temp.path())
            .arg("setup")
            .output()
            .unwrap(),
    );
    success(
        Command::new(bin)
            .arg("--data-dir")
            .arg(temp.path())
            .args(["observe", "--input"])
            .arg(input)
            .output()
            .unwrap(),
    );
    let dashboard = Dashboard::start(temp.path(), false);

    let page = dashboard.get_data("/api/sessions");
    assert_eq!(page["sessions"].as_array().unwrap().len(), 24);
    assert_eq!(page["sessions"][0]["id"], "session-104");
    let before = page["next_before"].as_i64().unwrap();
    let next = dashboard.get_data(&format!("/api/sessions?before={before}"));
    assert_eq!(next["sessions"][0]["id"], "session-080");
    let matching = dashboard.get_data("/api/sessions?q=SESSION-000");
    assert_eq!(matching["sessions"][0]["id"], "session-000");

    let result =
        dashboard.get_data("/api/dashboard?q=ROW-0&kind=agent.usage.reported&day=2026-12-04");
    assert_eq!(result["totals"]["events"], 1);
    assert_eq!(result["events"][0]["event"]["event_id"], "row-0");
    assert_eq!(result["activity"][0]["date"], "2026-12-04");
    assert_eq!(result["activity"][0]["events"], 1);
    assert_eq!(
        dashboard.get_data("/api/dashboard?q=%25")["totals"]["events"],
        0
    );
    assert_eq!(
        dashboard.get_data("/api/dashboard?kind=agent.tool.completed")["totals"]["events"],
        0
    );
    let (head, _) = dashboard.request(
        "GET",
        "/api/dashboard?day=2026-02-30",
        &dashboard.host,
        &dashboard.authorization(),
    );
    assert!(head.starts_with("HTTP/1.1 400"), "{head}");
}

#[test]
fn dashboard_reads_committed_events_while_a_writer_has_an_open_transaction() {
    let temp = TempDir::new().unwrap();
    let dashboard = Dashboard::start(temp.path(), false);
    let mut connection = rusqlite::Connection::open(temp.path().join("observer.sqlite3")).unwrap();
    let transaction = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let sample = include_str!("../dashboard/demo.jsonl")
        .lines()
        .next()
        .unwrap();
    let event: Value = serde_json::from_str(sample).unwrap();
    transaction
        .execute(
            "INSERT INTO events (event_id, payload) VALUES (?1, ?2)",
            rusqlite::params![event["event_id"].as_str().unwrap(), sample],
        )
        .unwrap();
    let during = dashboard.get_data("/api/dashboard");
    assert_eq!(during["totals"]["events"], 0);
    assert!(during["events"].as_array().unwrap().is_empty());
    assert!(during["sessions"].as_array().unwrap().is_empty());

    transaction.commit().unwrap();
    let after = dashboard.get_data("/api/dashboard");
    assert_eq!(after["totals"]["events"], 1);
    assert_eq!(after["sessions"][0]["events"], 1);
    assert_eq!(after["events"][0]["event"], event);
}

#[test]
fn install_is_idempotent_and_uninstall_preserves_user_data_and_other_executables() {
    let temp = TempDir::new().unwrap();
    let bin_dir = temp.path().join("path with spaces");
    let data_dir = temp.path().join("data");
    let source = env!("CARGO_BIN_EXE_adk");
    let path = bin_dir.join(format!("adk{}", std::env::consts::EXE_SUFFIX));
    for _ in 0..2 {
        success(
            Command::new(source)
                .args(["install", "--bin-dir"])
                .arg(&bin_dir)
                .output()
                .unwrap(),
        );
    }
    success(
        Command::new(&path)
            .arg("setup")
            .arg("--data-dir")
            .arg(&data_dir)
            .output()
            .unwrap(),
    );
    success(
        Command::new(source)
            .args(["uninstall", "--bin-dir"])
            .arg(&bin_dir)
            .output()
            .unwrap(),
    );
    assert!(!path.exists());
    assert!(data_dir.join("observer.sqlite3").is_file());

    fs::write(&path, "other executable").unwrap();
    for action in ["install", "uninstall"] {
        let result = Command::new(source)
            .args([action, "--bin-dir"])
            .arg(&bin_dir)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert_eq!(fs::read_to_string(&path).unwrap(), "other executable");
    }
}
