# Deliverable 2 — Architecture Decision Record (ADR-001)

- **Title:** Migrate Countdown Timer 2.0 from Electron + Next.js to Tauri v2 (Rust) + Vite/React 18
- **Status:** Accepted (Target: `feat/countdown-timer-v2`, QA Candidate `2.0.0`)
- **Date:** 2026-12-07
- **Aligned Standards:** `D:\An-tool-ecosystem\global-docs\APP\APP_ARCHITECTURE.md`, `ux-design-baseline`

---

## 1. Context

Countdown Timer 2.0 must be a lightweight, offline-first Windows power management utility supporting Shutdown (non-forced default), Sleep, Restart, custom duration, exact-time scheduling, System Tray, floating mini timer, pre-execution warnings, Light/Dark themes, EN/VI localization, single authoritative timer state, verified OS execution, and secure GitHub Release auto-updates.

---

## 2. Options Evaluated

| Criteria | **Option A: Tauri v2 (Rust) + Vite/React 18/TS/Tailwind 3 (Selected)** | Option B: Electron 28 + Next.js (Legacy) | Option C: WPF / WinUI 3 (.NET 8) | Option D: Pure Rust (`egui`/`iced`) |
|---|---|---|---|---|
| **Installer Size** | **~3–6 MB** (uses OS WebView2) | ~115 MB (bundles Chromium + Node) | ~15–70 MB (or requires .NET runtime) | ~3–5 MB |
| **Idle RAM Footprint** | **Low (~25–45 MB WebView2 + ~5 MB Rust)** | High (~150–250 MB multi-process) | Low (~30–60 MB) | Lowest (~10–20 MB) |
| **Native Windows APIs** | Direct Rust FFI (`PowrProf.dll`, `shutdown.exe` w/ `CREATE_NO_WINDOW`, native tray) | Requires Node `child_process` or native addons | Native Win32/WinRT | Direct Rust FFI |
| **Ecosystem Alignment** | **100% aligned** with `APP_ARCHITECTURE.md` & `ux-design-baseline` | Violates `APP_ARCHITECTURE.md` | Diverges from web/Tailwind UI baseline | Diverges from UI baseline; weaker i18n/a11y |
| **Auto-Update Security** | Built-in `tauri-plugin-updater` with Ed25519 signature verification | Requires Electron autoUpdater + external signing setup | MSIX/Velopack setup | Custom implementation |
| **Multi-Window (Main + Mini)** | Native multi-window in Tauri v2 (`main` + always-on-top `mini`) | Heavy (extra Chromium renderer per window) | Native | Limited multi-window tray ergonomics |

### Decision
Select **Option A: Tauri v2 (Rust backend) + Vite + React 18 + TypeScript + Tailwind CSS 3**.

Note on `APP_ARCHITECTURE.md` 3-layer rule: Because this utility only performs lightweight OS power management and timer orchestration (no heavy Python/COM/PSCAD processing), the **Rust Tauri backend** directly serves as the authoritative native service layer—avoiding a redundant ~40 MB PyInstaller sidecar—while strictly preserving the **Frontend ↔ Host boundary** via a single abstraction module (`src/lib/host.ts`).

---

## 3. Core Architectural Design

### 3.1 Single Authoritative Timer State (Rust Single Writer)
- **Single Writer:** `TimerEngine` inside `src-tauri/src/timer.rs`, protected by a single `Mutex` inside `AppState`.
- **Frontend is a pure projection:** Both the main window and the floating mini timer window subscribe to `timer:state` Tauri events and invoke typed commands (`schedule_duration`, `schedule_exact_time`, `add_time`, `cancel_timer`, `execute_now`, `get_state`). Neither window runs its own countdown `setInterval`.
- **State Machine:**
  - `Idle` → no active schedule.
  - `Scheduled` → active countdown (`remaining_ms > warning_threshold_ms`).
  - `PreWarning` → active countdown within pre-execution warning window (default 60s, configurable 15s/30s/60s/120s); brings alert to foreground / emits warning event.
  - `Executing` → OS power command currently running and awaiting verified OS return status.
  - `Executed` → OS command returned verified success (exit code 0 / Win32 `TRUE`).
  - `Failed` → OS command returned non-zero exit code, Win32 error, or spawn failure (with exact OS error message).
  - `Cancelled` → user cancelled (and if any OS shutdown was pending, `shutdown /a` verified).

### 3.2 Handling Sleep/Resume, Clock Changes & Unexpected Termination
1. **Duration Mode (Monotonic-Anchored):**
   - Tracks `monotonic_deadline = Instant::now() + duration` and `wall_target_epoch_ms = now_utc + duration`.
   - On each 250ms ticker step, compares monotonic elapsed vs wall-clock elapsed:
     - **Clock jump detected** (`|wall_delta - mono_delta| > 5_000 ms`): records a `clock_adjusted` notice, keeps remaining duration anchored to monotonic elapsed time, and recalculates `wall_target_epoch_ms` so the displayed target clock stays accurate.
     - **System sleep/resume detected** (large forward jump in wall clock): updates `last_wall_ms`, emits `sleep_resume_detected` notice; if timer would have expired during sleep, transitions to **`PreWarning` with a 30-second grace window** instead of ambushing the user with an immediate shutdown on wake.
2. **Exact-Time Mode (Wall-Clock-Anchored):**
   - Anchored to `wall_target_epoch_ms`.
   - If the system clock jumps forward past `wall_target_epoch_ms` (or wakes from sleep past target), transitions safely to **`PreWarning` (30s grace)** with a clear reason (`missed_during_sleep_or_clock_jump`) rather than silently killing the machine.
3. **Unexpected Termination Recovery:**
   - Every state transition atomically writes `%LOCALAPPDATA%\CountdownTimer\session.json` (temp file + rename).
   - On startup, if `session.json` shows an uncancelled `Scheduled`/`PreWarning` session from a dead process, the engine resets to `Idle`, clears the file, and surfaces a non-blocking recovery banner (`recovered_from_unexpected_exit`) so the user knows the previous schedule did not survive crash/force-kill.

### 3.3 Verified OS Power Execution (Windows Native)
- **Zero false positives:** Every execution path awaits the OS result synchronously on a worker thread and returns `Result<ExecutionReceipt, ExecutionError>` containing the exact command/API, exit code / Win32 error code, and stdout/stderr.
- **Shutdown (Default: Non-Forced):**
  - Runs `shutdown.exe /s /t 0` (explicitly **omits `/f`** by default; `/f` only if user explicitly opts in via Settings).
  - Spawned with `CREATE_NO_WINDOW` (`0x08000000`) to prevent console flashes.
  - Verified: `output.status.success()` (exit code `0`). Any non-zero code (e.g. privilege denied, shutdown already in progress `1190`) returns `Failed` with exact stderr/code.
- **Restart (Default: Non-Forced):**
  - Runs `shutdown.exe /r /t 0` (omits `/f` by default), `CREATE_NO_WINDOW`, verified exit code `0`.
- **Sleep:**
  - Direct Win32 FFI call to `PowrProf.dll::SetSuspendState(0 /* Hibernate=FALSE */, 0 /* Force=FALSE */, 0 /* WakeEvents=FALSE */)`.
  - Verified: returns `BOOLEAN != 0`; if `0`, captures `GetLastError()` and transitions to `Failed`.
- **Cancel OS Shutdown:**
  - Runs `shutdown.exe /a` when needed, ignores harmless `1116` ("no shutdown in progress") cleanly while reporting real errors.
- **Dry-Run / Test Mode:**
  - Trait `PowerExecutor` (`WindowsPowerExecutor` in production, `MockPowerExecutor` in unit/integration tests) enables 100% deterministic testing of success, failure, and timeout paths without shutting down the test machine.

### 3.4 System Tray & Floating Mini Timer
- **System Tray:** Native Tauri v2 `TrayIconBuilder` with dynamic tooltip (`Countdown Timer — 14:32 (Shutdown)`), quick menu (`Show Main Window`, `Toggle Mini Timer`, `Quick +5m / +15m`, `Cancel Schedule`, `Quit`). Closing the main window minimizes to tray while a timer is active (configurable).
- **Floating Mini Timer:** Separate lightweight Tauri window (`mini`, 240×84, `alwaysOnTop: true`, `decorations: false`, `resizable: false`, draggable) displaying live remaining time, action icon, `+5m`, and `Cancel`—synchronized from the same Rust `TimerEngine`.

### 3.5 Security, Offline-First & Release Pipeline
- **100% Offline-First:** Zero remote fonts, zero remote images/GIFs, zero telemetry, zero cloud/DB/AI.
- **Auto-Update:** `tauri-plugin-updater` configured in `tauri.conf.json` with GitHub Releases `latest.json` endpoint and Ed25519 public key placeholder (documented in `docs/D-001/release-guide.md`); `.github/workflows/release.yml` builds and signs on tag push (`v*`), gated behind Owner Acceptance.
