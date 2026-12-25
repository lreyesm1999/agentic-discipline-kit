//! `quality.py`: the configured commands of a project, their metrics and thresholds.
//!
//! The configuration comes already validated (`validation.load_quality_config`), so what
//! its schema requires is taken as given.

use crate::clock::round;
use crate::error::{GateError, Result};
use crate::files;
use crate::json::{Json, Refusal, dict, list, loads, show};
use crate::pattern::{IGNORECASE, MULTILINE, Pattern, characters};
use crate::process::{Ending, Run, run};
use crate::shell;
use crate::text::{self, tail};
use adk_assurance::json::py_float_repr;
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::path::Path;
use std::time::Instant;

/// How many characters of each stream a report keeps.
pub(crate) const KEPT: usize = 20_000;

#[derive(Debug, Clone, PartialEq)]
pub struct GateResult {
    pub name: String,
    pub required: bool,
    pub command: Value,
    pub exit_code: i64,
    /// `PASS`, `FAIL`, or `ERROR` when no verdict was reached.
    pub status: &'static str,
    pub duration_seconds: f64,
    pub metrics: Vec<(String, Json)>,
    pub threshold_failures: Vec<String>,
    pub stdout: String,
    pub stderr: String,
    pub error: Option<String>,
}

impl From<&GateResult> for Json {
    fn from(gate: &GateResult) -> Json {
        dict([
            ("name", (&gate.name).into()),
            ("required", Json::Bool(gate.required)),
            ("command", (&gate.command).into()),
            ("exit_code", Json::Int(gate.exit_code.into())),
            ("status", gate.status.into()),
            ("duration_seconds", Json::Float(gate.duration_seconds)),
            ("metrics", Json::Dict(gate.metrics.clone())),
            ("threshold_failures", list(&gate.threshold_failures)),
            ("stdout", (&gate.stdout).into()),
            ("stderr", (&gate.stderr).into()),
            ("error", gate.error.as_ref().map_or(Json::Null, Json::from)),
        ])
    }
}

fn crash<T>(message: &str) -> Result<T> {
    Err(GateError::Crash(message.to_owned()))
}

pub fn extract_metrics(text: &str, parser: Option<&Value>) -> Result<Vec<(String, Json)>> {
    let mut metrics = Vec::new();
    let Some(parser) = parser else {
        return Ok(metrics);
    };
    let empty = Map::new();
    let wanted = parser["metrics"].as_object().unwrap_or(&empty);
    let wanted = wanted
        .iter()
        .map(|(name, how)| (name, how.as_str().unwrap_or_default()));
    if parser["type"] == "regex" {
        let text = characters(text);
        for (name, pattern) in wanted {
            let pattern = Pattern::new(pattern, IGNORECASE | MULTILINE)
                .map_err(|error| GateError::Crash(format!("re.error: {error}")))?;
            let Some(found) = pattern.search(&text) else {
                continue;
            };
            if found.groups() == 0 {
                return crash("IndexError: no such group");
            }
            let Some(value) = found.group(&text, 1) else {
                return crash(
                    "TypeError: float() argument must be a string or a real number, not 'NoneType'",
                );
            };
            let value = text::float(&value).map_or(Json::Str(value), Json::Float);
            metrics.push((name.clone(), value));
        }
    } else if parser["type"] == "json" {
        let data = match loads(text) {
            Ok(loaded) => loaded.json,
            Err(Refusal::Syntax { .. }) => return Ok(metrics),
            Err(Refusal::Value(message)) => return Err(GateError::Other(message)),
        };
        for (name, dotted_path) in wanted {
            let step = |current, part| step(current, part);
            if let Some(value) = dotted_path.split('.').try_fold(&data, step) {
                metrics.push((name.clone(), value.clone()));
            }
        }
    }
    Ok(metrics)
}

/// `current[part]`, or `None` where the metric is left out.
fn step<'a>(current: &'a Json, part: &str) -> Option<&'a Json> {
    let Json::List(items) = current else {
        return current.get(part);
    };
    let index = text::index(part)?;
    let index = if index < 0 {
        items
            .len()
            .checked_sub(usize::try_from(index.unsigned_abs()).ok()?)?
    } else {
        usize::try_from(index).ok()?
    };
    items.get(index)
}

/// `float(metric)`; `None` where Python raises `TypeError` or `ValueError`.
fn number(metric: &Json) -> Result<Option<f64>> {
    let too_large = || crash("OverflowError: int too large to convert to float");
    Ok(match metric {
        Json::Bool(flag) => Some(f64::from(u8::from(*flag))),
        Json::Int(integer) => Some(*integer as f64),
        Json::Big(digits) => match digits.parse::<f64>() {
            Ok(float) if float.is_finite() => Some(float),
            _ => return too_large(),
        },
        Json::Float(float) => Some(*float),
        Json::Str(text) => text::float(text),
        Json::Null | Json::List(_) | Json::Dict(_) => None,
    })
}

/// Compares as Python does: an integer keeps its exact value.
fn compare(value: f64, limit: &Value) -> Option<Ordering> {
    let integer = limit.as_i64().map(i128::from);
    let integer = integer.or_else(|| limit.as_u64().map(i128::from));
    match integer {
        Some(integer) if value.abs() < 1e30 => {
            let whole = value.trunc();
            let order = (whole as i128).cmp(&integer);
            Some(order.then(value.partial_cmp(&whole)?))
        }
        _ => value.partial_cmp(&limit.as_f64()?),
    }
}

pub fn evaluate_thresholds(
    metrics: &[(String, Json)],
    thresholds: Option<&Value>,
) -> Result<Vec<String>> {
    let mut failures = Vec::new();
    for (metric, rule) in thresholds.and_then(Value::as_object).into_iter().flatten() {
        let Some((_, value)) = metrics.iter().find(|(name, _)| name == metric) else {
            failures.push(format!("{metric}=UNKNOWN"));
            continue;
        };
        let Some(value) = number(value)?.filter(|value| value.is_finite()) else {
            failures.push(format!("{metric}=INVALID"));
            continue;
        };
        for (key, sign, bad) in [
            ("min", "<", [Ordering::Less; 2]),
            ("max", ">", [Ordering::Greater; 2]),
            ("eq", "!=", [Ordering::Less, Ordering::Greater]),
        ] {
            if let Some(limit) = rule.get(key)
                && compare(value, limit).is_none_or(|order| bad.contains(&order))
            {
                let value = py_float_repr(value);
                failures.push(format!("{metric} {value} {sign} {}", show(limit)));
            }
        }
    }
    Ok(failures)
}

/// The words of a command written as one line or as a list.
pub(crate) fn command_parts(command: &Value, posix: bool) -> Result<Vec<String>> {
    match command {
        Value::String(line) => shell::split(line, posix),
        Value::Array(parts) => Ok(parts.iter().map(show).collect()),
        _ => Ok(Vec::new()),
    }
}

/// `run_gate`: one gate of a validated configuration, run in `folder`.
pub fn run_gate(gate: &Value, folder: &Path) -> Result<GateResult> {
    let started = Instant::now();
    let command = command_parts(&gate["command"], true)?;
    let default_limit = Value::from(900);
    let limit = gate.get("timeout_seconds").unwrap_or(&default_limit);
    let ending = run(&Run {
        command: &command,
        folder,
        seconds: limit.as_f64().unwrap_or(900.0),
        variables: &[],
        // Under an MCP server the input is the channel an agent speaks through.
        reads_input: false,
    })?;
    let mut result = GateResult {
        name: gate["name"].as_str().unwrap_or_default().to_owned(),
        required: gate
            .get("required")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        command: gate["command"].clone(),
        exit_code: 127,
        status: "ERROR",
        duration_seconds: 0.0,
        metrics: Vec::new(),
        threshold_failures: Vec::new(),
        stdout: String::new(),
        stderr: String::new(),
        error: None,
    };
    let output = match ending {
        Ending::NotStarted(reason) => {
            result.error = Some(reason);
            None
        }
        Ending::TimedOut(output) => {
            result.exit_code = 124;
            result.error = Some(format!("gate timed out after {} seconds", show(limit)));
            Some(output)
        }
        Ending::Exited(code, output) => {
            let combined = format!("{}\n{}", output.stdout, output.stderr);
            result.metrics = extract_metrics(&combined, gate.get("parser"))?;
            result.threshold_failures =
                evaluate_thresholds(&result.metrics, gate.get("thresholds"))?;
            result.exit_code = code;
            result.status = crate::verdict(code == 0 && result.threshold_failures.is_empty());
            Some(output)
        }
    };
    if let Some(output) = output {
        result.stdout = tail(&output.stdout, KEPT).to_owned();
        result.stderr = tail(&output.stderr, KEPT).to_owned();
    }
    result.duration_seconds = round(started.elapsed().as_secs_f64(), 3);
    Ok(result)
}

#[derive(Debug, Clone, PartialEq)]
pub struct QualityReport {
    pub project: String,
    pub artifacts_dir: String,
    pub results: Vec<GateResult>,
}

impl QualityReport {
    pub fn passed(&self) -> bool {
        let failed = |gate: &GateResult| gate.required && gate.status != "PASS";
        !self.results.iter().any(failed)
    }
}

impl From<&QualityReport> for Json {
    fn from(report: &QualityReport) -> Json {
        dict([
            ("project", (&report.project).into()),
            ("artifacts_dir", (&report.artifacts_dir).into()),
            ("status", crate::verdict(report.passed()).into()),
            ("results", list(&report.results)),
        ])
    }
}

/// `run_quality`: every gate of the validated `config`, from the folder it was read from.
pub fn run_quality(config: &Value, config_path: &Path) -> Result<QualityReport> {
    let config_path = files::resolve(config_path)?;
    let root = files::parent(&config_path);
    let text = |value: &Value, key: &str, missing: &str| {
        let text = value.get(key).and_then(Value::as_str);
        text.unwrap_or(missing).to_owned()
    };
    let gates = config["gates"].as_array().into_iter().flatten();
    let results = gates.map(|gate| {
        let folder = root.join(text(gate, "working_directory", "."));
        run_gate(gate, &files::path(&files::show(&folder)))
    });
    Ok(QualityReport {
        results: results.collect::<Result<_>>()?,
        project: text(config, "project", ""),
        artifacts_dir: text(config, "artifacts_dir", "artifacts"),
    })
}
