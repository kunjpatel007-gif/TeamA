# Agent Guide 04: OAuth PKCE, Refresh Mutex & Cloudflare Worker

## Scope & Dependencies
- **Files:** `cloudflare_worker/` (`wrangler.toml`, `package.json`, `tsconfig.json`, `src/index.ts`, `src/oauth.ts`, `src/fallback_html.ts`, `public/_headers`, `public/.well-known/*`), `flutter_app/lib/core/auth/` (`token_provider.dart`, `auth_service.dart`, `token_store.dart`, `token_refresh_mutex.dart`), `flutter_app/lib/{main.dart, app.dart}`, `android/app/src/main/AndroidManifest.xml`, `ios/Runner/Info.plist`, Login UI.
- **Hard Rules:** Zero source code, AST parsing, or webhooks on `cloudflare_worker/`. Separate GitHub App registrations for Dev (`diffwalk://callback`) and Prod (`https://diffwalk.dev/auth/callback`). Never pass tokens inside URL query fragments/parameters.

---

## 1. Cloudflare Worker API Contracts (`cloudflare_worker/`)

### Wrangler Environments (`wrangler.toml`)
Separate `[env.dev]` and `[env.prod]` strictly so production never accepts custom-scheme redirects:
- `[assets]`: `directory = "./public"`, `binding = "ASSETS"`, `not_found_handling = "none"`
- `[env.dev.vars]`: `GITHUB_CLIENT_ID` (Dev app), `ALLOWED_REDIRECT_URI = "diffwalk://callback"`
- `[env.prod.vars]`: `GITHUB_CLIENT_ID` (Prod app), `ALLOWED_REDIRECT_URI = "https://diffwalk.dev/auth/callback"`
- Secret per env: `npx wrangler secret put GITHUB_CLIENT_SECRET --env prod` (and `--env dev`)

### Static Asset Headers (`public/_headers`)
Apple requires an exact `application/json` MIME type for the extensionless AASA file (without redirects):
```text
/.well-known/apple-app-site-association
  Content-Type: application/json
```

### Endpoints
1. **`GET /health`** -> `200 { "ok": true, "service": "diffwalk-worker" }`
2. **`POST /auth/exchange`**
   - Wrap `await request.json()` in `try/catch` (return `400 { "error": "invalid_json" }` on malformed JSON).
   - **Request JSON:** `{ "code": "...", "code_verifier": "...", "redirect_uri": "..." }`
   - **Strict Validation:** Reject empty `code`/`code_verifier` (`400`). Reject unless `redirect_uri === env.ALLOWED_REDIRECT_URI` (never allow `diffwalk://callback` when `ALLOWED_REDIRECT_URI` is `https://...`).
   - **Upstream POST** (`https://github.com/login/oauth/access_token`, `Accept: application/json`, `application/x-www-form-urlencoded`): sends `client_id`, `client_secret`, `code`, `code_verifier`, `redirect_uri`.
   - **HTTP 200 Error Trap:** GitHub may return HTTP `200` with `{"error": "..."}` in the JSON body. Always inspect `data.error` / `!data.access_token` regardless of upstream status:
     - Success (`200`, `Cache-Control: no-store`): `{ "access_token", "refresh_token", "expires_in", "refresh_token_expires_in", "token_type", "scope" }`
     - Error: `400 { "error", "error_description" }`
3. **`POST /auth/refresh`**
   - Wrap `await request.json()` in `try/catch` (`400`).
   - **Request JSON:** `{ "refresh_token": "..." }`
   - **Upstream POST:** sends `client_id`, `client_secret`, `grant_type: "refresh_token"`, `refresh_token`.
   - Check `data.error` even on upstream HTTP `200`: map `bad_refresh_token` to **HTTP `401`** `{ "error": "bad_refresh_token", "error_description": "..." }`; other errors -> `400`.
4. **`GET /.well-known/apple-app-site-association` & `assetlinks.json`**
   - Served via `env.ASSETS.fetch(request)`.
   - `apple-app-site-association`: `applinks.details` with `appIDs: ["TEAMID.dev.diffwalk.app"]` and `components` matching `/auth/callback` strictly in v1 (`/*/*/pull/*` remains web-fallback-only until v2 `app_links` PR routing).
   - `assetlinks.json`: `delegate_permission/common.handle_all_urls` for `package_name: "dev.diffwalk.app"` and colon-separated uppercase `sha256_cert_fingerprints`.
5. **`GET /:owner/:repo/pull/:number`**
   - Validate `owner` and `repo` against `^[A-Za-z0-9_.-]{1,100}$` and `number` against `^\d{1,10}$` (`404` otherwise). HTML-escape values before rendering static fallback page linking to GitHub (`rel="noopener noreferrer"`).

---

## 2. Flutter Secure Storage, Native Deep Links & Token Rotation (`core/auth/`)

### Storage & Android Backup Guard (`token_store.dart` + `AndroidManifest.xml`)
- Use `flutter_secure_storage: ^11.2.0` with **default modern ciphers** (RSA OAEP + AES-GCM). **Do NOT pass `encryptedSharedPreferences: true`** (deprecated in v10 and removed in v11.0.0).
- Set **`android:allowBackup="false"`** in `android/app/src/main/AndroidManifest.xml` so Android Auto Backup never restores corrupted Keystore-encrypted tokens onto a new device.
- Storage keys: `dw_access_token`, `dw_refresh_token`, `dw_expires_at_epoch_ms`, `dw_refresh_expires_at_epoch_ms`.

### Native Deep Link Manifests
- **`android/app/src/main/AndroidManifest.xml`:**
  - Declare `com.linusu.flutter_web_auth_2.CallbackActivity` (dev flavor custom scheme `diffwalk`).
  - Declare `<intent-filter android:autoVerify="true">` for `https://diffwalk.dev/auth/callback` in v1 (deferring `/*/*/pull/*` to v2 `app_links`, using `android:pathPattern="/.*/.*/pull/.*"` — never `/*/*/pull/*`).
- **`ios/Runner/Info.plist` & `Runner.entitlements`:**
  - Add `CFBundleURLTypes` with `CFBundleURLSchemes: ["diffwalk"]` (dev) and `com.apple.developer.associated-domains: ["applinks:diffwalk.dev"]` (prod).

### Single-Flight Refresh Mutex (`token_provider.dart` + `token_refresh_mutex.dart`)
GitHub 8-hour tokens issue **single-use** refresh tokens—concurrent or stale-token refreshes invalidate the session. Define `enum AuthStatus { authenticated, unauthenticated }`, `AuthRequiredException`, and `TokenProvider` in `token_provider.dart` with a **broadcast** `statusStream`:

```dart
abstract interface class TokenProvider {
  Future<String> getAccessToken();
  Future<String> forceRefresh({required String failedToken});
  Stream<AuthStatus> get statusStream;
}
```

**Exact `getAccessToken()` & `forceRefresh(failedToken)` State Machine:**
1. Read `(accessToken, refreshToken, expiresAt)` from `TokenStore`. If missing, emit `AuthStatus.unauthenticated` and throw `AuthRequiredException`.
2. In `getAccessToken()`: if `now < expiresAt - (5 * 60 * 1000)`, return `accessToken`.
3. **In `forceRefresh(failedToken)`:** Before acquiring or firing a refresh, check `if (accessToken != failedToken && now < expiresAt - (5 * 60 * 1000)) return accessToken;` *(Prevents Request B arriving 50 ms late with `401` on `T1` from triggering a redundant `T2 -> T3` rotation after Request A already rotated `T1 -> T2`!)*
4. **Mutex Lock:**
   - If `_inFlightRefresh != null`, `return _inFlightRefresh!.future;`.
   - Otherwise create `_inFlightRefresh = Completer<String>()`:
     1. Re-check `TokenStore` inside the lock against `failedToken` (for `forceRefresh`).
     2. Call `POST {workerBaseUrl}/auth/refresh` with `refreshToken`.
     3. On `200`: compute new `expiresAt = now + expires_in * 1000`. **Await `tokenStore.saveTokens(...)` BEFORE calling `_inFlightRefresh!.complete(newAccessToken)`.**
     4. On `401` (`bad_refresh_token`) or missing refresh token: **await `tokenStore.clear()`**, emit `AuthStatus.unauthenticated` (triggering Guide `03` 5-table Drift privacy wipe), and complete with `AuthRequiredException`.
     5. Set `_inFlightRefresh = null` inside `finally`.

### Primary PKCE & GitHub App Device Flow (`auth_service.dart`)
- **PKCE (`flutter_web_auth_2: ^6.1.0`):**
  1. Generate random `codeVerifier` (64 chars `[A-Za-z0-9-._~]`), `codeChallenge = base64UrlNoPad(sha256(codeVerifier))`, and random `state` (32 bytes hex).
  2. Launch `FlutterWebAuth2.authenticate(...)` to `https://github.com/login/oauth/authorize` with `client_id`, `redirect_uri`, `code_challenge`, `code_challenge_method=S256`, `state`.
     - Prod: `FlutterWebAuth2Options(httpsHost: 'diffwalk.dev', httpsPath: '/auth/callback', preferAuthTabs: true, authTabsTimeout: 1000)`
     - Dev: `callbackUrlScheme: 'diffwalk'`
  3. Verify returned `state == expectedState` (abort on mismatch).
  4. `POST /auth/exchange` to Worker (`code`, `codeVerifier`, `redirectUri`) and persist tokens.
- **GitHub App Device Flow Fallback (Toggleable):**
  1. `POST https://github.com/login/device/code` (`Accept: application/json`, `client_id`, and optionally `scope: "offline_access"` if forcing expiring tokens when global expiry is disabled; never send classic permission scopes like `repo`).
  2. Poll `POST https://github.com/login/oauth/access_token` (`client_id`, `device_code`, `grant_type: "urn:ietf:params:oauth:grant-type:device_code"`) respecting `interval` seconds. On `slow_down`, add `+5s` to `interval`. Handle `expired_token` and `access_denied` cleanly.

## Verification
- **Mutex concurrency & stale-token tests:**
  1. Spawn 5 concurrent `getAccessToken()` calls with `< 5 min` remaining -> exactly **1** `POST /auth/refresh` fires.
  2. Call `forceRefresh(failedToken: "T1")` after `"T2"` is already stored -> **0** `/auth/refresh` calls fire and `"T2"` returns immediately.
  3. Mock `401 { "error": "bad_refresh_token" }` -> `TokenStore` clears and `statusStream` emits `AuthStatus.unauthenticated`.
- **Worker tests:** `tsc --noEmit`; `400` on disallowed `redirect_uri`; `401` passthrough even when GitHub returns HTTP `200 { "error": "bad_refresh_token" }`; `Content-Type: application/json` on AASA; XSS escaping on fallback HTML.
