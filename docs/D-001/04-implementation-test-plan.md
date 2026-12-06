# Deliverable 4 — Implementation & Test Plan (D-001)

- **Branch:** `feat/countdown-timer-v2`
- **Target Version:** `2.0.0` (QA Candidate)
- **Single Writer:** Rust `TimerEngine` (`src-tauri/src/timer.rs`)

---

## 1. Implementation Plan

### Phase A — Repository & Build Scaffold
1. Replace legacy Electron/Next.js bloat on `feat/countdown-timer-v2` (while `main` remains untouched as legacy baseline) with a minimal **Vite + React 18 + TypeScript + Tailwind CSS 3** frontend and **Tauri v2** Rust backend (`src-tauri/`).
2. Remove all 48 unused shadcn/ui components, `recharts`, `framer-motion`, `next`, `electron`, and remote Vercel Blob assets.
3. Generate native Windows app icon (`src-tauri/icons/icon.ico` + PNG sizes) from existing icon assets.

### Phase B — Authoritative Rust Backend (`src-tauri/src/`)
1. `power.rs` — `PowerExecutor` trait + `WindowsPowerExecutor`:
   - `shutdown(force: bool)` → `shutdown.exe /s /t 0` (plus `/f` **only** when `force == true`, default `false`), `CREATE_NO_WINDOW`, verifies `status.success()`.
   - `restart(force: bool)` → `shutdown.exe /r /t 0` (plus `/f` only when `force == true`), `CREATE_NO_WINDOW`, verifies `status.success()`.
   - `sleep()` → Win32 FFI `PowrProf.dll::SetSuspendState(0, 0, 0)`, verifies non-zero `BOOLEAN` return + captures `GetLastError()` on failure.
   - `cancel_os_shutdown()` → `shutdown.exe /a` (treats exit code `1116` "no shutdown in progress" as benign).
   - **Invariant:** Never return `Ok` without verified OS return status.
2. `persistence.rs` — Atomic session file (`%LOCALAPPDATA%\CountdownTimer\session.json`):
   - Writes active schedule state atomically (`.tmp` → rename) on schedule/update/cancel.
   - On startup, detects unclean exit (`Scheduled`/`PreWarning` left on disk) → clears safely and sets `recovered_from_unexpected_exit = true` without auto-executing.
3. `timer.rs` — Single Authoritative `TimerEngine`:
   - Supports `ScheduleMode::Duration` (monotonic-anchored) and `ScheduleMode::ExactTime` (wall-clock-anchored).
   - Supports `PowerAction::Shutdown | Sleep | Restart`, `force: bool` (default `false`), configurable `warning_seconds` (default `60`).
   - 250ms tick loop comparing monotonic delta vs wall-clock delta:
     - Detects **clock jumps** (`|wall_delta - mono_delta| > 5s`) and **sleep/resume**.
     - Prevents ambush execution after sleep/clock-jump by entering `PreWarning` with a 30s grace window.
   - Emits `timer:state` snapshots to all windows (`main` + `mini`) and updates System Tray tooltip.
4. `lib.rs` — Tauri v2 Commands, Multi-Window (`main` + `mini`), System Tray, and Updater Plugin:
   - Commands: `get_state`, `schedule_duration`, `schedule_exact_time`, `add_time`, `cancel_timer`, `update_preferences`, `toggle_mini_window`, `show_main_window`, `dismiss_notice`.
   - Tray menu: Show Main, Toggle Mini Timer, +5m, +15m, Cancel, Quit.
   - Window close behavior: minimizes to tray if a timer is active (with tray tooltip) so the authoritative timer is never accidentally killed.

### Phase C — Offline-First React Frontend (`src/`)
1. `src/lib/host.ts` — Single host abstraction boundary (Tauri `invoke`/`listen` with clean browser preview fallback).
2. `src/lib/i18n.ts` — Full EN / VI dictionary (zero hardcoded strings in components).
3. `src/components/MainView.tsx` — Quick presets (`10m, 15m, 30m, 1h, 1.5h, 2h`), Custom Duration (h/m), Exact Time (`HH:MM`), Action selector (Shutdown / Sleep / Restart), Non-forced default indicator + optional Settings popover (warning threshold, force toggle, theme, language), Pre-Execution Warning banner, Verified Execution / Error status panel, Recovery banner.
4. `src/components/MiniTimerView.tsx` — Compact always-on-top floating mini timer (`?window=mini`) with drag region, live `HH:MM:SS`, action badge, `+5m`, `Cancel`, and `Expand` button.

### Phase D — Release & Auto-Update Infrastructure
1. Configure `tauri-plugin-updater` in `src-tauri/tauri.conf.json` with GitHub Releases `latest.json` endpoint and Ed25519 signature verification.
2. Add `.github/workflows/release.yml` (manual/tag-triggered, gated behind Owner Acceptance; no production release published automatically).

---

## 2. Test Plan

### 2.1 Rust Unit & State-Machine Tests (`cargo test`)
| Test ID | Scenario | Expected Result |
|---|---|---|
| `T-01` | Schedule Duration (Shutdown, default non-forced) | State = `Scheduled`, `force == false`, remaining_ms accurate |
| `T-02` | Add time (`+5m`, `+15m`) while `Scheduled` or `PreWarning` | Remaining increases, `target_epoch_ms` updates, exits `PreWarning` if above threshold |
| `T-03` | Exact-Time scheduling (future today & rollover to tomorrow) | Computes exact positive delta; rejects invalid/zero time |
| `T-04` | Pre-Execution Warning transition | Transitions `Scheduled` → `PreWarning` when `remaining <= warning_seconds` |
| `T-05` | Verified OS Execution Success (MockExecutor returns `Ok`) | Transitions to `Executed` with receipt containing command & exit code 0 |
| `T-06` | Verified OS Execution Failure (MockExecutor returns `Err`) | Transitions to `Failed` with exact OS error; **never** reports `Executed` |
| `T-07` | Non-forced default argument verification | `shutdown_args(false)` omits `/f`; `shutdown_args(true)` includes `/f` |
| `T-08` | System Clock Jump (forward & backward > 5s) in Duration mode | Emits `clock_adjusted` notice; monotonic remaining time preserved without instant expiry |
| `T-09` | Sleep/Resume past deadline in Exact-Time or Duration mode | Enters `PreWarning` with 30s grace window + `sleep_resume_detected` notice (no ambush execution) |
| `T-10` | Cancel during `Scheduled` and `PreWarning` | Transitions to `Cancelled` → `Idle`; invokes OS cancel safeguard |
| `T-11` | Unexpected termination recovery (`session.json` persistence) | Startup detects stale `Scheduled` file, clears it, starts in `Idle` with `recovered_from_unexpected_exit` notice |

### 2.2 Frontend Type-Check & Unit Tests (`npm run check` & `npm test`)
- TypeScript strict check (`tsc --noEmit`).
- Pure helper tests: time formatting (`HH:MM:SS`), EN/VI i18n key parity (100% keys present in both locales), exact-time validation.

### 2.3 Build & Runtime Verification (QA Candidate 2.0.0)
- `npm run tauri build` succeeds cleanly and produces both standalone `.exe` and NSIS installer.
- Launch built binary, measure real RAM, CPU, cold-start time, and installer size vs legacy v1.0.0 baseline.
- Independent adversarial review against all D-001 requirements and constraints.
