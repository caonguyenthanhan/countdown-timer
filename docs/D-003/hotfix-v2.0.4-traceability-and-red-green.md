# Hotfix `v2.0.4` — Tier 1 Traceability Matrix & RED → GREEN Evidence

- **Branch:** `hotfix/v2.0.4` (branched from `main` @ `ceaaff3`; **NOT merged, NOT published — awaiting Independent AI-r PASS, Manager Gate & Owner Acceptance**)
- **Approved Scope:** Tier 1 (`H1–H6`) ONLY per Manager Decision (`2026-12-07`). Deferred risks (`RISK-06`, `RISK-09` icons/shortcuts, `RISK-10`, `RISK-11`, `RISK-12` non-Tier-1 UX/HTTP/UA, `RISK-13..18`, non-Tier-1 `RISK-19`) remain untouched.
- **Release Binary Under Audit:** `src-tauri/target/release/countdown-timer.exe`
  - **Size:** `4,153,856` bytes (`3.96 MiB`)
  - **SHA-256:** `26c5d240863dceb3e89b6c56dadab0fa2d32a853a24d421d967754d7bd5636a8`

---

## 1. H-ID ↔ Risk ID ↔ Business Rule ↔ Test ↔ Evidence Traceability Matrix

| H-ID | Risk ID(s) | Business Rule(s) | Modified Source File(s) | Pre-Fix RED Proof (on unmodified `v2.0.3`) | Post-Fix GREEN Verification |
|---|---|---|---|---|---|
| **H1** | `RISK-01`, `RISK-02` | `BL-FORB-04`, `BL-DT-10`, `BL-DT-11`, `BL-DT-12`, `BL-UND-06`, `BL-UND-07` | `src-tauri/src/power.rs`, `src-tauri/src/timer.rs`, `src-tauri/src/lib.rs` | `cargo test red_probe_` (`task-798`): `red_probe_h1_s0ix_duration_ambush` **FAILED** (`left: TriggerExecution, right: EnteredPreWarning`); `red_probe_h1_forward_ntp_slashes_duration` **FAILED** (`left: PreWarning, right: Scheduled`). | **`t24_s0ix_hibernate_vs_forward_ntp_safety`** PASS (live Win32 `PowerRegisterSuspendResumeNotification` + `QueryUnbiasedInterruptTime`, S0ix/stall past-deadline & sub-30s wake grace from `Scheduled` & `PreWarning` in `Duration` & `ExactTime`, S0ix pre-deadline `SleepResumeDetected`, pure NTP `+605s` monotonic preservation); existing `t04_t05_t06`, `t08`, `t09`, `t19` PASS. |
| **H2** | `RISK-04` | `BL-DT-25`, `BL-FORB-06`, `BL-UND-18` | `src-tauri/src/system.rs` (`lib.rs:552` calls updated `cleanup_post_update_artifacts`) | Live `%TEMP%\ct-repro-r04` harness: `R04_SWAP_EXIT=2 BAK_STILL_EXISTS=False ROLLBACK_LOST=True`; `cargo test red_probe_h2_bak_deleted_by_swap_only_after_probe_pass` **FAILED** (`.bak` not deleted by swap script after probe pass). | **`t25_rollback_survives_startup_and_deletes_bak_only_after_probe_pass`** PASS (real `cmd.exe`: crash at ~350ms exits `2` & restores `HEALTHY_V1`; healthy v2 exits `0` & deletes `.bak`; `:rollback` retries copy 5×500ms); existing `t17`, `t21` PASS. |
| **H3** | `RISK-03`, `RISK-07`, `RISK-05 (UI)` | `BL-SM-03`, `BL-SM-07`, `BL-UND-04`, `BL-UND-10`, `BL-UND-16` | `src/components/MainView.tsx` | Unmodified `v2.0.3` `MainView.tsx`: zero `useEffect` resetting `showSettings`/`showConfirm`/`showShortcutPreview`/`showUninstallConfirm` on `pre_warning`; `L221` read `snapshot.preferences.force_shutdown` unconditionally; `L769-779` fell through to `statusIdle` (`"Ready"`) and `L138` rendered setup minutes during `executing`. | **Vitest `H3 UI safety contracts`** (3 tests importing exported `MainView.tsx` helpers directly — `7/7` Vitest PASS) + pending Independent AI-r live Release Binary screenshot proof. |
| **H4** | `RISK-05 (Backend)`, `RISK-07 (Backend)` | `BL-SM-04`, `BL-SM-05`, `BL-SM-07`, `BL-WM-05`, `BL-UND-01..05`, `BL-UND-16` | `src-tauri/src/timer.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/power.rs` | `cargo test red_probe_h4_executing_clobber_and_force_mutation` **FAILED** (`v2.0.3 mutated self.force during Executing`; unguarded `cancel()` + stale `complete_execution()` clobbered new schedule); `lib.rs:146,185,256,581,598` allowed exit/uninstall during `Executing`; `power.rs:138` passed `force` to `SetSuspendState`. | **`t26_executing_guards_generation_cancel_and_exit`**, **`t23_mini_close_action_truth_table`**, **`t28_update_guard_rejects_active_or_executing_timer`** PASS (`cancel()` rejects `Executing`, `complete_execution(gen, res) -> Option`, `SetSuspendState(0, 0, 0)`, all 4 exit/uninstall paths guarded, `update_preferences` guarded to `Idle`); `t04_t05_t06`, `t10_t11` updated & PASS. |
| **H5** | `RISK-08` | `BL-DT-09C`, `BL-SM-01`, `BL-UND-20` | `src-tauri/src/persistence.rs`, `src-tauri/src/timer.rs` | `cargo test red_probe_h5_corrupt_session_and_unsanitized_prefs` **FAILED** (`left: None, right: Some(RecoveredFromUnexpectedExit)` on corrupt `session.json`; `warning_seconds: 0` loaded unsanitized); `persistence.rs:101-104` deleted target before rename without `sync_all()`. | **`t27_durable_write_corrupt_session_and_unsanitized_prefs_recovery`** PASS (`File::create` + `write_all` + `sync_all()` + Win32 `MoveFileExW(REPLACE_EXISTING \| WRITE_THROUGH)`, `SessionRecovery::Corrupt` emits notice, `warning_seconds: 0` clamped to `10`). |
| **H6** | `RISK-12 (Active-Timer Guard)` | `BL-DT-26`, `BL-UND-18` | `src-tauri/src/lib.rs` | Unmodified `v2.0.3` `lib.rs:238-253`: `apply_verified_update` did not accept `State<'_, AppState>` and performed zero timer-state checks before blocking up to 120s. | **`t28_update_guard_rejects_active_or_executing_timer`** PASS (`apply_verified_update` and `uninstall_and_clean_exit` reject `Scheduled`, `PreWarning`, and `Executing` via `engine.is_busy()`). |

---

## 2. Verbatim Pre-Fix RED Execution Log (Unmodified `v2.0.3` Production Code)

Captured before modifying any production code on `hotfix/v2.0.4` (temporary `red_probe_*` tests executed against unmodified `v2.0.3` engine/swap code, then cleanly removed prior to implementation):

```text
running 5 tests
thread 'timer::tests::red_probe_h5_corrupt_session_and_unsanitized_prefs' panicked:
assertion `left == right` failed: H5 RED: v2.0.3 silently dropped corrupt session.json with zero notice
  left: None
 right: Some(RecoveredFromUnexpectedExit)

thread 'timer::tests::red_probe_h1_forward_ntp_slashes_duration' panicked:
assertion `left == right` failed: H1 RED: v2.0.3 misclassifies +605s forward NTP as SleepResume and slashes Duration to 30s PreWarning
  left: PreWarning
 right: Scheduled

thread 'timer::tests::red_probe_h1_s0ix_duration_ambush' panicked:
assertion `left == right` failed: H1 RED: v2.0.3 ambushes into TriggerExecution on S0ix instead of 30s PreWarning grace
  left: TriggerExecution { action: Shutdown, force: false }
 right: EnteredPreWarning

thread 'timer::tests::red_probe_h4_executing_clobber_and_force_mutation' panicked:
H4 RED: v2.0.3 mutated self.force during Executing

thread 'system::tests::red_probe_h2_bak_deleted_by_swap_only_after_probe_pass' panicked:
H2 RED: v2.0.3 swap script does NOT delete .bak after probe pass (forcing unsafe startup deletion in lib.rs:552)

test result: FAILED. 0 passed; 5 failed; 0 ignored; 0 measured; 20 filtered out
```

---

## 3. Post-Fix GREEN Verification Summary (Master Self-Check — Pending Independent AI-r Audit)

- **`npm test` (Vitest):** `7 passed (7)` (`src/lib/__tests__/core.test.ts`).
- **`cargo test`:** `25 passed; 0 failed` (`0` compiler warnings).
- **`npm run tauri build`:** Built cleanly (`src-tauri/target/release/countdown-timer.exe`, `4,153,856` bytes, SHA-256 `26c5d240863dceb3e89b6c56dadab0fa2d32a853a24d421d967754d7bd5636a8`).
- **Status:** `QA CANDIDATE — PENDING INDEPENDENT AI-r VERIFICATION ON RELEASE BINARY`.
