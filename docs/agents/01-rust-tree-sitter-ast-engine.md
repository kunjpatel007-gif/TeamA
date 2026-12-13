# Agent Guide 01: Rust Tree-sitter AST & Noise-Stripping Engine

## Scope & Dependencies
- **Files:** `rust_core/Cargo.toml`, `rust_core/src/parser.rs`, `rust_core/src/normalizer.rs`, `rust_core/src/differ.rs`.
- **Contract:** Reads `PrFileInput` and emits `DiffCard`s / `NoiseFileSummary` / `SkippedFile` per [00-shared-data-contract.md](00-shared-data-contract.md).
- **Exact `Cargo.toml` Configuration:**
  ```toml
  [package]
  name = "diffwalk_core"
  version = "0.1.0"
  edition = "2021"

  [lib]
  name = "diffwalk_core"
  crate-type = ["cdylib", "staticlib", "rlib"]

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
- **Hard Rules:** Zero runtime grammar downloads (`tree_sitter_language_pack` is prohibited), zero disk/network I/O, zero LLMs, and always parse complete `base_content` / `head_content` files (never partial `.patch` hunks).

---

## 1. `parser.rs` & File Routing Specification

### Public API
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportedLang { TypeScript, Tsx, JavaScript, Python }

pub fn detect_language(path: &str) -> Option<SupportedLang>
pub fn parse_source(lang: SupportedLang, source: &str) -> Result<tree_sitter::Tree, String>
pub fn has_fatal_parse_error(tree: &tree_sitter::Tree) -> bool
```

### Exact Grammar & File Routing Rules
| File Category | Routing Target |
|:---|:---|
| `.ts`, `.mts`, `.cts` | Parse via `tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()` |
| `.tsx` | Parse via `tree_sitter_typescript::LANGUAGE_TSX.into()` |
| `.js`, `.jsx`, `.mjs`, `.cjs` | Parse via `tree_sitter_javascript::LANGUAGE.into()` |
| `.py`, `.pyw` | Parse via `tree_sitter_python::LANGUAGE.into()` |
| Config / infra (`.env*`, `*.json` excluding lockfiles, `*.yaml`, `*.yml`, `*.toml`, `Dockerfile`, `pyproject.toml`) | `ExecutionLayer::ConfigOrInfra` (`symbol_kind: Config`, `symbol_name: "<file>"`) via `parse_unified_patch` or line diff |
| Unsupported code/scripts (`.sql`, `.sh`, `.prisma`, `.graphql`, `.rs`, `.dart`, `.go`, `.java`, `.kt`, `.swift`, `.c`, `.cpp`, `.rb`, `.php`, `.css`, `.html`) | `ExecutionLayer::Unlinked` card via `parse_unified_patch` if `patch.len() <= MAX_PATCH_FALLBACK_BYTES` (`100_000`), else `SkippedFile` |
| Unsupported readable prose docs (`.md`, `.txt`, `.rst`, `.adoc`) | `SkippedFile { file_path, reason: "Documentation file", raw_patch: Some(...) }` if `<= 100_000` bytes (stored temporarily in Drift `cached_decks` so users can still read it from the drawer without cluttering code cards) |
| Lockfiles (8), generated/minified globs, binaries, pure renames (`Renamed && changes == 0`) | `SkippedFile { file_path, reason, raw_patch: None }` |
| Oversized (`> 512_000` bytes) OR non-lockfile/non-binary/non-generated/non-prose/non-pure-rename with `base_content: None, head_content: None` | `ExecutionLayer::Unlinked` via `parse_unified_patch` if `raw_patch` is `Some` and `<= 100_000` bytes, else `SkippedFile { raw_patch: None }` |

- **Empty-Safe Fatal Parse Check (`has_fatal_parse_error`):**
  - Return `false` if `root.child_count() == 0 && !root.is_error()` (valid empty file!).
  - Return `true` if `root.is_error()` OR `(root.child_count() > 0 && error_children * 2 > root.child_count())`.
  - On fatal parse error, emit an `ExecutionLayer::Unlinked` card carrying `raw_patch` rather than failing the PR.

---

## 2. `normalizer.rs` Specification

### Verified Grammar Node Kinds (`node-types.json`)
| Concept | TypeScript (`0.23.2`) & JavaScript (`0.25.0`) | Python (`0.25.0`) |
|:---|:---|:---|
| Comments (strip) | `comment`, `html_comment` | `comment` |
| Imports (canonicalize) | `import_statement` (`import_clause`, `named_imports`, `import_specifier`, `namespace_import`) | `import_statement`, `import_from_statement` (`relative_import`, `import_prefix`, `aliased_import`) |
| Exports & Overloads (unwrap / skip) | `export_statement` (unwrap declaration child; `export default` anonymous -> `"default"`); skip bodyless TS `function_signature` / `method_signature` overloads | *(n/a)* |
| Functions | `function_declaration`, `generator_function_declaration` | `function_definition`, `decorated_definition` (unwrap `function_definition`) |
| Assigned Functions | `lexical_declaration` / `variable_declaration` -> `variable_declarator` whose `value` is `arrow_function` or `function_expression` | *(n/a)* |
| Classes, Methods & Arrow Fields | `class_declaration`, `abstract_class_declaration` (TS) -> `class_body` -> `method_definition` (prefix `get:`/`set:` for accessors) & `public_field_definition` (TS) / `field_definition` (JS) with arrow/function value | `class_definition` & `decorated_definition` (wrapping `class_definition`) -> `block` -> `function_definition` / `decorated_definition` |
| Type-only TS Declarations | `interface_declaration`, `type_alias_declaration`, `enum_declaration` -> mark `is_top_level_exec = false` | *(n/a)* |
| Top-level Statements | Named top-level `lexical_declaration`/`variable_declaration` -> use bound identifier (`"foo"`); remaining unnamed blocks -> `is_top_level_exec = true` | Named top-level `assignment` -> target identifier; remaining unnamed blocks -> `is_top_level_exec = true` |

### Structural AST Normalization Algorithm (Fixes Indentation & 1-Tuples)
```rust
pub struct ExtractedSymbol {
    pub qualified_name: String,
    pub kind: SymbolKind,
    pub start_line: u32,        // 1-based
    pub end_line: u32,          // 1-based
    pub raw_text: String,
    pub normalized_hash: u64,   // Deterministic 64-bit FNV-1a (never RandomState DefaultHasher)
    pub is_top_level_exec: bool,
    pub exec_order_index: u32,  // Position among top-level executable statements
}
```
1. **Structural S-Expression Token Stream (`normalize_node`):**
   - Walk DFS over the symbol AST with `TreeCursor`.
   - **Skip** `comment` and `html_comment` subtrees completely.
   - On entering every **named non-leaf node**, feed `(` + `node.kind()` into the FNV-1a hasher (`0xcbf29ce484222325` / `0x100000001b3`) and feed `)` on leaving it—preserving Python `block` / `if_statement` / `try_statement` indentation boundaries!
   - On **every leaf node (both named and anonymous)**: skip anonymous `";"` tokens; skip `","` **only when** it is a trailing comma whose parent node kind is NOT Python `tuple` or `tuple_pattern`; feed `(node.kind(), trimmed_slice)` for all remaining leaves (preserving operators `+`, `-`, `!`, `==`, `!=`, identifiers, and literals).
   - Canonicalize `import_statement` / `import_from_statement`: extract module path + sorted `(imported_name, alias)` specifiers and hash into a single per-file `<imports>` symbol.
   - Always keep `raw_text` untouched for display.

---

## 3. `differ.rs` Specification

### Symbol Matching & `ReorderedOnly` Detection
1. Disambiguate colliding `qualified_name`s within a file (`#2`, `#3`) before matching, then match named symbols (`Function`, `Method`, `Class`, named `TopLevel`, `<imports>`) between `base` and `head` by `qualified_name`.
2. For remaining **unnamed** `is_top_level_exec = true` blocks that did not match by name:
   - First match unmatched `base` and `head` blocks by **`normalized_hash`**!
   - If matched by hash and their relative `exec_order_index` sequence changed -> emit `SymbolChangeKind::ReorderedOnly` (shows minimal hunk so reviewers verify TDZ / decorator side effects).
   - If matched by hash and order did not change -> pure formatting/comment noise.
3. For named matches with `base.normalized_hash == head.normalized_hash`:
   - If `is_top_level_exec == true` and relative order among top-level executable statements changed -> `SymbolChangeKind::ReorderedOnly`.
   - Otherwise -> **noise collapsed!** Compute raw changed lines within that symbol (only when raw text differed) into `collapsed_noise_lines`.
4. **Whole-File Collapse & Exact `total_noise_lines_hidden` Accounting:**
   - If a `Modified` or `Renamed` parsed file produces **0** `DiffCard`s (while raw text differed), emit 1 `NoiseFileSummary` into `collapsed_noise_files` with `raw_changed_lines` = count of raw added/removed lines in that file.
   - If a parsed file emits `>= 1` `DiffCard`s, attach that file's `collapsed_symbol_noise_lines` once onto its first `DiffCard.collapsed_noise_lines`.
   - `DeckStats.total_noise_lines_hidden = sum(collapsed_noise_files.raw_changed_lines) + sum(cards.collapsed_noise_lines)` — never count the same file in both!
5. **Line Diffing (`build_semantic_hunks`) & `parse_unified_patch`:**
   - Split `base.raw_text` and `head.raw_text` into lines and run Myers / LCS diff (cap fallback to whole-symbol remove+add if `base_lines * head_lines > 250_000`).
   - Implement `parse_unified_patch(raw_patch: &str) -> Vec<SemanticHunk>` parsing `@@ -old(?:,c)? +new(?:,c)? @@` headers (skipping `\ No newline at end of file`) so `ConfigOrInfra` and `Unlinked` cards populate 1-based `old_line`/`new_line` accurately.
   - Emit `SemanticHunk`s with up to **3 context lines** above/below edits and 1-based `old_line` / `new_line`.
   - Set `card_id = format!("{}::{}::{:?}", file.path, sym.qualified_name, change_kind)`.

---

## Unit Test Checklist (`cargo test`)
- `parser.rs`: `.TS`/`.tsx`/`.js`/`.mjs`/`.py`/config/`.sql`/`.md`/lockfiles; empty file returns `has_fatal_parse_error == false`; TSX fails under `TypeScript` and passes under `Tsx`.
- `normalizer.rs`: Prettier multi-line reformat, comment edits, semicolon removal, and sorted imports yield identical `normalized_hash`; **Python dedenting a statement out of `if is_admin:` changes the hash**; **Python `(x,)` vs `(x)` yields different hashes**; `export function` and `@dataclass class Foo` unwrap to real symbol names.
- `differ.rs`: Pure formatting file collapses to `NoiseFileSummary` with exact non-double-counted `total_noise_lines_hidden`; 1-line edit inside 40 reformatted lines emits 1 `DiffCard`; swapping two top-level statements emits `ReorderedOnly`.
