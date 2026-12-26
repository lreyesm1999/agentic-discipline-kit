//! The console over a real connection, against v2's.

use crate::common::Builder;
use crate::differential::run;
use adk_assurance_plane::console;
use adk_assurance_plane::record::record;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;

fn exchange(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the console listens");
    stream.write_all(request.as_bytes()).expect("it reads");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("it answers");
    answer
}

fn start(root: &Path) -> u16 {
    let listener = console::bind(0).expect("a free port");
    let port = listener.local_addr().expect("an address").port();
    let root = root.to_path_buf();
    // It listens until the tests end.
    std::thread::spawn(move || console::serve(&listener, &root));
    port
}

/// The `console` step: status, headers and body of each request.
pub fn ask(root: &Path, requests: &Value) -> Value {
    let port = start(root);
    let requests = requests.as_array().expect("requests").iter();
    let answers = requests.map(|request| {
        let said = |index: usize| request[index].as_str().unwrap_or_default();
        let host = request[2].as_str().map_or(String::new(), |host| {
            format!("Host: {}\r\n", host.replace("{port}", &port.to_string()))
        });
        let text = format!("{} {} HTTP/1.1\r\n{host}\r\n", said(0), said(1));
        let answer = exchange(port, &text);
        let (head, body) = answer.split_once("\r\n\r\n").expect("a head");
        let mut lines = head.split("\r\n");
        let status = lines.next().expect("a status").split(' ').nth(1);
        let status: u64 = status.expect("a number").parse().expect("a number");
        if status != 200 {
            return json!([status]);
        }
        let mut headers = record([]);
        for line in lines {
            let (name, value) = line.split_once(": ").expect("a header");
            if name != "Connection" {
                headers.insert(name.to_lowercase(), value.into());
            }
        }
        json!([status, headers, body])
    });
    answers.collect()
}

#[test]
fn the_console_shows_the_project_and_nothing_else() {
    let mut s = Builder::default();
    let here = "127.0.0.1:{port}";
    let requests = json!([
        ["GET", "/", here],
        ["GET", "/app.css", "localhost:{port}"],
        ["GET", "/app.js?v=1", here],
        ["GET", "/api/status", here],
        ["GET", "/api/timeline?limit=1", here],
        ["GET", "/api/assurance", here],
        ["GET", "/api/status/", here],
        ["GET", "/../app.py", here],
        ["GET", "/", null],
        ["GET", "/", "127.0.0.1"],
        ["GET", "/api/status", "example.invalid:{port}"],
        ["POST", "/api/status", here],
        ["HEAD", "/", here],
    ]);
    let healthy = s.step(json!({"do": "console", "requests": requests}));
    s.step(json!({"do": "schema", "version": "9"}));
    let broken = s.step(json!({"do": "console", "requests": [["GET", "/api/status", here]]}));
    let results = run("console", s);
    let statuses: Vec<u64> = results[healthy]["ok"]
        .as_array()
        .expect("answers")
        .iter()
        .map(|answer| answer[0].as_u64().expect("a status"))
        .collect();
    assert_eq!(
        statuses,
        [
            200, 200, 200, 200, 200, 200, 404, 404, 403, 403, 403, 501, 501
        ]
    );
    assert_eq!(results[broken]["ok"], json!([[503]]));
}

#[test]
fn a_silent_or_broken_connection_does_not_stop_the_console() {
    let port = start(Path::new("."));
    let _silent = TcpStream::connect(("127.0.0.1", port)).expect("the console listens");
    for broken in [
        "\r\n\r\n",
        "GET /\r\n\r\n",
        "GET / HTTP/2\r\n\r\n",
        "GET / HTTP/1.1 more\r\n\r\n",
    ] {
        assert!(exchange(port, broken).starts_with("HTTP/1.0 400 "));
    }
    let page = format!("GET / HTTP/1.1\r\nhost: localhost:{port}\r\nHost: other\r\n\r\n");
    assert!(exchange(port, &page).starts_with("HTTP/1.0 200 OK\r\n"));
}
