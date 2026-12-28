# Unrender

[![CI](https://github.com/Argonebee/Unrender/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Argonebee/Unrender/actions/workflows/ci.yml)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-blue)](LICENSE)

**A local web engine for AI agents.** Give Unrender a URL and a goal, such
as extracting a title, finding links or capturing a screenshot. It chooses
between a cached response, HTTP parsing and a private Chromium context.
The same Rust engine powers the CLI, MCP server, Python and Node.js SDKs.

[Quick start](#quick-start) · [Integrations](#integrations) · [Inspector](#optional-http-server-and-inspector) · [Benchmarks](#benchmarks) · [Contributing](#contributing)

![Unrender inspector showing the local Field journal page and its HTTP and semantic extraction steps](docs/images/inspector.png)

## How it works

1. **Choose a strategy.** The planner considers the goal, available backends,
   permissions, budgets and prior results for the origin.
2. **Stop when the goal is satisfied.** A title can be available in the first
   response chunks. Other goals can use the same HTML document, embedded JSON
   or a live DOM. A screenshot requires Chromium.
3. **Inspect the result.** JSON output includes the data, status, attempts,
   provenance, missing fields and resource estimates. Named sessions let an
   agent compare revisions and reject actions against stale pages.

Unrender is under active development. The default build has no telemetry and
needs no background service or browser download. Fetching a URL contacts the
site. Rendered pages can run scripts and make additional requests. Treat
returned content as untrusted data.

## Quick start

Use stable Rust and the native build tools for your platform. The default
build includes the CLI and MCP server. Python 3 serves the local example.
On Windows, append `.exe` to executable paths if your shell requires it.

```sh
git clone https://github.com/Argonebee/Unrender.git
cd Unrender
cargo build --release --locked
./target/release/unrender doctor
python -m http.server 8000 --bind 127.0.0.1 --directory examples/site
```

Leave that fixture running and use another terminal in the repository root.

```sh
./target/release/unrender extract http://127.0.0.1:8000/ --goal title --no-browser
# Field journal
./target/release/unrender fetch http://127.0.0.1:8000/ --explain
./target/release/unrender extract http://127.0.0.1:8000/ --selector h1 --format json
./target/release/unrender actions http://127.0.0.1:8000/
```

Use `--format json` for the complete result and `--explain` for a trace on
stderr. A completed goal returns exit code 0. An incomplete result returns 2.
Check stderr for invocation or engine errors.
Use `--timeout-ms`, `--max-requests`, `--max-bytes` and `--max-tokens` to bound
work. Token counts are estimates. Memory settings guide planning and response
limits and do not impose an OS memory cap.

### Browser and configuration

The examples below use `unrender` for the executable built above. Substitute
`./target/release/unrender` if it is outside your PATH.

- `doctor` reports the detected browser and local data directory. To choose an
  existing executable, set `UNRENDER_CHROMIUM` to its full path. For a PNG, run
  `unrender screenshot http://127.0.0.1:8000/ --output journal.png`.
- Use `--no-browser` to keep a request on HTTP. `--respect-robots` also limits the
  operation to HTTP and checks robots.txt on each hop. Lightweight browsers and
  standalone JavaScript execution are unavailable.
- Run `unrender --config unrender.example.toml config show` to inspect the sample
  settings. Use `unrender config init` to create a local config. The response
  cache is in memory by default. Enabling `engine.persistent_cache` stores
  eligible HTTP responses on disk. `unrender cache clear` clears that database.
  Named sessions and learning history live in the current engine process.
- Browser sessions use temporary profiles. A named session stays on Chromium
  after rendering. Close sessions when finished. After a lost browser session,
  start a fresh session. Never retry a mutation with an uncertain outcome.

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

### Python and Node.js

Build the native SDKs from the repository root with Python 3.10+ in a virtual
environment and Node.js 24 with npm.

```sh
python -m pip install ./bindings/python
npm ci --prefix bindings/node
npm run build --prefix bindings/node
npm run check --prefix bindings/node
python tests/integrations.py
```

Python supports both `Browser` and `AsyncBrowser`.

```python
from unrender import Browser

with Browser() as browser:
    page = browser.open("http://127.0.0.1:8000/", goal="title")
    print(page.result["status"], page.markdown())
```

Run the following as an ES module in the repository root. If you installed
the packaged npm tarball, import from `"unrender-engine"` instead.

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

The ignored tests require an existing Chromium browser. To build local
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
