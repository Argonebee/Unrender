//! Single-operator local API. It deliberately requires an explicit origin list.
use anyhow::{Context, Result, bail};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request as HttpRequest, State},
    http::{HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};
use tokio::sync::{Mutex, Semaphore};
use unrender::{Browser, Builder, Goal, Request};

#[derive(clap::Args)]
pub struct Options {
    #[arg(long, default_value_t = 7272)]
    port: u16,
    /// Trusted HTTP(S) origin. Repeat for multiple origins.
    #[arg(long, required = true)]
    origin: Vec<String>,
    /// Allow local Chromium for trusted content.
    #[arg(long)]
    browser: bool,
    /// Serve the prebuilt dashboard from dashboard/dist.
    #[arg(long)]
    dashboard: bool,
    /// Shut down when the parent process closes standard input.
    #[arg(long)]
    exit_on_eof: bool,
}
struct App {
    browser: Browser,
    auth: String,
    origins: Vec<String>,
    chromium: bool,
    counter: AtomicU64,
    completed: AtomicU64,
    hits: AtomicU64,
    limit: Semaphore,
    window: Mutex<(Instant, u32)>,
}
type Shared = Arc<App>;
type Reply = std::result::Result<Json<Value>, (StatusCode, Json<Value>)>;
fn error(code: StatusCode, msg: impl ToString) -> (StatusCode, Json<Value>) {
    (code, Json(json!({"error":msg.to_string()})))
}
fn invalid(msg: impl ToString) -> (StatusCode, Json<Value>) {
    error(StatusCode::BAD_REQUEST, msg)
}
async fn gate(State(s): State<Shared>, request: HttpRequest, next: Next) -> Response {
    let id = s.counter.fetch_add(1, Ordering::Relaxed) + 1;
    let mut result = async {
        if request
            .headers()
            .get("authorization")
            .and_then(|h| h.to_str().ok())
            != Some(s.auth.as_str())
        {
            return error(StatusCode::UNAUTHORIZED, "bearer token required").into_response();
        }
        let mut window = s.window.lock().await;
        if window.0.elapsed().as_secs() >= 60 {
            *window = (Instant::now(), 0)
        }
        if window.1 >= 120 {
            return error(StatusCode::TOO_MANY_REQUESTS, "120 requests per minute").into_response();
        }
        window.1 += 1;
        drop(window);
        let Ok(_permit) = s.limit.try_acquire() else {
            return error(StatusCode::TOO_MANY_REQUESTS, "busy").into_response();
        };
        next.run(request).await
    }
    .await;
    result
        .headers_mut()
        .insert("x-request-id", HeaderValue::from(id));
    result
        .headers_mut()
        .insert("cache-control", HeaderValue::from_static("no-store"));
    result
}
async fn execute(s: &App, mut r: Request) -> Reply {
    if r.goal.writes() {
        return Err(error(StatusCode::FORBIDDEN, "REST is read only"));
    }
    r.execution.allowed_actions.clear();
    r.execution.max_redirects = 0;
    r.execution.browser_allowed &= s.chromium;
    r.execution.timeout_ms = r.execution.timeout_ms.min(30000);
    r.execution.max_requests = r.execution.max_requests.min(50);
    r.execution.max_response_bytes = r.execution.max_response_bytes.min(8 << 20);
    r.execution.max_memory_bytes = r.execution.max_memory_bytes.min(512 << 20);
    r.output.max_tokens = r.output.max_tokens.min(16000);
    let p = s.browser.execute(r).await.map_err(invalid)?;
    s.completed.fetch_add(1, Ordering::Relaxed);
    if p.metrics.cache_hit {
        s.hits.fetch_add(1, Ordering::Relaxed);
    }
    Ok(Json(json!(p)))
}
async fn fetch(State(s): State<Shared>, Json(r): Json<Request>) -> Reply {
    execute(&s, r).await
}
async fn navigate(
    State(s): State<Shared>,
    Path(id): Path<String>,
    Json(mut r): Json<Request>,
) -> Reply {
    r.session = Some(id);
    r.goal = Goal::Navigate;
    execute(&s, r).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewSession {
    id: String,
}
async fn create(State(s): State<Shared>, Json(body): Json<NewSession>) -> Reply {
    s.browser.create_session(&body.id).await.map_err(invalid)?;
    Ok(Json(json!({"id":body.id})))
}
async fn info(State(s): State<Shared>, Path(id): Path<String>) -> Reply {
    let snapshot = s.browser.snapshot(&id).await.map_err(invalid)?;
    Ok(Json(
        json!({"id":id,"url":snapshot.url,"revision":snapshot.revision,"title":snapshot.title}),
    ))
}
async fn close(State(s): State<Shared>, Path(id): Path<String>) -> Reply {
    s.browser.close_session(&id).await.map_err(invalid)?;
    Ok(Json(json!({"closed":true})))
}
async fn snapshot(State(s): State<Shared>, Path(id): Path<String>) -> Reply {
    Ok(Json(json!(s.browser.snapshot(&id).await.map_err(invalid)?)))
}
async fn diff(State(s): State<Shared>, Path(id): Path<String>) -> Reply {
    Ok(Json(s.browser.diff(&id).await.map_err(invalid)?))
}
async fn actions(State(s): State<Shared>, Path(id): Path<String>) -> Reply {
    Ok(Json(json!(
        s.browser.snapshot(&id).await.map_err(invalid)?.actions
    )))
}
async fn screenshot(State(s): State<Shared>, Path(id): Path<String>) -> Reply {
    let url = s.browser.snapshot(&id).await.map_err(invalid)?.url;
    let mut r = Request::new(url, Goal::Screenshot);
    r.session = Some(id);
    execute(&s, r).await
}
async fn metrics(State(s): State<Shared>) -> Json<Value> {
    Json(
        json!({"executions":s.completed.load(Ordering::Relaxed),"hits":s.hits.load(Ordering::Relaxed),"pool":s.browser.pool_metrics().await}),
    )
}
async fn capabilities(State(s): State<Shared>) -> Json<Value> {
    Json(
        json!({"origins":s.origins,"chromium":s.chromium,"http":true,"writes":false,"lightweight":false,"version":unrender::VERSION}),
    )
}
pub async fn serve(mut config: Builder, opt: Options) -> Result<()> {
    let token = std::env::var("UNRENDER_SERVER_TOKEN")
        .context("set UNRENDER_SERVER_TOKEN to a private random value")?;
    if token.len() < 32 || token.chars().any(char::is_whitespace) {
        bail!("server token must be at least 32 characters without whitespace")
    }
    let mut origins = vec![];
    for item in opt.origin {
        let u = url::Url::parse(&item)?;
        if !matches!(u.scheme(), "http" | "https")
            || u.path() != "/"
            || u.query().is_some()
            || u.fragment().is_some()
            || !u.username().is_empty()
            || u.password().is_some()
        {
            bail!("provide a trusted HTTP(S) origin without a path or credentials")
        }
        origins.push(u.origin().ascii_serialization())
    }
    config.allowed_origins = origins.clone();
    let chromium = opt.browser
        && config.browser_fallback
        && config
            .executable
            .clone()
            .or_else(unrender::browser_path)
            .is_some_and(|p| p.is_file());
    config.browser_fallback = chromium;
    let browser = config.build()?;
    let state = Arc::new(App {
        browser: browser.clone(),
        auth: format!("Bearer {token}"),
        origins,
        chromium,
        counter: AtomicU64::new(0),
        completed: AtomicU64::new(0),
        hits: AtomicU64::new(0),
        limit: Semaphore::new(8),
        window: Mutex::new((Instant::now(), 0)),
    });
    let mut app = Router::new()
        .route("/health", get(|| async { Json(json!({"ok":true})) }))
        .route("/v1/capabilities", get(capabilities))
        .route("/v1/metrics", get(metrics))
        .route("/v1/fetch", post(fetch))
        .route("/v1/extract", post(fetch))
        .route("/v1/sessions", post(create))
        .route("/v1/sessions/{id}", get(info).delete(close))
        .route("/v1/sessions/{id}/navigate", post(navigate))
        .route("/v1/sessions/{id}/actions", get(actions).post(actions))
        .route("/v1/sessions/{id}/snapshot", get(snapshot))
        .route("/v1/sessions/{id}/diff", get(diff))
        .route("/v1/sessions/{id}/screenshot", get(screenshot))
        .layer(DefaultBodyLimit::max(65536))
        .layer(middleware::from_fn_with_state(state.clone(), gate))
        .with_state(state);
    if opt.dashboard {
        if !std::path::Path::new("dashboard/dist/index.html").is_file() {
            bail!("build dashboard first with npm run build --prefix dashboard")
        }
        app = app.fallback_service(tower_http::services::ServeDir::new("dashboard/dist"));
    }
    let tcp = tokio::net::TcpListener::bind(("127.0.0.1", opt.port)).await?;
    eprintln!("Unrender listening at http://{}", tcp.local_addr()?);
    let result = axum::serve(tcp, app)
        .with_graceful_shutdown(async move {
            if opt.exit_on_eof {
                let mut stdin = tokio::io::stdin();
                let mut sink = tokio::io::sink();
                tokio::select! {
                    _=tokio::io::copy(&mut stdin,&mut sink)=>{},
                    _=tokio::signal::ctrl_c()=>{}
                }
            } else {
                let _ = tokio::signal::ctrl_c().await;
            }
        })
        .await;
    browser.close().await?;
    result?;
    Ok(())
}
