//! Session analysis (ADK3-132): the time, resources and health of one session, told only as far
//! as its source events establish them.
//!
//! Every read goes through the `facts_session` index, so it touches the rows of one session and
//! never the rest of the store, and it reads at most `MAX_ANALYSED_EVENTS` of them, oldest
//! first; a longer session is reported as truncated rather than read whole.
//!
//! What no source reports stays unknown: the adapters record when usage was reported and when a
//! session was seen, not when a turn or a tool call started and ended, so active time is never
//! derived from the gaps between signals.

use super::{
    BTreeMap, Connection, CounterSnapshot, OffsetDateTime, OpenFlags, Path, Qualification, Reading,
    Result, Rfc3339, Session, Usage, UsageStats, apply_snapshots, lifecycle, open, params, text,
    usage_metric,
};

/// The most events of one session an analysis reads.
const MAX_ANALYSED_EVENTS: i64 = 20_000;
/// The longest gaps between signals that an analysis lists.
const MAX_GAPS: usize = 5;
/// The most models an analysis splits usage by; the rest are reported as truncated.
const MAX_MODELS: usize = 20;
/// The most event kinds an analysis lists durations for.
const MAX_DURATION_KINDS: usize = 20;

#[derive(serde::Serialize)]
pub struct SessionAnalysis {
    session: Option<Session>,
    /// Events read for the analysis, at most `limit`.
    analysed_events: u64,
    limit: i64,
    /// The session has more events than were read: everything below covers only the oldest.
    truncated: bool,
    time: Time,
    resources: Resources,
    health: Health,
}

#[derive(Default, serde::Serialize)]
struct Time {
    /// Milliseconds from the first to the last signal: when the session was seen, not how
    /// long it worked.
    span_milliseconds: Option<i64>,
    /// Distinct instants at which the session produced any event.
    signal_instants: u64,
    /// The longest silences between consecutive signals, longest first. What happened inside
    /// one is unknown: the source reported nothing then.
    longest_gaps: Vec<Gap>,
    /// Distinct instants at which usage was reported, with the first and the last.
    usage_instants: u64,
    first_usage: Option<String>,
    last_usage: Option<String>,
    /// Durations that events themselves measured or reported, by event kind.
    durations: Vec<Durations>,
    durations_truncated: bool,
}

#[derive(serde::Serialize)]
struct Gap {
    from: String,
    to: String,
    milliseconds: i64,
}

#[derive(serde::Serialize)]
struct Durations {
    kind: String,
    /// Durations that were measured or reported, and so are summed.
    counted: u64,
    /// Estimated or inferred durations, left out of the sum.
    excluded: u64,
    total_milliseconds: Option<f64>,
    longest_milliseconds: Option<f64>,
}

#[derive(Default, serde::Serialize)]
struct Resources {
    totals: BTreeMap<String, Usage>,
    /// Usage per model; a `null` model is usage whose source named none.
    models: Vec<ModelUsage>,
    models_truncated: bool,
}

#[derive(serde::Serialize)]
struct ModelUsage {
    model: Option<String>,
    usage: BTreeMap<String, Usage>,
}

#[derive(serde::Serialize)]
struct Health {
    /// `attention` when an event failed or counters contradict each other, `qualified` when
    /// something is unknown or partial, `clear` when nothing is.
    state: &'static str,
    errors: u64,
    findings: Vec<Finding>,
}

#[derive(serde::Serialize)]
struct Finding {
    code: &'static str,
    count: u64,
}

pub fn session_analysis(
    path: &Path,
    adapter: &str,
    session: &str,
    project: Option<&str>,
) -> Result<SessionAnalysis> {
    let mut database = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let snapshot = database.transaction()?;
    analyse(&snapshot, adapter, session, project, MAX_ANALYSED_EVENTS)
}

fn header(
    database: &Connection,
    adapter: &str,
    session: &str,
    project: Option<&str>,
) -> Result<Option<Session>> {
    let (events, last_sequence, first, last, owner): (
        i64,
        Option<i64>,
        Option<String>,
        Option<String>,
        _,
    ) = database
        .prepare_cached(
            "SELECT count(*), max(sequence), min(instant), max(instant), max(project)
             FROM facts WHERE session = ?1 AND adapter = ?2 AND (?3 IS NULL OR project IS ?3)",
        )?
        .query_row(params![session, adapter, project], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?;
    let (Some(last_sequence), Some(first), Some(last)) = (last_sequence, first, last) else {
        return Ok(None);
    };
    let latest: Option<(Option<String>, Option<String>)> = {
        use rusqlite::OptionalExtension;
        database
            .prepare_cached(
                "SELECT kind, status FROM facts
                 WHERE session = ?1 AND adapter = ?2 AND (?3 IS NULL OR project IS ?3)
                   AND kind IN ('agent.session.completed', 'agent.session.failed',
                                'agent.session.interrupted', 'agent.session.started')
                 ORDER BY instant DESC, sequence DESC LIMIT 1",
            )?
            .query_row(params![session, adapter, project], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?
    };
    let (kind, outcome) = latest.unwrap_or_default();
    Ok(Some(Session {
        id: session.to_owned(),
        adapter: adapter.to_owned(),
        project: owner,
        events,
        last_sequence,
        first_signal: first,
        last_signal: last,
        status: lifecycle(kind.as_deref(), outcome.as_deref()),
    }))
}

fn analyse(
    database: &Connection,
    adapter: &str,
    session: &str,
    project: Option<&str>,
    limit: i64,
) -> Result<SessionAnalysis> {
    let header = header(database, adapter, session, project)?;
    let mut statement = database.prepare_cached(
        "SELECT sequence, kind, instant, stamp, metric, value, provenance, coverage, semantics,
                counter, status, model, day
         FROM facts WHERE session = ?1 AND adapter = ?2 AND (?3 IS NULL OR project IS ?3)
         ORDER BY instant, sequence LIMIT ?4",
    )?;
    let mut rows = statement.query(params![session, adapter, project, limit])?;

    let mut usage = UsageStats {
        by_model: true,
        ..UsageStats::default()
    };
    let mut snapshots = Vec::new();
    let mut analysed = 0_u64;
    let mut errors = 0_u64;
    let mut unattributed = 0_u64;
    let mut partial_readings = 0_u64;
    let mut time = Time::default();
    let mut first_at: Option<OffsetDateTime> = None;
    let mut previous: Option<(String, OffsetDateTime)> = None;
    let mut gaps = Vec::new();
    let mut last_usage: Option<String> = None;
    let mut durations: BTreeMap<String, (u64, u64, Option<f64>, Option<f64>)> = BTreeMap::new();
    while let Some(row) = rows.next()? {
        analysed += 1;
        let kind = text(row, 1)?.unwrap_or_default();
        let instant: String = row.get(2)?;
        let stamp: String = row.get(3)?;
        let at = OffsetDateTime::parse(&stamp, &Rfc3339)?;
        first_at.get_or_insert(at);
        let status = text(row, 10)?;
        if status == Some("error") || kind == "agent.session.failed" {
            errors += 1;
        }
        match &previous {
            Some((seen, _)) if *seen == instant => {}
            _ => {
                time.signal_instants += 1;
                if let Some((seen, before)) = previous.take() {
                    gaps.push(Gap {
                        from: seen,
                        to: instant.clone(),
                        milliseconds: milliseconds(at - before),
                    });
                }
                previous = Some((instant.clone(), at));
            }
        }
        if kind == "agent.usage.reported" && last_usage.as_deref() != Some(&instant) {
            time.usage_instants += 1;
            if time.first_usage.is_none() {
                time.first_usage = Some(instant.clone());
            }
            last_usage = Some(instant.clone());
        }
        let Some(metric) = text(row, 4)? else {
            continue;
        };
        let provenance = text(row, 6)?.ok_or("stored measurement has no provenance")?;
        let trusted = matches!(provenance, "MEASURED" | "REPORTED");
        let value = text(row, 5)?;
        if metric == "duration" {
            let Some(milliseconds) = value.and_then(|value| value.parse::<f64>().ok()) else {
                continue;
            };
            if !durations.contains_key(kind) && durations.len() == MAX_DURATION_KINDS {
                time.durations_truncated = true;
                continue;
            }
            let entry = durations.entry(kind.to_owned()).or_default();
            if trusted {
                entry.0 += 1;
                entry.2 = Some(entry.2.unwrap_or(0.0) + milliseconds);
                entry.3 = Some(
                    entry
                        .3
                        .map_or(milliseconds, |longest| longest.max(milliseconds)),
                );
            } else {
                entry.1 += 1;
            }
            continue;
        }
        let Some(value) = value.and_then(|value| value.parse::<u64>().ok()) else {
            continue;
        };
        if !usage_metric(metric) {
            continue;
        }
        let complete = text(row, 7)? == Some("complete");
        let model = text(row, 11)?;
        let semantics = text(row, 8)?;
        let inferred_baseline = provenance == "INFERRED" && semantics == Some("CUMULATIVE_COUNTER");
        if !inferred_baseline {
            partial_readings += u64::from(!complete);
            unattributed += u64::from(trusted && model.is_none());
        }
        if semantics == Some("CUMULATIVE_COUNTER") {
            snapshots.push(CounterSnapshot {
                time: at,
                sequence: row.get(0)?,
                source: adapter.to_owned(),
                id: text(row, 9)?.unwrap_or_default().to_owned(),
                metric: metric.to_owned(),
                value,
                provenance: provenance.to_owned(),
                complete,
                selected: true,
                day: text(row, 12)?.map(str::to_owned),
                model: model.map(str::to_owned),
            });
        } else {
            let reading = Reading {
                delta: matches!(semantics, None | Some("DELTA_COUNTER")).then_some(value),
                complete,
                ..Reading::default()
            };
            usage.add(metric, None, adapter, model, reading, provenance);
        }
    }
    time.last_usage = last_usage;
    if let (Some(first), Some((_, last))) = (first_at, &previous) {
        time.span_milliseconds = Some(milliseconds(*last - first));
    }
    gaps.sort_by(|left, right| right.milliseconds.cmp(&left.milliseconds));
    gaps.retain(|gap| gap.milliseconds > 0);
    gaps.truncate(MAX_GAPS);
    time.longest_gaps = gaps;
    time.durations = durations
        .into_iter()
        .map(|(kind, (counted, excluded, total, longest))| Durations {
            kind,
            counted,
            excluded,
            total_milliseconds: total,
            longest_milliseconds: longest,
        })
        .collect();

    apply_snapshots(&mut usage, snapshots);
    let total_events = header.as_ref().map_or(0, |session| session.events);
    let truncated = i64::try_from(analysed).unwrap_or(i64::MAX) < total_events;
    let mut qualification = Qualification::default();
    let mut excluded = 0;
    for total in usage.totals.values() {
        qualification.missing_baselines += total.qualification.missing_baselines;
        qualification.resets += total.qualification.resets;
        qualification.decreases += total.qualification.decreases;
        qualification.ambiguous += total.qualification.ambiguous;
        excluded += total.excluded;
    }
    let models_truncated = usage.models.len() > MAX_MODELS;
    let models = usage
        .models
        .into_iter()
        .take(MAX_MODELS)
        .map(|(model, metrics)| ModelUsage {
            model,
            usage: metrics
                .into_iter()
                .map(|(metric, total)| (metric, total.into()))
                .collect(),
        })
        .collect();
    let resources = Resources {
        totals: usage
            .totals
            .into_iter()
            .map(|(metric, total)| (metric, total.into()))
            .collect(),
        models,
        models_truncated,
    };

    let status = header.as_ref().map_or("UNKNOWN", |session| session.status);
    let not_read = u64::try_from(total_events)
        .unwrap_or(0)
        .saturating_sub(analysed);
    let findings: Vec<Finding> = [
        ("failed", u64::from(status == "FAILED")),
        ("errors", errors),
        ("decreases", qualification.decreases),
        ("ambiguous", qualification.ambiguous),
        ("interrupted", u64::from(status == "INTERRUPTED")),
        ("resets", qualification.resets),
        ("missing_baselines", qualification.missing_baselines),
        ("excluded_readings", excluded),
        ("partial_coverage", partial_readings),
        ("model_unreported", unattributed),
        (
            "lifecycle_unknown",
            u64::from(header.is_some() && status == "UNKNOWN"),
        ),
        ("truncated", not_read),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .map(|(code, count)| Finding { code, count })
    .collect();
    let attention = findings.iter().any(|finding| {
        matches!(
            finding.code,
            "failed" | "errors" | "decreases" | "ambiguous"
        )
    });
    let state = if attention {
        "attention"
    } else if findings.is_empty() {
        "clear"
    } else {
        "qualified"
    };
    Ok(SessionAnalysis {
        session: header,
        analysed_events: analysed,
        limit,
        truncated,
        time,
        resources,
        health: Health {
            state,
            errors,
            findings,
        },
    })
}

fn milliseconds(span: time::Duration) -> i64 {
    i64::try_from(span.whole_milliseconds())
        .unwrap_or(i64::MAX)
        .max(0)
}

#[cfg(test)]
#[path = "analysis_tests.rs"]
mod tests;
