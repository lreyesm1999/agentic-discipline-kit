use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};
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
    let (unauthenticated, _) = dashboard.request("GET", "/api/v1/project", &dashboard.host, "");
    assert!(unauthenticated.starts_with("HTTP/1.1 401"));
    let (missing, page) = dashboard.request("GET", "/no-such-page", &dashboard.host, "");
    assert!(missing.starts_with("HTTP/1.1 404"));
    assert!(
        missing
            .to_ascii_lowercase()
            .contains("content-type: text/html")
    );
    assert!(page.contains("Página no encontrada"));
    let (missing_api, error) = dashboard.request("GET", "/api/v1/missing", &dashboard.host, "");
    assert!(missing_api.starts_with("HTTP/1.1 404"));
    assert!(error.contains("\"status\":404"));
    let project = dashboard.get_data("/api/v1/project");
    assert!(
        project["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|task| task["id"] == "ADK3-110")
    );
    assert!(project["runs"][0]["observed"].is_string());
    assert!(project["runs"][0].get("artifact").is_none());
    assert!(project["runs"][0].get("command").is_none());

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
    assert_eq!(overview["usage_by_source"][0]["adapter"], "demo");
    assert_eq!(overview["usage_by_source"][0]["input_tokens"], "4285");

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
    for index in 0..3 {
        sample["event_id"] = Value::from(format!("extra-{index}"));
        sample["session_id"] = Value::from("session-037");
        content.push_str(&format!("{sample}\n"));
    }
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

    let most = dashboard.get_data("/api/v1/sessions?order=events");
    assert_eq!(most["sessions"][0]["id"], "session-037");
    assert_eq!(most["sessions"][0]["events"], 4);
    let alphabetical = dashboard.get_data("/api/v1/sessions?order=name");
    assert_eq!(alphabetical["sessions"][0]["id"], "session-000");
    assert_eq!(most["sessions"][23]["id"], "session-082");
    assert_eq!(alphabetical["sessions"][23]["id"], "session-023");

    // Live ingestion: the sessions that anchor both cursors receive new events before
    // the next page is requested. The cursor must still continue where the page ended.
    let live = temp.path().join("live.jsonl");
    let mut appended = String::new();
    for session in ["session-082", "session-023"] {
        sample["event_id"] = Value::from(format!("live-{session}"));
        sample["session_id"] = Value::from(session);
        appended.push_str(&format!("{sample}\n"));
    }
    fs::write(&live, appended).unwrap();
    success(
        Command::new(bin)
            .arg("--data-dir")
            .arg(temp.path())
            .args(["observe", "--input"])
            .arg(&live)
            .output()
            .unwrap(),
    );

    let more = dashboard.get_data(&format!(
        "/api/v1/sessions?order=events&before={}",
        most["next_before"].as_i64().unwrap()
    ));
    assert_eq!(more["sessions"][0]["id"], "session-081");
    assert_eq!(more["sessions"].as_array().unwrap().len(), 24);
    let next_alphabetical = dashboard.get_data(&format!(
        "/api/v1/sessions?order=name&before={}",
        alphabetical["next_before"].as_i64().unwrap()
    ));
    assert_eq!(next_alphabetical["sessions"][0]["id"], "session-024");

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
fn cumulative_totals_use_source_order_and_previous_baselines_across_filters() {
    let root = TempDir::new().unwrap();
    let dashboard = Dashboard::start(root.path(), false);
    let input = root.path().join("events.jsonl");
    let example = include_str!("../dashboard/demo.jsonl")
        .lines()
        .nth(1)
        .unwrap();
    let baseline = 9_007_199_254_740_993_u64;
    let events: String = [
        (
            "day2-end",
            "2026-12-02T10:00:00Z",
            baseline + 800,
            "REPORTED",
        ),
        (
            "day1-baseline",
            "2026-12-01T10:00:00Z",
            baseline,
            "REPORTED",
        ),
        (
            "day2-drop",
            "2026-12-02T09:00:00Z",
            baseline - 1,
            "REPORTED",
        ),
        (
            "day2-middle",
            "2026-12-02T04:00:00-05:30",
            baseline + 250,
            "REPORTED",
        ),
        (
            "day2-approx",
            "2026-12-02T09:50:00Z",
            baseline + 7_000,
            "ESTIMATED",
        ),
    ]
    .into_iter()
    .map(|(id, timestamp, value, provenance)| {
        let mut event: Value = serde_json::from_str(example).unwrap();
        event["event_id"] = id.into();
        event["timestamp"] = timestamp.into();
        event["project_id"] = "observer".into();
        event["measurement"]["semantics"] = "CUMULATIVE_COUNTER".into();
        event["measurement"]["counter_id"] = "thread-1".into();
        event["measurement"]["value"] = value.into();
        event["measurement"]["provenance"] = provenance.into();
        format!("{event}\n")
    })
    .collect();
    fs::write(&input, events).unwrap();
    success(
        Command::new(env!("CARGO_BIN_EXE_adk"))
            .arg("--data-dir")
            .arg(root.path())
            .args(["observe", "--input"])
            .arg(input)
            .output()
            .unwrap(),
    );
    let page = dashboard.get_data("/api/v1/dashboard?project=observer&day=2026-12-02");
    assert_eq!(page["totals"]["input_tokens"], "800");
    assert_eq!(page["totals"]["usage"]["input_tokens"]["excluded"], 2);
    assert_eq!(page["totals"]["usage"]["input_tokens"]["partial"], true);
    let end = dashboard.get_data("/api/v1/dashboard?q=day2-end");
    assert_eq!(end["totals"]["input_tokens"], "550");
    let baseline_only = dashboard.get_data("/api/v1/dashboard?q=day1-baseline");
    assert_eq!(baseline_only["totals"]["input_tokens"], Value::Null);
    assert_eq!(dashboard.get_data("/api/v1/status")["revision"], "5");
    let context = dashboard.get_data("/api/v1/context");
    assert_eq!(context["projects"][0], "observer");
    assert_eq!(context["sources"][0]["events"], 5);
    let (head, body) = dashboard.request(
        "GET",
        "/api/v1/events/1/export",
        &dashboard.host,
        &dashboard.authorization(),
    );
    assert!(head.contains("application/x-ndjson"));
    let exported: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        exported["measurement"]["value"].as_u64(),
        Some(baseline + 800)
    );
}

/// Runs the installer of a package holding this binary, as a user would.
fn installer(package: &Path, bin_dir: &Path, uninstall: bool) -> Output {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("powershell");
        command
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(package.join("install.ps1"))
            .arg("-BinDir")
            .arg(bin_dir)
            // Windows PowerShell cannot load the modules of a PowerShell 7 parent.
            .env_remove("PSModulePath");
        if uninstall {
            command.arg("-Uninstall");
        }
        command
    } else {
        let mut command = Command::new("sh");
        command
            .arg(package.join("install.sh"))
            .arg("--bin-dir")
            .arg(bin_dir);
        if uninstall {
            command.arg("--uninstall");
        }
        command
    };
    command.output().unwrap()
}

#[test]
fn install_is_idempotent_and_uninstall_preserves_user_data_and_other_executables() {
    let temp = TempDir::new().unwrap();
    let package = temp.path().join("unpacked package");
    let bin_dir = temp.path().join("path with spaces");
    let data_dir = temp.path().join("data");
    let name = format!("adk{}", std::env::consts::EXE_SUFFIX);
    let path = bin_dir.join(&name);
    fs::create_dir(&package).unwrap();
    let executable = fs::read(env!("CARGO_BIN_EXE_adk")).unwrap();
    fs::write(package.join(&name), &executable).unwrap();
    let digest: String = Sha256::digest(&executable)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    fs::write(package.join("adk.sha256"), format!("{digest}\n")).unwrap();
    for script in ["install.ps1", "install.sh"] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("install")
            .join(script);
        fs::copy(source, package.join(script)).unwrap();
    }

    success(installer(&package, &bin_dir, true));
    assert!(!bin_dir.exists());
    for _ in 0..2 {
        success(installer(&package, &bin_dir, false));
        assert_eq!(fs::read(&path).unwrap(), executable);
        // Nothing half-copied is left beside it.
        assert_eq!(fs::read_dir(&bin_dir).unwrap().count(), 1);
    }
    success(
        Command::new(&path)
            .arg("setup")
            .arg("--data-dir")
            .arg(&data_dir)
            .output()
            .unwrap(),
    );
    success(installer(&package, &bin_dir, true));
    assert!(!path.exists());
    assert!(data_dir.join("observer.sqlite3").is_file());

    fs::write(&path, "other executable").unwrap();
    for uninstall in [false, true] {
        assert!(!installer(&package, &bin_dir, uninstall).status.success());
        assert_eq!(fs::read_to_string(&path).unwrap(), "other executable");
    }

    fs::remove_file(&path).unwrap();
    fs::write(package.join(&name), "tampered").unwrap();
    assert!(!installer(&package, &bin_dir, false).status.success());
    assert!(!path.exists());
}

#[test]
fn dashboard_imports_codex_sessions_that_appear_while_it_runs() {
    let root = TempDir::new().unwrap();
    let sessions = root.path().join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_adk"))
        .arg("--data-dir")
        .arg(root.path())
        .args(["ui", "--no-open", "--watch-codex"])
        .arg(&sessions)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut address = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut address)
        .unwrap();
    assert!(address.starts_with("http://127.0.0.1:"), "{address}");

    let day = sessions.join("2026/12/05");
    fs::create_dir_all(&day).unwrap();
    let meta = serde_json::json!({
        "type": "session_meta", "timestamp": "2026-12-05T10:00:00Z",
        "payload": {"id": "12345678-1234-4321-9876-0123456789ab", "cli_version": "0.173.0-alpha.4.1"},
    });
    let usage = serde_json::json!({
        "type": "event_msg", "timestamp": "2026-12-05T10:00:01Z",
        "payload": {"type": "token_count", "info": {"total_token_usage": {
            "input_tokens": 10, "output_tokens": 2
        }}},
    });
    fs::write(day.join("rollout-new.jsonl"), format!("{meta}\n{usage}\n")).unwrap();

    let events = || {
        let output = Command::new(env!("CARGO_BIN_EXE_adk"))
            .arg("--data-dir")
            .arg(root.path())
            .arg("status")
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["events"]
            .as_u64()
            .unwrap()
    };
    let mut seen = 0;
    for _ in 0..100 {
        seen = events();
        if seen == 7 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    // The session, its four zero baselines and two reported counters.
    assert_eq!(seen, 7);
}

#[test]
fn watch_codex_is_refused_in_demo_mode() {
    let root = TempDir::new().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_adk"))
        .arg("--data-dir")
        .arg(root.path())
        .args(["ui", "--no-open", "--demo", "--watch-codex"])
        .arg(root.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
}

#[test]
fn a_project_filter_skips_events_without_a_project() {
    let root = TempDir::new().unwrap();
    let rollout = root.path().join("rollout.jsonl");
    let meta = serde_json::json!({
        "type": "session_meta", "timestamp": "2026-12-05T10:00:00Z",
        "payload": {"id": "12345678-1234-4321-9876-0123456789ab", "cli_version": "0.151.0"},
    });
    let usage = serde_json::json!({
        "type": "event_msg", "timestamp": "2026-12-05T10:00:01Z",
        "payload": {"type": "token_count", "info": {"total_token_usage": {
            "input_tokens": 10, "output_tokens": 2
        }}},
    });
    fs::write(&rollout, format!("{meta}\n{usage}\n")).unwrap();
    let imported = Command::new(env!("CARGO_BIN_EXE_adk"))
        .arg("--data-dir")
        .arg(root.path())
        .args(["observe-codex", "--rollout"])
        .arg(&rollout)
        .output()
        .unwrap();
    assert!(imported.status.success(), "{imported:?}");
    let dashboard = Dashboard::start(root.path(), false);
    for query in [
        "project=agentic-discipline",
        "project=agentic-discipline&include_sessions=false",
    ] {
        let page = dashboard.get_data(&format!("/api/v1/dashboard?{query}"));
        assert_eq!(
            page["events"].as_array().map(Vec::len),
            Some(0),
            "{query}: {page}"
        );
    }
    let everything = dashboard.get_data("/api/v1/dashboard");
    assert_eq!(
        everything["events"].as_array().map(Vec::len),
        Some(7),
        "{everything}"
    );
}

#[test]
fn concurrent_reads_wait_for_a_reader_instead_of_failing() {
    let root = TempDir::new().unwrap();
    let dashboard = Dashboard::start(root.path(), true);
    let (host, authorization) = (dashboard.host.clone(), dashboard.authorization());
    let readers: Vec<_> = (0..16)
        .map(|index| {
            let (host, authorization) = (host.clone(), authorization.clone());
            std::thread::spawn(move || {
                let mut stream = TcpStream::connect(&host).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(20)))
                    .unwrap();
                write!(
                    stream,
                    "GET /api/v1/dashboard?project=p{index} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{authorization}\r\n"
                )
                .unwrap();
                let mut response = String::new();
                stream.read_to_string(&mut response).unwrap();
                response.lines().next().unwrap_or_default().to_string()
            })
        })
        .collect();
    for reader in readers {
        let status = reader.join().unwrap();
        assert!(status.starts_with("HTTP/1.1 200"), "{status}");
    }
}

#[test]
fn codex_session_totals_match_the_final_reported_usage() {
    let root = TempDir::new().unwrap();
    let sessions = root.path().join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let id = "12345678-1234-4321-9876-0123456789ab";
    let meta = |timestamp: &str, resumed: bool| {
        let mut payload = serde_json::json!({"id": id, "cli_version": "0.173.0"});
        if resumed {
            payload["history_base"] = serde_json::json!({"rollout": "earlier"});
        }
        serde_json::json!({"type": "session_meta", "timestamp": timestamp, "payload": payload})
    };
    let usage = |timestamp: &str, input: u64| {
        serde_json::json!({
            "type": "event_msg", "timestamp": timestamp,
            "payload": {"type": "token_count", "info": {"total_token_usage": {
                "input_tokens": input, "output_tokens": 1
            }}},
        })
    };
    let rollout = |name: &str, records: [serde_json::Value; 3]| {
        let text: String = records
            .iter()
            .map(|record| {
                format!(
                    "{record}
"
                )
            })
            .collect();
        fs::write(sessions.join(name), text).unwrap();
    };
    rollout(
        "rollout-first.jsonl",
        [
            meta("2026-12-01T10:00:00Z", false),
            usage("2026-12-01T10:00:01Z", 10),
            usage("2026-12-01T10:00:02Z", 25),
        ],
    );
    // A resumed rollout of the same thread carries its total on from 25.
    rollout(
        "rollout-second.jsonl",
        [
            meta("2026-12-02T10:00:00Z", true),
            usage("2026-12-02T10:00:01Z", 25),
            usage("2026-12-02T10:00:02Z", 40),
        ],
    );
    let imported = Command::new(env!("CARGO_BIN_EXE_adk"))
        .arg("--data-dir")
        .arg(root.path())
        .args(["observe-codex", "--sessions-dir"])
        .arg(&sessions)
        .output()
        .unwrap();
    assert!(imported.status.success(), "{imported:?}");

    let dashboard = Dashboard::start(root.path(), false);
    let page = dashboard.get_data("/api/v1/dashboard");
    // The last total Codex reported, the first 10 tokens of the new thread included.
    assert_eq!(page["totals"]["input_tokens"], "40", "{page}");
    assert_eq!(page["totals"]["output_tokens"], "1", "{page}");

    // A repeated request is answered from the cache until a new event arrives.
    assert_eq!(dashboard.get_data("/api/v1/dashboard"), page);
    rollout(
        "rollout-third.jsonl",
        [
            meta("2026-12-03T10:00:00Z", true),
            usage("2026-12-03T10:00:01Z", 40),
            usage("2026-12-03T10:00:02Z", 55),
        ],
    );
    let imported = Command::new(env!("CARGO_BIN_EXE_adk"))
        .arg("--data-dir")
        .arg(root.path())
        .args(["observe-codex", "--sessions-dir"])
        .arg(&sessions)
        .output()
        .unwrap();
    assert!(imported.status.success(), "{imported:?}");
    let page = dashboard.get_data("/api/v1/dashboard");
    assert_eq!(page["totals"]["input_tokens"], "55", "{page}");
}

#[test]
fn a_version_one_store_is_upgraded_and_reads_the_same_as_a_fresh_one() {
    let bin = env!("CARGO_BIN_EXE_adk");
    let temp = TempDir::new().unwrap();
    let demo = include_str!("../dashboard/demo.jsonl");

    let old = temp.path().join("old");
    fs::create_dir_all(&old).unwrap();
    {
        let database = rusqlite::Connection::open(old.join("observer.sqlite3")).unwrap();
        database
            .execute_batch(
                "PRAGMA page_size = 4096;
                 CREATE TABLE events (
                     sequence INTEGER PRIMARY KEY,
                     event_id TEXT NOT NULL UNIQUE,
                     payload TEXT NOT NULL
                 ) STRICT;
                 PRAGMA application_id = 1094994737;
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        for line in demo.lines() {
            let event: Value = serde_json::from_str(line).unwrap();
            database
                .execute(
                    "INSERT INTO events (event_id, payload) VALUES (?1, ?2)",
                    rusqlite::params![event["event_id"].as_str().unwrap(), line],
                )
                .unwrap();
        }
    }
    // A read-only command upgrades the store before it reads.
    let status = Command::new(bin)
        .arg("--data-dir")
        .arg(&old)
        .arg("status")
        .output()
        .unwrap();
    success(status.clone());
    let status: Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(status["events"], demo.lines().count());
    let version: i32 = rusqlite::Connection::open(old.join("observer.sqlite3"))
        .unwrap()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 2);

    let fresh = temp.path().join("fresh");
    let input = temp.path().join("events.jsonl");
    fs::write(&input, demo).unwrap();
    success(
        Command::new(bin)
            .arg("--data-dir")
            .arg(&fresh)
            .arg("setup")
            .output()
            .unwrap(),
    );
    success(
        Command::new(bin)
            .arg("--data-dir")
            .arg(&fresh)
            .args(["observe", "--input"])
            .arg(&input)
            .output()
            .unwrap(),
    );

    let upgraded = Dashboard::start(&old, false);
    let created = Dashboard::start(&fresh, false);
    for path in [
        "/api/v1/dashboard",
        "/api/v1/dashboard?errors_only=true&include_sessions=true",
        "/api/v1/dashboard?q=demo",
        "/api/v1/sessions?order=events",
    ] {
        assert_eq!(upgraded.get_data(path), created.get_data(path), "{path}");
    }
    let mut context = [
        upgraded.get_data("/api/v1/context"),
        created.get_data("/api/v1/context"),
    ];
    for page in &mut context {
        page.as_object_mut().unwrap().remove("bytes_used");
        page.as_object_mut().unwrap().remove("revision");
    }
    assert_eq!(context[0], context[1]);
    assert!(!context[0]["sources"].as_array().unwrap().is_empty());
}

#[test]
fn session_analysis_reports_what_codex_establishes_and_nothing_more() {
    let root = TempDir::new().unwrap();
    let sessions = root.path().join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let id = "12345678-1234-4321-9876-0123456789ab";
    let records = [
        serde_json::json!({"type": "session_meta", "timestamp": "2026-12-01T10:00:00Z",
            "payload": {"id": id, "cli_version": "0.173.0"}}),
        serde_json::json!({"type": "event_msg", "timestamp": "2026-12-01T10:00:04Z",
            "payload": {"type": "token_count", "info": {"total_token_usage": {
                "input_tokens": 10, "output_tokens": 2}}}}),
        serde_json::json!({"type": "event_msg", "timestamp": "2026-12-01T10:01:04Z",
            "payload": {"type": "token_count", "info": {"total_token_usage": {
                "input_tokens": 25, "output_tokens": 5}}}}),
    ];
    let text: String = records.iter().map(|record| format!("{record}\n")).collect();
    fs::write(sessions.join("rollout-first.jsonl"), text).unwrap();
    let imported = Command::new(env!("CARGO_BIN_EXE_adk"))
        .arg("--data-dir")
        .arg(root.path())
        .args(["observe-codex", "--sessions-dir"])
        .arg(&sessions)
        .output()
        .unwrap();
    assert!(imported.status.success(), "{imported:?}");

    let dashboard = Dashboard::start(root.path(), false);
    // The adapter stores a digest of the thread ID, never the ID itself.
    let listed = dashboard.get_data("/api/v1/sessions");
    let session = listed["sessions"][0]["id"].as_str().unwrap().to_owned();
    assert_ne!(session, id);
    let url = format!("/api/v1/sessions/analysis?adapter=codex&session={session}");
    let page = dashboard.get_data(&url);
    assert_eq!(page["session"]["id"], session, "{page}");
    assert_eq!(page["truncated"], false);
    // The thread opened at zero, so every reported token counts; Codex names no model.
    let totals = &page["resources"]["totals"];
    assert_eq!(totals["input_tokens"]["value"], "25", "{page}");
    assert_eq!(totals["output_tokens"]["value"], "5", "{page}");
    assert_eq!(totals["input_tokens"]["missing_baselines"], 0);
    assert_eq!(page["resources"]["models"][0]["model"], Value::Null);
    // Time is what the records say: one session record and two usage reports a minute apart.
    assert_eq!(page["time"]["span_milliseconds"], 64_000);
    assert_eq!(page["time"]["usage_instants"], 2);
    assert_eq!(page["time"]["longest_gaps"][0]["milliseconds"], 60_000);
    assert_eq!(page["time"]["durations"], serde_json::json!([]));
    assert_eq!(page["health"]["state"], "qualified");
    let codes: Vec<&str> = page["health"]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| finding["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        ["partial_coverage", "model_unreported", "lifecycle_unknown"]
    );
    // Answered from the cache while the store is unchanged.
    assert_eq!(dashboard.get_data(&url), page);

    for (path, status) in [
        ("/api/v1/sessions/analysis?adapter=codex", "400"),
        (
            "/api/v1/sessions/analysis?adapter=codex&session=bad%20id",
            "400",
        ),
        (
            "/api/v1/sessions/analysis?adapter=codex&session=x&project=a%2Fb",
            "400",
        ),
        (
            "/api/v1/sessions/analysis?adapter=codex&session=x&limit=9",
            "400",
        ),
    ] {
        let (head, _) = dashboard.request("GET", path, &dashboard.host, &dashboard.authorization());
        assert!(
            head.starts_with(&format!("HTTP/1.1 {status}")),
            "{path}: {head}"
        );
    }
    let (head, _) = dashboard.request("GET", &url, &dashboard.host, "");
    assert!(head.starts_with("HTTP/1.1 401"), "{head}");
}

#[test]
fn session_analysis_of_the_demo_lists_measured_durations_by_event_kind() {
    let root = TempDir::new().unwrap();
    let dashboard = Dashboard::start(root.path(), true);
    let page =
        dashboard.get_data("/api/v1/sessions/analysis?adapter=demo&session=observer-dashboard");
    assert_eq!(page["session"]["status"], "COMPLETED", "{page}");
    let durations = &page["time"]["durations"][0];
    assert_eq!(durations["kind"], "agent.tool.completed");
    assert_eq!(durations["counted"], 2);
    // The demo reports usage without a model: that is the only qualification.
    assert_eq!(page["health"]["state"], "qualified", "{page}");
    assert_eq!(
        page["health"]["findings"],
        serde_json::json!([{"code": "model_unreported", "count": 2}])
    );
    let missing = dashboard.get_data(
        "/api/v1/sessions/analysis?adapter=demo&session=observer-dashboard&project=other",
    );
    assert_eq!(missing["session"], Value::Null);
}
