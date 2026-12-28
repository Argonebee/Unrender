# Unrender implementation plan

Rust workspace with one embeddable library and a thin command adapter. Keep the planner independent of browser internals. Pass the same typed request through every adapter. Avoid network services at runtime. Keep optional engines behind capability checks.

|Stage|Implementation and acceptance|
|---|---|
|1 Foundation|Stable Rust, serde models and clap. Check a clean checkout and CLI help.|
|2 Transport|Pooled Reqwest with Rustls, bounded async decompression, redirects, cancellation and one deadline. Exercise on loopback.|
|3 Semantics|HTML5 through scraper, JSON and typed goals. Test malformed pages, provenance, missing values, actions and budget omissions.|
|4 Planning|Rank eligible strategies with normalized weights, reuse response, record trace. Test static early stop and terminal failures.|
|5 Chromium|Private profiles, direct CDP over a local WebSocket, explicit browser acquisition. Prove dynamic content, interactions, screenshot and shutdown with a real browser.|
|6 State|Bound process and context usage, pin named sessions, diff revisions, isolate cache, learn from aggregate samples. Verify isolation and expiry.|
|7 Extensions|Probe lightweight and isolated script runtimes before enabling. Never claim unsupported capabilities.|
|8 Consumers|Native SDKs via PyO3 and napi-rs. Serve local MCP using rmcp. Exercise real clients.|
|9 Optional tools|Only after embedded integrations, consider protected local HTTP and diagnostics UI.|
|10 Performance|Controlled fixtures, accuracy oracles and repeatable distributions, identify missing measurements.|
|11 Distribution|Review build, tests, lint, platform packaging, docs, registry names and license. No publication from development.|

Release requires measured behavior, tested distribution artifacts and explicit review of limitations in PROGRESS.md.
