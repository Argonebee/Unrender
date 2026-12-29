# Engineering log

Initial development used Windows x64, Rust 1.99.1, Node 24.13.0 and a Python 3.13.12 build environment. Chrome and Edge were detected.

## Verified during development

- The core-only crate compiled without default features. Workspace checks, lints and release compilation succeeded before SDK expansion.
- Seven engine tests passed including an explicit Chrome run against a local fixture. Covered early title extraction, UTF-8 boundaries, schema completeness, permissions, redirects, decompression, cache validators, budgets, cancellation, browser escalation, session isolation and reuse, click/fill/select, stale revision rejection, semantic differences and a PNG.
- The first browser run exposed inconsistent invalid revision handling. Fixed the error mapping and reran. A process inventory after the successful run showed zero Unrender Chrome processes. The failed test left a temporary directory, so cleanup on cancellation is being strengthened.
- The CLI found system Chrome. Example.com did not resolve via Windows DNS or curl. Live TLS retrieval succeeded for the Rust homepage and PyPI.
- No Lightpanda, Obscura or standalone JS runtime found. Levels 4 and 5 remain unavailable. Do not treat this as full feature parity.

## Earlier verification checkpoint

The native Python wheel, Node addon, TypeScript type check, four CLI invocations and all 15 MCP schemas passed their integration script on Windows. The engine now supports bounded admission and multiple lazy Chromium workers. The expanded suite passed 12 tests including process loss and cancellation plus a doc test. Configurable robots handling uses direct HTTP. Forced Chromium's large-title, JSON and 204 failure cases were corrected and the local suite rerun. Adaptive and forced Chromium each matched 29 of 29 expected outcomes. The HTTP-only profile matched 18. See benchmarks/REPORT.md for measurement limits.

## Windows x64 candidate verification, 2026-12-28

The optional server, inspector and local distribution are working on Windows 11 x64.
Tested Rust 1.99.1, Python 3.13.12, maturin 1.17.1, Node 24.13.0,
npm 11.6.2 and the existing Chrome 159.0.8154.113. Package builds were local.

### Changes and results

- Regenerated the dashboard lockfile in an empty directory after npm rejected
  missing bundled dependencies. Clean installs, TypeScript and Vite builds
  succeeded. Vite still warns about two Lucide `use client` directives.
- The first live cancellation test failed under concurrent build load. Windows
  could retain files after Chromium exited. The profile owner now retries
  removal for a bounded period after the job handle closes. A locked-file
  regression test, both explicit Chrome tests and eight more process-loss and
  cancellation runs passed, with up to three runs in parallel. Both the lost
  and cancelled process profiles were checked. A final inventory found zero
  Chrome or Edge processes using Unrender profiles.
- Passed `cargo fmt --all --check`, `cargo check --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings`, the same lint with
  `--all-features`, `cargo test --workspace` (15 tests and one doc test),
  `cargo test -p unrender -- --ignored` (two Chrome tests),
  `cargo test -p unrender --no-default-features` (13 tests and one doc test)
  and `cargo build --release`. All four README quick-start commands worked
  against the local example.
- `scripts/build-windows.ps1` ran the shared `scripts/build-dist.py` successfully.
  The final build used npm's offline cache. The eight files listed in
  `dist/SHA256SUMS` include the default CLI, server CLI, dashboard ZIP, abi3
  wheel, Windows x64 npm tarball, README, license and example config. The
  default CLI has no HTTP server command.
- An independent Windows source check staged the 81 tracked and non-ignored
  files without build outputs. Formatting, a locked all-features workspace
  check, both npm clean installs, the dashboard build and Node type checking
  all passed offline with a fresh target directory.
- Bundled the eight candidate files and their manifest locally in
  `target/package/unrender-0.1.0-windows-x64.zip`. Verified the archive's
  member list, CRCs and all eight SHA-256 digests after compression.
- Both `python tests/distribution.py` and `python tests/distribution.py --browser`
  passed. Each checked all eight digests, installed the wheel and tarball
  offline in a clean temporary directory, and exercised Python sync and async,
  Node including cancellation, the npm CLI shim, CLI queries, 15 MCP schemas,
  MCP calls and shutdown. The source integration script also passed.
- The server tests verified default browser exclusion, bearer authentication,
  request IDs, no-store headers, origin and write restrictions, the request
  body limit and session lifecycle. Chrome exercised the extracted inspector
  on desktop and mobile, including separate content and screenshot revisions,
  actions, differences, closing a session and clearing the token on disconnect.
- `cargo package --offline --locked --allow-dirty -p unrender -p unrender-cli`
  rebuilt both archives with an isolated target directory. Copies are in
  `target/package/`. The initial build lacked repository metadata. The GitHub
  preparation step below adds the project URL.
- Ran a copy of the loopback benchmark against `dist/unrender.exe` with 10
  repetitions and concurrency 1, 5, 10, 25, 50 and 100. Adaptive and forced
  Chromium each matched 29/29 outcomes. HTTP-only matched 18/29. There were
  zero incorrect early returns. The small-title workload passed 7,650/7,650
  checks across the measured backends. Local output is under
  `target/candidate-benchmarks/`. The tracked report remains the earlier run.

### Remaining work and exclusions

- Review hosted CI and verify Linux, macOS and ARM before release. Docker and
  Podman were unavailable locally, so the container and Compose setup remain
  untested.
- Read-only metadata queries returned HTTP 404 for
  [unrender on crates.io](https://crates.io/api/v1/crates/unrender),
  [unrender-cli on crates.io](https://crates.io/api/v1/crates/unrender-cli),
  [unrender on PyPI](https://pypi.org/pypi/unrender/json) and
  [unrender-engine on npm](https://registry.npmjs.org/unrender-engine).
  Recheck names and review licensing, third-party notices and release metadata
  before distribution. The lookups do not reserve any name.
- Chromium coverage is a subset of automation semantics. Resource accounting
  remains approximate. The HTTP service is for one local operator with trusted
  origins. Lightweight and standalone script backends remain unavailable.
- Local cleanup restrictions left one disposable profile from the initial
  failed test and temporary build directories on the development machine.
  These are excluded from source control and distribution bundles.

## GitHub source preparation, 2026-12-28

- Retained the Apache 2.0 license from the existing GitHub repository and
  set the repository URL in the Rust, Python and npm package metadata.
  Rebuilding both Rust packages offline passed without metadata warnings.
- Verified README links within the tree and ran the CLI, Rust, Python and
  Node.js examples on the local fixture. The sample MCP configuration matches
  the example file. The inspector image shows that fixture with a temporary
  local session.
- Reran formatting, workspace checks, Clippy with default and all features,
  workspace tests, core-only tests, both explicit Chrome tests and the release
  build on Windows x64. All passed. The rebuilt SDKs, MCP, REST and inspector
  passed source and isolated package tests. The two Lucide warnings remain.
- Checked the upload against the ignore rules. Build output, local browser
  data, environment files, private config and machine-specific tooling stay
  outside the Git tree. Only source and documentation are intended for GitHub.
  Hosted CI results and package registry publication are separate from these
  local checks.

## Local Chromium fallback and GitHub update, 2026-12-29

The existing public repository is Argonebee/Unrender. Its previous main
revision 83d8d73 passed [CI on all three systems](https://github.com/Argonebee/Unrender/actions/runs/52342539593).
The checks below cover this update on Windows x64.

### Behavior

- The engine now collects local Chromium candidates from the per-engine
  preference, environment, registration, standard installations and absolute
  PATH directories. The CLI and server use the same discovery logic. Added
  executable preferences to queries and the Python and Node.js constructors.
- Startup checks the DevTools connection on a blank page within the request
  deadline. Another local executable can be tried before navigation. The
  browser task runs once. Losing a pinned session still requires a reset.
- An app placeholder surrounded by static navigation no longer satisfies a
  main-content or placeholder selector request. The new dynamic example
  exercises delayed replacement. Readiness is heuristic and cannot identify
  every site's loading states.
- The README now covers local setup, the dynamic example, browser selection,
  HTTP-only controls, SDKs and troubleshooting. Expanded Git exclusions for
  local profiles, registrations, credentials, screenshots and traces.

### Local verification

- Passed `cargo fmt --all --check`, `cargo check --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings`, the same lint with
  `--all-features`, `cargo test --workspace` (20 tests and a doc test),
  `cargo test -p unrender --no-default-features` (17 tests and a doc test)
  and `cargo build --release`. Tested the README's Cargo install command using
  a temporary install root.
- All three explicit browser tests passed separately with Chrome
  159.0.8154.113, Edge 159.0.4402.78 and Brave 159.1.101.68. They cover an
  unavailable first executable, a single navigation and click, lost sessions,
  cancellation, isolation, interactions and screenshots.
- One initial Edge cancellation left a temporary profile. Extended bounded
  Windows cleanup retries and tested a 750 ms file lock. The full Edge suite
  and four additional cancellation runs passed after the change. Automatic
  review blocked manually removing the first failed run's temporary profile
  outside the project. It is excluded from source and packages.
- Checked internal README links and MCP config, ran the six CLI examples and
  the Rust, Python and Node.js snippets. Each installed browser rendered the
  delayed example without switching executables.
- Reran the benchmark in `target/verification-20261229` with three repetitions
  at concurrency 1, 5 and 10. Adaptive and forced Chromium each matched 29/29
  outcomes, HTTP-only matched 18/29 and all 195 title checks passed. The
  tracked report still describes its own longer run.
- An initial check used the previous wheel when the build command failed to
  start. The new placeholder assertion caught it. Rebuilt with Python 3.13.12,
  maturin 1.17.1, Node 24.13.0 and npm 11.6.2 using cached dependencies.
  Type checking and both npm builds passed. Vite still reports two nonfatal
  Lucide module directive warnings.
- Both `python tests/distribution.py` and its `--browser` run verified all
  eight hashes, installed the packages offline, and passed SDK, npm shim,
  CLI, MCP and API checks. The browser run also passed the extracted
  inspector's desktop and mobile tests. Verified CRCs and SHA-256 hashes in
  the local Windows x64 ZIP in `target/package/`.
- Updated the project virtual environment with the new wheel via uv and ran
  `python tests/integrations.py --browser` against all three browsers. All
  passed, including the dynamic page through Python, Node, MCP and CLI. The
  final process inventory found zero browsers using Unrender profiles.

### Scope

- GitHub publication covers the source, tests and documentation on main.
  The Windows bundle stays local. No browser was downloaded and no release
  assets or registry packages were published.
- Docker and Podman were unavailable. Other OS/architecture combinations,
  standalone Chromium, the optional browser downloader and arbitrary live
  websites were outside the local checks. See the commit's GitHub Actions run
  for hosted results.
