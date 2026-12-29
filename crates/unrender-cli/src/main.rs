mod manager;
mod mcp;
#[cfg(feature = "server")]
mod server;
use anyhow::{Context, Result, bail};
use base64::Engine;
use clap::{Args, Parser, Subcommand};
use serde_json::json;
use std::{fs, path::PathBuf, process::ExitCode};
use unrender::{
    Browser, Builder, Cache, Execution, Format, Goal, Mode, Output, Request, VERSION, data_dir,
    discover_chromium,
};

#[derive(Parser)]
#[command(version, about = "Fetch what you need. Execute what you must.")]
struct Cli {
    #[arg(long, global = true, env = "UNRENDER_CONFIG")]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Cmd,
}
#[derive(Subcommand)]
enum Cmd {
    /// Read a page using the least costly eligible backend.
    Fetch(Query),
    /// Extract a goal, CSS selector, or typed object.
    Extract(Query),
    /// Return a detailed JSON execution trace.
    Inspect(Query),
    /// Discover links and form controls.
    Actions(Query),
    /// Save a viewport, full page, or element as a PNG.
    Screenshot(Query),
    /// Show local capabilities and browser path.
    Doctor,
    /// Start the opt-in local HTTP interface on 127.0.0.1.
    #[cfg(feature = "server")]
    Serve(server::Options),
    Version,
    /// Start a private MCP server over stdin/stdout.
    Mcp {
        #[arg(long)]
        stdio: bool,
        #[arg(long)]
        allow_actions: bool,
    },
    /// Detect Chromium or explicitly install Chrome Headless Shell.
    Install {
        #[arg(default_value = "chromium")]
        browser: String,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        executable: Option<PathBuf>,
    },
    /// Manage the isolated browser installation.
    Browsers {
        #[arg(value_parser=["path","list","update","remove"])]
        action: String,
        browser: Option<String>,
    },
    Config {
        #[arg(value_parser=["init","show"])]
        action: String,
    },
    Cache {
        #[arg(value_parser=["clear","stats","inspect"])]
        action: String,
    },
    History {
        #[arg(value_parser=["clear"])]
        action: String,
    },
    /// Clear this application's persistent HTTP cache.
    Clean,
    /// Run the repository's controlled loopback benchmarks.
    Benchmark {
        #[arg(long,default_value="local",value_parser=["local"])]
        suite: String,
        #[arg(long, default_value_t = 3)]
        repetitions: u32,
        #[arg(long, default_value = "1,5,10")]
        concurrency: String,
    },
    #[command(hide = true)]
    BenchWorker,
}
#[derive(Args)]
struct Query {
    /// Absolute HTTP(S) URL
    url: String,
    #[arg(long)]
    goal: Option<String>,
    #[arg(long)]
    selector: Option<String>,
    /// JSON object mapping field names to types or constraints
    #[arg(long)]
    schema: Option<String>,
    #[arg(long)]
    value: Option<String>,
    #[arg(long,env="UNRENDER_FORMAT",value_parser=["markdown","json","compact_json","text","html"])]
    format: Option<String>,
    /// Never launch a browser, even for incomplete pages.
    #[arg(long)]
    no_browser: bool,
    /// Check robots.txt on every hop and restrict this operation to HTTP.
    #[arg(long)]
    respect_robots: bool,
    /// Force Chromium or let the planner decide (default).
    #[arg(long,value_parser=["auto","chromium","lightweight"])]
    browser: Option<String>,
    /// Prefer this local Chromium-family executable for this command.
    #[arg(long)]
    executable: Option<PathBuf>,
    #[arg(long, env = "UNRENDER_MODE")]
    mode: Option<String>,
    #[arg(long, env = "UNRENDER_MAX_TOKENS")]
    max_tokens: Option<usize>,
    #[arg(long, env = "UNRENDER_TIMEOUT_MS")]
    timeout_ms: Option<u64>,
    #[arg(long)]
    max_requests: Option<u32>,
    #[arg(long)]
    max_bytes: Option<usize>,
    #[arg(long)]
    explain: bool,
    #[arg(long)]
    trace: bool,
    #[arg(long)]
    allow_action: bool,
    #[arg(long)]
    full_page: bool,
    #[arg(long)]
    output: Option<PathBuf>,
}
#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Config {
    engine: Builder,
    execution: Execution,
    output: Output,
}
fn config_path(explicit: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        return Ok(p);
    }
    Ok(data_dir()?.join("unrender.toml"))
}
#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(e) => {
            eprintln!("unrender: {e:#}");
            ExitCode::FAILURE
        }
    }
}
async fn run(cli: Cli) -> Result<bool> {
    let explicit = cli.config.is_some();
    let path = config_path(cli.config)?;
    if matches!(&cli.command,Cmd::Config{action} if action=="init") {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?
        }
        use std::io::Write;
        fs::File::create_new(&path)?
            .write_all(toml::to_string_pretty(&Config::default())?.as_bytes())?;
        println!("{}", path.display());
        return Ok(true);
    }
    let cfg: Config = if explicit || path.exists() {
        toml::from_str(&fs::read_to_string(&path)?)?
    } else {
        Config::default()
    };
    match cli.command {
        #[cfg(feature = "server")]
        Cmd::Serve(options) => server::serve(cfg.engine, options).await?,
        Cmd::Config { .. } => println!("{}", toml::to_string_pretty(&cfg)?),
        Cmd::Version => println!("unrender {VERSION}"),
        Cmd::Doctor => {
            let found = discover_chromium(cfg.engine.executable.as_deref());
            let info = json!({
                "version": VERSION, "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
                "http": true, "chromium": found.candidates.first(),
                "chromium_candidates": found.candidates, "warnings": found.warnings,
                "browser_fallback": cfg.engine.browser_fallback,
                "lightweight": false, "standalone_js": false, "data": data_dir()?,
                "telemetry": false
            });
            println!("{}", serde_json::to_string_pretty(&info)?);
        }
        Cmd::Mcp { allow_actions, .. } => mcp::serve(cfg.engine.build()?, allow_actions).await?,
        Cmd::Install {
            browser,
            all,
            executable,
        } => {
            if browser != "chromium" {
                bail!("only Chromium is supported by this build")
            }
            if all {
                eprintln!("Chromium is the only verified browser adapter")
            }
            manager::install(false, executable, cfg.engine.executable.as_deref())?
        }
        Cmd::Browsers { action, browser } => {
            if browser.as_deref().is_some_and(|s| s != "chromium") {
                bail!("unsupported browser")
            }
            match action.as_str() {
                "update" => manager::install(true, None, None)?,
                "remove" => manager::remove()?,
                _ => {
                    let found = discover_chromium(cfg.engine.executable.as_deref());
                    for warning in found.warnings {
                        eprintln!("{warning}");
                    }
                    if found.candidates.is_empty() {
                        bail!("no Chromium detected. Set UNRENDER_CHROMIUM to a local executable")
                    }
                    for path in found.candidates {
                        println!("{}", path.display());
                        if action == "path" {
                            break;
                        }
                    }
                }
            }
        }
        Cmd::Cache { action } => {
            let mut cache = Cache::new(true, cfg.engine.cache_bytes)?;
            if action == "clear" {
                cache.clear()?
            } else {
                println!("{}", cache.stats()?)
            }
        }
        Cmd::Clean => Cache::new(true, cfg.engine.cache_bytes)?.clear()?,
        Cmd::History { .. } => {
            println!("Learning history is process-local and expires when the process exits.")
        }
        Cmd::Benchmark {
            repetitions,
            concurrency,
            ..
        } => {
            let script = PathBuf::from("benchmarks/run.py");
            if !script.is_file() {
                bail!("run from the repository root with Python 3 installed")
            }
            let exe = std::env::current_exe()?;
            let mut command =
                std::process::Command::new(if cfg!(windows) { "python" } else { "python3" });
            return Ok(command
                .arg(script)
                .arg(exe)
                .arg(repetitions.to_string())
                .arg(concurrency)
                .status()?
                .success());
        }
        Cmd::BenchWorker => worker().await?,
        Cmd::Fetch(q) => return query(q, cfg, Goal::ExtractMainContent, false).await,
        Cmd::Extract(q) => return query(q, cfg, Goal::ExtractMainContent, false).await,
        Cmd::Inspect(q) => return query(q, cfg, Goal::Snapshot, true).await,
        Cmd::Actions(q) => return query(q, cfg, Goal::DiscoverActions, false).await,
        Cmd::Screenshot(q) => return query(q, cfg, Goal::Screenshot, false).await,
    }
    Ok(true)
}
async fn query(q: Query, mut cfg: Config, default: Goal, inspect: bool) -> Result<bool> {
    let goal = if default == Goal::Screenshot {
        default
    } else if let Some(name) = q.goal {
        Goal::parse(&name)?
    } else if q.schema.is_some() {
        Goal::ExtractBySchema
    } else if q.selector.is_some() {
        Goal::ExtractBySelector
    } else {
        default
    };
    let mut r = Request {
        execution: cfg.execution,
        output: cfg.output,
        selector: q.selector,
        value: q.value,
        full_page: q.full_page,
        ..Request::new(q.url, goal)
    };
    if let Some(schema) = q.schema {
        r.schema = serde_json::from_str(&schema)?
    }
    if let Some(format) = q.format {
        r.output.format = serde_json::from_value(json!(format))?
    }
    if inspect {
        r.output.format = Format::Json
    }
    if let Some(mode) = q.mode {
        r.execution.mode = serde_json::from_value(json!(mode))?
    }
    if let Some(n) = q.max_tokens {
        r.output.max_tokens = n
    }
    if let Some(n) = q.timeout_ms {
        r.execution.timeout_ms = n
    }
    if let Some(n) = q.max_requests {
        r.execution.max_requests = n
    }
    if let Some(n) = q.max_bytes {
        r.execution.max_response_bytes = n
    }
    if q.allow_action {
        r.execution.allowed_actions.push(goal)
    }
    if let Some(browser) = q.browser {
        r.execution.mode = match browser.as_str() {
            "chromium" => Mode::ChromiumOnly,
            "lightweight" => Mode::LightweightOnly,
            _ => Mode::Adaptive,
        }
    }
    if q.respect_robots {
        r.execution.respect_robots = true
    }
    if q.no_browser {
        r.execution.browser_allowed = false
    }
    if let Some(path) = q.executable {
        cfg.engine.executable = Some(path);
    }
    let format = r.output.format;
    let b = cfg.engine.build()?;
    let result = b.execute(r).await;
    b.close().await?;
    let p = result?;
    if q.explain || q.trace {
        eprintln!(
            "{}",
            serde_json::to_string_pretty(
                &json!({"steps":p.attempts,"metrics":p.metrics,"events":p.events,"evidence":p.evidence,"warnings":p.warnings,"errors":p.errors})
            )?
        )
    }
    if !q.explain && !q.trace && !matches!(format, Format::Json | Format::CompactJson) {
        for warning in &p.warnings {
            eprintln!("unrender: {warning}");
        }
    }
    if goal == Goal::Screenshot && p.complete() {
        let path = q.output.unwrap_or_else(|| "page.png".into());
        fs::write(
            &path,
            base64::engine::general_purpose::STANDARD
                .decode(p.data["png_base64"].as_str().context("missing PNG")?)?,
        )?;
        println!("{}", path.display());
    } else {
        match format {
            Format::Json => println!("{}", serde_json::to_string_pretty(&p)?),
            Format::CompactJson => println!("{}", serde_json::to_string(&p)?),
            _ => {
                println!("{}", p.markdown());
                if !p.complete() {
                    eprintln!("{:?} {:?} missing={:?}", p.status, p.errors, p.missing)
                }
            }
        }
    }
    Ok(p.complete())
}
async fn worker() -> Result<()> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let b = Browser::builder().build()?;
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(8))
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        let batch: Vec<(String, Request)> = serde_json::from_str(&line)?;
        let mut tasks = vec![];
        for (backend, request) in batch {
            let client = http.clone();
            let browser = b.clone();
            if !request.url.starts_with("http://127.0.0.1:") {
                bail!("loopback fixtures only")
            }
            tasks.push(tokio::spawn(async move{
 if backend=="raw"{
 let t=std::time::Instant::now();let response=client.get(request.url).send().await?;
 let data=response.text().await?;
 Ok::<_,anyhow::Error>(json!({"data":data,"metrics":{"total_ms":t.elapsed().as_secs_f64()*1000.,"network_bytes":data.len()}}))
 }else{Ok(json!(browser.execute(request).await?))}
 }));
        }
        let mut results = vec![];
        for task in tasks {
            results.push(task.await??)
        }
        println!("{}", serde_json::to_string(&results)?);
    }
    b.close().await?;
    Ok(())
}
