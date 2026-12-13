# Member 4 Agent Blueprint: Mobile Walkthrough UI & Compact Diff Viewer

> **Mandatory First Read:** [00a-agent-operating-rules.md](../00a-agent-operating-rules.md) — follow Verbatim-First, Atomic Checkpoints (1–3 files max), Anti-Tampering, 3-Strike Escalation, PowerShell syntax, `.gitignore` rules, and Human-Approval Commit rules.

## Role & Ownership
You own the entire mobile PR code-reading experience (`flutter_app/lib/features/walkthrough/`), narrow-screen diff rendering, checkpoint persistence UX, and widget tests. You develop and test in **pure Dart** from Day 1 against `InMemoryCheckpointReviewStore` and JSON fixtures—no Rust or Android NDK required.

### Owned Files
- `flutter_app/lib/features/walkthrough/`
  - `walkthrough_controller.dart`
  - `empty_deck_view.dart`
  - `pipeline_bar.dart`
  - `diff_card_page.dart`
  - `checkpoint_chip_list.dart`
  - `compact_diff_view.dart`
  - `noise_drawer_sheet.dart`
  - `walkthrough_screen.dart`
- `flutter_app/test/walkthrough/`

### Dependencies
- **Member 2:** `flutter_app/lib/core/storage/checkpoint_review_store.dart` (`CheckpointReviewEntry`, `CheckpointReviewStore`, `InMemoryCheckpointReviewStore`). **Never import concrete Drift `CheckpointReviewsDao` or `.g.dart` files!**
- **Member 3:** `WalkthroughDeck` / FRB Dart models (`WalkthroughDeckCodec` for fixture parsing in tests).

---

## Checkpoint M4.1 — `WalkthroughController` (Navigation, Safe Keys, Debounced Save & `dispose`)

* **Goal:** Implement pure-Dart state management bridging `WalkthroughDeck`, `PageController`, collision-safe `GlobalObjectKey`s, and `CheckpointReviewStore`.
* **Preconditions:** `checkpoint_review_store.dart` (`M2.1`) and Dart models / `WalkthroughDeckCodec` exist.
* **Files:** `flutter_app/lib/features/walkthrough/walkthrough_controller.dart`, `flutter_app/test/walkthrough/walkthrough_controller_test.dart`
* **Implementation Spec (Verbatim):**
  ```dart
  class WalkthroughController extends ChangeNotifier {
    WalkthroughController({
      required this.deck,
      required this.reviewStore,
    }) : pageController = PageController() {
      _reviewsSub = reviewStore.watchReviewsForPr(deck.prKey).listen((entries) {
        verifiedCheckpoints
          ..clear()
          ..addEntries(entries.map((e) => MapEntry(e.checkpointId, e.verified)));
        checkpointNotes
          ..clear()
          ..addEntries(entries.map((e) => MapEntry(e.checkpointId, e.note)));
        notifyListeners();
      });
    }

    final WalkthroughDeck deck;
    final CheckpointReviewStore reviewStore;
    final PageController pageController;

    int activeCardIndex = 0;
    bool wrapLongLines = true;
    final Map<String, bool> verifiedCheckpoints = {};
    final Map<String, String> checkpointNotes = {};
    final Map<String, GlobalObjectKey> _lineKeys = {};

    StreamSubscription<List<CheckpointReviewEntry>>? _reviewsSub;
    final Map<String, Timer> _noteDebounceTimers = {};
    final Map<String, String> _pendingNoteValues = {};

    void onPageChanged(int index) {
      if (index < 0 || index >= deck.cards.length) return;
      activeCardIndex = index;
      notifyListeners();
    }

    void toggleWrapLines() {
      wrapLongLines = !wrapLongLines;
      notifyListeners();
    }

    bool jumpToCardId(String targetCardId) {
      final idx = deck.cards.indexWhere((c) => c.cardId == targetCardId);
      if (idx < 0) return false;
      pageController.animateToPage(
        idx,
        duration: const Duration(milliseconds: 220),
        curve: Curves.easeOut,
      );
      return true;
    }

    bool jumpToFirstInLayer(ExecutionLayer layer) {
      final idx = deck.cards.indexWhere((c) => c.layer == layer);
      if (idx < 0) return false;
      pageController.animateToPage(
        idx,
        duration: const Duration(milliseconds: 220),
        curve: Curves.easeOut,
      );
      return true;
    }

    /// Call once per DiffLine row build. Returns a key ONLY for the first non-null
    /// occurrence of (cardId, isOldLine, lineNumber) — prevents duplicate GlobalKey crashes!
    GlobalObjectKey? registerLineKeyIfFirst(
      String cardId,
      bool isOldLine,
      int? lineNumber,
      Set<String> seenTokensInCardBuild,
    ) {
      if (lineNumber == null) return null;
      final token = '$cardId::$isOldLine::$lineNumber';
      if (!seenTokensInCardBuild.add(token)) return null;
      return _lineKeys.putIfAbsent(token, () => GlobalObjectKey(token));
    }

    Future<void> scrollToCheckpoint(RiskCheckpoint cp) async {
      if (deck.cards.isEmpty) return;
      final cardId = deck.cards[activeCardIndex].cardId;
      final key = _lineKeys['$cardId::${cp.isOldLine}::${cp.lineNumber}'];
      final ctx = key?.currentContext;
      if (ctx != null) {
        await Scrollable.ensureVisible(
          ctx,
          duration: const Duration(milliseconds: 250),
          alignment: 0.2,
        );
      }
    }

    Future<void> setCheckpointVerified(String checkpointId, bool verified) async {
      verifiedCheckpoints[checkpointId] = verified;
      notifyListeners();
      await reviewStore.upsertReview(
        prKey: deck.prKey,
        checkpointId: checkpointId,
        verified: verified,
        note: checkpointNotes[checkpointId] ?? '',
      );
    }

    void updateCheckpointNote(String checkpointId, String note) {
      checkpointNotes[checkpointId] = note;
      _pendingNoteValues[checkpointId] = note;
      _noteDebounceTimers[checkpointId]?.cancel();
      _noteDebounceTimers[checkpointId] = Timer(const Duration(milliseconds: 400), () {
        _flushNote(checkpointId);
      });
    }

    Future<void> _flushNote(String checkpointId) async {
      final note = _pendingNoteValues.remove(checkpointId);
      if (note == null) return;
      await reviewStore.upsertReview(
        prKey: deck.prKey,
        checkpointId: checkpointId,
        verified: verifiedCheckpoints[checkpointId] ?? false,
        note: note,
      );
    }

    @override
    void dispose() {
      _reviewsSub?.cancel();
      for (final timer in _noteDebounceTimers.values) {
        timer.cancel();
      }
      for (final cpId in _pendingNoteValues.keys.toList()) {
        unawaited(_flushNote(cpId));
      }
      pageController.dispose();
      super.dispose();
    }
  }
  ```
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; flutter test test/walkthrough/walkthrough_controller_test.dart; Pop-Location` -> passes jump, `registerLineKeyIfFirst` duplicate/null guard, `InMemoryCheckpointReviewStore` upsert/restore, and `dispose()` flush test.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M4.2 — `EmptyDeckView`, `PipelineBar` & `NoiseDrawerSheet`

* **Goal:** Render the empty-deck screen, pinned tappable layer bar, and noise/readable-doc bottom drawer.
* **Preconditions:** `M4.1` passed.
* **Files:** `flutter_app/lib/features/walkthrough/{empty_deck_view.dart, pipeline_bar.dart, noise_drawer_sheet.dart}`
* **Implementation Spec:**
  - **`EmptyDeckView`:** Mounted whenever `deck.cards.isEmpty` (never mounts `PageView` or renders `"Card 1 / 0"`). Shows `deck.collapsedNoiseFiles.length`, `deck.stats.totalNoiseLinesHidden`, `deck.skippedFiles.length`, and CTA opening `NoiseDrawerSheet`. **Never** labels the PR `"Safe"` or `"Bug-Free"`.
  - **`PipelineBar`:** Shows `"Card ${activeCardIndex + 1} / ${deck.cards.length}"`, `"${deck.stats.parseDurationMs} ms"` badge, 5 tappable compact pills (`Entry`, `Logic`, `DB`, `Config`, `Raw`) with counts, and `"Noise (${deck.collapsedNoiseFiles.length} · ${deck.stats.totalNoiseLinesHidden}L)"` button.
  - **`NoiseDrawerSheet`:** Lists `collapsedNoiseFiles` and `skippedFiles`. When `skipped.rawPatch != null` (temporary readable prose doc cached in Drift), show a `"View patch"` badge; tapping opens a scrollable monospace `AlertDialog` displaying `skipped.rawPatch!`.
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; flutter test test/walkthrough/pipeline_and_noise_test.dart; Pop-Location` -> passes.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M4.3 — `DiffCardPage`, `CheckpointChipList` & `CompactDiffView`

* **Goal:** Render each symbol card, caller/callee chips, checkpoint prompts, and non-lazy diff lines without bare `!` unwraps or key collisions.
* **Preconditions:** `M4.2` passed.
* **Files:** `flutter_app/lib/features/walkthrough/{diff_card_page.dart, checkpoint_chip_list.dart, compact_diff_view.dart}`
* **Implementation Spec:**
  - **`DiffCardPage`:** Displays `filePath` (ellipsized), `symbolName`, `symbolKind`, `changeKind`. When `changeKind == SymbolChangeKind.reorderedOnly`, render an amber warning banner: *"Top-level execution order changed — verify side effects and initialization order."* Render caller/callee `SymbolRef` pills: solid border for `importResolved`, dashed border + `"name match"` for `lexicalNameMatch`.
  - **`CheckpointChipList`:** Header text `"Deterministic Attention Prompts — Verify Manually"`. Sort `Severity.high` before `Severity.medium`. Display rule, `"${cp.isOldLine ? "Base " : ""}L${cp.lineNumber}"`, `cp.title`, monospace `cp.evidenceSnippet`, `Verified` checkbox, and inline `TextFormField` note wired to `controller.updateCheckpointNote`. Tap header -> `controller.scrollToCheckpoint(cp)`.
  - **`CompactDiffView` (Non-Lazy Column + Collision/Null-Safe Keys):**
    - Widget tree: `SingleChildScrollView` -> `Column` (NEVER `ListView.builder`, so `Scrollable.ensureVisible` finds lines below the fold!).
    - Create `final seenTokens = <String>{};` once per build, then for each `DiffLine`:
      ```dart
      final isOldLine = line.kind == DiffLineKind.remove;
      final lineNum = isOldLine ? line.oldLine : line.newLine;
      final rowKey = controller.registerLineKeyIfFirst(
        card.cardId,
        isOldLine,
        lineNum,
        seenTokens,
      );
      ```
      *(Zero bare `!` unwraps! Duplicate or `null` line numbers safely receive `key: null` without throwing Flutter's duplicate GlobalKey assertion.)*
    - Dual 56 px gutter (`line.oldLine?.toString() ?? ''` | `line.newLine?.toString() ?? ''`), `+`/`-`/space marker, subtle green/red tint, monospace font, and wrap vs horizontal scroll (`SingleChildScrollView(scrollDirection: Axis.horizontal)`) controlled by `controller.wrapLongLines`.
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; flutter test test/walkthrough/compact_diff_view_test.dart; Pop-Location` -> passes `isOldLine: true` vs `false` collision scroll test, null-line-number resilience test, and `ReorderedOnly` banner test.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.

---

## Checkpoint M4.4 — `WalkthroughScreen`, Pinned Footer & Day-1 Test Fixture

* **Goal:** Assemble `WalkthroughScreen` with gesture-safe Prev/Next footer and pass full 360 px widget tests using the concrete Day-1 fixture below.
* **Preconditions:** `M4.3` passed.
* **Files:** `flutter_app/lib/features/walkthrough/walkthrough_screen.dart`, `flutter_app/test/walkthrough/walkthrough_screen_test.dart`
* **Implementation Spec:**
  - Mount `EmptyDeckView` when `deck.cards.isEmpty`, else `Column`:
    1. `PipelineBar`
    2. `Expanded(child: PageView.builder(controller: controller.pageController, physics: controller.wrapLongLines ? null : const NeverScrollableScrollPhysics(), ...))`
    3. Pinned Footer Bar (`< Prev`, `"Card ${active + 1} of ${deck.cards.length}"`, `Next >`, Wrap toggle icon)
  - **Concrete Day-1 Test Fixture JSON (`WalkthroughDeck` covering all edge cases):**
    ```json
    {
      "pr_key": "acme/api#42@deadbeef",
      "cards": [
        {
          "card_id": "src/routes.ts::postOrder::Modified",
          "order_index": 0,
          "layer": "EntryPoint",
          "file_path": "src/routes.ts",
          "symbol_name": "postOrder",
          "symbol_kind": "RouteHandler",
          "change_kind": "Modified",
          "hunks": [{
            "old_start_line": 10,
            "new_start_line": 10,
            "lines": [
              { "kind": "Remove", "old_line": 11, "new_line": null, "text": "if (!req.user?.isAdmin) return res.status(403).end();" },
              { "kind": "Add", "old_line": null, "new_line": 11, "text": "await saveOrder(req.body);" }
            ]
          }],
          "collapsed_noise_lines": 3,
          "callers": [],
          "callees": [{ "target_card_id": "src/db.ts::saveOrder::Modified", "symbol_name": "saveOrder", "confidence": "ImportResolved" }],
          "checkpoints": [{
            "id": "src/routes.ts::postOrder::Modified::AuthBoundaryEdit::true::11",
            "rule": "AuthBoundaryEdit",
            "severity": "High",
            "line_number": 11,
            "is_old_line": true,
            "title": "Removed auth guard on line 11",
            "evidence_snippet": "if (!req.user?.isAdmin) return res.status(403).end();"
          }]
        },
        {
          "card_id": "src/db.ts::saveOrder::Modified",
          "order_index": 1,
          "layer": "StateOrDb",
          "file_path": "src/db.ts",
          "symbol_name": "saveOrder",
          "symbol_kind": "Function",
          "change_kind": "Modified",
          "hunks": [{
            "old_start_line": 4,
            "new_start_line": 4,
            "lines": [
              { "kind": "Context", "old_line": 4, "new_line": 4, "text": "export async function saveOrder(order: any) {" },
              { "kind": "Add", "old_line": null, "new_line": 5, "text": "  return await prisma.order.create({ data: order });" }
            ]
          }],
          "collapsed_noise_lines": 0,
          "callers": [{ "target_card_id": "src/routes.ts::postOrder::Modified", "symbol_name": "postOrder", "confidence": "LexicalNameMatch" }],
          "callees": [],
          "checkpoints": [{
            "id": "src/db.ts::saveOrder::Modified::StateOrDbWrite::false::5",
            "rule": "StateOrDbWrite",
            "severity": "High",
            "line_number": 5,
            "is_old_line": false,
            "title": "Added database write prisma.order.create",
            "evidence_snippet": "return await prisma.order.create({ data: order });"
          }]
        },
        {
          "card_id": "src/init.ts::initCache::ReorderedOnly",
          "order_index": 2,
          "layer": "BusinessLogic",
          "file_path": "src/init.ts",
          "symbol_name": "initCache",
          "symbol_kind": "TopLevel",
          "change_kind": "ReorderedOnly",
          "hunks": [{
            "old_start_line": 1,
            "new_start_line": 8,
            "lines": [
              { "kind": "Add", "old_line": null, "new_line": 8, "text": "const initCache = buildCache();" }
            ]
          }],
          "collapsed_noise_lines": 0,
          "callers": [],
          "callees": [],
          "checkpoints": []
        }
      ],
      "collapsed_noise_files": [{ "file_path": "src/format_only.ts", "reason": "Formatting/comments/import order only", "raw_changed_lines": 42 }],
      "skipped_files": [
        { "file_path": "package-lock.json", "reason": "Lockfile", "raw_patch": null },
        { "file_path": "README.md", "reason": "Documentation file", "raw_patch": "@@ -1,1 +1,2 @@\n # DiffWalk\n+Updated setup notes." }
      ],
      "stats": { "total_files": 6, "semantic_cards": 3, "collapsed_noise_files": 1, "total_noise_lines_hidden": 45, "checkpoint_count": 2, "parse_duration_ms": 18 }
    }
    ```
* **Verification Command (`powershell`):** `Push-Location "flutter_app"; flutter test test/walkthrough/; Pop-Location` -> all widget tests pass at `Size(360, 800)` with 0 overflow errors.
* **Human Gate (PAUSE):** Present `360 x 800` dp rendered screenshots/device preview to human for layout sign-off.
* **Progress & Commit:** Update `PROGRESS.md`, ask permission before `git commit`, STOP.
