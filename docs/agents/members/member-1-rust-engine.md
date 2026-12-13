# Member 1 Agent Blueprint: On-Device Rust AST & Analysis Engine

> **Mandatory First Read:** [00a-agent-operating-rules.md](../00a-agent-operating-rules.md) — follow Verbatim-First, Atomic Checkpoints (1–3 files max), Anti-Tampering, 3-Strike Escalation, PowerShell syntax, and Human-Approval Commit rules.

## Role & Ownership
You own **all on-device static analysis** in `rust_core/`. Your crate parses TypeScript, TSX, JavaScript, and Python natively with zero LLMs, zero network calls, and zero runtime grammar downloads.

### Owned Files
- `rust_core/Cargo.toml`
- `rust_core/src/lib.rs`, `rust_core/src/api.rs`
- `rust_core/src/models.rs`, `rust_core/src/parser.rs`, `rust_core/src/normalizer.rs`, `rust_core/src/differ.rs`, `rust_core/src/checkpoints.rs`, `rust_core/src/call_graph.rs`

### Out of Scope (Do Not Touch)
- Do **not** edit `rust_core/src/bin/validate_prs.rs` (already exists as a compiling stub owned by Member 2) or `rust_core/fixtures/`.
- Do **not** touch `flutter_app/` or `cloudflare_worker/`.

---

## Checkpoint M1.1 — Crate Configuration & Module Entrypoints

* **Goal:** Verify `Cargo.toml` static/dynamic library targets and module exports compile cleanly.
* **Preconditions:** Repo root exists; `rust_core/src/bin/validate_prs.rs` stub exists.
* **Files:** `rust_core/Cargo.toml`, `rust_core/src/lib.rs`, `rust_core/src/api.rs`
* **Implementation Spec:**
  ```toml
  [package]
  name = "diffwalk_core"
  version = "0.1.0"
  edition = "2021"

  [lib]
  name = "diffwalk_core"
  crate-type = ["cdylib", "staticlib", "rlib"]

  [[bin]]
  name = "validate_prs"
  path = "src/bin/validate_prs.rs"

  [dependencies]
  flutter_rust_bridge = "=2.13.0"
  tree-sitter = "0.25"
  tree-sitter-language = "0.1"
  tree-sitter-typescript = "0.23.2"
  tree-sitter-javascript = "0.25.0"
  tree-sitter-python = "0.25.0"
  serde = { version = "1", features = ["derive"] }
  serde_json = "1"
  ```
  `rust_core/src/lib.rs`: expose `pub mod api; pub mod call_graph; pub mod checkpoints; pub mod differ; pub mod models; pub mod normalizer; pub mod parser;`.
* **Verification Command (`powershell`):**
  `Push-Location "rust_core"; cargo check --all-targets; Pop-Location` -> exits `0`.
* **Progress & Commit:** Update `PROGRESS.md`, list staged files, ask human permission before `git commit`, STOP.

---

## Checkpoint M1.2 — `models.rs` Shared Contract & Pre-Filter Constants

* **Goal:** Define every FFI-safe struct/enum (`u32`, flat owned types) and shared pre-filter constants.
* **Preconditions:** `M1.1` passed.
* **Files:** `rust_core/src/models.rs`
* **Implementation Spec (Verbatim):**
  ```rust
  use serde::{Deserialize, Serialize};

  pub const MAX_FILE_BYTES: usize = 512_000;
  pub const MAX_PATCH_FALLBACK_BYTES: usize = 100_000;
  pub const LOCKFILES: &[&str] = &[
      "package-lock.json", "pnpm-lock.yaml", "yarn.lock", "bun.lockb",
      "poetry.lock", "uv.lock", "Pipfile.lock", "Cargo.lock",
  ];
  pub const BINARY_EXTENSIONS: &[&str] = &[
      ".png", ".jpg", ".jpeg", ".gif", ".webp", ".pdf",
      ".zip", ".woff2", ".ttf", ".so", ".dll", ".exe",
  ];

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
      AuthBoundaryEdit, StateOrDbWrite, RemovedErrorHandling, DroppedAwait, EnvOrConfigMutation,
  }

  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
  pub enum Severity { High, Medium }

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
      pub previous_path: Option<String>,
      pub status: FileChangeStatus,
      pub base_content: Option<String>,
      pub head_content: Option<String>,
      pub raw_patch: Option<String>,
  }

  #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
  pub struct WalkthroughDeck {
      pub pr_key: String,
      pub cards: Vec<DiffCard>,
      pub collapsed_noise_files: Vec<NoiseFileSummary>,
      pub skipped_files: Vec<SkippedFile>,
      pub stats: DeckStats,
  }

  impl WalkthroughDeck {
      pub fn make_pr_key(owner: &str, repo: &str, pr_number: u32, head_sha: &str) -> String {
          format!("{owner}/{repo}#{pr_number}@{head_sha}")
      }
  }

  #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
  pub struct DiffCard {
      pub card_id: String,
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
      pub old_line: Option<u32>,
      pub new_line: Option<u32>,
      pub text: String,
  }

  #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
  pub struct RiskCheckpoint {
      pub id: String,
      pub rule: CheckpointRule,
      pub severity: Severity,
      pub line_number: u32,
      pub is_old_line: bool,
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
      pub raw_patch: Option<String>,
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
* **Unit Tests:** `builds_canonical_pr_key`, `deserializes_pr_analyze_request_json`, `round_trips_walkthrough_deck_json` (with `is_old_line: true` and `SkippedFile.raw_patch: Some(...)`).
* **Verification Command (`powershell`):** `Push-Location "rust_core"; cargo test models::tests; Pop-Location` -> `3 passed; 0 failed`.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M1.3 — `parser.rs` Grammars, Error Guard & File Routing

* **Goal:** Implement static language detection, Tree-sitter parsing, fatal-error detection, and exact non-AST routing.
* **Preconditions:** `M1.2` passed.
* **Files:** `rust_core/src/parser.rs`
* **Implementation Spec:**
  - `pub enum SupportedLang { TypeScript, Tsx, JavaScript, Python }`
  - `detect_language(path: &str) -> Option<SupportedLang>` (case-insensitive POSIX path):
    - `.ts`, `.mts`, `.cts` -> `TypeScript` (`tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()`)
    - `.tsx` -> `Tsx` (`tree_sitter_typescript::LANGUAGE_TSX.into()`)
    - `.js`, `.jsx`, `.mjs`, `.cjs` -> `JavaScript` (`tree_sitter_javascript::LANGUAGE.into()`)
    - `.py`, `.pyw` -> `Python` (`tree_sitter_python::LANGUAGE.into()`)
  - `parse_source(lang: SupportedLang, source: &str) -> Result<Tree, String>`
  - `has_fatal_parse_error(tree: &Tree) -> bool`:
    - Return `false` if `root.child_count() == 0 && !root.is_error()` (valid empty file).
    - Return `true` if `root.is_error()` OR `(root.child_count() > 0 && error_children * 2 > root.child_count())`.
  - **File Routing Helper (`classify_file(file: &PrFileInput) -> FileRoute`):**
    1. Matches any of `LOCKFILES`, `BINARY_EXTENSIONS`, generated/minified globs (`*.min.js`, `*.min.css`, `*.bundle.js`, `*.g.dart`, `*.freezed.dart`), or `status == Renamed` with empty blobs & empty patch -> `FileRoute::Skip { raw_patch: None }`.
    2. Readable prose docs (`.md`, `.txt`, `.rst`, `.adoc`) -> `FileRoute::Skip { raw_patch: capped_patch(file, MAX_PATCH_FALLBACK_BYTES) }` (stored temporarily in Drift `cached_decks` for drawer preview).
    3. Config/infra (`.env*`, `*.json` non-lockfile, `*.yaml`, `*.yml`, `*.toml`, `Dockerfile`, `pyproject.toml`) -> `FileRoute::ConfigOrInfra`.
    4. Any file exceeding `MAX_FILE_BYTES` (`base_content`/`head_content` > 512_000 bytes) OR non-lockfile/non-binary/non-generated/non-prose/non-pure-rename file arriving with `base_content: None, head_content: None`:
       - If `raw_patch` is `Some(p)` and `p.len() <= MAX_PATCH_FALLBACK_BYTES` -> `FileRoute::UnlinkedPatch`.
       - Else -> `FileRoute::Skip { raw_patch: None }`.
    5. `detect_language(&file.path) == Some(lang)` -> `FileRoute::Ast(lang)`.
    6. Unsupported code/script extension (`.sql`, `.sh`, `.prisma`, `.graphql`, `.rs`, `.dart`, `.go`, etc.) -> `FileRoute::UnlinkedPatch` if `raw_patch <= 100_000` bytes, else `FileRoute::Skip { raw_patch: None }`.
* **Unit Test Matrix:** `.TS`/`.tsx`/`.mjs`/`.py`/`.md`/`.sql`/lockfiles; TSX fails under `TypeScript` and passes under `Tsx`; empty file returns `has_fatal_parse_error == false`; `base: None, head: None, raw_patch: Some(...)` on `.ts` routes to `UnlinkedPatch`; `.md` routes to `Skip { raw_patch: Some(...) }`.
* **Verification Command (`powershell`):** `Push-Location "rust_core"; cargo test parser::tests; Pop-Location` -> all tests pass (triggers Member 3's Early NDK Gate!).
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M1.4 — `normalizer.rs` Structural Hashing & Symbol Extraction

* **Goal:** Extract qualified symbols, strip comments/formatting, and compute structural FNV-1a AST hashes.
* **Preconditions:** `M1.3` passed.
* **Files:** `rust_core/src/normalizer.rs`
* **Implementation Spec & Reference Code:**
  ```rust
  pub fn fnv1a_64(bytes: &[u8], mut hash: u64) -> u64 {
      const PRIME: u64 = 0x100000001b3;
      for &b in bytes {
          hash ^= b as u64;
          hash = hash.wrapping_mul(PRIME);
      }
      hash
  }
  pub const FNV_OFFSET: u64 = 0xcbf29ce484222325;
  ```
  - **Verified Node Kinds (`node-types.json`):**
    - TS/JS: `comment`, `html_comment`, `import_statement`, `export_statement`, `function_declaration`, `generator_function_declaration`, `lexical_declaration`, `variable_declaration`, `variable_declarator`, `arrow_function`, `function_expression`, `class_declaration`, `abstract_class_declaration`, `method_definition`, `public_field_definition` (TS), `field_definition` (JS), `interface_declaration`, `type_alias_declaration`, `enum_declaration`, `function_signature`, `method_signature`.
    - Python: `comment`, `import_statement`, `import_from_statement`, `decorated_definition`, `function_definition`, `class_definition`, `tuple`, `tuple_pattern`, `assignment`.
  - **Extraction & Unwrapping Rules:**
    - Skip bodyless TS overload signatures (`function_signature`, `method_signature`) — prevents `card_id` collisions!
    - TS/JS `export_statement`: unwrap declaration child; `export default` anonymous function/class uses `"default"`.
    - TS/JS class members: `method_definition` prefixes `get:`/`set:` for getter/setter accessors (`Class.get:prop`); `public_field_definition`/`field_definition` with arrow/function value -> `Class.fieldName`.
    - Python `decorated_definition`: unwrap `function_definition` or `class_definition` (include decorators in `start_line..end_line` and AST hash!).
    - TS `interface_declaration`, `type_alias_declaration`, `enum_declaration` -> `is_top_level_exec = false`.
    - Named top-level variable/assignment (`const foo = ...` / `foo = ...`) -> qualified name `"foo"`; remaining top-level statements -> `is_top_level_exec = true` with sequential `exec_order_index`.
  - **Structural TreeCursor Walker (`hash_subtree(node: Node, src: &str, lang: SupportedLang) -> u64`):**
    1. Walk DFS with `TreeCursor`. Skip `comment` and `html_comment` subtrees completely.
    2. On entering every **named non-leaf node** (`node.is_named() && node.child_count() > 0`): feed `b"("`, `node.kind().as_bytes()`, `b" "`; on exit feed `b")"`. *(Preserves Python `block` / `if_statement` indentation boundaries!)*
    3. On **every leaf node (`node.child_count() == 0`) — BOTH named and anonymous**:
       - Skip anonymous `";"`.
       - Skip `","` **only if** it is a trailing comma whose parent kind is **NOT** Python `tuple` or `tuple_pattern` (`!matches!(parent_kind, "tuple" | "tuple_pattern")`).
       - Feed `b"("`, `node.kind().as_bytes()`, `b":"`, `trimmed_slice.as_bytes()`, `b")"` — **preserving operators like `+`, `-`, `!`, `==`, `!=`!**
    4. Canonicalize all `import_statement` / `import_from_statement` nodes per file (module + sorted `(imported, alias)` pairs) into a single `<imports>` symbol (`is_top_level_exec = false`).
* **Unit Test Matrix:**
  - `a + b` vs `a - b` -> **different hashes**
  - Python dedent out of `if is_admin:` -> **different hash**
  - Python `(x,)` vs `(x)` -> **different hashes**
  - Prettier reformat, comment-only changes, trailing commas (non-tuple), TS semicolon removal, and sorted imports -> **identical hashes**
  - `export function foo`, `export default () => {}`, `@dataclass class Foo`, and TS overload `function f(a: string): void; function f(a: any) {}` -> clean non-colliding `qualified_name`s.
* **Verification Command (`powershell`):** `Push-Location "rust_core"; cargo test normalizer::tests; Pop-Location` -> all tests pass.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M1.5 — `differ.rs` Symbol Diffing, `parse_unified_patch` & Collision Guards

* **Goal:** Match base/head symbols, detect `ReorderedOnly`, collapse noise without double-counting, and parse unified patches for `Unlinked`/`ConfigOrInfra` cards.
* **Preconditions:** `M1.4` passed.
* **Files:** `rust_core/src/differ.rs`
* **Implementation Spec & Reference Code:**
  - **Duplicate Name Disambiguation:** If multiple symbols in the same file share a `qualified_name` (e.g., unnamed `<top-level>` or duplicate helper names), suffix occurrences 2, 3... with `#2`, `#3` before building `card_id = format!("{path}::{name}::{change_kind:?}")`.
  - **Matching Order:**
    1. Match named symbols (`qualified_name`) between `base` and `head`.
    2. Match remaining unmatched `is_top_level_exec = true` blocks by **`normalized_hash`**! Equal hash with changed relative `exec_order_index` -> `SymbolChangeKind::ReorderedOnly` (never collapse top-level execution reorders silently!).
    3. Named match with equal hash: if `is_top_level_exec` & relative order changed -> `ReorderedOnly`; else collapse as noise (`raw_diff_lines` added to file's collapsed symbol noise).
  - **Non-Double-Counted Noise Stats:**
    - If a parsed modified/renamed file emits **0** `DiffCard`s while raw text differed -> emit 1 `NoiseFileSummary` (`raw_changed_lines`).
    - If a parsed file emits `>= 1` `DiffCard`s, attach that file's `collapsed_symbol_noise_lines` once onto its first `DiffCard.collapsed_noise_lines` (never sum into both `NoiseFileSummary` and `DiffCard`).
  - **Required Unified Patch Parser (`pub fn parse_unified_patch(raw_patch: &str) -> Vec<SemanticHunk>`):**
    - Scan lines sequentially:
      - Ignore `--- `, `+++ `, and `\ No newline at end of file`.
      - On `@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@`: start a new `SemanticHunk { old_start_line, new_start_line, lines: vec![] }` and initialize cursors `old_cur = old_start`, `new_cur = new_start`. *(Notice `(?:,\d+)?` handles git omitting `,1` on single-line hunks!)*
      - Inside an active hunk:
        - Leading `'+'`: push `DiffLine { kind: Add, old_line: None, new_line: Some(new_cur), text }`, `new_cur += 1`.
        - Leading `'-'`: push `DiffLine { kind: Remove, old_line: Some(old_cur), new_line: None, text }`, `old_cur += 1`.
        - Leading `' '` (or empty context line): push `DiffLine { kind: Context, old_line: Some(old_cur), new_line: Some(new_cur), text }`, `old_cur += 1; new_cur += 1`.
      - Fallback if `raw_patch` has **no** `@@` headers at all: emit 1 hunk starting at `1, 1` assigning sequential `new_line = 1..` (`Context`/`Add`) so `DiffLine` never relies on missing line numbers.
* **Unit Test Matrix:** Pure formatting file -> `NoiseFileSummary` (`cards.isEmpty()`); 1-line semantic edit inside 40 reformatted lines -> 1 `DiffCard` + accurate `collapsed_noise_lines`; swapped top-level statements -> `ReorderedOnly`; `parse_unified_patch` handles `@@ -1 +1,2 @@`, `\ No newline at end of file`, and malformed headerless patches.
* **Verification Command (`powershell`):** `Push-Location "rust_core"; cargo test differ::tests; Pop-Location` -> all tests pass.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M1.6 — `checkpoints.rs` Deterministic Risk Engine

* **Goal:** Detect all 5 structural risk rules before `call_graph` runs (so `StateOrDbWrite` drives layer classification).
* **Preconditions:** `M1.5` passed.
* **Files:** `rust_core/src/checkpoints.rs`
* **Implementation Spec:**
  - Run **both** on AST-parsed `DiffCard`s (comparing `base` and `head` symbol trees) **and** on `ConfigOrInfra` cards (`EnvOrConfigMutation` on `Add`/`Remove` hunk lines).
  - Deterministic ID: `format!("{}::{:?}::{}::{}", card.card_id, rule, is_old_line, line_number)`.
  - **Word-boundary Tokenizer for `AuthBoundaryEdit`:** Split identifiers on `_` and camelCase boundaries (`isAdminUser` -> `["is", "admin", "user"]`, `temperature` -> `["temperature"]`) before checking against `["auth", "user", "role", "admin", "perm", "permission", "token", "session", "acl", "scope"]`.
  - **Two-Tier `StateOrDbWrite` Rule:**
    - Match sinks (`prisma.`, `drizzle`, `knex`, `sequelize`, `mongoose`, `db.`, `session.`, `cursor.execute`, `.commit(`, `.save(`, `.update(`, `.delete(`, `.insert(`, SQL `INSERT`/`UPDATE`/`DELETE`, `fetch`/`axios` `POST`/`PUT`/`PATCH`/`DELETE`):
      - Sink sits on a `DiffLineKind::Add` line -> **`Severity::High`**, `is_old_line = false`.
      - Sink sits on an unchanged (`Context`) line inside a symbol that *also* triggered `AuthBoundaryEdit` or `RemovedErrorHandling` -> **`Severity::Medium`**, `is_old_line = false`.
  - **Remaining Rules:**
    - `RemovedErrorHandling` (`High`): TS/JS `try_statement`/`catch_clause` or Python `try_statement`/`except_clause` count dropped (`is_old_line = true`), or empty `catch {}`/`except: pass` added (`is_old_line = false`).
    - `DroppedAwait` (`High`): TS/JS `await_expression` or Python `await` count dropped while matching call remains in `head` (`is_old_line = false`).
    - `EnvOrConfigMutation` (`Medium`): added/modified `process.env`, `import.meta.env`, `os.environ`, `os.getenv`, or `Add`/`Remove` line on `ExecutionLayer::ConfigOrInfra` card.
* **Unit Test Matrix:** Deleted `catch` -> `High` (`is_old_line = true`); `temperature` variable -> **0** `AuthBoundaryEdit`; deleted `if (!isAdmin)` above unchanged `db.save()` -> `AuthBoundaryEdit (High)` + `StateOrDbWrite (Medium)`; Python dropped `await` -> `DroppedAwait`; `.env.example` `Add` line -> `EnvOrConfigMutation`.
* **Verification Command (`powershell`):** `Push-Location "rust_core"; cargo test checkpoints::tests; Pop-Location` -> all tests pass.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M1.7 — `call_graph.rs` + `api.rs` Final Pipeline Wiring

* **Goal:** Resolve intra-PR imports/calls, invert Tarjan SCC order, classify layers using checkpoints, and wire `api.rs`.
* **Preconditions:** `M1.6` passed.
* **Files:** `rust_core/src/call_graph.rs`, `rust_core/src/api.rs`
* **Implementation Spec:**
  - **Exact `api.rs` Pipeline Order (CRITICAL — `checkpoints` BEFORE `call_graph`):**
    1. Pre-filter & route files (`parser::classify_file`)
    2. Parse ASTs & normalize symbols (`parser` + `normalizer`)
    3. Diff symbols & parse unified patches (`differ`)
    4. Run deterministic checkpoints (`checkpoints` — populates `card.checkpoints`)
    5. Build call graph, classify `ExecutionLayer` (using `StateOrDbWrite` checkpoints + sinks), Tarjan SCC sort, assign `order_index` (`call_graph`)
    6. Populate `WalkthroughDeck` + `DeckStats` (`total_noise_lines_hidden` non-double-counted, `parse_duration_ms` as `u32`).
  - **Import Resolution (POSIX `/` paths):**
    - TS/JS `import_statement`: strip `.js`/`.mjs`/`.cjs` before probing `[".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", "/index.ts", "/index.tsx", "/index.js"]`.
    - Python `import_from_statement`/`import_statement`: resolve relative dots (`.`, `..`) AND intra-PR absolute dotted modules (`from app.auth.verify import check` suffix-matched against `app/auth/verify.py` or `src/app/auth/verify.py`).
  - **Tarjan SCC & Explicit Rank Inversion:**
    - Run Tarjan SCC on directed `caller -> callee` edges (`0..num_sccs`).
    - Because Tarjan outputs sinks/callees first (`tarjan_idx = 0`), invert rank: `let scc_topo_rank = num_sccs - 1 - tarjan_idx;` so **callers precede callees**.
    - Sort `cards` by `(layer_priority, scc_topo_rank, file_path, symbol_start_line)` where `layer_priority` is `EntryPoint(0) < BusinessLogic(1) < StateOrDb(2) < ConfigOrInfra(3) < Unlinked(4)`. Assign dense `order_index = 0..`.
* **Unit Test Matrix:** NodeNext `./auth.js` -> `auth.ts` (`ImportResolved`); Python `src/app/auth.py` absolute import; mutual recursion `a() <-> b()` does not loop and orders `entry -> (a,b) -> db_save`; `order_index` dense `0..cards.len()`.
* **Verification Command (`powershell`):** `Push-Location "rust_core"; cargo test; Pop-Location` -> **all** tests across all modules pass with 0 failures.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.
