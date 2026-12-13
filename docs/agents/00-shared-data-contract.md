# Agent Guide 00: Shared Data Contract (`rust_core/src/models.rs`)

## Role
Single source of truth shared between `rust_core`, `flutter_app`, Phase-0 PR fixtures (`rust_core/fixtures/`), and `flutter_rust_bridge` codegen. Read [00a-agent-operating-rules.md](00a-agent-operating-rules.md) first; do not rename enum variants, struct fields, or JSON keys without updating every consumer guide (`01`–`06` and `members/`).

## Shared Pure-Dart Interface File Paths
- `flutter_app/lib/core/storage/checkpoint_review_store.dart`: `CheckpointReviewEntry`, `abstract interface class CheckpointReviewStore`, `InMemoryCheckpointReviewStore` (zero Drift imports).
- `flutter_app/lib/core/auth/token_provider.dart`: `enum AuthStatus { authenticated, unauthenticated }`, `AuthRequiredException`, `abstract interface class TokenProvider` (with broadcast `statusStream`).

## FFI & JSON Rules
- Every struct and enum crossing FFI lives in `rust_core/src/models.rs`, re-exported via `pub use crate::models::*;` inside `rust_core/src/api.rs`.
- Every struct and enum must derive `Debug, Clone, PartialEq, Eq, Serialize, Deserialize` (pure enums also derive `Copy`).
- Use `u32` (never `u64`) for `pr_number`, line numbers, counts, and `parse_duration_ms` so `flutter_rust_bridge` maps them to plain Dart `int` instead of `BigInt`.
- Use only flat owned types (`String`, `Vec<T>`, `Option<T>`, primitives) — no Rust lifetimes, trait objects, or non-string-keyed maps.
- Dart JSON persistence (`cached_decks`) and `FixtureWalkthroughAnalyzer` use a standalone pure-Dart `WalkthroughDeckCodec` (see Guide `05`) rather than calling Rust over FFI or annotating generated FRB classes.

## Shared Pre-Filter Constants (Enforced in Both `01` and `03`)
- `MAX_FILE_BYTES = 512_000` (500 KiB raw source limit)
- `MAX_PATCH_FALLBACK_BYTES = 100_000` (100 KB patch cap for `Unlinked` / readable skipped previews)
- `MAX_DIFF_LINES_PREFILTER = 4_000` (`additions + deletions > 4000` skips full-blob fetch)
- **Lockfiles (8):** `package-lock.json`, `pnpm-lock.yaml`, `yarn.lock`, `bun.lockb`, `poetry.lock`, `uv.lock`, `Pipfile.lock`, `Cargo.lock`
- **Generated / minified patterns:** `*.min.js`, `*.min.css`, `*.bundle.js`, `*.g.dart`, `*.freezed.dart`
- **Binary extensions:** `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.pdf`, `.zip`, `.woff2`, `.ttf`, `.so`, `.dll`, `.exe`

## Exact Schema

### Enums
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileChangeStatus { Added, Modified, Removed, Renamed }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExecutionLayer { EntryPoint, BusinessLogic, StateOrDb, ConfigOrInfra, Unlinked }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SymbolKind { Function, Method, Class, RouteHandler, TopLevel, Config }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SymbolChangeKind { Added, Modified, Removed, ReorderedOnly }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EdgeConfidence { ImportResolved, LexicalNameMatch }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiffLineKind { Context, Add, Remove }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckpointRule {
    AuthBoundaryEdit,
    StateOrDbWrite,
    RemovedErrorHandling,
    DroppedAwait,
    EnvOrConfigMutation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity { High, Medium }
```

### Input Structs (Dart / JSON Fixtures -> Rust)
```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrAnalyzeRequest {
    pub owner: String,
    pub repo: String,
    pub pr_number: u32,
    pub head_sha: String,
    pub files: Vec<PrFileInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrFileInput {
    pub path: String,
    pub previous_path: Option<String>, // Required when status == Renamed
    pub status: FileChangeStatus,
    pub base_content: Option<String>,  // None when status == Added or skipped
    pub head_content: Option<String>,  // None when status == Removed or skipped
    pub raw_patch: Option<String>,     // Fallback text for Unlinked / ConfigOrInfra / readable skipped docs
}
```

### Output Structs (Rust -> Dart / JSON Fixtures)
```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalkthroughDeck {
    pub pr_key: String, // "{owner}/{repo}#{pr_number}@{head_sha}"
    pub cards: Vec<DiffCard>,
    pub collapsed_noise_files: Vec<NoiseFileSummary>,
    pub skipped_files: Vec<SkippedFile>,
    pub stats: DeckStats,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffCard {
    pub card_id: String, // Deterministic: "{file_path}::{symbol_name}::{change_kind:?}"
    pub order_index: u32,
    pub layer: ExecutionLayer,
    pub file_path: String,
    pub symbol_name: String,
    pub symbol_kind: SymbolKind,
    pub change_kind: SymbolChangeKind,
    pub hunks: Vec<SemanticHunk>,
    pub collapsed_noise_lines: u32,
    pub callers: Vec<SymbolRef>,
    pub callees: Vec<SymbolRef>,
    pub checkpoints: Vec<RiskCheckpoint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticHunk {
    pub old_start_line: u32,
    pub new_start_line: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<u32>, // 1-based line in base_content (None for Add)
    pub new_line: Option<u32>, // 1-based line in head_content (None for Remove)
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskCheckpoint {
    pub id: String, // Deterministic: "{card_id}::{rule:?}::{is_old_line}::{line_number}"
    pub rule: CheckpointRule,
    pub severity: Severity,
    pub line_number: u32,
    pub is_old_line: bool, // true when pointing to deleted base line; false for head line
    pub title: String,
    pub evidence_snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolRef {
    pub target_card_id: String,
    pub symbol_name: String,
    pub confidence: EdgeConfidence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoiseFileSummary {
    pub file_path: String,
    pub reason: String,
    pub raw_changed_lines: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedFile {
    pub file_path: String,
    pub reason: String,
    pub raw_patch: Option<String>, // Populated <= 100 KB for readable docs (.md/.txt/.rst) stored temporarily in Drift; None for lockfiles/binaries
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DeckStats {
    pub total_files: u32,
    pub semantic_cards: u32,
    pub collapsed_noise_files: u32,
    pub total_noise_lines_hidden: u32,
    pub checkpoint_count: u32,
    pub parse_duration_ms: u32,
}
```

## Global Invariants
1. `WalkthroughDeck::make_pr_key` always produces `"{owner}/{repo}#{pr_number}@{head_sha}"`.
2. Line numbers in `DiffLine` and `RiskCheckpoint` are strictly **1-based**.
3. `order_index` is dense `0..cards.len()` matching `cards` array indices after sorting.
4. Both `flutter_app` and `rust_core` enforce identical pre-filter constants (`MAX_FILE_BYTES`, `MAX_PATCH_FALLBACK_BYTES`, lockfiles, generated globs, binary extensions).
