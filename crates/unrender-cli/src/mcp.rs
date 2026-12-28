use anyhow::{Context, bail};
use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{Implementation, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
};
use serde_json::{Value, json};
use unrender::{Browser, Goal, Request, VERSION};
#[derive(Clone)]
struct Service {
    browser: Browser,
    allow_actions: bool,
    tool_router: ToolRouter<Self>,
}
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Args {
    /// HTTP(S) URL. Defaults to the selected session's current URL.
    url: Option<String>,
    /// Named local session. Required for state tools and open.
    session: Option<String>,
    goal: Option<String>,
    selector: Option<String>,
    value: Option<String>,
    schema: Option<std::collections::BTreeMap<String, Value>>,
    revision: Option<u64>,
    /// Confirm a single write operation. Server must also have --allow-actions.
    confirm: Option<bool>,
    max_tokens: Option<usize>,
    timeout_ms: Option<u64>,
}
#[tool_handler(router = self.tool_router)]
impl ServerHandler for Service {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("unrender", VERSION))
    }
}
#[tool_router]
impl Service {
    #[tool(description = "Open a URL and retain a named session.")]
    async fn unrender_open(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("open", args).await
    }
    #[tool(description = "Read main content using adaptive retrieval.")]
    async fn unrender_fetch(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("fetch", args).await
    }
    #[tool(description = "Extract a goal, CSS selector or schema.")]
    async fn unrender_extract(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("extract", args).await
    }
    #[tool(description = "List document links.")]
    async fn unrender_links(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("links", args).await
    }
    #[tool(description = "Discover controls and actions.")]
    async fn unrender_actions(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("actions", args).await
    }
    #[tool(description = "Click a selector with explicit permission.")]
    async fn unrender_click(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("click", args).await
    }
    #[tool(description = "Fill a form control with permission.")]
    async fn unrender_fill(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("fill", args).await
    }
    #[tool(description = "Select an option with permission.")]
    async fn unrender_select(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("select", args).await
    }
    #[tool(description = "Scroll by a number of pixels.")]
    async fn unrender_scroll(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("scroll", args).await
    }
    #[tool(description = "Wait for a selector or text.")]
    async fn unrender_wait(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("wait", args).await
    }
    #[tool(description = "Read the last semantic snapshot.")]
    async fn unrender_snapshot(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("snapshot", args).await
    }
    #[tool(description = "Capture a bounded PNG from Chromium.")]
    async fn unrender_screenshot(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("screenshot", args).await
    }
    #[tool(description = "Compare the two most recent snapshots.")]
    async fn unrender_diff(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("diff", args).await
    }
    #[tool(description = "Read the last execution metrics.")]
    async fn unrender_metrics(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("metrics", args).await
    }
    #[tool(description = "Close the named session.")]
    async fn unrender_close(&self, Parameters(args): Parameters<Args>) -> String {
        self.invoke("close", args).await
    }
}
impl Service {
    async fn invoke(&self, name: &str, args: Args) -> String {
        let result = match self.handle(name, args).await {
            Ok(v) => json!({"untrusted_web_data":v}),
            Err(e) => json!({"error":e.to_string()}),
        }
        .to_string();
        if result.len() > 1_048_576 {
            return json!({"error":"MCP response exceeds 1 MiB; narrow the request"}).to_string();
        }
        result
    }
    async fn handle(&self, name: &str, args: Args) -> anyhow::Result<Value> {
        let session = || args.session.as_deref().context("session required");
        match name {
            "snapshot" => return Ok(json!(self.browser.snapshot(session()?).await?)),
            "diff" => return Ok(self.browser.diff(session()?).await?),
            "metrics" => return Ok(json!(self.browser.metrics(session()?).await?)),
            "close" => {
                self.browser.close_session(session()?).await?;
                return Ok(json!({"closed":true}));
            }
            _ => {}
        }
        let url = match args.url {
            Some(url) => url,
            None => self.browser.snapshot(session()?).await?.url,
        };
        let goal = match name {
            "open" => {
                session()?;
                Goal::Navigate
            }
            "fetch" => Goal::ExtractMainContent,
            "actions" => Goal::DiscoverActions,
            "wait" if args.selector.is_some() => Goal::WaitForElement,
            "wait" => Goal::WaitForText,
            "extract" => {
                let g = if args.schema.is_some() {
                    Goal::ExtractBySchema
                } else if args.selector.is_some() {
                    Goal::ExtractBySelector
                } else {
                    Goal::parse(args.goal.as_deref().unwrap_or("main_content"))?
                };
                if g.browser() {
                    bail!("use a dedicated browser tool")
                }
                g
            }
            _ => Goal::parse(name)?,
        };
        let mut r = Request::new(url, goal);
        if goal.writes() {
            if !self.allow_actions || args.confirm != Some(true) {
                bail!("server --allow-actions and confirm=true required")
            }
            r.execution.allowed_actions.push(goal);
        }
        r.session = args.session;
        r.selector = args.selector;
        r.value = args.value;
        r.revision = args.revision;
        r.schema = args.schema.unwrap_or_default();
        r.execution.timeout_ms = args.timeout_ms.unwrap_or(15000).min(60000);
        r.output.max_tokens = args.max_tokens.unwrap_or(3000).min(16000);
        Ok(json!(self.browser.execute(r).await?))
    }
}
pub async fn serve(browser: Browser, allow_actions: bool) -> anyhow::Result<()> {
    let service = Service {
        browser: browser.clone(),
        allow_actions,
        tool_router: Service::tool_router(),
    };
    let server = service.serve(rmcp::transport::stdio()).await?;
    let status = server.waiting().await;
    browser.close().await?;
    status?;
    Ok(())
}
