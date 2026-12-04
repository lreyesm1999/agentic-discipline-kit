use std::fmt::Write as _;
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get};
use serde::{Deserialize, Serialize};
use time::{Date, format_description::well_known::Iso8601};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::{Result, event, store};

#[derive(Clone)]
struct Dashboard {
    database: PathBuf,
    host: String,
    origin: String,
    authorization: String,
    demo: bool,
    readers: Arc<Semaphore>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Filters {
    adapter: Option<String>,
    session: Option<String>,
    before: Option<i64>,
    q: Option<String>,
    kind: Option<String>,
    day: Option<String>,
    include_sessions: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionFilters {
    q: Option<String>,
    before: Option<i64>,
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
        };
        let app = Router::new()
            .route("/", get(index))
            .route("/app.css", get(stylesheet))
            .route("/app.js", get(script))
            .route("/api/dashboard", get(data))
            .route("/api/sessions", get(session_list))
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

async fn data(
    State(state): State<Dashboard>,
    Query(filters): Query<Filters>,
    headers: header::HeaderMap,
) -> std::result::Result<Json<Payload>, StatusCode> {
    let valid_scope = match (&filters.adapter, &filters.session) {
        (None, None) => true,
        (Some(adapter), Some(session)) => event::valid_id(adapter) && event::valid_id(session),
        _ => false,
    };
    if !valid_scope
        || !valid_query(filters.q.as_deref(), filters.before)
        || filters
            .kind
            .as_deref()
            .is_some_and(|kind| !event::valid_event_type(kind))
        || filters
            .day
            .as_deref()
            .is_some_and(|day| day.len() != 10 || Date::parse(day, &Iso8601::DATE).is_err())
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let demo = state.demo;
    read(state, &headers, move |database| {
        store::dashboard(
            &database,
            store::TimelineFilter {
                adapter: filters.adapter.as_deref(),
                session: filters.session.as_deref(),
                before: filters.before,
                search: filters.q.as_deref(),
                kind: filters.kind.as_deref(),
                day: filters.day.as_deref(),
                include_sessions: filters.include_sessions.unwrap_or(true),
            },
        )
        .ok()
        .map(|page| Payload { demo, page })
    })
    .await
}

async fn session_list(
    State(state): State<Dashboard>,
    Query(filters): Query<SessionFilters>,
    headers: header::HeaderMap,
) -> std::result::Result<Json<store::SessionPage>, StatusCode> {
    if !valid_query(filters.q.as_deref(), filters.before) {
        return Err(StatusCode::BAD_REQUEST);
    }
    read(state, &headers, move |database| {
        store::sessions(&database, filters.q.as_deref(), filters.before).ok()
    })
    .await
}

fn valid_query(query: Option<&str>, before: Option<i64>) -> bool {
    query.is_none_or(|query| query.chars().count() <= 120) && before.is_none_or(|before| before > 0)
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
    let permit = state
        .readers
        .try_acquire_owned()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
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
