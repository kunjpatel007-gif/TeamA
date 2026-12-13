# Member 3 Agent Blueprint: Cloudflare Worker, OAuth Auth, FFI Bridge & App Shell

> **Mandatory First Read:** [00a-agent-operating-rules.md](../00a-agent-operating-rules.md) — follow Verbatim-First, Atomic Checkpoints (1–3 files max), Anti-Tampering, 3-Strike Escalation, PowerShell syntax, `.gitignore` rules, and Human-Approval Commit rules.

## Role & Ownership
You own the thin TypeScript Cloudflare Worker (`cloudflare_worker/`), `token_provider.dart` + OAuth PKCE/Device Flow + single-use token rotation (`flutter_app/lib/core/auth/`), Login UI, `pubspec.yaml` + `flutter_rust_bridge` FFI bridge + `WalkthroughDeckCodec` (`flutter_app/lib/core/bridge/`), Android/iOS build configs, and the `main.dart` App Shell / DI / Router wiring.

### Owned Files
- `cloudflare_worker/` (`package.json`, `tsconfig.json`, `wrangler.toml`, `src/{index.ts, oauth.ts, fallback_html.ts}`, `public/_headers`, `public/.well-known/*`)
- `flutter_app/pubspec.yaml`, `flutter_app/flutter_rust_bridge.yaml`
- `flutter_app/lib/core/auth/` (`token_provider.dart`, `token_store.dart`, `token_refresh_mutex.dart`, `auth_service.dart`)
- `flutter_app/lib/core/bridge/` (`walkthrough_analyzer.dart`, `walkthrough_deck_codec.dart`, `generated/`)
- `flutter_app/lib/features/auth/` (Login & Device Code UI)
- `flutter_app/lib/main.dart`, `flutter_app/lib/app.dart` (DI & router shell)
- `flutter_app/android/` (`AndroidManifest.xml`, `app/build.gradle.kts`), `flutter_app/ios/` (`Info.plist`, `Runner.entitlements`), `.github/workflows/ios_ci.yml`

### Shared Contracts
- **Provides to Member 2:** `flutter_app/lib/core/auth/token_provider.dart` (`AuthStatus`, `AuthRequiredException`, `TokenProvider`).
- **Provides to Member 4:** `WalkthroughAnalyzer` (`FixtureWalkthroughAnalyzer` & `RustWalkthroughAnalyzer`) and `WalkthroughDeckCodec`.
- **Consumes from Member 1:** `rust_core/src/api.rs` (`crate::api`). You do **not** write Rust AST code.

---

## Checkpoint M3.1 — Cloudflare Worker (`cloudflare_worker/` TypeScript)

* **Goal:** Implement the zero-code-storage Auth + Fallback HTML Cloudflare Worker and `.well-known` assets.
* **Preconditions:** `node` installed; `cloudflare_worker/` folders exist.
* **Files:** `cloudflare_worker/{package.json, tsconfig.json, wrangler.toml, public/_headers, public/.well-known/*, src/index.ts, src/oauth.ts, src/fallback_html.ts}`
* **Implementation Spec:**
  - **`wrangler.toml` (Strict Env Separation + `not_found_handling = "none"`):**
    ```toml
    name = "diffwalk-worker"
    main = "src/index.ts"
    compatibility_date = "2026-06-01"

    [assets]
    directory = "./public"
    binding = "ASSETS"
    not_found_handling = "none"

    [env.dev.vars]
    GITHUB_CLIENT_ID = "REPLACE_DEV_CLIENT_ID"
    ALLOWED_REDIRECT_URI = "diffwalk://callback"

    [env.prod.vars]
    GITHUB_CLIENT_ID = "REPLACE_PROD_CLIENT_ID"
    ALLOWED_REDIRECT_URI = "https://diffwalk.dev/auth/callback"
    ```
  - **`public/_headers`:**
    ```text
    /.well-known/apple-app-site-association
      Content-Type: application/json
    ```
  - **`.well-known/apple-app-site-association` (v1 App Links strictly for `/auth/callback`; `/*/*/pull/*` is web-fallback-only in v1 unless `app_links` is added later!):**
    ```json
    {
      "applinks": {
        "details": [{
          "appIDs": ["REPLACE_TEAM_ID.dev.diffwalk.app"],
          "components": [{ "/": "/auth/callback" }]
        }]
      }
    }
    ```
  - **`.well-known/assetlinks.json`:** `delegate_permission/common.handle_all_urls`, `package_name: "dev.diffwalk.app"`, colon-separated uppercase `sha256_cert_fingerprints`.
  - **TypeScript Contracts & Error Mapping (`src/oauth.ts`, `src/fallback_html.ts`):**
    ```ts
    export interface WorkerEnv {
      GITHUB_CLIENT_ID: string;
      GITHUB_CLIENT_SECRET: string;
      ALLOWED_REDIRECT_URI: string;
      ASSETS: Fetcher;
    }
    interface GitHubTokenResponse {
      access_token?: string;
      refresh_token?: string;
      expires_in?: number;
      refresh_token_expires_in?: number;
      token_type?: string;
      scope?: string;
      error?: string;
      error_description?: string;
    }
    ```
    - Wrap `await request.json()` in `try/catch` -> `400 { "error": "invalid_json" }`.
    - `POST /auth/exchange`: enforce **`redirect_uri === env.ALLOWED_REDIRECT_URI`** (`400 { "error": "invalid_redirect_uri" }` on mismatch).
    - **HTTP 200 Upstream Error Trap:** GitHub can return HTTP `200` with `{"error": "bad_refresh_token"}`. Always check `if (!res.ok || data.error || !data.access_token)`:
      - `bad_refresh_token` -> HTTP `401 { "error": "bad_refresh_token", "error_description": ... }`
      - Other upstream errors -> HTTP `400`
      - Success -> HTTP `200` with `Cache-Control: no-store`
    - `GET /:owner/:repo/pull/:number`: validate `^[A-Za-z0-9_.-]{1,100}$` and `^\d{1,10}$` (`404` otherwise), escape `&`, `<`, `>`, `"`, `'` with `escapeHtml()`, link to GitHub (`rel="noopener noreferrer"`).
* **Verification Command (`powershell`):** `Push-Location "cloudflare_worker"; npm install; npm run typecheck; Pop-Location` -> 0 TypeScript errors.
* **Human Gate (PAUSE before prod deploy):** Human runs `npx wrangler secret put GITHUB_CLIENT_SECRET --env prod`, fills Team ID / Android SHA-256, and approves deploy.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M3.2 — `pubspec.yaml`, `token_provider.dart` & `TokenRefreshMutex`

* **Goal:** Lock exact Flutter dependencies (`crypto: ^3.0.8`, `build_runner: ^2.16.2`), create shared `token_provider.dart`, and implement race-proof single-use token rotation.
* **Preconditions:** `flutter_app/` exists.
* **Files:** `flutter_app/pubspec.yaml`, `flutter_app/lib/core/auth/token_provider.dart`, `flutter_app/lib/core/auth/token_store.dart`, `flutter_app/lib/core/auth/token_refresh_mutex.dart`
* **Implementation Spec (Verbatim):**
  - **`pubspec.yaml`:**
    ```yaml
    dependencies:
      flutter:
        sdk: flutter
      flutter_rust_bridge: 2.13.0
      drift: ^2.35.4
      drift_flutter: ^0.3.1
      path_provider: ^2.1.5
      flutter_web_auth_2: ^6.1.0
      flutter_secure_storage: ^11.2.0
      crypto: ^3.0.8
      http: ^1.3.0

    dev_dependencies:
      flutter_test:
        sdk: flutter
      drift_dev: ^2.35.3
      build_runner: ^2.16.2
    ```
  - **`token_provider.dart` (Exact Shared Interface for Member 2 & Member 3):**
    ```dart
    enum AuthStatus { authenticated, unauthenticated }

    class AuthRequiredException implements Exception {
      const AuthRequiredException([this.message = 'Authentication required']);
      final String message;
      @override
      String toString() => 'AuthRequiredException: $message';
    }

    abstract interface class TokenProvider {
      Future<String> getAccessToken();
      Future<String> forceRefresh({required String failedToken});
      Stream<AuthStatus> get statusStream; // MUST be a broadcast stream
    }
    ```
  - **`token_store.dart`:** `FlutterSecureStorage()` using default modern ciphers (**never** pass `encryptedSharedPreferences: true` — removed in v11). Keys: `dw_access_token`, `dw_refresh_token`, `dw_expires_at_epoch_ms`, `dw_refresh_expires_at_epoch_ms`.
  - **`token_refresh_mutex.dart` (Verbatim State Machine):**
    ```dart
    class TokenRefreshMutex implements TokenProvider {
      TokenRefreshMutex(this._store, this._workerClient);

      final TokenStore _store;
      final WorkerAuthClient _workerClient;
      final _statusController = StreamController<AuthStatus>.broadcast();
      Completer<String>? _inFlightRefresh;

      @override
      Stream<AuthStatus> get statusStream => _statusController.stream;

      @override
      Future<String> getAccessToken() async {
        final tokens = await _store.readTokens();
        if (tokens == null) {
          _statusController.add(AuthStatus.unauthenticated);
          throw const AuthRequiredException();
        }
        final now = DateTime.now().millisecondsSinceEpoch;
        if (now < tokens.expiresAtEpochMs - 300000) return tokens.accessToken;
        return _runSingleFlightRefresh(failedToken: null);
      }

      @override
      Future<String> forceRefresh({required String failedToken}) async {
        final tokens = await _store.readTokens();
        if (tokens == null) {
          _statusController.add(AuthStatus.unauthenticated);
          throw const AuthRequiredException();
        }
        final now = DateTime.now().millisecondsSinceEpoch;
        if (tokens.accessToken != failedToken && now < tokens.expiresAtEpochMs - 300000) {
          return tokens.accessToken;
        }
        return _runSingleFlightRefresh(failedToken: failedToken);
      }

      Future<String> _runSingleFlightRefresh({required String? failedToken}) async {
        final active = _inFlightRefresh;
        if (active != null) return active.future;

        final completer = Completer<String>();
        _inFlightRefresh = completer;
        try {
          final current = await _store.readTokens();
          if (current == null) {
            _statusController.add(AuthStatus.unauthenticated);
            throw const AuthRequiredException();
          }
          final now = DateTime.now().millisecondsSinceEpoch;
          if (failedToken != null &&
              current.accessToken != failedToken &&
              now < current.expiresAtEpochMs - 300000) {
            completer.complete(current.accessToken);
            return current.accessToken;
          }
          final rotated = await _workerClient.refresh(current.refreshToken); // throws BadRefreshTokenException on 401
          await _store.saveTokens(rotated); // MUST await persistence BEFORE completing mutex!
          _statusController.add(AuthStatus.authenticated);
          completer.complete(rotated.accessToken);
          return rotated.accessToken;
        } on BadRefreshTokenException {
          await _store.clear();
          _statusController.add(AuthStatus.unauthenticated);
          const err = AuthRequiredException('Refresh token expired or revoked');
          completer.completeError(err);
          throw err;
        } catch (e, st) {
          completer.completeError(e, st);
          rethrow;
        } finally {
          _inFlightRefresh = null;
        }
      }
    }
    ```
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; flutter pub get; flutter test test/core/auth/token_refresh_mutex_test.dart; Pop-Location` -> passes 5-concurrent-call = 1 refresh, stale `failedToken: "T1"` = 0 refreshes, `bad_refresh_token` = wipe + `unauthenticated`.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M3.3 — PKCE Auth Service, Device Flow & Login UI

* **Goal:** Implement `auth_service.dart` (PKCE S256 using `crypto`, state verification, Device Flow toggle) and Login/Device-Code screens.
* **Preconditions:** `M3.2` passed.
* **Files:** `flutter_app/lib/core/auth/auth_service.dart`, `flutter_app/lib/features/auth/login_screen.dart`
* **Implementation Spec:**
  - **PKCE:** `codeVerifier` (64 random `[A-Za-z0-9-._~]`), `codeChallenge = base64UrlEncode(sha256.convert(utf8.encode(codeVerifier)).bytes).replaceAll('=', '')`, random `state`, `FlutterWebAuth2.authenticate(...)` (`preferAuthTabs: true`, `authTabsTimeout: 1000`, `httpsHost`/`httpsPath` in prod, `callbackUrlScheme: 'diffwalk'` in dev), assert `state == expectedState`, POST `/auth/exchange`.
  - **GitHub App Device Flow (Toggle):** `POST https://github.com/login/device/code` (`client_id`, optionally `scope: "offline_access"` if forcing expiry when global expiry is off—never pass `repo`), display `user_code` + open `verification_uri`, poll `POST /login/oauth/access_token` respecting `interval` and `+5s` on `slow_down`.
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; flutter test test/core/auth/auth_service_test.dart; Pop-Location` -> passes state-mismatch rejection & Device Flow `slow_down` polling tests.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M3.4 — Native Manifests, FRB Bridge, `WalkthroughDeckCodec` & Android NDK

* **Goal:** Configure Android (`compileSdk = 37`, pinned `ndkVersion`, `minSdk = 24`) / iOS manifests, run FRB codegen, write `WalkthroughDeckCodec`, and pass early Android NDK C-compile.
* **Preconditions:** Member 1 completed `M1.3` (`models.rs` + `parser.rs` + `api.rs`); Android NDK installed under `D:\Android\ndk\<version>`.
* **Files:** `flutter_app/flutter_rust_bridge.yaml`, `flutter_app/lib/core/bridge/{walkthrough_analyzer.dart, walkthrough_deck_codec.dart}`, `android/app/build.gradle.kts`, `android/app/src/main/AndroidManifest.xml`, `ios/Runner/{Info.plist, Runner.entitlements}`, `.github/workflows/ios_ci.yml`
* **Implementation Spec:**
  - **`flutter_rust_bridge.yaml`:**
    ```yaml
    rust_input: crate::api
    rust_root: ../rust_core
    dart_output: lib/core/bridge/generated
    ```
  - **`android/app/build.gradle.kts`:**
    ```kotlin
    android {
        compileSdk = 37
        ndkVersion = "<exact_folder_name_under_D:\\Android\\ndk>"
        defaultConfig {
            minSdk = 24
            // ...
        }
    }
    ```
  - **`AndroidManifest.xml` (v1 App Links strictly for `/auth/callback`; `/*/*/pull/*` is web-fallback-only in v1; v2 uses `/.*/.*/pull/.*`):**
    ```xml
    <application android:allowBackup="false" ...>
      <activity android:name="com.linusu.flutter_web_auth_2.CallbackActivity" android:exported="true">
        <intent-filter android:label="flutter_web_auth_2">
          <action android:name="android.intent.action.VIEW" />
          <category android:name="android.intent.category.DEFAULT" />
          <category android:name="android.intent.category.BROWSABLE" />
          <data android:scheme="diffwalk" />
        </intent-filter>
      </activity>
      <activity android:name=".MainActivity" android:exported="true" ...>
        <!-- v1 Auth Tab / App Link callback only. In v2 with app_links, add:
             <data android:scheme="https" android:host="diffwalk.dev" android:pathPattern="/.*/.*/pull/.*" /> -->
        <intent-filter android:autoVerify="true">
          <action android:name="android.intent.action.VIEW" />
          <category android:name="android.intent.category.DEFAULT" />
          <category android:name="android.intent.category.BROWSABLE" />
          <data android:scheme="https" android:host="diffwalk.dev" android:path="/auth/callback" />
        </intent-filter>
      </activity>
    </application>
    ```
  - **`ios/Runner/Info.plist` & `Runner.entitlements`:**
    ```xml
    <!-- Info.plist (dev custom scheme) -->
    <key>CFBundleURLTypes</key>
    <array><dict>
      <key>CFBundleURLName</key><string>dev.diffwalk.app</string>
      <key>CFBundleURLSchemes</key><array><string>diffwalk</string></array>
    </dict></array>
    <!-- Runner.entitlements -->
    <key>com.apple.developer.associated-domains</key>
    <array><string>applinks:diffwalk.dev</string></array>
    ```
  - **`.github/workflows/ios_ci.yml` (`bash` on `macos-latest`):**
    ```yaml
    name: iOS Build Check
    on: [push, pull_request]
    jobs:
      ios:
        runs-on: macos-latest
        steps:
          - uses: actions/checkout@v4
          - uses: subosito/flutter-action@v2
          - run: rustup target add aarch64-apple-ios aarch64-apple-ios-sim
          - run: cd flutter_app && flutter pub get && flutter build ios --no-codesign
    ```
  - **`WalkthroughDeckCodec` Complete Field & Enum Mapping Table (Stand-alone outside `generated/`):**
    - JSON `snake_case` <-> Dart FRB `camelCase`:
      `pr_key` <-> `prKey`, `collapsed_noise_files` <-> `collapsedNoiseFiles`, `skipped_files` <-> `skippedFiles`, `card_id` <-> `cardId`, `order_index` <-> `orderIndex`, `file_path` <-> `filePath`, `symbol_name` <-> `symbolName`, `symbol_kind` <-> `symbolKind`, `change_kind` <-> `changeKind`, `collapsed_noise_lines` <-> `collapsedNoiseLines`, `old_start_line` <-> `oldStartLine`, `new_start_line` <-> `newStartLine`, `old_line` <-> `oldLine`, `new_line` <-> `newLine`, `line_number` <-> `lineNumber`, `is_old_line` <-> `isOldLine`, `evidence_snippet` <-> `evidenceSnippet`, `target_card_id` <-> `targetCardId`, `raw_changed_lines` <-> `rawChangedLines`, `raw_patch` <-> `rawPatch`, `total_files` <-> `totalFiles`, `semantic_cards` <-> `semanticCards`, `total_noise_lines_hidden` <-> `totalNoiseLinesHidden`, `checkpoint_count` <-> `checkpointCount`, `parse_duration_ms` <-> `parseDurationMs`.
    - Rust `PascalCase` JSON strings <-> FRB Dart `camelCase` enums:
      - `ExecutionLayer`: `"EntryPoint"` <-> `.entryPoint`, `"BusinessLogic"` <-> `.businessLogic`, `"StateOrDb"` <-> `.stateOrDb`, `"ConfigOrInfra"` <-> `.configOrInfra`, `"Unlinked"` <-> `.unlinked`
      - `SymbolKind`: `"Function"` <-> `.function`, `"Method"` <-> `.method`, `"Class"` <-> *(verify generated keyword identifier, e.g. `.class_`)*, `"RouteHandler"` <-> `.routeHandler`, `"TopLevel"` <-> `.topLevel`, `"Config"` <-> `.config`
      - `SymbolChangeKind`: `"Added"` <-> `.added`, `"Modified"` <-> `.modified`, `"Removed"` <-> `.removed`, `"ReorderedOnly"` <-> `.reorderedOnly`
      - `EdgeConfidence`: `"ImportResolved"` <-> `.importResolved`, `"LexicalNameMatch"` <-> `.lexicalNameMatch`
      - `DiffLineKind`: `"Context"` <-> `.context`, `"Add"` <-> `.add`, `"Remove"` <-> `.remove`
      - `CheckpointRule`: `"AuthBoundaryEdit"` <-> `.authBoundaryEdit`, `"StateOrDbWrite"` <-> `.stateOrDbWrite`, `"RemovedErrorHandling"` <-> `.removedErrorHandling`, `"DroppedAwait"` <-> `.droppedAwait`, `"EnvOrConfigMutation"` <-> `.envOrConfigMutation`
      - `Severity`: `"High"` <-> `.high`, `"Medium"` <-> `.medium`
* **Verification Command (`powershell`):**
  `Push-Location "flutter_app"; flutter_rust_bridge_codegen generate; flutter test test/core/bridge/walkthrough_deck_codec_test.dart; flutter build apk --debug; Pop-Location` -> APK compiles statically linked Rust + C grammars!
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M3.5 — App Shell, DI Graph & Navigation (`main.dart`, `app.dart`)

* **Goal:** Wire the root dependency graph and navigation flow (`Login -> Inbox -> Loading -> Walkthrough`).
* **Preconditions:** `M2.5`, `M3.3`, `M3.4`, and Member 4's `WalkthroughScreen` ready.
* **Files:** `flutter_app/lib/main.dart`, `flutter_app/lib/app.dart`
* **Implementation Spec (Exact DI Wiring Graph):**
  1. `await RustLib.init();`
  2. `final tokenStore = TokenStore(const FlutterSecureStorage());`
  3. `final tokenProvider = TokenRefreshMutex(tokenStore, workerAuthClient);`
  4. `final db = AppDatabase.defaults(tokenProvider: tokenProvider);` *(automatically subscribes 5-table logout wipe to `tokenProvider.statusStream`)*
  5. `final githubClient = GitHubClient(tokenProvider, db);`
  6. `final prFetcher = PrFetcher(githubClient, db);`
  7. `final analyzer = RustWalkthroughAnalyzer();`
  8. `DiffWalkApp` listens to `tokenProvider.statusStream`:
     - `AuthStatus.unauthenticated` -> `LoginScreen`
     - `AuthStatus.authenticated` -> `InboxScreen`
     - Selecting PR -> Loading overlay (`db.getCachedDeck` -> on miss `prFetcher.fetch` -> `analyzer.analyze` -> `db.saveCachedDeck`) -> push `WalkthroughScreen(deck: deck, reviewStore: db.checkpointReviewsDao)`.
  - *(Note: `/*/*/pull/*` remains web-fallback-only in v1; adding `app_links` PR deep-linking is deferred to v2.)*
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; flutter test; Pop-Location` -> full test suite passes.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.
