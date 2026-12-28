use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
pub use tokio_util::sync::CancellationToken;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid request: {0}")]
    Invalid(String),
    #[error("resource budget reached: {0}")]
    Budget(&'static str),
    #[error("access denied: {0}")]
    Denied(&'static str),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("network: {0}")]
    Network(String),
    #[error("browser: {0}")]
    Browser(String),
    #[error("cancelled")]
    Cancelled,
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("storage: {0}")]
    Storage(String),
}
pub type Result<T> = std::result::Result<T, Error>;
macro_rules! variants {
 ($name:ident,$first:ident $(,$rest:ident)*) => {
 #[derive(Debug,Default,Copy,Clone,Hash,PartialEq,Eq,Serialize,Deserialize)]
 #[serde(rename_all="snake_case")]
 pub enum $name { #[default] $first, $($rest),* }
 };
}
variants!(
    Goal,
    ExtractMainContent,
    ExtractTitle,
    ExtractText,
    ExtractMetadata,
    ExtractLinks,
    ExtractImages,
    ExtractTables,
    ExtractStructuredData,
    ExtractForms,
    DiscoverActions,
    ExtractBySelector,
    ExtractBySchema,
    SearchWithinPage,
    Navigate,
    Click,
    Fill,
    Select,
    Scroll,
    Screenshot,
    WaitForElement,
    WaitForText,
    Snapshot,
    Back,
    Forward,
    Reload,
    TypeText,
    Check,
    Uncheck,
    Hover,
    Press,
    Accessibility
);
variants!(
    Mode,
    Adaptive,
    Balanced,
    LowLatency,
    LowMemory,
    LowBandwidth,
    LowToken,
    MaximumCompatibility,
    HttpOnly,
    BrowserOnly,
    ChromiumOnly,
    LightweightOnly
);
variants!(Format, Markdown, Json, CompactJson, Text, Html);
variants!(Compression, Balanced, Minimal, Detailed, Lossless);
variants!(
    Status,
    Partial,
    Complete,
    Unsupported,
    BudgetExceeded,
    Failed,
    AccessDenied,
    Cancelled,
    OutcomeUncertain
);
variants!(
    Strategy,
    Http,
    Cache,
    Semantic,
    Embedded,
    Script,
    Lightweight,
    Chromium
);
variants!(
    Capability,
    Network,
    Dom,
    JavaScript,
    Layout,
    Storage,
    Interaction
);
variants!(
    Kind,
    EmptyResponse,
    StaticHtml,
    ServerRenderedHtml,
    ClientRenderedShell,
    HybridApplication,
    Json,
    Xml,
    PlainText,
    Redirect,
    AccessDenied,
    UnsupportedBinary,
    ErrorResponse
);
impl Goal {
    pub fn parse(s: &str) -> Result<Self> {
        let s = s.replace('-', "_");
        for name in [s.clone(), format!("extract_{s}")] {
            if let Ok(g) = serde_json::from_value(Value::String(name)) {
                return Ok(g);
            }
        }
        Err(Error::Invalid(format!("unknown goal {s}")))
    }
    pub fn writes(self) -> bool {
        matches!(
            self,
            Self::Click
                | Self::Fill
                | Self::Select
                | Self::TypeText
                | Self::Press
                | Self::Check
                | Self::Uncheck
        )
    }
    pub fn browser(self) -> bool {
        self.writes()
            || matches!(
                self,
                Self::Scroll
                    | Self::Screenshot
                    | Self::WaitForElement
                    | Self::WaitForText
                    | Self::Back
                    | Self::Forward
                    | Self::Reload
                    | Self::Hover
                    | Self::Accessibility
            )
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Execution {
    pub mode: Mode,
    pub browser_allowed: bool,
    pub javascript_allowed: bool,
    pub timeout_ms: u64,
    pub max_requests: u32,
    pub max_redirects: u32,
    pub max_response_bytes: usize,
    pub max_memory_bytes: usize,
    pub max_age_seconds: u64,
    pub min_completeness: f64,
    pub required: Vec<Capability>,
    pub allowed_actions: Vec<Goal>,
    pub weights: Option<[f64; 7]>,
    pub min_success: f64,
    pub retries: u8,
    pub respect_robots: bool,
}
impl Default for Execution {
    fn default() -> Self {
        Self {
            mode: Mode::Adaptive,
            browser_allowed: true,
            javascript_allowed: true,
            timeout_ms: 15000,
            max_requests: 30,
            max_redirects: 8,
            max_response_bytes: 8 << 20,
            max_memory_bytes: 512 << 20,
            max_age_seconds: 60,
            min_completeness: 1.,
            required: vec![],
            allowed_actions: vec![],
            weights: None,
            min_success: 0.,
            retries: 1,
            respect_robots: false,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Output {
    pub format: Format,
    pub compression: Compression,
    pub max_tokens: usize,
}
impl Default for Output {
    fn default() -> Self {
        Self {
            format: Format::Markdown,
            compression: Compression::Balanced,
            max_tokens: 4000,
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Request {
    pub url: String,
    pub goal: Goal,
    pub schema: BTreeMap<String, Value>,
    pub selector: Option<String>,
    pub value: Option<String>,
    pub session: Option<String>,
    pub revision: Option<u64>,
    pub execution: Execution,
    pub output: Output,
    pub full_page: bool,
}
impl Request {
    pub fn new(url: impl Into<String>, goal: Goal) -> Self {
        Self {
            url: url.into(),
            goal,
            ..Self::default()
        }
    }
    pub(crate) fn validate(&self) -> Result<url::Url> {
        let url = web_url(&self.url)?;
        let e = &self.execution;
        if e.timeout_ms > 3_600_000
            || !(0.0..=1.).contains(&e.min_completeness)
            || !(0.0..=1.).contains(&e.min_success)
            || e.weights
                .is_some_and(|w| w.iter().any(|x| !x.is_finite() || *x < 0.))
        {
            return Err(Error::Invalid(
                "invalid deadline, threshold or cost weights".into(),
            ));
        }
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.is_empty() || s.len() > 128)
        {
            return Err(Error::Invalid("session length".into()));
        }
        if self.goal.writes() && !e.allowed_actions.contains(&self.goal) {
            return Err(Error::Denied("explicit action permission required"));
        }
        if matches!(
            self.goal,
            Goal::ExtractBySelector
                | Goal::WaitForElement
                | Goal::Click
                | Goal::Fill
                | Goal::TypeText
                | Goal::Check
                | Goal::Uncheck
                | Goal::Hover
                | Goal::Select
        ) && self.selector.as_deref().is_none_or(str::is_empty)
        {
            return Err(Error::Invalid("selector required".into()));
        }
        if matches!(
            self.goal,
            Goal::SearchWithinPage
                | Goal::WaitForText
                | Goal::Press
                | Goal::Fill
                | Goal::Select
                | Goal::TypeText
        ) && self.value.is_none()
        {
            return Err(Error::Invalid("value required".into()));
        }
        if self.goal == Goal::ExtractBySchema {
            for rule in self.schema.values() {
                let ty = rule.as_str().or_else(|| rule.get("type")?.as_str());
                if !matches!(
                    ty,
                    Some("string" | "number" | "integer" | "array" | "object" | "boolean")
                ) || rule.as_object().is_some_and(|o| {
                    o.iter().any(|(key, value)| match key.as_str() {
                        "type" => false,
                        "minimum" | "maximum" => !value.is_number(),
                        "minLength" => !value.is_u64(),
                        "enum" => !value.is_array(),
                        _ => true,
                    })
                }) {
                    return Err(Error::Invalid(
                        "unsupported schema type or constraint".into(),
                    ));
                }
            }
        }
        if self.goal == Goal::ExtractBySchema && self.schema.is_empty() {
            return Err(Error::Invalid("nonempty schema required".into()));
        }
        Ok(url)
    }
}
pub(crate) fn web_url(s: &str) -> Result<url::Url> {
    let u =
        url::Url::parse(s).map_err(|_| Error::Invalid("absolute HTTP(S) URL required".into()))?;
    if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some()
    {
        return Err(Error::Denied("only HTTP(S) without user information"));
    }
    Ok(u)
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Node {
    pub id: String,
    pub role: String,
    pub text: String,
    pub target: Option<String>,
    pub attributes: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Snapshot {
    pub url: String,
    pub title: String,
    pub revision: u64,
    pub nodes: Vec<Node>,
    pub actions: Vec<Node>,
}
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Metrics {
    pub total_ms: f64,
    pub network_ms: f64,
    pub ttfb_ms: Option<f64>,
    pub useful_ms: Option<f64>,
    pub parse_ms: f64,
    pub startup_ms: f64,
    pub waiting_ms: f64,
    pub requests: u32,
    pub network_bytes: u64,
    pub decoded_bytes: usize,
    pub token_estimate: usize,
    pub browser_fallbacks: u32,
    pub browser_reused: bool,
    pub cache_hit: bool,
    pub early_stop: bool,
    pub dns_ms: Option<f64>,
    pub connect_ms: Option<f64>,
    pub tls_ms: Option<f64>,
    pub js_ms: Option<f64>,
    pub peak_memory_bytes: Option<u64>,
    pub cpu_ms: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Estimate {
    pub strategy: Strategy,
    pub latency_ms: f64,
    pub memory_mb: f64,
    pub cpu_ms: f64,
    pub network_kb: f64,
    pub tokens: f64,
    pub success: f64,
    pub fallback: f64,
    pub cost: f64,
    pub samples: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attempt {
    pub strategy: Strategy,
    pub reason: String,
    pub candidates: Vec<Estimate>,
    pub elapsed_ms: f64,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Page {
    pub final_url: String,
    pub status: Status,
    pub strategy: Strategy,
    pub kind: Kind,
    pub evidence: Vec<String>,
    pub data: Value,
    pub actions: Vec<Node>,
    pub provenance: Vec<String>,
    pub completeness: f64,
    pub confidence: f64,
    pub missing: Vec<String>,
    pub metrics: Metrics,
    pub attempts: Vec<Attempt>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub events: Vec<String>,
    pub truncated: bool,
    pub omitted: usize,
    pub revision: u64,
    #[serde(skip)]
    pub(crate) snapshot: Snapshot,
}
impl Page {
    pub fn markdown(&self) -> String {
        match &self.data {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        }
    }
    pub fn actions(&self) -> &[Node] {
        &self.actions
    }
    pub fn metrics(&self) -> &Metrics {
        &self.metrics
    }
    pub fn complete(&self) -> bool {
        self.status == Status::Complete
    }
    pub(crate) fn fail(&mut self, err: Error) {
        self.status = match err {
            Error::Budget(_) => Status::BudgetExceeded,
            Error::Denied(_) => Status::AccessDenied,
            Error::Unsupported(_) => Status::Unsupported,
            Error::Cancelled => Status::Cancelled,
            _ => Status::Failed,
        };
        self.errors.push(err.to_string());
        self.events.push("error".into());
    }
}
pub(crate) fn ms(t: std::time::Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
