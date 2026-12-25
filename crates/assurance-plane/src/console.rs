//! `console.py`: a page on this machine that reads the project and cannot change it.
//!
//! The answers have the status, the type, the security headers and the body of v2's. The
//! names of the server and the date are not sent, an error has a line of text instead of a
//! page, and every connection has its own thread and a time limit, so that one that stays
//! silent does not stop the others.

use crate::plane::Plane;
use crate::{Record, Result, api};
use adk_assurance::json::encode;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

/// The most bytes of a request that are read.
const LONGEST: u64 = 65_536;
const PATIENCE: Duration = Duration::from_secs(10);

/// An answer, before it is written to the connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub mime: &'static str,
    pub body: String,
}

fn failure(status: u16, reason: &str) -> Response {
    Response {
        status,
        mime: "text/plain",
        body: format!("{reason}\n"),
    }
}

fn read(root: &Path, operation: &str) -> Result<Record> {
    api::call(&mut Plane::open(root)?, operation, &Record::new(), false)
}

/// What a request gets. Another `host` than this machine is refused, so that no page of the
/// web can read the project through the browser.
pub fn respond(root: &Path, port: u16, method: &str, target: &str, host: Option<&str>) -> Response {
    if method != "GET" {
        return failure(501, "Unsupported method");
    }
    let here = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !host.is_some_and(|host| here.iter().any(|one| one == host)) {
        return failure(403, "Forbidden");
    }
    let page = |mime: &'static str, body: &str| Response {
        status: 200,
        mime,
        body: body.to_owned(),
    };
    let route = target.split('?').next().unwrap_or_default();
    let operation = match route {
        "/" => return page("text/html", include_str!("console/index.html")),
        "/app.css" => return page("text/css", include_str!("console/app.css")),
        "/app.js" => return page("text/javascript", include_str!("console/app.js")),
        "/api/status" => "status",
        "/api/timeline" => "timeline",
        "/api/assurance" => "assurance_status",
        _ => return failure(404, "Not Found"),
    };
    match read(root, operation) {
        Ok(answer) => page("application/json", &encode(&Value::Object(answer))),
        // The reason stays here: it may name what the project does not publish.
        Err(_) => failure(503, "Project state unavailable"),
    }
}

/// `server`: port 0 takes a free one.
pub fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
}

/// `serve_forever`, on a listener of [`bind`].
pub fn serve(listener: &TcpListener, root: &Path) -> std::io::Result<()> {
    let port = listener.local_addr()?.port();
    loop {
        // A connection that is gone before it is accepted concerns nobody else. The pause is
        // for a machine that has no more files to open.
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let root = root.to_path_buf();
        std::thread::spawn(move || answer(&stream, &root, port));
    }
}

fn answer(stream: &TcpStream, root: &Path, port: u16) -> std::io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let response = match head(stream)? {
        Some((method, target, host)) => respond(root, port, &method, &target, host.as_deref()),
        None => failure(400, "Bad request"),
    };
    let reason = match response.status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        501 => "Not Implemented",
        _ => "Service Unavailable",
    };
    let head = format!(
        "HTTP/1.0 {} {reason}\r\n\
         Content-Type: {}; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'self'; frame-ancestors 'none'; base-uri 'none'\r\n\
         Connection: close\r\n\r\n",
        response.status,
        response.mime,
        response.body.len()
    );
    let mut stream = stream;
    stream.write_all(head.as_bytes())?;
    stream.write_all(response.body.as_bytes())?;
    stream.flush()
}

/// The method, the target and the first `Host` of a request.
type Head = (String, String, Option<String>);

/// What a request asks for, or nothing when it is not one.
fn head(stream: &TcpStream) -> std::io::Result<Option<Head>> {
    let mut lines = BufReader::new(stream.take(LONGEST));
    let mut line = String::new();
    lines.read_line(&mut line)?;
    let words: Vec<&str> = line.split_whitespace().collect();
    let [method, target, version] = words[..] else {
        return Ok(None);
    };
    if !version.starts_with("HTTP/1.") {
        return Ok(None);
    }
    let (method, target) = (method.to_owned(), target.to_owned());
    let mut host = None;
    loop {
        line.clear();
        // The end of the text without an empty line is a request that was cut.
        if lines.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let text = line.trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            return Ok(Some((method, target, host)));
        }
        if let Some((name, value)) = text.split_once(':')
            && name.eq_ignore_ascii_case("host")
            && host.is_none()
        {
            host = Some(value.trim().to_owned());
        }
    }
}
