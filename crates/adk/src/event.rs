use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::Result;

#[derive(Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    schema_version: u32,
    pub event_id: String,
    event_type: String,
    timestamp: String,
    received_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    task_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trace_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    span_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_span_id: Option<String>,
    source: Source,
    attributes: Attributes,
    measurement: Measurement,
}

#[derive(Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Source {
    adapter: String,
    adapter_version: String,
}

#[derive(Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Attributes {
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<String>,
}

#[derive(Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Measurement {
    provenance: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    metric: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<serde_json::Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    coverage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    semantics: Option<Semantics>,
    #[serde(skip_serializing_if = "Option::is_none")]
    counter_id: Option<String>,
}

#[derive(Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Semantics {
    DeltaCounter,
    CumulativeCounter,
    Gauge,
    Duration,
}

impl Event {
    pub fn matches_replay(&self, mut stored: Self) -> bool {
        stored.received_at.clone_from(&self.received_at);
        self == &stored
    }

    /// Claude Code copies earlier messages into the transcript of a resumed or forked
    /// session. The copy reports the same API response under another session, so it is the
    /// same observation and must not be counted twice.
    pub fn matches_copy(&self, mut stored: Self) -> bool {
        if self.source.adapter != "claude-code" {
            return false;
        }
        stored.received_at.clone_from(&self.received_at);
        stored.project_id.clone_from(&self.project_id);
        stored.session_id.clone_from(&self.session_id);
        stored.agent_id.clone_from(&self.agent_id);
        self == &stored
    }
}

pub fn decode(content: &[u8]) -> Result<Event> {
    // Decode errors can contain source field names or values.
    let event: Event = serde_json::from_slice(content).map_err(|_| "invalid event envelope")?;
    if event.schema_version != 1 {
        return Err("unsupported event schema version".into());
    }
    if !valid_event_type(&event.event_type) {
        return Err("invalid event type".into());
    }
    for timestamp in [&event.timestamp, &event.received_at] {
        if timestamp.len() > 64 || OffsetDateTime::parse(timestamp, &Rfc3339).is_err() {
            return Err("invalid event timestamp".into());
        }
    }
    let mandatory_ids = [
        event.event_id.as_str(),
        event.source.adapter.as_str(),
        event.source.adapter_version.as_str(),
    ];
    let optional_ids = [
        event.project_id.as_deref(),
        event.session_id.as_deref(),
        event.agent_id.as_deref(),
        event.task_id.as_deref(),
        event.trace_id.as_deref(),
        event.span_id.as_deref(),
        event.parent_span_id.as_deref(),
        event.attributes.provider.as_deref(),
        event.attributes.model.as_deref(),
        event.measurement.method.as_deref(),
        event.measurement.counter_id.as_deref(),
    ];
    if !mandatory_ids
        .into_iter()
        .chain(optional_ids.into_iter().flatten())
        .all(valid_id)
    {
        return Err("invalid event identifier".into());
    }
    if let Some(status) = event.attributes.status.as_deref()
        && !matches!(status, "ok" | "error" | "cancelled" | "unknown")
    {
        return Err("invalid event status".into());
    }
    event.measurement.validate()?;
    Ok(event)
}

pub fn valid_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    id.len() <= 128
        && bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
}

pub fn valid_event_type(kind: &str) -> bool {
    let Some((namespace, name)) = kind.split_once('.') else {
        return false;
    };
    kind.len() <= 96
        && namespace
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_lowercase)
        && namespace
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && name.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-".contains(&byte)
                })
        })
}

impl Measurement {
    fn validate(&self) -> Result<()> {
        if !matches!(
            self.provenance.as_str(),
            "MEASURED" | "REPORTED" | "ESTIMATED" | "INFERRED" | "UNKNOWN"
        ) {
            return Err("invalid measurement provenance".into());
        }
        let expected_unit = match self.metric.as_deref() {
            None => None,
            Some(
                "input_tokens"
                | "output_tokens"
                | "cached_tokens"
                | "reasoning_tokens"
                | "cache_creation_tokens"
                | "cache_read_tokens",
            ) => Some("tokens"),
            Some("requests" | "retry_count") => Some("count"),
            Some("duration") => Some("milliseconds"),
            Some("cost") => Some("USD"),
            _ => return Err("invalid metric".into()),
        };
        if let Some(unit) = self.unit.as_deref()
            && Some(unit) != expected_unit
        {
            return Err("measurement unit does not match metric".into());
        }
        if let Some(coverage) = self.coverage.as_deref()
            && !matches!(coverage, "complete" | "partial" | "unknown")
        {
            return Err("invalid measurement coverage".into());
        }
        match self.semantics {
            Some(Semantics::CumulativeCounter)
                if self.counter_id.is_none()
                    || !matches!(expected_unit, Some("tokens" | "count"))
                    || self.value.is_none() =>
            {
                return Err(
                    "cumulative counters require a series identifier and an integer value".into(),
                );
            }
            Some(Semantics::CumulativeCounter) => {}
            _ if self.counter_id.is_some() => {
                return Err("counter identifier requires cumulative semantics".into());
            }
            _ => {}
        }
        if let Some(value) = &self.value {
            if self.provenance == "UNKNOWN"
                || self.metric.is_none()
                || self.unit.is_none()
                || self.method.is_none()
                || self.coverage.is_none()
            {
                return Err(
                    "measurement value requires provenance, metric, unit, method and coverage"
                        .into(),
                );
            }
            if matches!(expected_unit, Some("tokens" | "count")) && !value.is_u64() {
                return Err("token and count measurements must be nonnegative integers".into());
            }
            if value.as_f64().is_some_and(|number| number < 0.0) {
                return Err("measurement value must be nonnegative".into());
            }
        }
        Ok(())
    }
}
