//! Lazy CDP workers with a serialized connection per process. Each named session owns an incognito context.
//! Taking the worker out of the slot ensures that cancelling a command discards its connection.
use crate::*;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{collections::HashMap, process::Stdio};
use tokio::process::{Child, Command};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};
type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
fn browser(e: impl std::fmt::Display) -> Error {
    Error::Browser(e.to_string())
}
fn field(v: &Value, k: &str) -> Result<String> {
    v[k].as_str()
        .map(str::to_owned)
        .ok_or_else(|| browser(format!("missing CDP field {k}")))
}
#[derive(Clone)]
struct Tab {
    context: String,
    session: String,
    url: String,
}
struct PrivateProfile(tempfile::TempDir);
impl PrivateProfile {
    fn new() -> Result<Self> {
        Ok(Self(
            tempfile::Builder::new().prefix("unrender-").tempdir()?,
        ))
    }
    fn path(&self) -> &std::path::Path {
        self.0.path()
    }
}
#[cfg(windows)]
impl Drop for PrivateProfile {
    fn drop(&mut self) {
        // Allow extra time for Edge to release handles after the job closes.
        // Retry only this worker's own profile, with at most 2.23s of backoff.
        for delay in [10, 20, 40, 80, 160, 320, 400, 400, 400, 400] {
            if std::fs::remove_dir_all(self.path()).is_ok()
                || matches!(self.path().try_exists(), Ok(false))
            {
                self.0.disable_cleanup(true);
                return;
            }
            std::thread::sleep(Duration::from_millis(delay));
        }
        // TempDir makes the final attempt when it drops.
    }
}
struct ManagedChild {
    child: Child,
    // Fields drop in declaration order. Release the job before the profile.
    #[cfg(windows)]
    job: win32job::Job,
    profile: PrivateProfile,
}
impl Drop for ManagedChild {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.start_kill();
            // Windows may retain profile locks until the child has exited.
            for _ in 0..50 {
                if !matches!(self.child.try_wait(), Ok(None)) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}
struct Process {
    managed: ManagedChild,
    ws: Socket,
    id: u64,
    tabs: HashMap<String, Tab>,
    last: Instant,
    requests: u32,
    bytes: u64,
    max_requests: u32,
    max_bytes: u64,
    write: bool,
    visual: bool,
    active: String,
    loaded: bool,
    document_status: u16,
    origins: Vec<String>,
    redirects: u32,
    max_redirects: u32,
    started: Instant,
}
pub(crate) struct Pool {
    workers: Vec<Worker>,
    allowed: Vec<String>,
    pub(crate) discovery: ChromiumDiscovery,
    next: std::sync::atomic::AtomicUsize,
}
impl Pool {
    pub fn new(discovery: ChromiumDiscovery, config: &Builder) -> Self {
        let workers = (0..config.max_instances)
            .map(|_| Worker {
                headless: config.headless,
                slot: Mutex::default(),
                idle: Duration::from_secs(config.idle_timeout_seconds),
                lifetime: Duration::from_secs(config.max_lifetime_seconds),
            })
            .collect();
        Self {
            workers,
            discovery,
            next: Default::default(),
            allowed: config.allowed_origins.clone(),
        }
    }
    fn choose(&self, name: Option<&str>) -> &Worker {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let index = if let Some(id) = name {
            let mut hash = DefaultHasher::new();
            id.hash(&mut hash);
            hash.finish() as usize
        } else {
            self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        };
        &self.workers[index % self.workers.len()]
    }
    pub async fn run(
        &self,
        r: &Request,
        p: &mut Page,
        pinned: bool,
        dispatched: &mut bool,
        start: Instant,
    ) -> Result<()> {
        self.choose(r.session.as_deref())
            .run(r, p, pinned, dispatched, self, start)
            .await
    }
    pub async fn dispose(&self, id: &str) -> Result<()> {
        self.choose(Some(id)).dispose(id).await
    }
    pub async fn shutdown(&self) {
        for worker in &self.workers {
            worker.shutdown().await
        }
    }
    pub async fn stats(&self) -> serde_json::Value {
        let (mut processes, mut contexts, mut busy) = (0, 0, 0);
        for worker in &self.workers {
            if let Ok(slot) = worker.slot.try_lock() {
                if let Some(proc) = slot.as_ref() {
                    processes += 1;
                    contexts += proc.tabs.len()
                }
            } else {
                busy += 1
            }
        }
        json!({"slots":self.workers.len(),"idle_processes":processes,"idle_contexts":contexts,"busy_slots":busy})
    }
}
struct Worker {
    idle: Duration,
    lifetime: Duration,
    headless: bool,
    slot: Mutex<Option<Process>>,
}
impl Worker {
    // Fail over only while connecting to about:blank. Never replay a page task.
    async fn launch(
        &self,
        discovery: &ChromiumDiscovery,
        p: &mut Page,
        deadline: Instant,
    ) -> Result<Process> {
        p.warnings.extend_from_slice(&discovery.warnings);
        let paths = &discovery.candidates;
        for (index, path) in paths.iter().enumerate() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Error::Budget("deadline"));
            }
            let last = index + 1 == paths.len();
            let startup = self.connect(path);
            let result = if last {
                // execute_with_cancel enforces the overall request deadline.
                startup.await
            } else {
                let slice = (remaining / 2).min(Duration::from_secs(5));
                tokio::time::timeout(slice, startup)
                    .await
                    .unwrap_or_else(|_| Err(browser("startup timed out")))
            };
            match result {
                Ok(proc) => return Ok(proc),
                Err(e) if last => {
                    return Err(browser(format!(
                        "no working Chromium after {} launch attempt(s): {e}. Check unrender doctor and UNRENDER_CHROMIUM",
                        paths.len()
                    )));
                }
                Err(e) => {
                    p.events.push("browser_launch_failed".into());
                    p.warnings.push(format!("Chromium candidate {} failed to start ({e}). Trying the next local browser.", index + 1));
                }
            }
        }
        Err(browser("no Chromium executable"))
    }
    async fn connect(&self, path: &std::path::Path) -> Result<Process> {
        let profile = PrivateProfile::new()?;
        let mut cmd = Command::new(path);
        let mut user_data = std::ffi::OsString::from("--user-data-dir=");
        user_data.push(profile.path());
        cmd.arg(user_data).args([
            "--remote-debugging-address=127.0.0.1",
            "--remote-debugging-port=0",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--disable-sync",
            "--disable-background-networking",
        ]);
        if self.headless {
            cmd.arg("--headless=new");
        }
        let child = cmd
            .env_remove("UNRENDER_SERVER_TOKEN")
            .arg("about:blank")
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // Windows closes the job handle even if the owning service is force-terminated.
        #[cfg(windows)]
        let job = {
            let mut limits = win32job::ExtendedLimitInfo::new();
            limits.limit_kill_on_job_close();
            let job = win32job::Job::create_with_limit_info(&limits).map_err(browser)?;
            let handle = child
                .raw_handle()
                .ok_or_else(|| browser("missing process handle"))?;
            job.assign_process(handle as isize).map_err(browser)?;
            job
        };
        let mut managed = ManagedChild {
            #[cfg(windows)]
            job,
            child,
            profile,
        };
        let info = loop {
            if let Some(code) = managed.child.try_wait()? {
                return Err(browser(format!("Chromium exited at startup ({code})")));
            }
            if let Ok(info) =
                tokio::fs::read_to_string(managed.profile.path().join("DevToolsActivePort")).await
                && info.lines().count() >= 2
            {
                break info;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        };
        let mut parts = info.lines();
        let port = parts
            .next()
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| browser("invalid port"))?;
        let endpoint = parts
            .next()
            .filter(|s| s.starts_with("/devtools/browser/"))
            .ok_or_else(|| browser("invalid CDP endpoint"))?;
        let (ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}{endpoint}"))
            .await
            .map_err(browser)?;
        let mut proc = Process {
            managed,
            ws,
            id: 0,
            tabs: HashMap::new(),
            last: Instant::now(),
            requests: 0,
            bytes: 0,
            max_requests: 0,
            max_bytes: 0,
            write: false,
            visual: false,
            active: String::new(),
            loaded: false,
            document_status: 0,
            origins: vec![],
            redirects: 0,
            max_redirects: 0,
            started: Instant::now(),
        };
        proc.call("", "Browser.getVersion", json!({})).await?;
        Ok(proc)
    }
    pub async fn run(
        &self,
        r: &Request,
        p: &mut Page,
        pinned: bool,
        dispatched: &mut bool,
        pool: &Pool,
        start: Instant,
    ) -> Result<()> {
        let mut slot = self.slot.lock().await;
        let mut worker = slot.take();
        if let Some(proc) = worker.as_mut()
            && (proc.managed.child.try_wait()?.is_some()
                || (proc.tabs.is_empty()
                    && (proc.last.elapsed() > self.idle || proc.started.elapsed() > self.lifetime)))
        {
            proc.stop().await;
            worker = None;
        }
        p.metrics.browser_reused = worker.is_some();
        if pinned && worker.is_none() {
            return Err(browser(
                "browser session lost; reset the session before proceeding",
            ));
        }
        let mut proc = if let Some(proc) = worker {
            proc
        } else {
            let t = Instant::now();
            let deadline = start + Duration::from_millis(r.execution.timeout_ms);
            let launched = self.launch(&pool.discovery, p, deadline).await;
            p.metrics.startup_ms = ms(t);
            let proc = launched?;
            p.events.push("browser_started".into());
            proc
        };
        proc.requests = 0;
        proc.bytes = 0;
        proc.max_requests = r.execution.max_requests.saturating_sub(p.metrics.requests);
        proc.max_bytes = r.execution.max_response_bytes as u64;
        proc.write = r.goal.writes();
        proc.visual = r.goal == Goal::Screenshot;
        proc.document_status = 0;
        proc.origins.clone_from(&pool.allowed);
        proc.redirects = 0;
        proc.max_redirects = r.execution.max_redirects;
        #[cfg(windows)]
        let cpu_start = proc.job_cpu();
        let result = proc.task(r, p, pinned, dispatched).await;
        #[cfg(windows)]
        if let (Some(a), Some(b)) = (cpu_start, proc.job_cpu()) {
            p.metrics.cpu_ms = Some(b.saturating_sub(a).as_secs_f64() * 1000.);
        }
        p.metrics.requests += proc.requests;
        p.metrics.network_bytes += proc.bytes;
        if result.is_ok() {
            proc.last = Instant::now();
            *slot = Some(proc)
        } else {
            proc.stop().await
        }
        result
    }
    pub async fn dispose(&self, id: &str) -> Result<()> {
        let mut slot = self.slot.lock().await;
        if let Some(proc) = slot.as_mut()
            && let Some(tab) = proc.tabs.remove(id)
        {
            proc.dispose(&tab).await?;
        }
        Ok(())
    }
    pub async fn shutdown(&self) {
        if let Some(mut proc) = self.slot.lock().await.take() {
            proc.stop().await
        }
    }
}
impl Process {
    #[cfg(windows)]
    fn job_cpu(&self) -> Option<Duration> {
        let data = self.managed.job.query_basic_and_io_accounting_info().ok()?;
        Some(data.total_user_time + data.total_kernel_time)
    }
    async fn stop(&mut self) {
        let _ = self.send("", "Browser.close", json!({})).await;
        if tokio::time::timeout(Duration::from_secs(3), self.managed.child.wait())
            .await
            .is_err()
        {
            let _ = self.managed.child.kill().await;
        }
    }
    async fn send(&mut self, session: &str, method: &str, params: Value) -> Result<u64> {
        self.id += 1;
        let mut msg = json!({"id":self.id,"method":method,"params":params});
        if !session.is_empty() {
            msg["sessionId"] = json!(session)
        }
        self.ws
            .send(Message::Text(msg.to_string().into()))
            .await
            .map_err(browser)?;
        Ok(self.id)
    }
    async fn receive(&mut self) -> Result<Value> {
        let message = self
            .ws
            .next()
            .await
            .ok_or_else(|| browser("CDP disconnected"))?
            .map_err(browser)?;
        if message.is_close() {
            return Err(browser("browser closed"));
        }
        if !message.is_text() {
            return Ok(Value::Null);
        }
        let v: Value = serde_json::from_slice(&message.into_data())?;
        let sid = v["sessionId"].as_str().unwrap_or_default();
        let params = &v["params"];
        match v["method"].as_str().unwrap_or_default() {
            "Fetch.requestPaused" => {
                let req = &params["request"];
                let kind = params["resourceType"].as_str().unwrap_or_default();
                if sid == self.active
                    && kind == "Document"
                    && params.get("redirectedRequestId").is_some()
                {
                    self.redirects += 1;
                    if self.redirects > self.max_redirects {
                        return Err(Error::Budget("browser redirects"));
                    }
                }
                let allowed = sid == self.active
                    && (self.visual || !matches!(kind, "Media" | "Font" | "Image"))
                    && (self.write
                        || matches!(req["method"].as_str(), Some("GET" | "HEAD" | "OPTIONS")))
                    && req["url"].as_str().is_some_and(|s| {
                        web_url(s).is_ok_and(|url| {
                            self.origins.is_empty()
                                || self.origins.contains(&url.origin().ascii_serialization())
                        })
                    });
                let id = &params["requestId"];
                if allowed {
                    if self.requests >= self.max_requests {
                        return Err(Error::Budget("browser request count"));
                    }
                    self.requests += 1;
                    self.send(sid, "Fetch.continueRequest", json!({"requestId":id}))
                        .await?;
                } else {
                    self.send(
                        sid,
                        "Fetch.failRequest",
                        json!({"requestId":id,"errorReason":"BlockedByClient"}),
                    )
                    .await?;
                }
            }
            "Page.loadEventFired" if sid == self.active => self.loaded = true,
            "Network.responseReceived" if sid == self.active && params["type"] == "Document" => {
                let code = params["response"]["status"].as_f64().unwrap_or_default() as u16;
                self.document_status = code;
                if matches!(code, 401 | 403 | 407 | 429 | 451) {
                    return Err(Error::Denied("browser document denied"));
                }
                if code >= 400 {
                    return Err(browser(format!("document HTTP {code}")));
                }
            }
            "Network.loadingFinished" if sid == self.active => {
                self.bytes += params["encodedDataLength"].as_f64().unwrap_or_default() as u64;
                if self.bytes > self.max_bytes {
                    return Err(Error::Budget("browser transfer"));
                }
            }
            _ => {}
        }
        Ok(v)
    }
    async fn call(&mut self, sid: &str, method: &str, params: Value) -> Result<Value> {
        let id = self.send(sid, method, params).await?;
        loop {
            let msg = self.receive().await?;
            if msg["id"] == id {
                if let Some(error) = msg.get("error") {
                    return Err(browser(format!("{method}: {}", error["message"])));
                }
                return Ok(msg["result"].clone());
            }
        }
    }
    async fn create(&mut self) -> Result<Tab> {
        let context = field(
            &self
                .call(
                    "",
                    "Target.createBrowserContext",
                    json!({"disposeOnDetach":true}),
                )
                .await?,
            "browserContextId",
        )?;
        let target = field(
            &self
                .call(
                    "",
                    "Target.createTarget",
                    json!({"url":"about:blank","browserContextId":context}),
                )
                .await?,
            "targetId",
        )?;
        let session = field(
            &self
                .call(
                    "",
                    "Target.attachToTarget",
                    json!({"targetId":target,"flatten":true}),
                )
                .await?,
            "sessionId",
        )?;
        for method in ["Page.enable", "Network.enable", "Fetch.enable"] {
            self.call(&session, method, json!({})).await?;
        }
        self.call(
            &session,
            "Network.setBypassServiceWorker",
            json!({"bypass":true}),
        )
        .await?;
        Ok(Tab {
            context,
            session,
            url: String::new(),
        })
    }
    async fn dispose(&mut self, t: &Tab) -> Result<()> {
        self.call(
            "",
            "Target.disposeBrowserContext",
            json!({"browserContextId":t.context}),
        )
        .await?;
        Ok(())
    }
    async fn task(
        &mut self,
        r: &Request,
        p: &mut Page,
        pinned: bool,
        dispatched: &mut bool,
    ) -> Result<()> {
        let mut tab = if pinned {
            r.session
                .as_ref()
                .and_then(|k| self.tabs.remove(k))
                .ok_or_else(|| browser("stale session; reset required"))?
        } else {
            self.create().await?
        };
        let sid = &tab.session;
        self.active = sid.clone();
        let target = web_url(&r.url)?.to_string();
        let t = Instant::now();
        self.loaded = false;
        let mut loading = true;
        match r.goal {
            Goal::Back | Goal::Forward => {
                let history = self
                    .call(sid, "Page.getNavigationHistory", json!({}))
                    .await?;
                let idx = history["currentIndex"].as_i64().unwrap_or(0)
                    + if r.goal == Goal::Back { -1 } else { 1 };
                let id = history["entries"]
                    .get(idx as usize)
                    .filter(|e| e["url"].as_str().is_some_and(|s| web_url(s).is_ok()))
                    .ok_or_else(|| browser("no history entry"))?["id"]
                    .clone();
                self.call(sid, "Page.navigateToHistoryEntry", json!({"entryId":id}))
                    .await?;
            }
            Goal::Reload if pinned => {
                self.call(sid, "Page.reload", json!({})).await?;
            }
            _ if tab.url != target || r.goal == Goal::Navigate => {
                let res = self
                    .call(sid, "Page.navigate", json!({"url":target}))
                    .await?;
                if self.document_status == 204 {
                    p.metrics.network_ms += ms(t);
                    p.final_url = target;
                    semantic::evaluate(r, "", "text/html", p)?;
                    self.dispose(&tab).await?;
                    return Ok(());
                }
                if let Some(error) = res["errorText"].as_str() {
                    return Err(browser(error));
                }
                loading = res.get("loaderId").is_some();
            }
            _ => loading = false,
        }
        while loading && !self.loaded {
            self.receive().await?;
        }
        p.metrics.network_ms += ms(t);
        let t = Instant::now();
        let wait = p.kind == Kind::ClientRenderedShell
            || matches!(
                r.goal,
                Goal::ExtractMainContent | Goal::ExtractText | Goal::Navigate | Goal::Snapshot
            );
        let args = json!({"goal":r.goal,"selector":r.selector,"value":r.value,"wait":wait});
        let expression = format!("({})({args})", include_str!("page.js"));
        *dispatched = r.goal.writes();
        let res = self
            .call(
                sid,
                "Runtime.evaluate",
                json!({"expression":expression,"awaitPromise":true,"returnByValue":true}),
            )
            .await?;
        if res.get("exceptionDetails").is_some() {
            return Err(browser("element, field value or page operation failed"));
        }
        let value = &res["result"]["value"];
        tab.url = field(value, "url")?;
        web_url(&tab.url)?;
        p.final_url = tab.url.clone();
        if r.goal == Goal::Press {
            let key = r.value.as_deref().unwrap_or_default();
            let code = match key {
                "Enter" => 13,
                "Tab" => 9,
                "Escape" => 27,
                "Backspace" => 8,
                _ => 0,
            };
            for kind in ["keyDown", "keyUp"] {
                self.call(
                    sid,
                    "Input.dispatchKeyEvent",
                    json!({"type":kind,"key":key,"windowsVirtualKeyCode":code}),
                )
                .await?;
            }
        }
        p.metrics.waiting_ms += ms(t);
        let html = field(value, "html")?;
        if html.len() > r.execution.max_response_bytes {
            return Err(Error::Budget("DOM size"));
        }
        let t = Instant::now();
        if let Some(raw) = value["jsonBody"].as_str()
            && !r.goal.browser()
        {
            semantic::evaluate(r, raw, "application/json", p)?;
        } else {
            semantic::evaluate(r, &html, "text/html", p)?;
        }
        p.provenance.push("live Chromium DOM".into());
        p.metrics.parse_ms += ms(t);
        if r.goal == Goal::Screenshot {
            let mut options = json!({"format":"png","captureBeyondViewport":true});
            if r.selector.is_some() {
                if value["clip"].is_null() {
                    return Err(browser("screenshot element missing"));
                }
                options["clip"] = value["clip"].clone();
            } else if r.full_page {
                let layout = self.call(sid, "Page.getLayoutMetrics", json!({})).await?;
                let size = &layout["cssContentSize"];
                options["clip"] =
                    json!({"x":0,"y":0,"width":size["width"],"height":size["height"],"scale":1});
            }
            if let Some(c) = options.get("clip")
                && c["width"].as_f64().unwrap_or_default()
                    * c["height"].as_f64().unwrap_or_default()
                    > 32_000_000.
            {
                return Err(Error::Budget("screenshot pixels"));
            }
            let shot = self.call(sid, "Page.captureScreenshot", options).await?;
            let data = field(&shot, "data")?;
            if data.len() > r.execution.max_response_bytes {
                return Err(Error::Budget("screenshot size"));
            }
            p.data = json!({"png_base64":data});
        } else if r.goal == Goal::Accessibility {
            p.data = self
                .call(sid, "Accessibility.getFullAXTree", json!({}))
                .await?["nodes"]
                .clone()
        } else if r.goal == Goal::ExtractBySelector
            && let Some(text) = value["shadowText"].as_str()
            && !text.is_empty()
        {
            p.data = json!([text]);
            p.status = Status::Complete;
            p.missing.clear();
            p.completeness = 1.;
            p.confidence = 1.;
        }
        if let Some(id) = &r.session {
            self.tabs.insert(id.clone(), tab);
        } else {
            self.dispose(&tab).await?
        }
        *dispatched = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
