# Agent Guide 06: Mobile Walkthrough UI & Compact Diff Viewer

## Scope & Dependencies
- **Files:** `flutter_app/lib/features/walkthrough/` (`walkthrough_screen.dart`, `walkthrough_controller.dart`, `pipeline_bar.dart`, `diff_card_page.dart`, `compact_diff_view.dart`, `checkpoint_chip_list.dart`, `noise_drawer_sheet.dart`) and `flutter_app/test/walkthrough/`.
- **Contract:** Consumes `WalkthroughDeck` strictly per [00-shared-data-contract.md](00-shared-data-contract.md) and persists reviewer checkpoint states via `CheckpointReviewStore` (`checkpoint_review_store.dart`, with `InMemoryCheckpointReviewStore` for Day-1 pure-Dart dev & tests).
- **Hard Constraints:** Mobile-first `PageView` + unified diff layout targeting 360–410 px portrait viewports (no 2D pan/zoom graph canvas, no side-by-side split diff). Never label a PR or card "Safe" or "Bug-Free" when `checkpoints` is empty; frame checkpoints as *"Attention Prompts — Verify Manually"*.

---

## 1. Controller & Persisted Review State (`walkthrough_controller.dart`)
Hold UI state cleanly separate from widgets:
- `final WalkthroughDeck deck;`
- `final CheckpointReviewStore reviewStore;`
- `final PageController pageController;`
- `int activeCardIndex` (safe even when `deck.cards.isEmpty`, in which case `PageView` is replaced by the Empty-Deck View)
- `bool wrapLongLines` (default `true` for 360 px viewports; toggleable to horizontal scroll)
- `Map<String, bool> verifiedCheckpoints` & `Map<String, String> checkpointNotes` (hydrated from `reviewStore.watchReviewsForPr(deck.prKey)` and persisted on change via `reviewStore.upsertReview(...)`—cleared automatically when Drift wipes on logout!)
- `void jumpToCardId(String targetCardId)`: looks up index in `deck.cards`, calls `pageController.animateToPage(...)` (graceful no-op snackbar if missing).
- `void jumpToFirstInLayer(ExecutionLayer layer)`: jumps to the first card matching `layer`.
- `GlobalObjectKey? registerLineKeyIfFirst(...)`: returns key ONLY for the first non-null `(cardId, isOldLine, lineNumber)` per card build (zero bare `!` unwraps).
- `void scrollToCheckpoint(RiskCheckpoint cp)`: builds unambiguous key `(activeCard.cardId, cp.isOldLine, cp.lineNumber)` and calls `Scrollable.ensureVisible(...)`.
- `void dispose()`: cancels `watchReviewsForPr` subscription, cancels/flushes pending debounced `upsertReview` note saves immediately, and disposes `pageController`.

---

## 2. Exact Widget Specifications

### A. Empty-Deck View (`deck.cards.isEmpty`)
When a PR consists purely of formatting noise or skipped files (`deck.cards.isEmpty`):
- Do **not** mount `PageView` or compute `"Card 1 / 0"`.
- Render a dedicated empty-deck summary showing `deck.collapsedNoiseFiles.length`, `deck.stats.totalNoiseLinesHidden`, and `deck.skippedFiles.length` with a primary button opening `noise_drawer_sheet.dart` (never labeling the PR "Safe" or "Bug-Free").

### B. `pipeline_bar.dart` (Pinned Header)
- Displays:
  - Progress label: `"Card ${activeCardIndex + 1} / ${deck.cards.length}"` + `deck.stats.parseDurationMs` badge.
  - Compact tappable layer pills with counts: `Entry`, `Logic`, `DB`, `Config`, `Raw` (mapped from `EntryPoint`, `BusinessLogic`, `StateOrDb`, `ConfigOrInfra`, `Unlinked`)—tapping jumps to the first card in that layer.
  - Trigger button `"Noise (${deck.collapsedNoiseFiles.length} files · ${deck.stats.totalNoiseLinesHidden} lines)"` opening `noise_drawer_sheet.dart`.

### C. `diff_card_page.dart` & `compact_diff_view.dart`
1. **Header Strip:** `file_path`, `symbol_name`, `symbol_kind` tag, and `change_kind` badge.
   - When `change_kind == SymbolChangeKind.ReorderedOnly`, display an explicit amber notice banner: *"Top-level execution order changed — verify side effects and initialization order."*
2. **Caller / Callee Jump Pills:**
   - Render `callers` (`"Called by:"`) and `callees` (`"Calls:"`) chips from `SymbolRef`.
   - Solid border = `EdgeConfidence.ImportResolved`; dashed border = `EdgeConfidence.LexicalNameMatch` (`"name match"` label).
   - Tapping calls `controller.jumpToCardId(ref.targetCardId)`.
3. **`checkpoint_chip_list.dart`:**
   - Sort `Severity.High` before `Severity.Medium`.
   - Display rule label, `${cp.isOldLine ? "Base " : ""}L${cp.lineNumber}`, `title`, monospace `evidence_snippet`, a **Verified** toggle checkbox, and an inline note input persisted via `reviewsDao`.
   - Tapping the chip header calls `controller.scrollToCheckpoint(cp)`.
4. **`compact_diff_view.dart` (Non-Lazy Mounted Column):**
   - Render diff hunks inside **`SingleChildScrollView` + `Column`** (not lazy `ListView.builder`) so `Scrollable.ensureVisible` works reliably for lines far down a symbol.
   - Attach a `GlobalObjectKey` via `registerLineKeyIfFirst` keyed by `(card.cardId, isOldLine, lineNumber)` on the first non-null occurrence per card (`isOldLine = true` for `DiffLineKind.Remove` using `old_line`; `false` for `Add`/`Context` using `new_line`; `null` or duplicate lines safely omit key with zero bare `!` unwraps).
   - Fixed-width line gutter (`old_line ?? ''` | `new_line ?? ''`, ~56 px), `+`/`-`/space marker, subtle green/red tint, monospace font, and `wrapLongLines` toggle.
   - Inline badge when `card.collapsedNoiseLines > 0`.

### D. Pinned Prev / Next Footer Bar
- Pin a thin bottom bar (`< Prev`, `"Card X of Y"`, `Next >`) on `walkthrough_screen.dart`.
- **Gesture Protection:** When `wrapLongLines == false`, horizontal scrolling inside `compact_diff_view.dart` competes with horizontal `PageView` swipes—disable swipe physics or rely cleanly on the pinned Prev/Next buttons so reviewers never fight horizontal gesture conflicts.

### E. `noise_drawer_sheet.dart` (`showModalBottomSheet`)
- **Section 1 (`collapsed_noise_files`):** Shows `file_path`, `reason`, and `raw_changed_lines` hidden.
- **Section 2 (`skipped_files`):** Shows `file_path` and `reason`. When `skipped.rawPatch != null` (temporary readable prose docs cached in Drift), allow tapping the row to inspect its `raw_patch` inside a clean monospace dialog.

---

## Verification (`flutter test`)
- Empty-deck test (`deck.cards == []`) renders the empty-deck screen without division-by-zero or range crashes.
- Swiping `PageView` or tapping Prev/Next updates `activeCardIndex` and layer pills; tapping a layer pill jumps to that layer's first card.
- Tapping a `SymbolRef` pill navigates `PageView` to the target card.
- Tapping a `RiskCheckpoint` scrolls cleanly to `(cardId, isOldLine, lineNumber)` even when `old_line == new_line` on adjacent remove/add rows and even below the fold.
- Toggling checkpoint `Verified` or editing a note calls `CheckpointReviewsDao.upsertReview(...)` and restores state when reloading the deck.
- Tapping a readable `SkippedFile` row with `raw_patch != null` opens the patch preview modal.
- Layout pump at `Size(360, 800)` throws zero `RenderFlex overflowed` warnings.
