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
