# DiffWalk

On-device static analysis and structured pull request walkthroughs for mobile.

## Repository Layout
- `rust_core/` — Statically linked Rust + Tree-sitter C AST engine (`TypeScript`, `JavaScript`, `Python`), lexical call-graph ordering, deterministic risk checkpoints, and CLI validation harness.
- `flutter_app/` — Android & iOS Flutter application (PR blob ingestion, Drift SQLite cache, PKCE authentication, `PageView` walkthrough deck).
- `cloudflare_worker/` — Minimal TypeScript Cloudflare Worker + static Pages assets (`POST /auth/exchange`, `POST /auth/refresh`, `/.well-known/*`, fallback PR link page). Zero source code is processed or stored on the server.
- `docs/` — Architecture guide (`DiffWalk_Team_Guide.pdf`) and per-subsystem technical agent specifications (`docs/agents/`).
