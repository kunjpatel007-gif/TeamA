# Member 2 Agent Blueprint: GitHub Ingestion, Drift SQLite Cache, Inbox UI & Phase-0 Harness

> **Mandatory First Read:** [00a-agent-operating-rules.md](../00a-agent-operating-rules.md) — follow Verbatim-First, Atomic Checkpoints (1–3 files max), Anti-Tampering, 3-Strike Escalation, PowerShell syntax, `.gitignore` rules, and Human-Approval Commit rules.

## Role & Ownership
You bridge GitHub's REST/Search APIs with on-device Drift SQLite caching, own the Review Inbox UI, and implement the Phase-0 CLI validation harness + PR fixture suite for `rust_core`.

### Owned Files
- `flutter_app/lib/core/storage/checkpoint_review_store.dart` (pure Dart, **zero** Drift imports)
- `flutter_app/lib/core/storage/app_database.dart` (+ Drift DAOs & generated `.g.dart`)
- `flutter_app/lib/core/github/github_client.dart`
- `flutter_app/lib/core/github/pr_fetcher.dart`
- `flutter_app/lib/features/inbox/` (`inbox_screen.dart`, `inbox_controller.dart`, `pr_url_parser.dart`)
- `rust_core/src/bin/validate_prs.rs`
- `rust_core/fixtures/manifest.json` + `rust_core/fixtures/*.json`

### Shared Contracts With Teammates
- **Consumes from Member 3:** `flutter_app/lib/core/auth/token_provider.dart` (`AuthStatus`, `AuthRequiredException`, `TokenProvider`) and `WalkthroughDeckCodec`.
- **Provides to Member 4:** `checkpoint_review_store.dart` (`CheckpointReviewEntry`, `CheckpointReviewStore`, `InMemoryCheckpointReviewStore`) implemented on `CheckpointReviewsDao`.
- **Consumes from Member 1:** `models.rs` (`PrAnalyzeRequest`, `WalkthroughDeck`) and `analyze_pull_request`.

---

## Checkpoint M2.1 — Pure-Dart `CheckpointReviewStore` Interface

* **Goal:** Create the zero-Drift-dependency checkpoint persistence interface so Member 4 develops and tests on Day 1 without waiting for `drift_dev`.
* **Preconditions:** `flutter_app/lib/core/storage/` exists.
* **Files:** `flutter_app/lib/core/storage/checkpoint_review_store.dart`, `flutter_app/test/core/storage/checkpoint_review_store_test.dart`
* **Implementation Spec (Verbatim — ZERO Drift imports in this file):**
  ```dart
  class CheckpointReviewEntry {
    const CheckpointReviewEntry({
      required this.prKey,
      required this.checkpointId,
      required this.verified,
      required this.note,
      required this.updatedAtEpochMs,
    });

    final String prKey;
    final String checkpointId;
    final bool verified;
    final String note;
    final int updatedAtEpochMs;
  }

  abstract interface class CheckpointReviewStore {
    Stream<List<CheckpointReviewEntry>> watchReviewsForPr(String prKey);
    Future<void> upsertReview({
      required String prKey,
      required String checkpointId,
      required bool verified,
      required String note,
    });
    Future<void> deleteReviewsForPr(String prKey);
  }

  class InMemoryCheckpointReviewStore implements CheckpointReviewStore {
    // Broadcast StreamController per prKey for immediate Day-1 UI and widget tests
  }
  ```
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; flutter test test/core/storage/checkpoint_review_store_test.dart; Pop-Location` -> passes.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M2.2 — Drift SQLite 5-Table Schema, TTL & 50 MB LRU Eviction

* **Goal:** Implement all 5 Drift tables, `CheckpointReviewsDao` (`implements CheckpointReviewStore`), 7-day temporary TTL purge, 50 MB LRU eviction, and full logout wipe.
* **Preconditions:** `M2.1` passed; `drift`, `drift_flutter`, `drift_dev`, `build_runner` added by Member 3 in `pubspec.yaml`.
* **Files:** `flutter_app/lib/core/storage/app_database.dart`, `flutter_app/test/core/storage/app_database_test.dart`
* **Implementation Spec:**
  - **Exact 5 Tables:**
    ```dart
    class CachedBlobs extends Table {
      TextColumn get repoFullName => text()();
      TextColumn get path => text()();
      TextColumn get commitSha => text()();
      TextColumn get content => text()();
      IntColumn get byteSize => integer()();
      IntColumn get lastAccessedAt => integer()();
      @override
      Set<Column> get primaryKey => {repoFullName, path, commitSha};
    }

    class CachedDecks extends Table {
      TextColumn get owner => text()();
      TextColumn get repo => text()();
      IntColumn get prNumber => integer()();
      TextColumn get headSha => text()();
      TextColumn get deckJson => text()();
      IntColumn get createdAt => integer()();
      @override
      Set<Column> get primaryKey => {owner, repo, prNumber, headSha};
    }

    class CachedEtags extends Table {
      TextColumn get requestUrl => text()();
      TextColumn get etag => text()();
      TextColumn get responseJson => text()();
      IntColumn get updatedAt => integer()();
      @override
      Set<Column> get primaryKey => {requestUrl};
    }

    class InboxItems extends Table {
      TextColumn get owner => text()();
      TextColumn get repo => text()();
      IntColumn get prNumber => integer()();
      TextColumn get title => text()();
      TextColumn get author => text()();
      TextColumn get updatedAt => text()();
      @override
      Set<Column> get primaryKey => {owner, repo, prNumber};
    }

    class CheckpointReviews extends Table {
      TextColumn get prKey => text()();
      TextColumn get checkpointId => text()();
      BoolColumn get verified => boolean().withDefault(const Constant(false))();
      TextColumn get note => text().withDefault(const Constant(''))();
      IntColumn get updatedAt => integer()();
      @override
      Set<Column> get primaryKey => {prKey, checkpointId};
    }
    ```
  - **Database Constructor (`NativeDatabase.memory()` testing):** Accept `AppDatabase(QueryExecutor e)` alongside `AppDatabase.defaults()`. *Windows Test Note:* When running `flutter test` on Windows with `NativeDatabase.memory()`, ensure `sqlite3` `3.x` native hooks (via `drift_flutter`) or `sqlite3.dll` in `flutter_app/` is present so Dart VM tests resolve SQLite.
  - **Exact 7-Day Temporary TTL Purge:**
    - Run inside `beforeOpen` (on DB initialization) AND before inserting into `cached_decks`:
      `DELETE FROM cached_decks WHERE created_at < (nowMs - 604800000);`
      `DELETE FROM cached_blobs WHERE last_accessed_at < (nowMs - 604800000);`
    - **`checkpoint_reviews` is explicitly EXEMPT from the 7-day TTL purge** (only deleted via `deleteReviewsForPr` or full logout wipe!).
  - **Exact 50 MB LRU Eviction (`52_428_800` bytes):**
    - After inserting into `cached_blobs`, run inside a transaction:
      1. Query `SELECT COALESCE(SUM(byte_size), 0) FROM cached_blobs`.
      2. While total `> 52_428_800`, select oldest rows `ORDER BY last_accessed_at ASC LIMIT 25` and delete until `<= 52_428_800`.
  - **Privacy Wipe on `AuthStatus.unauthenticated`:**
    - Subscribe to `tokenProvider.statusStream` (broadcast stream from `token_provider.dart`); on `AuthStatus.unauthenticated`, run a transaction deleting ALL rows from `cached_blobs`, `cached_decks`, `cached_etags`, `inbox_items`, and `checkpoint_reviews`.
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; dart run build_runner build --delete-conflicting-outputs; flutter test test/core/storage/app_database_test.dart; Pop-Location` -> passes all DB tests (SHA cache hit, 7-day TTL exempting `checkpoint_reviews`, 50 MB LRU eviction, 5-table logout wipe).
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M2.3 — `github_client.dart` (Headers, ETags, 401 Replay & Search Debounce)

* **Goal:** Implement authenticated GitHub REST/Search HTTP wrapper with ETag conditional caching and quota guards.
* **Preconditions:** `M2.2` passed; `token_provider.dart` exists.
* **Files:** `flutter_app/lib/core/github/github_client.dart`, `flutter_app/test/core/github/github_client_test.dart`
* **Implementation Spec:**
  - **Mandatory Headers on Every Request:**
    - `Authorization: Bearer $token`
    - `User-Agent: DiffWalk/1.0`
    - `X-GitHub-Api-Version: 2022-11-28`
  - **ETags (JSON endpoints ONLY):** Store `ETag` in `cached_etags` only for JSON APIs (`/pulls/{n}`, `/pulls/{n}/files`, `/search/issues`) — **never** for `/contents` raw blob responses. On `304 Not Modified`, return `cached_etags.response_json`.
  - **401 Single Replay:** On HTTP `401`, call `await tokenProvider.forceRefresh(failedToken: usedToken)` and replay the exact request once.
  - **Search API Cooldown (30 req/min limit):** Enforce `DateTime.now().difference(_lastInboxSearch) < Duration(seconds: 15)` on `/search/issues?q=is:pr+is:open+review-requested:@me`; return cached `inbox_items` during cooldown.
  - **Secondary Rate Limits:** Check `Retry-After` and `x-ratelimit-remaining == "0"` and throw a typed `GitHubRateLimitException(resetAt)`.
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; flutter test test/core/github/github_client_test.dart; Pop-Location` -> passes.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M2.4 — `pr_fetcher.dart` (Subdirectory Encoding, Concurrency Pool & Streaming Cap)

* **Goal:** Fetch full base/head file blobs commit-pinned, avoiding wasted calls on unsupported scripts, forks, and huge files.
* **Preconditions:** `M2.3` passed.
* **Files:** `flutter_app/lib/core/github/pr_fetcher.dart`, `flutter_app/test/core/github/pr_fetcher_test.dart`
* **Implementation Spec & Reference Code:**
  - **PR URL Regex:** `RegExp(r'^https?://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+)/pull/(\d+)(?:/.*)?$')`
  - **Segment Encoding (Fixes Subdirectory 404s):**
    ```dart
    String encodeGitHubPath(String path) =>
        path.split('/').map(Uri.encodeComponent).join('/');
    ```
  - **Shared Pre-Filter Constants:** `maxFileBytes = 512000`, `maxPatchFallbackBytes = 100000`, `maxDiffLinesPrefilter = 4000`, 8 lockfiles, binary extensions, generated globs.
  - **Step-by-Step Fetcher:**
    1. `GET /repos/$owner/$repo/pulls/$prNumber`: read `baseSha = base['sha']`, `headSha = head['sha']`, `baseRepo = base['repo']['full_name']`, `headRepo = head['repo']?['full_name'] ?? baseRepo`.
    2. Paginate `GET /repos/$owner/$repo/pulls/$prNumber/files?per_page=100&page=$page` (cap at 3 pages / 300 files). Map statuses: `added`/`copied` -> `Added`, `modified`/`changed` -> `Modified`, `removed` -> `Removed`, `renamed` -> `Renamed`.
    3. **Skip `/contents` Downloads Early** (pass `base_content: null, head_content: null`) for:
       - Lockfiles, binaries, generated/minified globs
       - Pure renames (`status == 'renamed' && changes == 0`)
       - Oversized diffs (`(additions + deletions) > 4000`) -> pass capped/null `raw_patch`
       - Unsupported prose docs (`.md`, `.txt`, `.rst`, `.adoc`) -> pass `raw_patch <= 100_000` bytes
       - Unsupported code/scripts (`.sql`, `.sh`, `.prisma`, `.graphql`, `.rs`, `.dart`, `.go`, `.java`, `.kt`, `.swift`, `.c`, `.cpp`, `.rb`, `.php`, `.css`, `.html`) -> **do NOT fetch base/head blobs**; pass `raw_patch <= 100_000` bytes directly!
       - Only **TS/TSX/JS/Python** and **config files** (`.env*`, non-lockfile `*.json`, `*.yaml`, `*.yml`, `*.toml`, `Dockerfile`, `pyproject.toml`) proceed to blob download.
    4. **Bounded Concurrency Pool (Max 6 In-Flight) + Streaming 512 KB Abort:**
       ```dart
       Future<String?> fetchRawBlobCapped(String repoFullName, String filePath, String refSha) async {
         // Check Drift cached_blobs first; on miss stream with Accept: application/vnd.github.raw+json
         final builder = BytesBuilder(copy: false);
         await for (final chunk in streamedResponse.stream) {
           builder.add(chunk);
           if (builder.length > 512000) {
             // Abort immediately before OOM; caller falls back to capped raw_patch
             client.closeAbortedStream();
             return null;
           }
         }
         try {
           return utf8.decode(builder.takeBytes());
         } on FormatException {
           return null; // Extensionless binary -> SkippedFile
         }
       }
       ```
       If `headRepo != baseRepo` returns `404`, retry once against `baseRepo`. Handle `403 too_large` cleanly via `raw_patch <= 100_000` fallback.
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; flutter test test/core/github/pr_fetcher_test.dart; Pop-Location` -> passes all mock cases (`added`, `copied`, `removed`, `renamed`, `changes == 0`, `head.repo == null`, `.sql` skips blob fetch, subdirectory `/`, `> 512_000` stream abort without `Content-Length`, `FormatException`, `<= 6` concurrency).
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M2.5 — Review Inbox UI (`features/inbox/`)

* **Goal:** Build Inbox list, manual PR URL input, and `AppLifecycleState.resumed` clipboard PR banner.
* **Preconditions:** `M2.3`, `M2.4` passed.
* **Files:** `flutter_app/lib/features/inbox/pr_url_parser.dart`, `inbox_controller.dart`, `inbox_screen.dart`
* **Implementation Spec:** Render `inbox_items`, enforce Search cooldown on pull-to-refresh, validate pasted URLs with `pr_url_parser.dart`, and inspect `Clipboard.getData('text/plain')` on resume without repeating an already-dismissed URL.
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; flutter test test/features/inbox/; Pop-Location` -> passes.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M2.6 — Phase-0 PR Fixtures & `validate_prs.rs` CLI Benchmark

* **Goal:** Build `rust_core/fixtures/` (`manifest.json` + 15–25 real PRs + 5 synthetic bugs) and `validate_prs.rs` benchmark runner.
* **Preconditions:** Member 1 completed `M1.7` (`cargo test` passing).
* **Files:** `rust_core/fixtures/manifest.json`, `rust_core/fixtures/*.json`, `rust_core/src/bin/validate_prs.rs`
* **Implementation Spec:**
  - **Exact `rust_core/fixtures/manifest.json` Schema & Minimal Sample:**
    ```json
    [
      {
        "file": "prettier_reformat_pr12.json",
        "category": "pure_format",
        "expected_checkpoint_rule": null
      },
      {
        "file": "trap_dropped_await.json",
        "category": "synthetic_bug",
        "expected_checkpoint_rule": "DroppedAwait"
      },
      {
        "file": "fastapi_auth_pr88.json",
        "category": "real_pr",
        "expected_checkpoint_rule": null
      }
    ]
    ```
    Categories: `"pure_format"` (5 PRs), `"real_pr"` (5–10 TS/JS + 5–10 Python PRs), `"synthetic_bug"` (5 traps: `!` flip inside 40 reformatted lines, dropped `await`, removed `if (!isAdmin)`, top-level `const` reorder, deleted `except` block).
  - **Minimal Valid `PrAnalyzeRequest` Fixture Sample (`trap_dropped_await.json`):**
    ```json
    {
      "owner": "acme",
      "repo": "cache-svc",
      "pr_number": 7,
      "head_sha": "a1b2c3d4",
      "files": [
        {
          "path": "src/cache.ts",
          "previous_path": null,
          "status": "Modified",
          "base_content": "export async function writeCache(db: any, k: string) {\n  await db.set(k, 1);\n}\n",
          "head_content": "export async function writeCache(db: any, k: string) {\n  db.set(k, 1);\n}\n",
          "raw_patch": null
        }
      ]
    }
    ```
  - **`validate_prs.rs` CLI Report & `rust_core/target/checkpoint_audit.md` Format:**
    1. Load `manifest.json`, call `diffwalk_core::api::analyze_pull_request(req)` per fixture.
    2. Print summary metrics to stdout (`Parse rate`, `Synthetic bugs caught`, `Pure-format collapse %`, `Avg ms / 15-file PR`). Assert exit gates (`>= 98%` parse, `0%` missed `synthetic_bug`, `>= 85%` `pure_format` collapse, `< 150 ms` per 15-file PR `--release`); exit non-zero on failure.
    3. Write `rust_core/target/checkpoint_audit.md`:
       ```markdown
       # Phase-0 Checkpoint Audit
       | Fixture | Card | Rule | Severity | Line | Evidence | False Positive? (Y/N) |
       |:---|:---|:---|:---|:---|:---|:---|
       | fastapi_auth_pr88.json | `src/auth.py::login::Modified` | `AuthBoundaryEdit` | `High` | `L14` | `if not user:` | [ ] |
       ```
* **Verification Command (`powershell`):**
  `Push-Location "rust_core"; cargo run --release --bin validate_prs; Pop-Location` -> exits `0` printing metrics summary and writing `target/checkpoint_audit.md`.
* **Human Gate (PAUSE):** Present `rust_core/target/checkpoint_audit.md` to human for manual `<= 20%` false-positive sign-off before proceeding!
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.
