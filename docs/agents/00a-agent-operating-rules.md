# Agent Operating Rules (Mandatory for All Members)

Read this file before executing any checkpoint in `docs/agents/members/`.

---

## 1. Verbatim-First Rule
Whenever a checkpoint provides exact structs, enum names, field names, SQL/Drift columns, JSON payloads, or reference implementations:
- Copy signatures, identifiers, and edge-case guards **verbatim**.
- Never rename fields, collapse edge-case checks, or refactor across module boundaries prematurely.
- Never alter shared contracts (`models.rs`, `checkpoint_review_store.dart`, `token_provider.dart`) without updating every dependent guide.

---

## 2. Atomic Checkpoint Execution (1–3 Files Max per Step)
Execute checkpoints strictly in numerical order (`M1.1 -> M1.2 -> ...`). Each checkpoint follows a 6-part cycle:
1. **Goal:** One-sentence objective.
2. **Preconditions:** Required files and green tests before starting.
3. **Files:** Exact relative paths to create or modify (at most 1–3 files per checkpoint).
4. **Implementation Spec & Reference Code:** Exact types, invariants, and edge-case handling.
5. **Verification Command:** One deterministic command and its exact expected pass output.
6. **Progress & Commit Approval:** Update `PROGRESS.md` at the repo root, list the exact staged files (`git add ...`) and proposed commit message, **ask the human for explicit permission before running `git commit` or `git push`**, and STOP before the next checkpoint.

---

## 3. Anti-Tampering & 3-Strike Escalation
- **Never** relax or delete failing test assertions, lower Phase-0 thresholds (`>= 98%` parse rate, `0%` missed synthetic bugs, `>= 85%` pure formatter collapse, `< 150 ms` per 15-file PR), or silence failures with `#[ignore]` / `skip: true`.
- **3-Strike Rule:** If a checkpoint's verification command fails after **3** genuine fix attempts:
  1. Revert experimental/broken edits in the current checkpoint (`git checkout -- <files>` or undo edits).
  2. Record the exact command, error output, and hypotheses under `## BLOCKED` in `PROGRESS.md`.
  3. **STOP** and ask the human for guidance.

---

## 4. OS, Shell & `.gitignore` Hygiene
- **Local Windows Commands (`powershell`):** Use Windows PowerShell 5.1 syntax only (`;` instead of `&&`, PowerShell cmdlets instead of `grep`/`head`/`rm -rf`), and double-quote paths containing spaces (`"d:\Projects\GDG\REVIEW APP\..."`).
- **CI Commands (`bash`):** Commands labeled `bash` run strictly on `macos-latest` / Ubuntu GitHub Actions runners.
- **`.gitignore` Verification Rules:** Ensure the repository root `.gitignore` keeps fixtures tracked while ignoring build artifacts and secrets:
  - **Tracked (MUST NOT be ignored):**
    - `!rust_core/fixtures/*.json`
    - `!rust_core/fixtures/manifest.json`
    - `PROGRESS.md`, `docs/**`
  - **Ignored (MUST NEVER be committed):**
    - `rust_core/target/`
    - `flutter_app/build/`, `flutter_app/.dart_tool/`, `flutter_app/.flutter-plugins*`
    - `cloudflare_worker/node_modules/`, `cloudflare_worker/.wrangler/`, `cloudflare_worker/.dev.vars`
    - `.env*` (never read or commit secret `.env` files!)

---

## 5. Mandatory Human-in-the-Loop Gates
Pause and obtain explicit human sign-off at each of these gates before proceeding:
1. **Phase-0 Checkpoint Audit Gate:** Human inspects `rust_core/target/checkpoint_audit.md` and signs off that obvious false positives across flagged checkpoints are `<= 20%`.
2. **Mobile Viewport Visual Gate:** Human inspects rendered/device screenshots at `360 x 800` dp for diff line wrapping, horizontal scroll/swipe behavior, and checkpoint readability.
3. **Production Worker Secrets & Deploy Gate:** Human runs or explicitly approves `npx wrangler secret put GITHUB_CLIENT_SECRET --env prod`, `wrangler deploy --env prod`, and filling real Team ID / signing fingerprints in `.well-known/*`.
4. **Git Commit / Push Gate:** Human explicitly approves exact file lists before any `git commit` or `git push`.
