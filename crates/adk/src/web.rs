use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get};
use serde::{Deserialize, Serialize};
use time::{Date, format_description::well_known::Iso8601};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::{Result, event, project, store};

const READER_WAIT: std::time::Duration = std::time::Duration::from_secs(15);
/// Responses kept for the current store revision; the store only grows, so a new event
/// changes the revision and invalidates them.
const CACHED_RESPONSES: usize = 64;

#[derive(Clone)]
struct Dashboard {
    database: PathBuf,
    host: String,
    origin: String,
    authorization: String,
    demo: bool,
    readers: Arc<Semaphore>,
    cache: Arc<Mutex<Cache>>,
}

#[derive(Default)]
struct Cache {
    revision: i64,
    responses: HashMap<String, Arc<[u8]>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Filters {
    adapter: Option<String>,
    session: Option<String>,
    before: Option<i64>,
    q: Option<String>,
    trace: Option<String>,
    task: Option<String>,
    kind: Option<String>,
    day: Option<String>,
    from: Option<String>,
    project: Option<String>,
    source: Option<String>,
    errors_only: Option<bool>,
    include_sessions: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionFilters {
    q: Option<String>,
    before: Option<i64>,
    project: Option<String>,
    #[serde(default)]
    order: store::SessionOrder,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnalysisFilters {
    adapter: String,
    session: String,
    project: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextFilters {
    project: Option<String>,
}

#[derive(Serialize)]
struct Payload {
    demo: bool,
    #[serde(flatten)]
    page: store::DashboardPage,
}

pub fn serve(database: PathBuf, port: u16, demo: bool, no_open: bool) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).await?;
        let host = listener.local_addr()?.to_string();
        let origin = format!("http://{host}");
        let mut randomness = [0_u8; 32];
        getrandom::fill(&mut randomness).map_err(|_| "dashboard token generation failed")?;
        let mut token = String::with_capacity(randomness.len() * 2);
        for byte in randomness {
            write!(token, "{byte:02x}")?;
        }
        let url = format!("{origin}/#{token}");
        let state = Dashboard {
            database,
            host,
            origin,
            authorization: format!("Bearer {token}"),
            demo,
            readers: Arc::new(Semaphore::new(4)),
            cache: Arc::default(),
        };
        let app = Router::new()
            .route("/", get(index))
            .route("/app.css", get(stylesheet))
            .route("/app.js", get(script))
            .route("/project.js", get(project_script))
            .route("/i18n.js", get(i18n_script))
            .route("/messages.js", get(messages_script))
            .route("/api/dashboard", get(data))
            .route("/api/sessions", get(session_list))
            .route("/api/v1/dashboard", get(data))
            .route("/api/v1/sessions", get(session_list))
            .route("/api/v1/sessions/analysis", get(session_analysis))
            .route("/api/v1/status", get(status))
            .route("/api/v1/context", get(context))
            .route("/api/v1/project", get(project_data))
            .route("/api/v1/events/{sequence}/export", get(export_event))
            .fallback(not_found)
            .layer(middleware::from_fn_with_state(state.clone(), local_only))
            .with_state(state);

        println!("{url}");
        io::stdout().flush()?;
        if !no_open && open::that_detached(&url).is_err() {
            eprintln!("adk: open the local address printed above");
        }
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await?;
        Ok(())
    })
}

async fn local_only(State(state): State<Dashboard>, request: Request, next: Next) -> Response {
    let versioned_api = request.uri().path().starts_with("/api/v1/");
    let host_ok = request
        .headers()
        .get(header::HOST)
        .is_some_and(|host| host == state.host.as_str());
    let origin_ok = request
        .headers()
        .get(header::ORIGIN)
        .is_none_or(|origin| origin == state.origin.as_str());
    let mut response = if host_ok && origin_ok {
        next.run(request).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    };
    let status = response.status();
    if versioned_api && (status.is_client_error() || status.is_server_error()) {
        let mut structured = (
            status,
            Json(serde_json::json!({
                "error": {
                    "status": status.as_u16(),
                    "message": status.canonical_reason().unwrap_or("Request failed"),
                }
            })),
        )
            .into_response();
        if let Some(allow) = response.headers().get(header::ALLOW) {
            structured
                .headers_mut()
                .insert(header::ALLOW, allow.clone());
        }
        response = structured;
    }
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"
            .parse()
            .expect("static dashboard CSP"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        header::HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    response
}

async fn index() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        include_str!("../dashboard/index.html"),
    )
}

async fn not_found() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        include_str!("../dashboard/404.html"),
    )
}

async fn stylesheet() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../dashboard/app.css"),
    )
}

async fn script() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../dashboard/app.js"),
    )
}

async fn project_script() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../dashboard/project.js"),
    )
}

async fn i18n_script() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../dashboard/i18n.js"),
    )
}

async fn messages_script() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../dashboard/messages.js"),
    )
}

async fn project_data(
    State(state): State<Dashboard>,
    headers: header::HeaderMap,
) -> std::result::Result<Json<project::Overview>, StatusCode> {
    read(state, &headers, |_| logged(project::overview())).await
}

async fn data(
    State(state): State<Dashboard>,
    Query(filters): Query<Filters>,
    headers: header::HeaderMap,
    uri: axum::http::Uri,
) -> std::result::Result<Response, StatusCode> {
    let valid_scope = match (&filters.adapter, &filters.session) {
        (None, None) => true,
        (Some(adapter), Some(session)) => event::valid_id(adapter) && event::valid_id(session),
        _ => false,
    };
    if !valid_scope
        || !valid_query(filters.q.as_deref(), filters.before)
        || !filters.project.as_deref().is_none_or(event::valid_id)
        || !filters.source.as_deref().is_none_or(event::valid_id)
        || !filters.trace.as_deref().is_none_or(event::valid_id)
        || !filters.task.as_deref().is_none_or(event::valid_id)
        || filters
            .kind
            .as_deref()
            .is_some_and(|kind| !event::valid_event_type(kind))
        || !valid_day(filters.day.as_deref())
        || !valid_day(filters.from.as_deref())
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let demo = state.demo;
    read_cached(state, &headers, &uri, move |database| {
        logged(store::dashboard(
            &database,
            store::TimelineFilter {
                adapter: filters.adapter.as_deref(),
                session: filters.session.as_deref(),
                project: filters.project.as_deref(),
                source: filters.source.as_deref(),
                errors_only: filters.errors_only.unwrap_or(false),
                before: filters.before,
                search: filters.q.as_deref(),
                trace: filters.trace.as_deref(),
                task: filters.task.as_deref(),
                kind: filters.kind.as_deref(),
                day: filters.day.as_deref(),
                from: filters.from.as_deref(),
                include_sessions: filters.include_sessions.unwrap_or(true),
            },
        ))
        .map(|page| Payload { demo, page })
    })
    .await
}

async fn session_list(
    State(state): State<Dashboard>,
    Query(filters): Query<SessionFilters>,
    headers: header::HeaderMap,
    uri: axum::http::Uri,
) -> std::result::Result<Response, StatusCode> {
    if !valid_query(filters.q.as_deref(), filters.before)
        || !filters.project.as_deref().is_none_or(event::valid_id)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    read_cached(state, &headers, &uri, move |database| {
        logged(store::sessions(
            &database,
            filters.q.as_deref(),
            filters.before,
            filters.project.as_deref(),
            filters.order,
        ))
    })
    .await
}

/// The time, resources and health of one session, from the rows of that session only.
async fn session_analysis(
    State(state): State<Dashboard>,
    Query(filters): Query<AnalysisFilters>,
    headers: header::HeaderMap,
    uri: axum::http::Uri,
) -> std::result::Result<Response, StatusCode> {
    if !event::valid_id(&filters.adapter)
        || !event::valid_id(&filters.session)
        || !filters.project.as_deref().is_none_or(event::valid_id)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    read_cached(state, &headers, &uri, move |database| {
        logged(store::session_analysis(
            &database,
            &filters.adapter,
            &filters.session,
            filters.project.as_deref(),
        ))
    })
    .await
}

async fn status(
    State(state): State<Dashboard>,
    headers: header::HeaderMap,
) -> std::result::Result<Json<serde_json::Value>, StatusCode> {
    let demo = state.demo;
    read(state, &headers, move |database| {
        Some(serde_json::json!({
            "revision": logged(store::revision(&database))?.to_string(),
            "demo": demo,
            "mode": "observer",
            "version": env!("CARGO_PKG_VERSION"),
            "platform": std::env::consts::OS,
            "architecture": std::env::consts::ARCH,
        }))
    })
    .await
}

async fn context(
    State(state): State<Dashboard>,
    Query(filters): Query<ContextFilters>,
    headers: header::HeaderMap,
    uri: axum::http::Uri,
) -> std::result::Result<Response, StatusCode> {
    if !filters.project.as_deref().is_none_or(event::valid_id) {
        return Err(StatusCode::BAD_REQUEST);
    }
    read_cached(state, &headers, &uri, move |database| {
        logged(store::context(&database, filters.project.as_deref()))
    })
    .await
}

async fn export_event(
    State(state): State<Dashboard>,
    Path(sequence): Path<i64>,
    headers: header::HeaderMap,
) -> std::result::Result<impl IntoResponse, StatusCode> {
    let Json(payload) = read(state, &headers, move |database| {
        logged(store::event_json(&database, sequence))
    })
    .await?;
    Ok((
        [(header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8")],
        payload.ok_or(StatusCode::NOT_FOUND)?,
    ))
}

fn valid_day(value: Option<&str>) -> bool {
    value.is_none_or(|day| day.len() == 10 && Date::parse(day, &Iso8601::DATE).is_ok())
}

fn valid_query(query: Option<&str>, before: Option<i64>) -> bool {
    query.is_none_or(|query| query.chars().count() <= 120) && before.is_none_or(|before| before > 0)
}

/// Answer from the response computed for the same request at the current store revision, or
/// compute it once. Repeated refreshes of an unchanged store then cost one indexed lookup.
async fn read_cached<T: Serialize + Send + 'static>(
    state: Dashboard,
    headers: &header::HeaderMap,
    uri: &axum::http::Uri,
    query: impl FnOnce(PathBuf) -> Option<T> + Send + 'static,
) -> std::result::Result<Response, StatusCode> {
    let key = uri.to_string();
    let cache = state.cache.clone();
    let Json(body) = read(state, headers, move |database| {
        let revision = logged(store::revision(&database))?;
        if let Ok(cache) = cache.lock()
            && cache.revision == revision
            && let Some(body) = cache.responses.get(&key)
        {
            return Some(body.clone());
        }
        let body: Arc<[u8]> = serde_json::to_vec(&query(database)?).ok()?.into();
        if let Ok(mut cache) = cache.lock() {
            if cache.revision != revision || cache.responses.len() >= CACHED_RESPONSES {
                cache.responses.clear();
                cache.revision = revision;
            }
            cache.responses.insert(key, body.clone());
        }
        Some(body)
    })
    .await?;
    Ok(([(header::CONTENT_TYPE, "application/json")], body.to_vec()).into_response())
}

/// Report why a read failed on standard error, where `adk ui` writes, so a 503 has a cause.
fn logged<T, E: std::fmt::Display>(result: std::result::Result<T, E>) -> Option<T> {
    result
        .map_err(|error| eprintln!("adk ui: a read failed and was answered 503: {error}"))
        .ok()
}

async fn read<T: Send + 'static>(
    state: Dashboard,
    headers: &header::HeaderMap,
    query: impl FnOnce(PathBuf) -> Option<T> + Send + 'static,
) -> std::result::Result<Json<T>, StatusCode> {
    if !headers
        .get(header::AUTHORIZATION)
        .is_some_and(|value| value == state.authorization.as_str())
    {
        return Err(StatusCode::UNAUTHORIZED);
    }
    // Bursts such as the portfolio queue for one of the bounded readers rather than fail.
    let permit = tokio::time::timeout(READER_WAIT, state.readers.clone().acquire_owned())
        .await
        .ok()
        .and_then(std::result::Result::ok)
        .ok_or_else(|| {
            eprintln!("adk ui: every reader stayed busy for {READER_WAIT:?}; answered 503");
            StatusCode::SERVICE_UNAVAILABLE
        })?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        query(state.database)
    })
    .await
    .ok()
    .flatten()
    .map(Json)
    .ok_or(StatusCode::SERVICE_UNAVAILABLE)
}
