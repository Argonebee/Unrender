# Engineering log

The workspace started empty. Local Git on main, Windows x64, Rust 1.99.1, Node 24.13.0, Python 3.15.2 with a 3.13.12 build environment. Chrome and Edge detected. Nothing published.

## Verified during development

- The core-only crate compiled without default features. Workspace checks, lints and release compilation succeeded before SDK expansion.
- Seven engine tests passed including an explicit Chrome run against a local fixture. Covered early title extraction, UTF-8 boundaries, schema completeness, permissions, redirects, decompression, cache validators, budgets, cancellation, browser escalation, session isolation and reuse, click/fill/select, stale revision rejection, semantic differences and a PNG.
- The first browser run exposed inconsistent invalid revision handling. Fixed the error mapping and reran. A process inventory after the successful run showed zero Unrender Chrome processes. The failed test left a temporary directory, so cleanup on cancellation is being strengthened.
- The CLI found system Chrome. Example.com did not resolve via Windows DNS or curl. Live TLS retrieval succeeded for the Rust homepage and PyPI.
- No Lightpanda, Obscura or standalone JS runtime found. Levels 4 and 5 remain unavailable. Do not treat this as full feature parity.

## Active work

Verify Python and Node native packages, MCP stdio, local measurements, release files and the expanded workspace. Outstanding limitations include single-process browser scheduling, a subset of web automation semantics, coarse resource accounting, optional services and cross-platform testing.

## Verification checkpoint

The native Python wheel, Node addon, TypeScript type check, four CLI invocations and all 15 MCP schemas passed their integration script on Windows. The engine now supports bounded admission and multiple lazy Chromium workers. The expanded suite passed 12 tests including process loss and cancellation plus a doc test. Configurable robots handling uses direct HTTP. Forced Chromium's large-title, JSON and 204 failure cases were corrected and the local suite rerun. Adaptive and forced Chromium each matched 29 of 29 expected outcomes. The HTTP-only profile matched 18. See benchmarks/REPORT.md for measurement limits. Optional local tooling and distribution verification are next.
