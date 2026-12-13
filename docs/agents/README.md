# DiffWalk Technical Agent Guides

## Per-Member Complete Execution Blueprints
Read [00a — Agent Operating Rules](00a-agent-operating-rules.md) first, then your single self-contained blueprint:

- **Operating Rules (All Members):** [00a-agent-operating-rules.md](00a-agent-operating-rules.md)
- **Member 1 (Rust AST Engine):** [member-1-rust-engine.md](members/member-1-rust-engine.md)
- **Member 2 (GitHub Ingestion, Drift Cache, Inbox & Phase-0 Harness):** [member-2-github-cache-fixtures.md](members/member-2-github-cache-fixtures.md)
- **Member 3 (Cloudflare Worker, OAuth Auth, NDK/iOS, FFI Bridge & App Shell):** [member-3-auth-worker-bridge.md](members/member-3-auth-worker-bridge.md)
- **Member 4 (Mobile Walkthrough UI & Compact Diff Viewer):** [member-4-walkthrough-ui.md](members/member-4-walkthrough-ui.md)

---

## Topic Reference Guides (`00`–`06`)
Cross-cutting reference specs split by technical subsystem:

0. [00 — Shared Data Contract (`models.rs`)](00-shared-data-contract.md) *(All Members)*
1. [01 — Rust Tree-sitter AST & Noise-Stripping Engine](01-rust-tree-sitter-ast-engine.md) *(Member 1)*
2. [02 — Lexical Call Graph, Risk Checkpoints & Validation Harness](02-lexical-call-graph-and-checkpoints.md) *(Member 1 & Member 2)*
3. [03 — GitHub PR Fetching, Drift Cache & Inbox](03-github-api-pr-fetching-and-drift-cache.md) *(Member 2)*
4. [04 — OAuth PKCE, Refresh Mutex & Cloudflare Worker](04-oauth-pkce-refresh-mutex-and-worker.md) *(Member 3)*
5. [05 — flutter_rust_bridge, Cargokit & Mobile Builds](05-flutter-rust-bridge-and-mobile-builds.md) *(Member 3)*
6. [06 — Mobile Walkthrough UI & Compact Diff Viewer](06-mobile-walkthrough-ui-and-diff-viewer.md) *(Member 4)*
