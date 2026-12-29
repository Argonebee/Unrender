//! Local, goal-directed web execution.
//!
//! ```no_run
//! # async fn example()->unrender::Result<()> {
//! let browser=unrender::Browser::builder().build()?;
//! let page=browser.open("https://example.com").await?;
//! println!("{}",page.markdown());
//! browser.close().await?;
//! # Ok(()) }
//! ```
mod binaries;
mod cache;
#[cfg(feature = "chromium")]
mod chromium;
mod model;
mod net;
mod planner;
mod semantic;
mod state;
pub use binaries::*;
pub use cache::{Cache, data_dir};
pub use model::*;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, Semaphore};
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Builder {
    pub browser_fallback: bool,
    pub headless: bool,
    pub executable: Option<PathBuf>,
    pub max_concurrency: usize,
    pub per_origin: usize,
    pub persistent_cache: bool,
    pub cache_bytes: usize,
    pub learning: bool,
    pub max_sessions: usize,
    pub allowed_origins: Vec<String>,
    pub max_instances: usize,
    pub idle_timeout_seconds: u64,
    pub max_lifetime_seconds: u64,
    pub max_queue: usize,
}
impl Default for Builder {
    fn default() -> Self {
        Self {
            browser_fallback: true,
            headless: true,
            executable: None,
            max_concurrency: 16,
            per_origin: 4,
            persistent_cache: false,
            cache_bytes: 32 << 20,
            learning: true,
            max_sessions: 32,
            allowed_origins: Vec::new(),
            max_instances: 1,
            idle_timeout_seconds: 60,
            max_lifetime_seconds: 1800,
            max_queue: 128,
        }
    }
}
impl Builder {
    pub fn adaptive(self, on: bool) -> Self {
        self.browser_fallback(on)
    }
    pub fn browser_fallback(mut self, on: bool) -> Self {
        self.browser_fallback = on;
        self
    }
    pub fn build(self) -> Result<Browser> {
        if self.max_concurrency == 0
            || self.max_concurrency > 4096
            || self.per_origin == 0
            || self.per_origin > 4096
        {
            return Err(Error::Invalid("concurrency must be 1..4096".into()));
        }
        if !(1..=8).contains(&self.max_instances) || self.max_queue > 65536 {
            return Err(Error::Invalid(
                "max_instances must be 1..8 and max_queue at most 65536".into(),
            ));
        }
        #[cfg(feature = "chromium")]
        let discovery = if self.browser_fallback {
            discover_chromium(self.executable.as_deref())
        } else {
            ChromiumDiscovery::default()
        };
        Ok(Browser(Arc::new(Engine {
            transport: net::Transport::new(self.per_origin)?,
            limit: Semaphore::new(self.max_concurrency),
            admission: Semaphore::new(self.max_queue + self.max_concurrency),
            cache: Mutex::new(Cache::new(self.persistent_cache, self.cache_bytes)?),
            planner: Mutex::default(),
            sessions: Mutex::default(),
            #[cfg(feature = "chromium")]
            pool: chromium::Pool::new(discovery, &self),
            config: self,
        })))
    }
}
type Handle = Arc<Mutex<state::Session>>;
struct Engine {
    config: Builder,
    transport: net::Transport,
    cache: Mutex<Cache>,
    planner: Mutex<planner::Planner>,
    sessions: Mutex<HashMap<String, Handle>>,
    limit: Semaphore,
    admission: Semaphore,
    #[cfg(feature = "chromium")]
    pool: chromium::Pool,
}
#[derive(Clone)]
pub struct Browser(Arc<Engine>);
impl Browser {
    pub fn builder() -> Builder {
        Builder::default()
    }
    /// Whether this engine has a local Chromium candidate and permits its use.
    pub fn browser_available(&self) -> bool {
        #[cfg(feature = "chromium")]
        {
            !self.0.pool.discovery.candidates.is_empty()
        }
        #[cfg(not(feature = "chromium"))]
        false
    }
    pub async fn pool_metrics(&self) -> serde_json::Value {
        #[cfg(feature = "chromium")]
        {
            self.0.pool.stats().await
        }
        #[cfg(not(feature = "chromium"))]
        {
            serde_json::json!({"slots":0})
        }
    }
    pub async fn clear_history(&self) {
        *self.0.planner.lock().await = planner::Planner::default()
    }
    pub async fn open(&self, url: &str) -> Result<Page> {
        self.execute(Request::new(url, Goal::ExtractMainContent))
            .await
    }
    pub async fn create_session(&self, id: &str) -> Result<()> {
        if id.is_empty() || id.len() > 128 {
            return Err(Error::Invalid("session length".into()));
        }
        let mut sessions = self.0.sessions.lock().await;
        if !sessions.contains_key(id) && sessions.len() >= self.0.config.max_sessions {
            return Err(Error::Budget("session limit"));
        }
        sessions.entry(id.to_owned()).or_default();
        Ok(())
    }
    async fn session(&self, id: &str) -> Result<Handle> {
        self.0
            .sessions
            .lock()
            .await
            .get(id)
            .cloned()
            .ok_or_else(|| Error::Invalid("unknown session".into()))
    }
    pub async fn snapshot(&self, id: &str) -> Result<Snapshot> {
        Ok(self.session(id).await?.lock().await.current.clone())
    }
    pub async fn history(&self, id: &str) -> Result<Vec<String>> {
        Ok(self.session(id).await?.lock().await.history.clone())
    }
    pub async fn diff(&self, id: &str) -> Result<serde_json::Value> {
        Ok(self.session(id).await?.lock().await.diff())
    }
    pub async fn metrics(&self, id: &str) -> Result<Metrics> {
        Ok(self.session(id).await?.lock().await.metrics.clone())
    }
    pub async fn close_session(&self, id: &str) -> Result<()> {
        let mut sessions = self.0.sessions.lock().await;
        if let Some(s) = sessions.remove(id) {
            let _lock = s.lock().await;
            #[cfg(feature = "chromium")]
            self.0.pool.dispose(id).await?;
        }
        Ok(())
    }
    pub async fn reset_session(&self, id: &str) -> Result<()> {
        self.close_session(id).await?;
        self.create_session(id).await
    }
    pub async fn close(&self) -> Result<()> {
        self.0.limit.close();
        self.0.sessions.lock().await.clear();
        #[cfg(feature = "chromium")]
        self.0.pool.shutdown().await;
        Ok(())
    }
    pub async fn execute(&self, r: Request) -> Result<Page> {
        self.execute_with_cancel(r, CancellationToken::new()).await
    }
    pub async fn execute_with_cancel(&self, r: Request, cancel: CancellationToken) -> Result<Page> {
        let url = r.validate()?;
        if !self.0.config.allowed_origins.is_empty()
            && (!self
                .0
                .config
                .allowed_origins
                .contains(&url.origin().ascii_serialization())
                || r.execution.max_redirects > 0)
        {
            return Err(Error::Denied(
                "explicit origin list requires an allowed origin and max_redirects=0",
            ));
        }
        let start = Instant::now();
        let mut p = Page {
            final_url: r.url.clone(),
            events: vec!["request_started".into()],
            ..Page::default()
        };
        let mut dispatched = false;
        let work = async {
            let _ticket = self
                .0
                .admission
                .try_acquire()
                .map_err(|_| Error::Budget("execution queue full"))?;
            if r.execution.timeout_ms == 0 {
                return Err(Error::Budget("deadline"));
            }
            let _slot = self.0.limit.acquire().await.map_err(|_| Error::Cancelled)?;
            let mut session = if let Some(id) = &r.session {
                self.create_session(id).await?;
                Some(self.session(id).await?.lock_owned().await)
            } else {
                None
            };
            if let Some(rev) = r.revision
                && session.as_ref().is_none_or(|s| s.current.revision != rev)
            {
                return Err(Error::Invalid("stale document revision".into()));
            }
            let pinned = session.as_ref().is_some_and(|s| s.pinned);
            self.run(&r, url, &mut p, start, pinned, &mut dispatched)
                .await?;
            if ms(start) > r.execution.timeout_ms as f64 {
                return Err(Error::Budget("deadline"));
            }
            semantic::compress(&r, &mut p);
            p.metrics.total_ms = ms(start);
            #[cfg(all(windows, feature = "chromium"))]
            {
                use win32job::utils::{get_current_process, get_process_memory_info};
                p.metrics.peak_memory_bytes = get_process_memory_info(get_current_process())
                    .ok()
                    .map(|v| v.peak_working_set_size as u64);
            }
            if let Some(s) = session.as_mut() {
                s.save(&mut p);
                if r.goal == Goal::Snapshot && p.complete() && p.data.is_object() {
                    p.data["revision"] = serde_json::json!(p.revision);
                }
            }
            Ok::<(), Error>(())
        };
        let outcome = tokio::select! {biased;
        _=cancel.cancelled()=>Err(Error::Cancelled),
        _=tokio::time::sleep(Duration::from_millis(r.execution.timeout_ms))=>Err(Error::Budget("deadline")),
        result=work=>result
        };
        if let Err(e) = outcome {
            if matches!(e, Error::Invalid(_)) {
                return Err(e);
            }
            p.fail(e);
            if dispatched {
                p.status = Status::OutcomeUncertain
            }
        }
        if !p.errors.is_empty() {
            semantic::compress(&r, &mut p)
        }
        if p.complete() {
            p.events.push("goal_satisfied".into());
        }
        p.events.push("request_completed".into());
        p.metrics.total_ms = ms(start);
        Ok(p)
    }
    async fn run(
        &self,
        r: &Request,
        url: url::Url,
        p: &mut Page,
        start: Instant,
        pinned: bool,
        dispatched: &mut bool,
    ) -> Result<()> {
        let origin = url.origin().ascii_serialization();
        let can_cache = !r.execution.respect_robots
            && r.session.is_none()
            && url.query().is_none()
            && !r.goal.browser();
        let key = format!("v1:{url}");
        let old = if can_cache {
            self.0.cache.lock().await.get(&key)
        } else {
            None
        };
        let now = cache::now();
        let fresh = old.as_ref().is_some_and(|v| {
            v.expires > now && now >= v.stored && now - v.stored < r.execution.max_age_seconds
        });
        let mut choices = planner::eligible(r, pinned, self.browser_available(), fresh)?;
        let mut reason = "lowest estimated cost among eligible strategies".to_string();
        loop {
            let candidates = self.0.planner.lock().await.options(r, &origin, &choices);
            let Some(best) = candidates.first() else {
                return Err(Error::Budget("memory or minimum predicted success"));
            };
            let strategy = best.strategy;
            let t = Instant::now();
            p.strategy = strategy;
            p.attempts.push(Attempt {
                strategy,
                reason: reason.clone(),
                candidates,
                elapsed_ms: 0.,
            });
            p.events.push("strategy_changed".into());
            if strategy == Strategy::Chromium {
                if p.attempts.len() > 1 {
                    p.metrics.browser_fallbacks += 1
                }
                #[cfg(feature = "chromium")]
                {
                    self.0.pool.run(r, p, pinned, dispatched, start).await?;
                }
                #[cfg(not(feature = "chromium"))]
                {
                    let _ = dispatched;
                    return Err(Error::Unsupported("compiled without chromium".into()));
                }
            } else {
                let entry = if strategy == Strategy::Cache {
                    p.metrics.cache_hit = true;
                    old.clone()
                        .ok_or_else(|| Error::Storage("cache entry unavailable".into()))?
                } else {
                    let result = self
                        .0
                        .transport
                        .fetch(url.clone(), r, old.clone(), p, start)
                        .await;
                    p.metrics.network_ms = ms(t);
                    let (entry, store) = result?;
                    if can_cache
                        && (store || old.is_some())
                        && let Err(e) = self
                            .0
                            .cache
                            .lock()
                            .await
                            .put(key.clone(), store.then(|| entry.clone()))
                    {
                        p.warnings.push(e.to_string())
                    }
                    entry
                };
                if entry.decoded.max(entry.wire as usize)
                    > r.execution
                        .max_response_bytes
                        .min(r.execution.max_memory_bytes / 8)
                {
                    return Err(Error::Budget("cached response"));
                }
                p.final_url = entry.url;
                let parse = Instant::now();
                let html = entry.mime.contains("html")
                    || (entry.mime.is_empty() && entry.body.trim().starts_with('<'));
                if html {
                    let stage =
                        if matches!(r.goal, Goal::ExtractStructuredData | Goal::ExtractBySchema) {
                            Strategy::Embedded
                        } else {
                            Strategy::Semantic
                        };
                    let estimates = self.0.planner.lock().await.options(r, &origin, &[stage]);
                    if estimates.is_empty() {
                        return Err(Error::Budget("parser resources"));
                    }
                    if strategy != Strategy::Cache {
                        p.strategy = stage
                    }
                    if let Some(a) = p.attempts.last_mut() {
                        a.elapsed_ms = ms(t)
                    }
                    p.attempts.push(Attempt {
                        strategy: stage,
                        reason: "reuse the received document for this goal".into(),
                        candidates: estimates,
                        elapsed_ms: 0.,
                    });
                }
                semantic::evaluate(r, &entry.body, &entry.mime, p)?;
                p.metrics.parse_ms += ms(parse);
            }
            if let Some(a) = p.attempts.last_mut() {
                a.elapsed_ms = if matches!(a.strategy, Strategy::Semantic | Strategy::Embedded) {
                    p.metrics.parse_ms
                } else {
                    ms(t)
                }
            }
            if self.0.config.learning && strategy != Strategy::Cache {
                self.0
                    .planner
                    .lock()
                    .await
                    .record(&origin, r.goal, strategy, ms(t), p.complete())
            }
            if p.complete() {
                p.metrics.useful_ms.get_or_insert_with(|| ms(start));
                return Ok(());
            }
            if strategy == Strategy::Chromium
                || !matches!(
                    p.kind,
                    Kind::ClientRenderedShell | Kind::HybridApplication | Kind::ServerRenderedHtml
                )
            {
                return Ok(());
            }
            if !choices.contains(&Strategy::Chromium) {
                if let Some(reason) = planner::browser_unavailable(r, self.browser_available()) {
                    p.warnings.push(reason.into());
                }
                return Ok(());
            }
            if p.metrics.requests >= r.execution.max_requests {
                return Err(Error::Budget("request count"));
            }
            reason = format!("goal incomplete with {:?}; render the document", p.kind);
            choices = vec![Strategy::Chromium];
        }
    }
}
