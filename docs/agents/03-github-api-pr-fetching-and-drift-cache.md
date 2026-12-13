# Agent Guide 03: GitHub PR Fetching, Drift Cache & Inbox

## Scope & Dependencies
- **Files:** `flutter_app/lib/core/github/github_client.dart`, `flutter_app/lib/core/github/pr_fetcher.dart`, `flutter_app/lib/core/storage/{checkpoint_review_store.dart, app_database.dart}` (+ DAOs), `flutter_app/lib/features/inbox/`, `rust_core/fixtures/manifest.json` + `*.json`, `rust_core/src/bin/validate_prs.rs`.
- **Contract:** Produces `PrAnalyzeRequest` matching [00-shared-data-contract.md](00-shared-data-contract.md) and persists `WalkthroughDeck` JSON + `checkpoint_reviews` locally.
- **Auth Dependency:** Receives a valid Bearer token via `TokenProvider` from `flutter_app/lib/core/auth/token_provider.dart` (see [04-oauth-pkce-refresh-mutex-and-worker.md](04-oauth-pkce-refresh-mutex-and-worker.md)).

---

## 1. GitHub HTTP Headers & PR Fetching (`github_client.dart`, `pr_fetcher.dart`)

### Mandatory Request Headers
Every GitHub API call must include:
- `Authorization: Bearer {token}`
- `User-Agent: DiffWalk/1.0` *(GitHub rejects requests missing `User-Agent` with HTTP `403`)*
- `X-GitHub-Api-Version: 2022-11-28`

### PR URL Parsing
Match `^https?://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+)/pull/(\d+)(?:/.*)?$` -> `(owner, repo, prNumber)`.

### Path Encoding Helper (Fixes Subdirectory 404s)
Never pass a full repo path through `Uri.encodeComponent` (it turns `/` into `%2F` and returns `404`). Encode segment-by-segment:
```dart
String encodeGitHubPath(String path) =>
    path.split('/').map(Uri.encodeComponent).join('/');
```

### Exact 4-Step Fetch Algorithm
1. **PR Metadata:** `GET https://api.github.com/repos/{owner}/{repo}/pulls/{prNumber}`
   - `baseSha = json['base']['sha']`
   - `headSha = json['head']['sha']`
   - `baseRepo = json['base']['repo']['full_name']`
   - `headRepo = json['head']['repo']?['full_name'] ?? baseRepo` *(handles deleted contributor forks)*
2. **Paginated File List:**
   - Loop `page = 1..`: `GET /repos/{owner}/{repo}/pulls/{prNumber}/files?per_page=100&page={page}` until `items.length < 100` (cap at 3 pages / 300 files and show truncated warning if capped).
   - Map GitHub status strings: `"added"` / `"copied"` -> `Added`; `"modified"` / `"changed"` -> `Modified`; `"removed"` -> `Removed`; `"renamed"` -> `Renamed`.
3. **Pre-Filter Before Fetching Blobs (Shared Constants from Guide `00`):**
   Skip `/contents` calls for:
   - The 8 lockfiles, binary extensions, and generated/minified patterns in Guide `00`
   - Pure renames (`status == 'renamed' && changes == 0`)
   - Oversized diffs (`(additions + deletions) > 4000`)
   - Unsupported readable prose docs (`.md`, `.txt`, `.rst`, `.adoc`) and unsupported code/scripts (`.sql`, `.sh`, `.prisma`, `.graphql`, `.rs`, `.dart`, `.go`, etc.) -> skip `/contents` blob downloads and pass `raw_patch` (capped `<= 100_000` bytes) directly! Only TS/TSX/JS/Python and config files trigger full blob fetches.
4. **Bounded Raw Blob Fetching (`Accept: application/vnd.github.raw+json`):**
   - Run blob fetches through a **bounded concurrency pool (max 6 in-flight requests)** and respect `Retry-After` / `x-ratelimit-remaining == 0` headers.
   - **Base blob** (skip on `Added` / `copied`): check Drift `cached_blobs` for `(baseRepo, previous_filename ?? filename, baseSha)`; on miss, fetch `GET /repos/{baseRepo}/contents/{encodeGitHubPath(basePath)}?ref={baseSha}`.
   - **Head blob** (skip on `Removed`): check Drift `cached_blobs` for `(headRepo, filename, headSha)`; on miss, fetch `GET /repos/{headRepo}/contents/{encodeGitHubPath(filename)}?ref={headSha}` (retry once against `baseRepo` if fork returns `404`).
   - **Streaming 512 KB Abort & UTF-8 Guard:**
     - Chunked/gzipped responses may omit `Content-Length`. Read response bytes incrementally and **abort stream immediately if byte count exceeds `512_000` bytes**, routing to `raw_patch` (`<= 100_000` bytes) or `SkippedFile`.
     - Wrap `utf8.decode(bytes)` in `try/on FormatException`—extensionless binary files fall back cleanly to `SkippedFile`.
     - Handle `403` (`too_large`) cleanly using `raw_patch` (`<= 100_000` bytes) fallback.

---

## 2. Rate Limits, ETags & Auth-Retry (`github_client.dart`)
- **ETag Conditional Requests (JSON endpoints only):** Store `ETag` in `cached_etags` ONLY for JSON endpoints (`/pulls/{n}`, `/pulls/{n}/files`, `/search/issues`)—never store raw `/contents` blobs in `cached_etags`. Send `If-None-Match`; `304 Not Modified` preserves core quota.
- **Search API Debounce (30 req/min limit):** Enforce a minimum 15-second cooldown on `GET /search/issues?q=is:pr+is:open+review-requested:@me`; return cached `inbox_items` inside the cooldown window.
- **401 Replay:** Call `TokenProvider.forceRefresh(failedToken: usedToken)` once and replay the HTTP request once.

---

## 3. Drift SQLite Schema (`app_database.dart`)

| Table | Primary Key | Columns | Retention / Policy |
|:---|:---|:---|:---|
| `cached_blobs` | `(repo_full_name, path, commit_sha)` | `content` (TEXT), `byte_size` (INT), `last_accessed_at` (INT) | Immutable per SHA; evict oldest `last_accessed_at` rows when `SUM(byte_size) > 52_428_800` (50 MB) or age > 7 days. |
| `cached_decks` | `(owner, repo, pr_number, head_sha)` | `deck_json` (TEXT), `created_at` (INT) | Stores serialized `WalkthroughDeck` (including temporary readable `raw_patch` on `Unlinked` / `SkippedFile` docs); purge entries > 7 days old. |
| `cached_etags` | `request_url` | `etag` (TEXT), `response_json` (TEXT), `updated_at` (INT) | JSON endpoints only (`304 Not Modified` fallback). |
| `inbox_items` | `(owner, repo, pr_number)` | `title` (TEXT), `author` (TEXT), `updated_at` (TEXT) | Replaced on Inbox refresh. |
| `checkpoint_reviews` | `(pr_key, checkpoint_id)` | `verified` (BOOL), `note` (TEXT), `updated_at` (INT) | Persists reviewer checkmarks and per-checkpoint notes across sessions for a PR. |

- **`CheckpointReviewsDao implements CheckpointReviewStore`** (`checkpoint_review_store.dart`, zero Drift imports in the interface): `watchReviewsForPr`, `upsertReview`, `deleteReviewsForPr`.
- **7-day TTL purge:** Runs in `beforeOpen` and before `cached_decks` inserts (`cached_blobs` and `cached_decks` only; **`checkpoint_reviews` is exempt from TTL**). For Windows `flutter test` (`NativeDatabase.memory()`), ensure `sqlite3` 3.x native hooks or `sqlite3.dll` are available.
- **Logout Privacy Invariant:** Whenever `TokenProvider.statusStream` (broadcast) emits `AuthStatus.unauthenticated` (logout or `bad_refresh_token`), **delete all rows from all 5 Drift tables** (`cached_blobs`, `cached_decks`, `cached_etags`, `inbox_items`, `checkpoint_reviews`) so private repo source never leaks across accounts.

---

## 4. Inbox UI (`features/inbox/`) & Phase-0 Fixtures
- Displays cached/live open review requests, manual PR URL paste, and clipboard URL detection on `AppLifecycleState.resumed`.
- Fixture harvester exports 15–25 public TS/JS/Py PRs into `rust_core/fixtures/` + `manifest.json` formatted as `PrAnalyzeRequest` JSON.

## Verification
- Mocked HTTP tests verify: subdirectory `/contents/src/auth/login.ts` keeps `/` unencoded, `User-Agent` + `X-GitHub-Api-Version` headers present, `added`/`copied` skip base, `removed` skips head, `renamed` fetches `previous_filename`, `changes == 0` makes 0 blob requests, `head.repo == null` falls back, streaming abort triggers at `> 512_000` bytes, `FormatException` handles binary files, and max concurrency <= 6.
- Drift in-memory tests verify: `checkpoint_reviews` upsert/watch, 7-day temporary TTL purge, 50 MB LRU eviction, and full 5-table wipe on `AuthStatus.unauthenticated`.
