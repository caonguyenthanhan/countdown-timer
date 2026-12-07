# D-003 — Independent Review & Release Stabilization Report (`v2.0.1`)

- **Stabilization Branch:** `release/v2.0.1-stabilization` (isolated — **NOT merged to `main`**, **NOT published**)
- **Candidate Binary:** `src-tauri/target/release/countdown-timer.exe` (`4,121,600 bytes` / **3.93 MiB**)
- **Candidate SHA-256:** `962d26efd7d1a0f49f454b5bafeb6e9ddfbd02de2e4ce06e8ddf2c3b46c9b98b`
- **Pinned Ed25519 Release Pubkey:** `96e723a0ecb46bed1912d03aa0b87f1e8274a5d212d908658dfbc0eb4f229b48`
- **Private Signing Seed Location (Outside Repo):** `%USERPROFILE%\.power-timer-signing\ed25519_private_seed.hex` (never committed; Owner uploads to GitHub Secret `POWER_TIMER_SIGNING_PRIVATE_KEY`)
- **Date:** 2026-12-07

---

## 1. Governance Audit Record

1. **Recorded Governance Deviation (`v2.0.0`):** `v2.0.0` was merged into `main` (`c5947f0`) and published as a GitHub Release (`https://github.com/caonguyenthanhan/countdown-timer/releases/tag/v2.0.0`) on `2026-12-06T19:28:45Z` immediately following the user's inline `"github release"` instruction, **prior to formal AI-Manager Gate sign-off**.
2. **`v2.0.0` Artifact Immutability Verified:** `gh release view v2.0.0` confirms `CountdownTimer-v2.0.0-win-x64.exe` (`4,068,352 B`, `updatedAt: 2026-12-06T19:28:45Z`) and `SHA256SUMS.txt` (`100 B`) remain completely untouched.
3. **`v2.0.1` Gate Enforcement:** Strictly held on `release/v2.0.1-stabilization`. Zero merge to `main`, zero Git tag, zero GitHub Release, zero overwrite of local installed `v2.0.0` until Owner Acceptance.
4. **Feature Freeze Compliance:** Zero new features or unrequested UI changes. Only stabilization bug fixes (Ed25519 updater signature + transactional rollback, schedule conflict guard, Win32 `IsPwrHibernateAllowed()`, lazy `mini` window RAM reduction, and `CloseRequested` teardown deadlock fix).

---

## 2. Bugs Found & Fixed During Stabilization

1. **Missing Cryptographic Authenticity on Updater (`system.rs`):** `v2.0.0` checked SHA-256 against `SHA256SUMS.txt` without asymmetric signature verification. Fixed by pinning a real 32-byte Ed25519 public key (`ed25519-dalek::VerifyingKey::verify_strict`) requiring detached `SHA256SUMS.txt.sig` + official release URL prefix + PE `MZ` check + SHA-256 match (fail-closed).
2. **Missing EXE Swap Rollback & Batch Self-Delete Bug (`system.rs`):** `v2.0.0` had no `.bak` backup or rollback, and multiline `del "%~f0"` before `exit /b` caused Windows `cmd.exe` `"The batch file cannot be found."` exit 1 (caught live by `t17`). Fixed with bounded 15s PID wait, `.bak` backup, automatic rollback on move/zero-byte failure, single-line `(goto) 2>NUL & del /F /Q "%~f0" & exit /b N`, and post-update `.bak` cleanup on startup.
3. **Schedule Conflict Overwrite (`timer.rs`):** `schedule_duration_at` and `schedule_exact_epoch_at` allowed silently overwriting an already active `Scheduled`/`PreWarning` timer. Fixed to reject any conflicting second schedule while `is_active()` (`t15`).
4. **Windows 11 Modern Standby Hibernate Detection (`shortcuts.rs`):** Registry `HibernateEnabled` was absent on host (`HibernateEnabledDefault = 1`, `C:\hiberfil.sys` hidden/system). Switched to authoritative read-only Win32 `PowrProf.dll::IsPwrHibernateAllowed()`.
5. **Idle Exit Deadlock & Dual-WebView2 Startup RAM (`lib.rs`, `tauri.conf.json`):** `clean_exit` previously called `main.destroy()` re-entrantly inside `main`'s `CloseRequested`, and `mini` was eagerly spawned hidden at startup (`414.36 MB` tree WS). Fixed via `prepare_clean_shutdown` + lazy-created `mini` window — tree Working Set dropped by **53.7 MB**, and full 7-process tree exits to **0 survivors in 238 ms** on `WM_CLOSE`.

---

## 3. Stabilization Matrix

| Requirement | Evidence | PASS/FAIL | Remaining Risk |
|---|---|---|---|
| **Feature Freeze** | `git diff main..release/v2.0.1-stabilization`: bug-fix & hardening only; 0 new features, 0 UI layout changes. | **PASS** | Low — only `signature_url` check & `v2.0.1` version string touched in `src/`. |
| **Ed25519 Digital Signature for Portable Auto-Update** | `src-tauri/src/system.rs` (`verify_signed_update_payload`, `PINNED_RELEASE_PUBKEY_HEX`), `.github/workflows/release.yml`, `cargo test` `t16` (accepts valid; rejects wrong key, tampered manifest, tampered EXE, non-PE, non-official URL). | **PASS** | Owner must upload `%USERPROFILE%\.power-timer-signing\ed25519_private_seed.hex` to GitHub Secret `POWER_TIMER_SIGNING_PRIVATE_KEY` before running signed CI release. Also `v2.0.0` lacked `.sig` so `v2.0.0`→`v2.0.1` is the last manual/SHA-only hop; `v2.0.1`→future releases are fully Ed25519-verified. |
| **EXE Replacement, Rollback & Invalid Update Rejection** | `build_transactional_swap_script` + `cleanup_post_update_artifacts`; `cargo test` `t17` ran real Windows `cmd.exe` proving v1→v2 atomic swap AND exit-2 automatic rollback restoring healthy EXE on corrupt 0-byte staged file. | **PASS** | Live network download + swap from a real published GitHub Release requires a signed `v2.0.1+` tag post-acceptance. |
| **Shortcut Manager, Taskbar, Hibernate & Schedule Conflicts** | `cargo test` `t14`, `t15`, `t18` (real `.lnk` idempotency, `[PowerTimer-Managed]` ownership guard protecting foreign `.lnk`, `/f` & `/hybrid` omitted, Hibernate skip when disabled, conflict rejection while active); host `IsPwrHibernateAllowed()` + `powercfg /a` verified; zero Taskbar Registry code; live Single Instance check (`SECOND_EXITED=True, RUNNING_COUNT=1`). | **PASS** | Owner should spot-check manual Right-click → *Pin to taskbar* and icon crispness on Windows 11 DPI 100%/125%/150%. |
| **Zero Surviving Process Tree After Idle Exit** | Live test on `v2.0.1` binary (`ROOT_PID=21868`, 7 processes incl. 6 `msedgewebview2.exe`): after `WM_CLOSE` on visible `"Countdown Timer"` window → `ROOT_EXIT_MS=203`, `FULL_TREE_ZERO_MS=238`, **`SURVIVING_COUNT=0`**. | **PASS** | None observed at idle; Tray Quit path shares identical `prepare_clean_shutdown` + `app.exit(0)`. |
| **Measured RAM, CPU & Startup Time** | Live `v2.0.1` measurement: Binary **3.93 MiB** (`4,121,600 B`), Startup to window ready **205 ms**, Main Rust process **7.76 MB Private / 29.20 MB WS**, Full 7-proc WebView2 tree **177.62 MB Private / 360.64 MB WS**, Idle 5s CPU delta **0.0469s (~0.09% CPU)**. | **PASS** | WebView2 shared browser runtime accounts for ~170 MB Private / ~331 MB WS while main window is open (inherent to Edge WebView2 on Windows; drops to 0 MB on exit). |
| **Owner E2E Checklist** | `docs/D-003/e2e-owner-checklist-v2.0.1.md` (17 actionable E2E checks + sign-off gate). | **PASS** | Physical OS Shutdown/Restart/Sleep power-cycle & multi-DPI visual check await Owner execution on real Windows hardware. |
| **Governance (`v2.0.0` Recorded, Untouched; `v2.0.1` Held)** | `v2.0.0` pre-gate publish documented in §1; `gh release view v2.0.0` confirms untouched artifacts; `v2.0.1` isolated on `release/v2.0.1-stabilization` (not merged, not published). | **PASS** | Awaiting Owner Acceptance before merge/tag/publish. |

---

## 4. Test Suite Evidence Summary
- `npm run check` (`tsc --noEmit`): **0 errors**
- `npm test` (`vitest run`): **3/3 PASS** (`4ms`)
- `cargo test --manifest-path src-tauri/Cargo.toml`: **15/15 PASS** (`2.93s`, **0 warnings**)
- `npm run tauri build`: **Exit 0** (`countdown-timer.exe`, `3.93 MiB`)
