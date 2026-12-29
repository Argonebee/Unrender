# Unrender

[![CI](https://github.com/Argonebee/Unrender/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Argonebee/Unrender/actions/workflows/ci.yml)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-blue)](LICENSE)

**Read a web page from the command line or an AI agent.** Unrender can
extract a title, turn an article into Markdown, find controls, or save a PNG.
It can answer from HTTP or cache and open a fresh, isolated Chromium profile
when the page needs JavaScript. The same Rust engine powers the CLI, MCP,
Python and Node.js.

[Quick start](#quick-start) · [Chromium fallback](#chromium-fallback) · [Troubleshooting](#troubleshooting) · [Integrations](#integrations) · [Inspector](#optional-http-server-and-inspector) · [Benchmarks](#benchmarks)

## Quick start

You need Git, stable Rust with Cargo, and a native compiler for your platform.
On Windows use the MSVC toolchain with the Visual Studio C++ build tools.
Python 3 is only used to serve the example. A browser is optional for HTTP
extraction. Building the CLI also gives you the MCP server.

### 1. Build and check your setup

```sh
git clone https://github.com/Argonebee/Unrender.git
cd Unrender
cargo build --locked --release
./target/release/unrender doctor
```

On Windows you can use `./target/release/unrender.exe` in PowerShell.
To install the command on your Cargo PATH, run
`cargo install --locked --path crates/unrender-cli` from the repository root.

### 2. Read a local page

In the first terminal, start the example site. Use `python3` if that is the
name of your Python executable.

```sh
python -m http.server 8000 --bind 127.0.0.1 --directory examples/site
```

In a second terminal, change to the same repository root and run these commands.

```sh
./target/release/unrender extract http://127.0.0.1:8000/ --goal title --no-browser
# Field journal
./target/release/unrender fetch http://127.0.0.1:8000/
./target/release/unrender extract http://127.0.0.1:8000/ --selector h1 --format json
./target/release/unrender actions http://127.0.0.1:8000/
```

### 3. Try automatic rendering

If `doctor` shows a browser under `chromium`, try the
[dynamic example](examples/site/dynamic.html). Its first response contains
`Loading…`. JavaScript replaces that placeholder after a short delay.

```sh
./target/release/unrender fetch http://127.0.0.1:8000/dynamic.html --explain
# 12 samples recorded
./target/release/unrender screenshot http://127.0.0.1:8000/ --output journal.png
```

The first command prints the rendered text on stdout. Look for
`"browser_fallbacks": 1` in the trace on stderr. The screenshot command writes
`journal.png` in your working directory. Stop the example server with Ctrl+C
when you finish the examples.

## Chromium fallback

In the commands below, `unrender` means the installed command or
`./target/release/unrender` from the build above.

| Goal | Command |
| --- | --- |
| Show all local browser candidates in order | `unrender browsers list` |
| Let Unrender decide when to render | `unrender fetch URL --browser auto` |
| Read without launching a browser | `unrender fetch URL --no-browser` |
| Check robots.txt on each HTTP hop | `unrender fetch URL --respect-robots` |
| Render from the start | `unrender fetch URL --browser chromium` |
| Prefer one executable for this invocation | `unrender fetch URL --executable "/path/to/chromium"` |
| Save the whole page | `unrender screenshot URL --full-page --output page.png` |
| Inspect the result, strategy, warnings and timings | `unrender inspect URL --goal title` |

Replace `URL` with an absolute HTTP or HTTPS address. Adaptive mode considers
the goal, permissions, cache, budgets and earlier results for the origin.
An incomplete script-driven page can escalate to Chromium. Access denials,
robots restrictions and exhausted budgets stop the request. Screenshots and
interactions need a browser from the start.

### Choose a browser

Unrender searches for local executables in this order.

1. The CLI's `--executable`, SDK constructor's `executable`, or the configured
   `engine.executable`. A per-command path overrides the config file.
2. The `UNRENDER_CHROMIUM` environment variable.
3. The registration saved by `unrender install chromium --executable "/path/to/chromium"`.
4. Standard installation locations for Chrome, Chromium, Edge and Brave,
   then recognized browser names in absolute PATH entries.

You can set a preference just for your shell. Use the executable file itself,
including the binary inside an application bundle on macOS.

```powershell
$env:UNRENDER_CHROMIUM = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
./target/release/unrender doctor
```

```sh
# Linux
export UNRENDER_CHROMIUM=/usr/bin/chromium
# macOS
export UNRENDER_CHROMIUM="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
```

`doctor` checks paths without starting a browser. A stale path is skipped.
If startup or the initial DevTools connection fails, Unrender can try the next
candidate within the same request deadline. These paths are preferences.
Once navigation starts, it never switches executables to retry the page or an
action. Use `--format json` to read `warnings`, `events` and `attempts`.

Normal queries never install a browser. To explicitly acquire Chrome Headless
Shell when no browser is detected, run `unrender install chromium` with Node.js
and npm available. This command can download software. Use
`unrender browsers remove` to unregister a browser or remove a managed copy.
System installations are left alone.

### Privacy and configuration

Unrender runs locally with telemetry off. It launches its own browser process
with a temporary profile, keeps the sandbox enabled and leaves your everyday
profile, cookies and open tabs alone. Requests contact the target site.
Rendered pages can run scripts and make other requests. Treat page content as
untrusted data. Avoid sharing traces or screenshots that contain private data.

- `unrender config init` creates a config and prints its location. Preview
  the [example](unrender.example.toml) with
  `unrender --config unrender.example.toml config show`. Set
  `browser_fallback = false` under `[engine]` to disable browser launches.
- The default HTTP cache lives in memory. Enable `engine.persistent_cache` to
  store eligible responses on disk. Run `unrender cache clear` to clear it.
- Named sessions and learning history live in the engine process. After a
  session renders, it stays on its browser. Close unused sessions.
- Limit work with `--timeout-ms`, `--max-requests`, `--max-bytes` and
  `--max-tokens`. Token and memory estimates are approximate.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| `doctor` reports `"chromium": null` | HTTP still works. Set an executable path above and run `doctor` again. |
| `partial` or a placeholder | Inspect `missing` and `warnings` in JSON. Try a more specific CSS selector or force Chromium for a read. |
| `unsupported` | Check browser availability, `browser_fallback`, JavaScript permissions and HTTP-only flags. Lightweight and standalone JS backends are unavailable. |
| `budget_exceeded` | Check the trace for the limiting resource. For a slow read, try `--timeout-ms 30000`. |
| Lost browser session or `outcome_uncertain` | Check the outcome independently. Start a fresh session and never replay an uncertain write. |

The CLI returns **0** for a completed goal, **2** for an incomplete result
and **1** for an engine or configuration error. Invalid CLI syntax can also
return **2**. Check stderr alongside the result.

## Integrations

### MCP

Add the [example configuration](examples/mcp/config.json) to a client that
supports MCP over stdio. Replace `command` with the absolute path to the
executable if needed.

```json
{
  "mcpServers": {
    "unrender": {
      "command": "unrender",
      "args": ["mcp", "--stdio"]
    }
  }
}
```

The server exposes 15 tools for extraction, navigation and session management.
Writes require both `--allow-actions` at startup and `confirm: true` on the
individual call. Keep the default read-only settings for general browsing.

### Rust

The [library](crates/unrender) can run in your process. Try the
[async example](crates/unrender/examples/read.rs) against the local page.

```sh
cargo run --locked --release -p unrender --example read -- http://127.0.0.1:8000/
```

### Python

With Rust and a Python 3.10+ virtual environment active, run this from the
repository root.

```sh
python -m pip install ./bindings/python
```

Python supports both `Browser` and `AsyncBrowser`. Pass
`Browser(executable="/path/to/chromium")` to prefer a browser or
`Browser(fallback=None)` to restrict the engine to HTTP.

```python
from unrender import Browser

with Browser() as browser:
    page = browser.open("http://127.0.0.1:8000/", goal="title")
    print(page.result["status"], page.markdown())
```

### Node.js

With Rust, Node.js 24 and npm installed, build the native addon and check the
TypeScript definitions.

```sh
npm ci --prefix bindings/node
npm run build --prefix bindings/node
npm run check --prefix bindings/node
```

Save the example as `read.mjs` at the repository root and run `node read.mjs`.
Pass `{ executable: "/path/to/chromium" }` to the constructor to prefer a
browser or `{ fallback: null }` to disable rendering.

```js
import { Browser } from "./bindings/node/index.js";

const browser = new Browser();
try {
  const page = await browser.open("http://127.0.0.1:8000/", { goal: "extract_title" });
  console.log(page.result.status, await page.markdown());
} finally {
  await browser.close();
}
```

## Optional HTTP server and inspector

![Unrender inspector showing the Field journal page and its HTTP and semantic extraction steps](docs/images/inspector.png)

Use the inspector to compare content, JSON, available actions, session changes
and screenshots alongside each execution trace. Build it from the repository root.

```sh
npm ci --prefix dashboard
npm run build --prefix dashboard
cargo build --release --locked -p unrender-cli --features server
```

Use a private, random token of at least 32 characters without whitespace.
The following PowerShell example uses the fixture above. Paste the token into
the inspector at `http://127.0.0.1:7272/`. Keep the terminal private.

```powershell
$env:UNRENDER_SERVER_TOKEN = python -c "import secrets; print(secrets.token_urlsafe(32))"
$env:UNRENDER_SERVER_TOKEN
./target/release/unrender serve --origin http://127.0.0.1:8000 --dashboard
```

For a prebuilt candidate, extract `dashboard.zip` beside `unrender-server`.
From that directory run `./unrender-server serve --origin http://127.0.0.1:8000 --dashboard`
with the same environment variable. The server looks for `dashboard/dist/index.html`
in its working directory. Stop it with Ctrl+C and clear the token from your shell.

The server listens on IPv4 loopback for one operator. Static inspector assets
are public to local clients. The API requires `Authorization: Bearer <token>`,
including on `GET /health`. Specify each trusted origin with `--origin`.
Redirects and write goals are disabled. Only enable `--browser` for trusted
pages when you need Chromium or screenshots. Enforce network isolation outside
the application if needed. Do not expose the server to other users.

| Request | Purpose |
| --- | --- |
| `GET /v1/capabilities`, `GET /v1/metrics` | Inspect allowed origins, browser availability, executions, cache hits and pool usage |
| `POST /v1/fetch`, `POST /v1/extract` | Submit a JSON request such as `{"url":"http://127.0.0.1:8000/","goal":"extract_title"}` |
| `POST /v1/sessions` | Create a session with `{"id":"journal"}` |
| `POST /v1/sessions/{id}/navigate` | Navigate with `{"url":"http://127.0.0.1:8000/"}` |
| `GET /v1/sessions/{id}`, `DELETE /v1/sessions/{id}` | Inspect or close a session |
| `GET /v1/sessions/{id}/{view}` | Choose `snapshot`, `actions`, `diff` or `screenshot` |

## Benchmarks

In the [recorded Windows run](benchmarks/REPORT.md), adaptive mode matched
29 of 29 expected outcomes and used Chromium on 11 cases. Forced Chromium
matched 29 and HTTP-only matched 18. These results describe the bundled
loopback fixtures, including expected failures. They do not predict accuracy
or latency on arbitrary websites.

To repeat the benchmark with an existing Chromium installation, run the
following from the repository root. It replaces the report and result files
in `benchmarks/`.

```sh
python -m pip install -r benchmarks/requirements.txt
./target/release/unrender benchmark --suite local --repetitions 10 --concurrency 1,5,10,25,50,100
```

## Verification and packaging

```sh
cargo fmt --all --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p unrender --no-default-features
cargo test -p unrender -- --ignored
cargo build --release
```

The ignored tests require an existing Chromium browser. After building both
SDKs above, run `python tests/integrations.py` to check the CLI, MCP, Python
and Node.js. Add `--browser` to exercise automatic rendering in all four.
To build local
candidates, use Python with venv and pip, Node.js 24, npm and Rust.

```sh
python -m pip install "maturin>=1.10,<2"
python scripts/build-dist.py
python tests/distribution.py
```

The Windows wrapper `scripts/build-windows.ps1` prefers the repository's
`.venv`. The build writes the CLI, server, dashboard archive, SDKs, docs,
sample config and `SHA256SUMS` to `dist/`. The verifier checks the manifest
and installs both SDKs offline in a temporary directory. For the browser
check, install `benchmarks/requirements.txt` with pip and run
`python tests/distribution.py --browser`. The npm tarball contains a native
addon and CLI for the build host's OS and CPU. No step publishes packages.

## Contributing

Start with the [implementation plan](PLAN.md) and [verification log](PROGRESS.md).
Engine changes belong in [crates/unrender/src](crates/unrender/src).
Keep the [CLI and MCP](crates/unrender-cli/src) and [SDKs](bindings) thin.
Include a deterministic local fixture with behavior changes. For bugs, open
an [issue](https://github.com/Argonebee/Unrender/issues) with reproduction
steps and a redacted trace. Omit credentials, private URLs and page contents.

## License

Unrender uses the [Apache License 2.0](LICENSE). The dashboard includes
[third-party notices](dashboard/public/THIRD-PARTY.txt).
