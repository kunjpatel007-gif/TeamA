# Agent Guide 02: Lexical Call Graph, Risk Checkpoints & Validation Harness

## Scope & Dependencies
- **Files:** `rust_core/src/call_graph.rs`, `rust_core/src/checkpoints.rs`, `rust_core/src/api.rs`, `rust_core/src/lib.rs`, `rust_core/src/bin/validate_prs.rs`, `rust_core/fixtures/manifest.json`.
- **Contract:** Consumes extracted symbols and `DiffCard`s; produces sorted `order_index`, `ExecutionLayer`, `callers`/`callees` (`SymbolRef`), and `RiskCheckpoint`s per [00-shared-data-contract.md](00-shared-data-contract.md).
- **Hard Rules:** Intra-PR static resolution only (no full-repo indexing or `tsc`), explicit `EdgeConfidence` tags, POSIX `/` path normalization internally (never OS `PathBuf` backslashes on Windows), and 100% deterministic AST checkpoints.

---

## 1. `call_graph.rs` Specification

### Step A — Intra-PR Import Table (TS/JS NodeNext & Python Absolute Support)
Normalize all `file_path` strings to POSIX `/` before resolving relative or module paths:
- **TypeScript / JavaScript (`import_statement`):**
  - Read `source` string literal. Ignore external packages (`"react"`, `"zod"`).
  - For relative paths (`./auth`, `../db/user.js`):
    - **Strip `.js`, `.mjs`, or `.cjs` extensions first** before probing (required for NodeNext / ESM TypeScript repos that import `.ts` files via `.js` specifiers!).
    - Probe candidate extensions against PR file paths:
      `[".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", "/index.ts", "/index.tsx", "/index.js"]`.
  - Map `import_specifier` (`name` -> `alias`), default `import_clause`, or `namespace_import` (`* as ns`).
- **Python (`import_statement`, `import_from_statement`):**
  - **Relative imports (`relative_import`):** Resolve dot count (`.`, `..`) + module segments relative to `file_path`'s directory against `.py` and `/__init__.py`.
  - **Intra-PR absolute imports (`from app.auth.verify import check`):** Convert dotted module `app.auth.verify` into `app/auth/verify.py` (and `app/auth/verify/__init__.py`) and suffix-match against PR file paths (handles `src/` layouts like `src/app/auth/verify.py`!).

### Step B — Call Extraction (Verified Node Kinds)
- **TS / JS:** `call_expression` -> `function` child:
  - `identifier` (`verifyToken(...)`) -> `"verifyToken"`.
  - `member_expression` (`authService.verifyToken(...)`) -> object `"authService"`, property `"verifyToken"`.
- **Python:** `call` -> `function` child:
  - `identifier` -> callee name.
  - `attribute` -> object + attribute name.

### Step C — Edge Matching & Confidence
1. Skip self-calls (`target_card_id == A.card_id`).
2. If local callee matches an entry in `A`'s resolved import table pointing to card `B` -> add edge `A -> B` with `EdgeConfidence::ImportResolved`.
3. Else if callee matches `B.symbol_name` (or unique method suffix among 1–3 candidates in the PR) -> add edge `A -> B` with `EdgeConfidence::LexicalNameMatch`.
4. Populate both `A.callees` and `B.callers` (deduplicated by `target_card_id`).

### Step D — Execution Layer & Tarjan SCC Ordering
Assign `DiffCard.layer`:
1. `ConfigOrInfra`: config files (`.env*`, `*.json`, `*.yaml`, `*.toml`, `Dockerfile`, `pyproject.toml`).
2. `Unlinked`: fallback parse-error cards and unsupported code/script `raw_patch` cards (`.sql`, `.sh`, etc.).
3. `StateOrDb`: any card containing a `StateOrDbWrite` checkpoint **or** matching DB/ORM/storage/mutation sinks (even if unchanged).
4. `EntryPoint`: card with **0 intra-PR `callers`** matching route/controller/component/decorator/`main`/exported-function patterns, OR having `callees` into other PR cards with `0` callers.
5. `BusinessLogic`: remaining modified functions/methods.

**Cycle-Safe Topological Sort (Explicit Tarjan Rank Inversion):**
1. Run Tarjan's Strongly Connected Components (SCC) algorithm on directed `A -> B` (`caller -> callee`) edges.
2. **Invert Tarjan output order:** Tarjan emits sinks (callees) first (`tarjan_idx = 0`), so compute:
   `scc_topo_rank = num_sccs - 1 - tarjan_idx`
   (ensuring **callers sort ahead of callees**!).
3. Sort `cards` by `(layer_priority, scc_topo_rank, file_path, symbol_start_line)` where:
   - `layer_priority`: `EntryPoint (0) -> BusinessLogic (1) -> StateOrDb (2) -> ConfigOrInfra (3) -> Unlinked (4)`
   - `symbol_start_line`: `ExtractedSymbol.start_line` (fallback `hunks.first().map(|h| h.new_start_line).unwrap_or(0)`).
4. Assign dense `card.order_index = idx as u32`.

---

## 2. `checkpoints.rs` Specification

Generate deterministic IDs: `id = format!("{card_id}::{rule:?}::{is_old_line}::{line_number}")`.

| Rule | Severity | Exact Detection Condition |
|:---|:---|:---|
| `RemovedErrorHandling` | `High` | `try_statement`/`catch_clause` (TS/JS) or `try_statement`/`except_clause` (Python) count decreased from `base` to `head` (`is_old_line = true`), **OR** a newly added `catch_clause`/`except_clause` has an empty body or only `pass`/comment (`is_old_line = false`). |
| `AuthBoundaryEdit` | `High` | Early-return/throw `if_statement` within the first 5 statements of `base` body referencing word-boundary auth tokens (`auth`, `user`, `role`, `admin`, `perm`, `permission`, `token`, `session`, `acl`, `scope`) was removed/modified (`is_old_line = true` if deleted), **OR** Python auth decorator changed. *Note: Split identifiers on camelCase and `_` boundaries first so `temperature` never matches `perm`.* |
| `StateOrDbWrite` | `High` / `Medium` | Match sink prefixes/methods (`prisma.`, `drizzle`, `knex`, `sequelize`, `mongoose`, `db.`, `session.`, `cursor.execute`, `.commit(`, `.save(`, `.update(`, `.delete(`, `.insert(`, SQL `INSERT`/`UPDATE`/`DELETE`, `fetch`/`axios` `POST`/`PUT`/`PATCH`/`DELETE`):<br>• **`Severity::High`**: call sits on a `DiffLineKind::Add` line (`is_old_line = false`).<br>• **`Severity::Medium`**: call is unchanged (`Context`) inside a symbol that *also* triggered `AuthBoundaryEdit` or `RemovedErrorHandling` (guards against deleted checks above existing DB writes). |
| `DroppedAwait` | `High` | `await_expression` (TS/JS) or `await` (Python) count decreased on a matching callee call that exists in `head` without `await` (`is_old_line = false`). |
| `EnvOrConfigMutation` | `Medium` | Edits in AST-parsed files referencing `process.env`, `import.meta.env`, `os.environ`, `os.getenv`, **OR** any `Add`/`Remove` hunk inside `ExecutionLayer::ConfigOrInfra` cards (`.env*`, `package.json`, `pyproject.toml`, permissions/config files). |

- `title` uses factual AST templates; `evidence_snippet` trims the exact line at `line_number` (max 160 chars).

---

## 3. `api.rs`, `lib.rs` & `validate_prs.rs`

### FRB Entry Point (`rust_core/src/api.rs`)
```rust
pub use crate::models::*;

#[flutter_rust_bridge::frb]
pub fn analyze_pull_request(request: PrAnalyzeRequest) -> Result<WalkthroughDeck, String>
```
**Pipeline order inside `analyze_pull_request`:** pre-filter/route (`parser`) -> parse & normalize (`parser` + `normalizer`) -> diff & `parse_unified_patch` (`differ`) -> **checkpoints (`checkpoints`) BEFORE `call_graph`** (so `StateOrDbWrite` drives `ExecutionLayer::StateOrDb`) -> call graph + Tarjan SCC sort (`call_graph`). Expose `pub mod api;` from `rust_core/src/lib.rs`. Populate `DeckStats.parse_duration_ms` as `u32`.

### Phase-0 Harness (`validate_prs.rs` stub + `rust_core/fixtures/manifest.json`)
`manifest.json` is an array of `{"file": "...", "category": "pure_format|real_pr|synthetic_bug", "expected_checkpoint_rule": "DroppedAwait|null"}`. `validate_prs.rs` runs automated CI assertions and writes `rust_core/target/checkpoint_audit.md` for human false-positive review:
- Supported-file clean parse rate `>= 98%`
- `0%` missed synthetic semantic bugs (`synthetic_bug` fixtures)
- `>= 85%` whole-file collapse rate on `pure_format` fixtures
- `< 150 ms` per 15-file PR in `--release`
- Manual sign-off on `target/checkpoint_audit.md` confirming `<= 20%` obvious checkpoint false positives
