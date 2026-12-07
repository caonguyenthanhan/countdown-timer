# Business Logic Specification — Power Timer (`v2.0.3` Case Study)

- **Baseline Commit:** `2d4a60eb11758f60bc7a93c107e22e381d258e87` (`main`, remote GitHub Release `v2.0.3`; note: no local git tag `v2.0.3`, `MAINTENANCE_MODE`)
- **Document Role:** Phase 1 Business Logic Specification & Factual Audit (**zero code changes**; **never legitimizes implementation quirks as Intended Behavior**)
- **Epistemic Status Tags (Strictly Enforced):**
  - `VERIFIED`: Proven by automated test (`cargo test` / `vitest`) or recorded independent AI-r session (`e06d2043` on `v2.0.2`, `b91eb061` on `v2.0.3`) directly covering the exact path.
  - `PARTIAL`: Only a subset of branches/conditions is verified; uncovered branches are named explicitly.
  - `UNVERIFIED`: No recorded automated or independent AI-r proof in repo (note: `docs/D-003/independent-review-v2.0.1.md` is a **Master Self-Review**, and `docs/D-003/e2e-owner-checklist-v2.0.1.md` has unchecked `[ ]` boxes in repo).
  - `BREACHED / DRIFT`: Actual `v2.0.3` implementation violates or contradicts Intended Behavior.

---

## 1. State Machines

### 1.1 `SM-TIMER` — Authoritative Timer Lifecycle (`src-tauri/src/timer.rs`)

> Solid arrows = intended transitions; labels marked `[ACTUAL-DRIFT]` = unintended transitions reachable in `v2.0.3`.

```mermaid
stateDiagram-v2
    [*] --> Idle : Startup (clean or stale/corrupt session.json cleared)
    Idle --> Scheduled : schedule_* (remaining > warning_s)
    Idle --> PreWarning : schedule_* (remaining <= warning_s)
    Idle --> Idle : [ACTUAL-DRIFT] cancel() sets Cancelled notice
    Scheduled --> Scheduled : tick / add_time / ClockJump / Hibernate resume (now < target & rem > warn_s)
    Scheduled --> PreWarning : tick (rem <= warn_s) / Hibernate-or-ExactTime jump past target (30s grace) / Duration resume (rem <= warn_s)
    Scheduled --> Executing : [ACTUAL-DRIFT] remaining==0 without drift>5s (S0ix wake or stall skips PreWarning)
    PreWarning --> PreWarning : tick / small add_time / ClockJump / resume
    PreWarning --> Scheduled : add_time (new_rem > warn_s)
    PreWarning --> Executing : tick (remaining == 0)
    Scheduled --> Idle : cancel
    PreWarning --> Idle : cancel
    Executing --> Idle : [ACTUAL-DRIFT] cancel() while worker still running
    Executing --> Executed : complete_execution(Ok(receipt))
    Executing --> Failed : complete_execution(Err(error))
    Executed --> Idle : dismiss_notice / cancel
    Failed --> Idle : dismiss_notice / cancel
    Executed --> Scheduled : schedule_* (rem > warn_s)
    Executed --> PreWarning : schedule_* (rem <= warn_s)
    Failed --> Scheduled : schedule_* (rem > warn_s)
    Failed --> PreWarning : schedule_* (rem <= warn_s)
    Scheduled --> Executed : [ACTUAL-DRIFT] stale worker calls unguarded complete_execution()
    Scheduled --> Failed : [ACTUAL-DRIFT] stale worker calls unguarded complete_execution()
```

#### `SM-TIMER` Intended vs Actual vs Verified

| Rule ID | Transition / Edge Case | Intended Behavior | Actual Behavior (`v2.0.3` `file:line`) | Verification Status |
|---|---|---|---|---|
| `BL-SM-01` | Startup with stale or corrupt `session.json` | Reset to `Idle`, clear file, warn user of unclean exit; never auto-execute. | `timer.rs:90-102`, `persistence.rs:119-129`: valid stale JSON → `Idle` + `RecoveredFromUnexpectedExit`. **DRIFT:** corrupt/unparseable JSON is silently deleted with **no** notice (`parsed` is `None`). | **PARTIAL** (valid stale JSON `t10_t11`, `t19`; corrupt JSON **UNVERIFIED**). |
| `BL-SM-02` | Schedule while `Scheduled` / `PreWarning` / `Executing` | Reject any conflicting schedule; preserve active state. | `timer.rs:207-215`, `301-309`: rejects when `status == Executing` or `is_active()`. | **PARTIAL** (`t15` tests `Scheduled` only; `PreWarning` & `Executing` **UNVERIFIED**). |
| `BL-SM-03` | `Scheduled` → `PreWarning` + UI focus | Enter `PreWarning` at `rem <= warning_s`; focus Main showing Pre-Warning banner, countdown, and Cancel CTA. | `timer.rs:234-236, 325-327, 438-443, 475-489, 512-516`, `lib.rs:446-448`: calls `show_main(&app)`. **CRITICAL DRIFT:** `MainView.tsx:338, 784-793` never resets `showSettings = false` or closes modals on `PreWarning`; if Settings was open, Main focuses showing Settings with **zero visible countdown/warning/Cancel**. | **BREACHED / DRIFT** (transition tested in `t04`, `t19`; live UI focus on `PreWarning` **UNVERIFIED**). |
| `BL-SM-04` | `PreWarning` → `Executing` → `Executed` / `Failed` | Run OS command off UI thread; show `Executing` status; set `Executed` only on verified OS success; focus Main on `Failed`. | `timer.rs:503-510, 521-554`, `lib.rs:449-466`, `power.rs:81-172`: worker executes OS command. **CRITICAL DRIFTS:** (1) `SetSuspendState(0, force, 0)` (`power.rs:138`) blocks worker in `Executing` until PC wakes (hours later) and forwards `force` (ADR specified `0`); (2) `MainView.tsx:71, 769-779` leaves `statusExecuting`/`statusExecuted` i18n keys (`i18n.ts:9-10, 82-83`) **DEAD** — displays `"Ready"` + enabled setup panel during `Executing` and `Executed`; Mini (`MiniTimerView.tsx:15, 57`) displays `--:--:--`. | **BREACHED / DRIFT** (`t04_t05_t06` calls `complete_execution` directly; `WindowsPowerExecutor` and `lib.rs:449-466` have **0** automated tests; `PowerExecutor` is **not** mocked in CI). |
| `BL-SM-05` | `cancel()` & stale worker during `Executing` | Either block cancel or safely abort without letting stale worker clobber subsequent states. | **CRITICAL DRIFT:** `timer.rs:386-400` forces `Executing -> Idle` while worker stays in flight; `complete_execution()` (`timer.rs:521-554`) has **zero status guard** — if user starts a new schedule, the stale worker clobbers the new active schedule into `Executed`/`Failed` and leaves stale `session.json`! | **BREACHED / UNVERIFIED**. |
| `BL-SM-06` | `Executed` / `Failed` dismissal & next schedule | Clear outcome cleanly on dismiss, cancel, or new schedule; display verified result while present. | `timer.rs:173-179, 230-232, 321-323`: `schedule_*` transitions directly to `Scheduled`/`PreWarning` and clears `last_receipt`/`last_error`. **DRIFT:** `dismiss_notice` and `cancel` do **not** clear `last_receipt`/`last_error`; `MainView.tsx:769-779` never renders `statusExecuted` (`"OS Verified"`), falling back to `"Ready"`. | **BREACHED / PARTIAL** (`t04_t05_t06` covers Rust state only). |
| `BL-SM-07` | `update_preferences` while `Scheduled` / `PreWarning` / `Executing` | Clamp/validate prefs; keep active schedule's `force` immutable; reflect active `force` accurately in UI. | `timer.rs:157-171`: clamps `warning_seconds` (`10..600`); lowering `warning_s` never demotes `PreWarning -> Scheduled`; `if !self.is_active()` (`L167`) allows mutating `self.force` during `Executing`! **HIGH DRIFT:** `MainView.tsx:221` displays `snapshot.preferences.force_shutdown` instead of `snapshot.force`, desyncing the header badge from the running schedule. | **BREACHED / UNVERIFIED** (0 unit tests). |

---

### 1.2 `SM-WINDOW` — Single-View Window & Process Lifecycle (`src-tauri/src/lib.rs`)

```mermaid
stateDiagram-v2
    [*] --> FullOnly : Launch (main visible, mini absent)
    FullOnly --> MiniOnly : Toggle Mini (creates mini visible BEFORE main.hide -> transient overlap)
    MiniOnly --> FullOnly : Expand / Single-Instance / Tray Show / Tray Left-Click / Tray Toggle Mini / PreWarning / Failed
    FullOnly --> TrayOnly : Close Main (active && minimize_to_tray=true)
    MiniOnly --> TrayOnly : Close Mini via X/Esc/Alt+F4 (active && minimize_to_tray=true)
    MiniOnly --> FullOnly : Close Mini via X/Esc/Alt+F4 (active && minimize_to_tray=false)
    TrayOnly --> FullOnly : Tray Show / Tray Left-Click / Single-Instance / PreWarning / Failed
    TrayOnly --> MiniOnly : Tray Toggle Mini (off-thread)
    TrayOnly --> TrayOnly : [ACTUAL-DRIFT] Tray Cancel -> (TrayOnly, Idle) OR Sleep Ok -> (TrayOnly, Executed)
    FullOnly --> Exited : Close Main (idle/Executed/Failed/Executing OR tray=false) / Tray Quit / Uninstall / Apply Update
    MiniOnly --> Exited : Close Mini (idle/Executed/Failed/Executing) / Tray Quit
    TrayOnly --> Exited : Tray Quit
    Exited --> [*] : 0 surviving processes (Rust + WebView2 tree)
```

#### `SM-WINDOW` Intended vs Actual vs Verified

| Rule ID | Transition / Edge Case | Intended Behavior | Actual Behavior (`v2.0.3` `file:line`) | Verification Status |
|---|---|---|---|---|
| `BL-WM-01` | `FullOnly` → `MiniOnly` | Create Mini off main thread (no WebView2 deadlock), hide Main (`mini XOR full`). | `lib.rs:97-134, 401-405`: `spawn_blocking` + `mini_op_lock`, builds `300×84` with theme `background_color`. **DRIFT:** builds Mini `.visible(true)` (`L124`) *before* `main.hide()` (`L130`), creating a brief transient `mini AND full` overlap. | **VERIFIED** (steady state: AI-r `b91eb061` Scenario A + `v203-mini-only.png`). |
| `BL-WM-02` | `MiniOnly` → `FullOnly` | Destroy Mini and focus Main cleanly without lock inversion or window loss. | `lib.rs:87-92, 169-177, 415-419`: `show_main_window` uses `mini_op_lock`. **HIGH DRIFT:** 5 other callers (`PreWarning` `L447`, `Failed` `L463`, Tray `"show"` `L492`, Tray click `L538`, Single-Instance `L562`) + `CloseRequested("mini")` (`L592-614`) do **not** hold `mini_op_lock` → race with `toggle_mini_off_thread` can hide Main after `show_main`, creating a **Hidden-Idle Zombie**. | **PARTIAL** (non-raced Expand & Single-Instance: AI-r `b91eb061` Scenarios B, C; Tray Show/Left-Click & concurrent race **UNVERIFIED**). |
| `BL-WM-03` | `MiniOnly` Close (`×` / `Esc` / `Alt+F4`) | Idle → `Exited (0 proc)`; Active+Tray ON → `TrayOnly`; Active+Tray OFF → `FullOnly`. | `lib.rs:68-76, 136-167, 592-614`: governed by `decide_mini_close_action(is_active, minimize_to_tray)`. | **PARTIAL** (`t23`; AI-r `b91eb061` verified Idle via `X`/`Esc`/`Alt+F4` [Scenario E] and Active via `X`/`Alt+F4` for Tray ON & OFF [Scenario D]; Active `Esc` & `Executed`/`Failed` **UNVERIFIED**). |
| `BL-WM-04` | `TrayOnly` → `MiniOnly` via Tray `"mini"` | Open Mini off-thread while Main stays hidden. | `lib.rs:493-498`: `spawn_blocking` → `toggle_mini_off_thread`. | **UNVERIFIED** (code audited by AI-r `e06d2043`; live Tray right-click menu never automated). |
| `BL-WM-05` | Close Main/Mini or Tray Quit while `Executing` | Wait for or safely guard in-flight OS call before exiting. | **CRITICAL DRIFT:** `is_active()` (`timer.rs:137-139`) is `false` during `Executing`; `prepare_clean_shutdown` (`lib.rs:179-203`) skips `cancel()`/`shutdown /a` and exits mid-OS-call (`lib.rs:586-590, 602-606`). | **BREACHED / UNVERIFIED**. |
| `BL-WM-06` | Tray Cancel or Sleep `Ok` while in `TrayOnly` | Never strand app invisible in `(TrayOnly, Idle)` consuming WebView2 RAM indefinitely. | **HIGH DRIFT:** Tray `"cancel"` (`lib.rs:517-525`) leaves app hidden in `(TrayOnly, Idle)` (~177 MB WebView2 RAM); `Sleep` returning `Ok` in `TrayOnly` leaves app hidden in `(TrayOnly, Executed)` (`lib.rs:462` only calls `show_main` on `Failed`). | **BREACHED / UNVERIFIED**. |

---

## 2. Decision Tables

### 2.1 `DT-WIN` — Window Close, Toggle & Tray Actions (`src-tauri/src/lib.rs`)

| Rule ID | View | Timer Status | `minimize_to_tray` | Trigger | Intended Action | Actual Action (`file:line`) | Verification Status |
|---|---|---|---|---|---|---|---|
| `BL-DT-01` | `FullOnly` | `Idle` / `Executed` / `Failed` | `true` / `false` | Main `×` / `Alt+F4` | Clean exit (`0` proc) | `lib.rs:586-590`: `prepare_clean_shutdown(true)` + `exit(0)` | **PARTIAL** (AI-r `e06d2043` verified `Idle`+`tray=true` on `v2.0.2`: `189ms`, `0` proc; `Executed`/`Failed`/`tray=false`/on `v2.0.3` **UNVERIFIED**). |
| `BL-DT-02` | `FullOnly` | `Scheduled` / `PreWarning` | `true` | Main `×` / `Alt+F4` | Hide to `TrayOnly`, keep timer | `lib.rs:583-585`: `prevent_close()` + `main.hide()` | **PARTIAL** (AI-r `e06d2043` on `v2.0.2`). |
| `BL-DT-03` | `FullOnly` | `Scheduled` / `PreWarning` | `false` | Main `×` / `Alt+F4` | Cancel timer + Clean exit (`0` proc) | `lib.rs:586-590`: cancels timer + `shutdown /a` + `exit(0)` | **UNVERIFIED** (live path). |
| `BL-DT-04` | `FullOnly` | Any | Any | Main Mini btn | Open Mini, hide Main (`MiniOnly`) | `lib.rs:97-134`: builds Mini, hides Main (transient overlap) | **VERIFIED** (AI-r `b91eb061` Scenario A). |
| `BL-DT-05` | `MiniOnly` | `Idle` / `Executed` / `Failed` / `Executing` | `true` / `false` | Mini `×` / `Esc` / `Alt+F4` | Idle/Done → Clean exit (`0` proc); `Executing` → guard OS call | `lib.rs:150-153, 602-606`: `ExitApp` → `0` proc (also exits mid-`Executing`!) | **PARTIAL** (AI-r `b91eb061` Scenario E verified `Idle`+`tray=true` via `X`/`Esc`/`Alt+F4`: `185–479ms`, `0` proc; other statuses **UNVERIFIED**). |
| `BL-DT-06` | `MiniOnly` | `Scheduled` / `PreWarning` | `true` | Mini `×` / `Esc` / `Alt+F4` | Close Mini → `TrayOnly` | `lib.rs:154-158, 607-609`: `HideToTray` | **PARTIAL** (AI-r `b91eb061` Scenario D verified `X` & `Alt+F4`; `Esc` **UNVERIFIED**). |
| `BL-DT-07` | `MiniOnly` | `Scheduled` / `PreWarning` | `false` | Mini `×` / `Esc` / `Alt+F4` | Close Mini → `FullOnly` | `lib.rs:159-164, 610-612`: `RestoreMain` | **PARTIAL** (AI-r `b91eb061` Scenario D verified `X` & `Alt+F4`; `Esc` **UNVERIFIED**). |
| `BL-DT-08` | `MiniOnly` | Any | Any | Mini `↗` / Single-Instance / Tray Show / Tray Left-Click | Close Mini → `FullOnly` | `lib.rs:87-92, 169-177, 492, 538, 562` | **PARTIAL** (AI-r `b91eb061` Scenarios B, C verified `↗` & Single-Instance; live Tray Show/Left-Click **UNVERIFIED**). |
| `BL-DT-09` | Any | Any | Any | Tray `Quit (Clean Exit)` / `Quick +5m/+15m` / `Cancel` | Quit exits `0` proc; `+5m`/`Cancel` disabled when Idle; localized EN/VI | **DRIFT:** `lib.rs:472-529`: items hardcoded EN, always enabled; `+5m`/`+15m` silently swallow `Err` when Idle (`L502, 511`); `Cancel` when Idle runs `shutdown /a` + injects phantom `Cancelled` notice (`L517-525`); `Quit` (`L526-528`). | **UNVERIFIED** (live Tray menu). |

### 2.2 `DT-TMR` — Timer Scheduling, `add_time`, Preferences & Persistence (`timer.rs`, `persistence.rs`)

| Rule ID | Operation / Condition | Intended Behavior | Actual Behavior (`v2.0.3` `file:line`) | Verification Status |
|---|---|---|---|---|
| `BL-DT-09A` | `schedule_duration(1..86400s)` / `schedule_exact_time(0..23, 0..59)` | Validate bounds; reject `0` or `>24h`; compute exact local target. | `timer.rs:196-339`: bounds validated; `MainView.tsx:148-151` preview uses JS calendar day while Rust `timer.rs:273` uses `Duration::days(1)`. | **PARTIAL** (`t01, t03`; `schedule_exact_time(h,m)` & `schedule_duration` invalid bounds **UNVERIFIED**). |
| `BL-DT-09B` | `add_time(extra_seconds)` while Active | Add exact seconds cleanly; cap/report if exceeding 24h; demote `PreWarning -> Scheduled` if `> warning_s`. | `timer.rs:346-384`: **DRIFT:** uses cached `self.remaining_ms` from last 250ms tick (up to 250ms drift in `ExactTime`), non-saturating `extra_seconds * 1000` (`L358`), silently clamps at 24h cap (`L359`) returning `Ok`. | **PARTIAL** (`t02` tests +300s exit PreWarning; 24h clamp, `0`, Idle error **UNVERIFIED**). |
| `BL-DT-09C` | `portable.flag` resolution & `write_atomic` & `load_preferences` | `portable.flag` beside EXE → `<exe_dir>/data`, else `%LOCALAPPDATA%\CountdownTimer`; atomic write; sanitized prefs load. | `persistence.rs:45-60, 95-105, 131-137`: **DRIFTS:** (1) `write_atomic` calls `fs::remove_file(path)` *before* `fs::rename(&tmp, path)` (`L101-104`, non-atomic crash window); (2) `load_preferences` loads disk JSON without clamping `warning_seconds` (`0` disables `PreWarning`) or validating theme/lang. | **UNVERIFIED** (0 unit tests for `resolve_app_dir`, `write_atomic`, `load_preferences`). |
| `BL-DT-09D` | `uninstall_and_clean_exit` | Remove Startup Run key, wipe ALL app data (incl. extracted icons/shortcuts or warn), cancel active timer with warning, exit cleanly (`0` proc). | `lib.rs:256-267`, `persistence.rs:145-154`: **HIGH DRIFT:** only deletes `session.json` & `preferences.json`; leaves `data_dir/icons/*.ico` (causing `fs::remove_dir` to fail silently) & Desktop `.lnk` shortcuts orphaned; cancels active schedule without warning in dialog (`MainView.tsx:1078`). | **PARTIAL** (`t12` tests `wipe_all_data` without `icons/`; Startup removal & live uninstall **UNVERIFIED**). |

### 2.3 `DT-RES` — Time Anomalies, Sleep/Hibernate & Crash Resilience (`src-tauri/src/timer.rs`)

| Rule ID | Mode | Anomaly Condition | Intended Behavior | Actual Behavior (`timer.rs`) | Verification Status |
|---|---|---|---|---|---|
| `BL-DT-10` | `Duration` | Clock jump (`\|wall_delta - mono_delta\| > 5s`, forward OR backward, no sleep) | Preserve monotonic remaining; recalculate `target_epoch_ms`; emit `ClockAdjusted`. | **CRITICAL DRIFT:** `L427-462`: only jumps `<= +30s` take `ClockAdjusted` (`L451-462`); ANY forward clock jump `> +30s` hits `L427` (`SleepResumeDetected`), subtracting jump duration (`L446-448`) or slashing to 30s `PreWarning` (`L436-443`)! | **BREACHED / PARTIAL** (`t08` only tests `-20s` backward; forward `>30s` fails spec). |
| `BL-DT-11` | `Duration` | Sleep/Hibernate (`wall_delta > mono_delta + 30s`) & `now < target` | Resync remaining to `target - now`; emit `SleepResumeDetected`. | `L427-449`: resets `mono_deadline = now_mono + (target - now_wall_ms)`. | **PARTIAL** (`t19` mocks `mono_delta = 1s`; does NOT hold on S0ix where `mono_delta ≈ wall_delta`). |
| `BL-DT-12` | `Duration` / `ExactTime` | Sleep/Hibernate or forward jump & `now >= target` | Never ambush-execute; grant **30s grace** in `PreWarning`. | `L436-443, 473-489`: works ONLY when `\|wall_delta - mono_delta\| > 5s`. **CRITICAL DRIFT:** On Windows Modern Standby (S0ix) or OS stall where QPC advances (`drift_ms <= 5s`), `L503` fires **immediate `Executing`** bypassing `PreWarning`! | **BREACHED / PARTIAL** (`t09` only tests `ExactTime` with mocked `mono_delta = 1s`; `Duration` past-target & S0ix **UNVERIFIED**). |
| `BL-DT-13` | `ExactTime` | Clock jump (`> 5s`) or Sleep/Hibernate & `now < target` | Stay anchored to `target_epoch_ms`; emit accurate notice; demote `PreWarning` if moved backward; enforce 24h bound. | **HIGH DRIFT:** `L491-498`: always emits `ClockAdjusted` (never `SleepResumeDetected` before target); backward jump has no 24h cap (breaks SVG ring offset `MainView.tsx:156`) and never demotes `PreWarning -> Scheduled`. | **BREACHED / UNVERIFIED**. |
| `BL-DT-14` | `ExactTime` | Local time across DST Spring-Forward / Fall-Back | Schedule exact wall-clock HH:MM tomorrow across DST; handle fold/gap gracefully. | **HIGH DRIFT:** `L267-274`: (1) `from_local_datetime(&naive).single()` rejects past-today DST gap even when tomorrow is valid; (2) `+ chrono::Duration::days(1)` adds 86,400s instead of 1 calendar day (±1h error vs `MainView.tsx:150`). | **BREACHED / UNVERIFIED**. |
| `BL-DT-15` | Any | Process kill / OS Restart while active | Clear stale `session.json`, boot in `Idle`, emit `RecoveredFromUnexpectedExit`. | `timer.rs:90-102`, `persistence.rs:119-129` (except corrupt JSON silently ignored). | **PARTIAL** (`t10_t11`, `t19`). |

### 2.4 `DT-SC` — Optional Quick Shortcut Manager (`src-tauri/src/shortcuts.rs`)

| Rule ID | Condition | Intended Behavior | Actual Behavior (`v2.0.3` `file:line`) | Verification Status |
|---|---|---|---|---|
| `BL-DT-16` | First app launch | **0** shortcuts auto-created. | Opt-in via Settings only (`MainView.tsx:446-612, 980-1060`). | **VERIFIED** (AI-r `e06d2043`, `b91eb061`: 0 Desktop `.lnk` diff). |
| `BL-DT-17` | Selected IDs include `hibernate` & `IsPwrHibernateAllowed() == false` | Skip Hibernate shortcut without altering Windows power config. | `shortcuts.rs:59-68, 266-268`: read-only Win32 `PowrProf.dll::IsPwrHibernateAllowed()`; skips cleanly. | **VERIFIED** (`t18`). |
| `BL-DT-18` | Existing Desktop `.lnk` lacks `[PowerTimer-Managed]` | Refuse overwrite AND refuse deletion (single & Remove All); no leftover extracted icons. | `shortcuts.rs:175-199, 269-275, 341-348, 376-378`. **DRIFT:** in multi-ID `apply_quick_shortcuts`, icons extracted for earlier IDs leak on disk if a later ID aborts on foreign `.lnk`. | **PARTIAL** (`t18` tests single foreign `.lnk`; multi-ID partial icon leak **UNVERIFIED**). |
| `BL-DT-19` | Power shortcut target & args | Execute `shutdown.exe` directly (`/s /t 0`, `/r /t 0`, `/h`), never `/f` or `/hybrid`, never launch Power Timer. | `shortcuts.rs:74-127`: exact target & args enforced. | **VERIFIED** (`t14`). |
| `BL-DT-20` | Taskbar pinning helper & UI threading | Default **OFF**; manual Explorer open only; zero Registry hacks; non-blocking UI. | `MainView.tsx:91` (`false`), `shortcuts.rs:395-406` (`explorer.exe`). **DRIFT:** `lib.rs:270-311` commands are sync `#[tauri::command]` spawning `powershell.exe` on UI IPC thread. | **PARTIAL** (static audit; live Create/Preview/Explorer UI flow **UNVERIFIED** by AI-r). |

### 2.5 `DT-UPD` — Signed Portable Auto-Update Gates (`src-tauri/src/system.rs`)

| Gate # | Rule ID | Check | On Fail | Actual (`system.rs`) | Verification Status |
|---|---|---|---|---|---|
| 1 | `BL-DT-21` | Official repo URL prefix + identical release tag across `.exe`, `.txt`, `.sig` | Reject before download | `L172-200`. **DRIFT:** compares parsed `(u64,u64,u64)` rather than raw tag strings (`parse_semver` `L75-82` strips `-prerelease` & ignores 4th dot segment), allowing `v2.0.4-rc1` + `v2.0.4` mix. | **PARTIAL** (`t16` tests wrong host & different numeric tags; prerelease mix **UNVERIFIED**). |
| 2 | `BL-DT-22` | Strict Anti-Downgrade (`target > current`) & URL tag == asset filename SemVer | Reject before download | `L111-144`. | **VERIFIED** (`t20`). |
| 3 | `BL-DT-23` | Ed25519 `verify_strict(SHA256SUMS.txt, SHA256SUMS.txt.sig)` with pinned pubkey | Reject before disk write | `L207-233`. | **VERIFIED** (`t16` + `scripts/sign-release.py`). |
| 4 | `BL-DT-24` | PE header (`MZ`, `len >= 64`) + exact SHA-256 match | Reject before disk write | `L235-254`. | **VERIFIED** (`t16` + `sign-release.py` tamper dry-run). |
| 5 | `BL-DT-25` | Backup `.bak` → atomic move → non-zero size → 1.5s launch probe → rollback on crash | Restore `.bak` (`exit 2`) | `L265-307` (+ `:fail_abort` `exit 1` on 15s PID timeout/backup error). **CRITICAL DRIFT:** new EXE calls `cleanup_post_update_artifacts()` at **`lib.rs:552`** (~100–200ms after spawn), deleting `.bak` **before** the 1500ms launch probe completes — breaking rollback if new EXE crashes at 200..1500ms! | **BREACHED / PARTIAL** (`t17`, `t21` use dummy scripts that never invoke `lib.rs:552`). |
| — | `BL-DT-26` | Update UX & active-timer guard | Warn/block update while active; surface error if `.sig` missing; non-blocking HTTP. | **DRIFTS:** (1) `lib.rs:233, 238` sync commands freeze UI thread up to 15s/120s; (2) `apply_verified_update` (`lib.rs:251`) silently cancels active timer (or ignores `Executing`); (3) `MainView.tsx:624-670` is a silent UI no-op if `update_available` lacks `.sig`/checksums; (4) `system.rs:374, 433` hardcodes UA `CountdownTimer-Updater/2.0.1`. | **BREACHED / UNVERIFIED**. |

---

## 3. Sequence & Activity Diagrams

### 3.1 `SEQ-PWR` — Verified OS Power Execution (Depicting Actual `v2.0.3` Flow & Drifts)

```mermaid
sequenceDiagram
    participant T as Ticker Thread (250ms)
    participant E as TimerEngine (Mutex)
    participant W as Worker Thread
    participant OS as Windows OS (shutdown.exe / PowrProf.dll)
    participant UI as Main / Mini UI

    T->>E: tick() -> remaining_ms == 0
    E->>E: status = Executing; clear session.json
    E-->>T: TickEffect::TriggerExecution(action, force)
    T->>UI: broadcast_state(Executing) [DRIFT: UI renders "Ready" / "--:--:--"]
    T->>W: spawn(execute(action, force))
    alt Shutdown / Restart
        W->>OS: shutdown.exe /s|/r /t 0 [/f if force] (CREATE_NO_WINDOW)
        OS-->>W: ExitStatus + stdout/stderr
    else Sleep
        W->>OS: PowrProf.dll::SetSuspendState(0, force, 0)
        Note over W,OS: Blocks synchronously until PC wakes from Sleep!
        OS-->>W: BOOLEAN (!=0 ok) / GetLastError()
    end
    W->>E: complete_execution(Ok | Err) [DRIFT: unguarded; clobbers any new schedule]
    E-->>W: TimerSnapshot(Executed | Failed)
    W->>UI: broadcast_state(snapshot)
    opt status == Failed
        W->>UI: show_main() (closes Mini, focuses Main — no mini_op_lock)
    end
```

### 3.2 `SEQ-UPD` — Signed Portable Auto-Update & Transactional Rollback (Depicting Actual `v2.0.3` Flow)

```mermaid
flowchart TD
    A["User clicks Install Update (sync IPC — blocks UI thread)"] --> B{"Gates 1-2: Official URL + Same SemVer Tag + Target > Current?"}
    B -- No --> R["Reject (Zero Disk Write)"]
    B -- Yes --> C["Fetch SHA256SUMS.txt, .sig, .exe (120s timeout)"]
    C --> D{"Gate 3: Ed25519 verify_strict (Pinned Pubkey)?"}
    D -- No --> R
    D -- Yes --> E{"Gate 4: PE 'MZ' (>=64B) + Exact SHA-256 Match?"}
    E -- No --> R
    E -- Yes --> F["Write CountdownTimer.update.exe -> Spawn swap .cmd -> clean_exit()"]
    F --> G{"Wait <=15s for PID exit + Staged exists + Copy target to .bak?"}
    G -- No --> FA[":fail_abort (exit 1): Delete staged, exit WITHOUT relaunch"]
    G -- Yes --> H["Move staged -> target + Size > 0?"]
    H -- No --> RB[":rollback (exit 2): Restore .bak -> Delete staged -> Relaunch Old EXE"]
    H -- Yes --> P["Launch New EXE + 1.5s Health Probe"]
    P -- "DRIFT: New EXE calls lib.rs:552 cleanup (~150ms) deleting .bak!" --> Q{"Exit code != 0 or Spawn threw within 1.5s?"}
    Q -- No --> OK["Success (exit 0)"]
    Q -- Yes --> RB
```

---

## 4. Invariants, Forbidden States & Undefined `(State × Event)` Matrix

### 4.1 System Invariants (`BL-INV-*`)

| Rule ID | Invariant Statement | Intended | Actual (`v2.0.3`) | Verification Status |
|---|---|---|---|---|
| `BL-INV-01` | **Single Authoritative State:** Only Rust `Arc<Mutex<TimerEngine>>` mutates timer state; UI windows are pure projections. | Required | Enforced in Tauri runtime (`lib.rs`, `host.ts`; `App.tsx:21` falls back to fake `Idle` snapshot if `getState()` IPC fails). | **PARTIAL** (live sync `e06d2043`, `b91eb061`; IPC failure path **UNVERIFIED**). |
| `BL-INV-02` | **Single View (`mini XOR full`):** `main` and `mini` are never both visible simultaneously. | Required | Enforced at steady state (`lib.rs:87-177`); **DRIFT:** transient overlap during build (`L124..L130`) & 5 unguarded `show_main` callers + `CloseRequested("mini")`. | **PARTIAL** (non-raced transitions: AI-r `b91eb061` Scenarios A–D; concurrent race **UNVERIFIED**). |
| `BL-INV-03` | **Zero Idle Process Tree:** Closing app at `Idle` leaves `0` `countdown-timer` and `0` child `msedgewebview2.exe` processes. | Required | `prepare_clean_shutdown` + `app.exit(0)`. **DRIFT:** Tray Cancel from `TrayOnly` creates `(TrayOnly, Idle)` keeping WebView2 alive indefinitely. | **PARTIAL** (Mini Idle `X`/`Esc`/`Alt+F4`: `b91eb061` Scenario E `185–479ms`, `0` proc; Main Idle verified on `v2.0.2` by `e06d2043`; `(TrayOnly, Idle)` **BREACHED**). |
| `BL-INV-04` | **Non-Forced Default:** Default Shutdown/Restart never passes `/f` or `/hybrid`. | Required | `Preferences::default().force_shutdown == false`; `shutdown_args(false)` omits `/f`; shortcuts omit `/f` & `/hybrid`. | **VERIFIED** (`t01`, `t07`, `t14`). |
| `BL-INV-05` | **Verified OS Execution Only:** Never transition to `Executed` unless OS returns verified exit 0 / Win32 `TRUE`. | Required | `power.rs:81-172`, `timer.rs:521-554`. **GAP:** `WindowsPowerExecutor` has 0 automated tests; UI never renders `"OS Verified"` (`MainView.tsx:769-779`). | **PARTIAL** (`t04_t05_t06` tests `TimerEngine` only; `power.rs` **UNVERIFIED** in CI). |
| `BL-INV-06` | **Fail-Closed Signed Updates:** No EXE write/swap occurs without valid Ed25519 + anti-downgrade + SHA-256 + PE check. | Required | `system.rs:423-475` (minor prerelease tag-mix laxity `BL-DT-21`; premature `.bak` delete `BL-DT-25`). | **PARTIAL** (`t16`, `t20`, `sign-release.py` dry-run; live in-app self-swap & Gate 5 race **BREACHED/UNVERIFIED**). |
| `BL-INV-07` | **Single Instance:** Maximum 1 running `CountdownTimer` process at any time. | Required | `tauri_plugin_single_instance` (`lib.rs:560-562`). | **VERIFIED** (AI-r `b91eb061` Scenario C: 2nd exits in `26ms`). |
| `BL-INV-08` | **100% Offline-First Runtime:** Zero background network calls; strict CSP (`connect-src 'self'`). | Required | `tauri.conf.json:27`, `system.rs:372`. | **PARTIAL** (static code & CSP audit only; zero runtime network-capture verification). |

### 4.2 Forbidden States (`BL-FORB-*`)

| Rule ID | Forbidden State | Intended Guard | Actual Status in `v2.0.3` |
|---|---|---|---|
| `BL-FORB-01` | Both `Countdown Timer` (Main) and `Countdown Mini` visible simultaneously. | Exclusive view transitions serialized under `mini_op_lock`. | **PARTIAL / DRIFT:** Steady state verified (`b91eb061`), but transient overlap at `lib.rs:124-130` & 5 unguarded `show_main` callers + `CloseRequested("mini")` race exist. |
| `BL-FORB-02` | Blank white unclosable Mini window (WebView2 deadlock `wry#583`). | Off-thread `spawn_blocking` build + theme `background_color` + Close/`Esc`/`Alt+F4`. | **VERIFIED** (AI-r `e06d2043`, `b91eb061`). |
| `BL-FORB-03` | Nested double scrollbar inside Settings panel. | `h-screen overflow-hidden`, single `<main>` scroll container, unbound Settings `<section>`, `color-scheme`. | **VERIFIED** (AI-r `e06d2043` 4 Settings screenshots on `v2.0.2`; layout code unchanged in `v2.0.3`). |
| `BL-FORB-04` | Immediate ambush shutdown on wake from Sleep/Hibernate or OS stall without 30s grace. | Detect wake/stall and enforce `PreWarning` grace. | **BREACHED (CRITICAL):** Fails on Windows Modern Standby (S0ix) & thread stalls where `\|wall_delta - mono_delta\| <= 5s` (`timer.rs:422, 503`). |
| `BL-FORB-05` | Overwriting or deleting user-owned Desktop shortcuts lacking `[PowerTimer-Managed]`. | `is_managed_shortcut()` check before every write/delete (`shortcuts.rs:175-199`). | **VERIFIED** (`t18`; minor multi-ID icon leak on abort `BL-DT-18`). |
| `BL-FORB-06` | Unverified, downgraded, or crashing update leaving user with broken/unverified binary. | 5-gate crypto verifier + `.bak` launch-probe rollback. | **BREACHED (CRITICAL):** Crypto/downgrade gates verified (`t16, t20`), but `lib.rs:552` deletes `.bak` inside the 1.5s rollback probe! |

### 4.3 Undefined `(State × Event)` Catalog (`BL-UND-01..23`)

All 23 pairs below are **unspecified in prior specs** and exhibit accidental/conflicting behavior in `v2.0.3`:

| ID | State (`SM-TIMER`, `SM-WINDOW`) | Event / Trigger | Actual `v2.0.3` Accidental Behavior |
|---|---|---|---|
| `BL-UND-01` | `(Executing, Any)` | `cancel_timer` / Tray `Cancel` | Forces `Idle` while worker stays running; worker later overwrites state via unguarded `complete_execution()`. |
| `BL-UND-02` | `(Scheduled, Any)` after cancel in `Executing` | Stale worker finishes `complete_execution()` | Clobbers newly scheduled active timer into `Executed`/`Failed`, leaving stale `session.json`. |
| `BL-UND-03` | `(Executing, FullOnly \| MiniOnly)` | Main/Mini `×`, `Esc`, `Alt+F4`, Tray `Quit` | `is_active() == false` → skips `cancel()`/`shutdown /a`, calls `app.exit(0)` mid-OS-call. |
| `BL-UND-04` | `(Executing, FullOnly)` | View rendering & Schedule click | Renders `"Ready"` + enabled setup panel; fails only after confirm modal via Rust error. |
| `BL-UND-05` | `(Executing [Sleep], Any)` | PC enters Sleep & wakes hours later | Worker blocks in `SetSuspendState` until wake; records wake timestamp as `verified_at_epoch_ms`. |
| `BL-UND-06` | `(Scheduled, Any)` | S0ix Modern Standby or OS stall past deadline (`drift <= 5s`) | Jumps `Scheduled -> Executing`, bypassing `PreWarning` & 30s grace (`BL-FORB-04` breach). |
| `BL-UND-07` | `(Scheduled [Duration], Any)` | Forward wall-clock jump `> 30s` (no sleep) | Misclassified as `SleepResumeDetected`; shortens countdown or forces 30s `PreWarning`. |
| `BL-UND-08` | `(Scheduled \| PreWarning [ExactTime], Any)` | Backward clock jump (large or across `warning_s`) | Remaining can exceed 24h (`ringOffset < 0`); `PreWarning` never demotes to `Scheduled`. |
| `BL-UND-09` | `(Scheduled [ExactTime], Any)` | Sleep/Hibernate resume *before* target | Emits `ClockAdjusted` instead of `SleepResumeDetected`. |
| `BL-UND-10` | `(PreWarning, FullOnly \| TrayOnly)` with `showSettings=true` | `EnteredPreWarning` → `show_main()` | Focuses Main still displaying Settings; Pre-Warning banner, timer & Cancel button stay hidden. |
| `BL-UND-11` | `(Scheduled \| PreWarning, TrayOnly)` | Tray `Cancel Schedule` | Leaves app hidden in `(TrayOnly, Idle)` holding ~177 MB WebView2 RAM indefinitely. |
| `BL-UND-12` | `(Executing [Sleep], TrayOnly)` | `SetSuspendState` returns `Ok` on wake | Leaves app hidden in `(TrayOnly, Executed)` (`show_main` only called on `Failed`). |
| `BL-UND-13` | `(Idle \| Executed \| Failed, Any)` | Tray `Cancel Schedule` | Spawns `shutdown.exe /a` and injects phantom `Cancelled` notice (retains old `last_receipt`/`last_error`). |
| `BL-UND-14` | `(Idle \| Executing \| Executed \| Failed, Any)` | Tray `Quick +5m` / `Quick +15m` | Returns `Err` internally, silently ignored (`lib.rs:502, 511`). |
| `BL-UND-15` | `(Scheduled \| PreWarning, Any)` | `add_time` near 24h cap / `extra == 0` / in `ExactTime` | Silently clamps to 24h (`Ok`), non-saturating `extra * 1000`, up to +250ms stale-tick drift per click. |
| `BL-UND-16` | `(Scheduled \| PreWarning \| Executing, FullOnly)` | `update_preferences` (`warning_s`, `force`, `tray`) | Lowering `warning_s` doesn't demote `PreWarning`; `force` mutates during `Executing`; header badge (`MainView.tsx:221`) desyncs from active `snapshot.force`. |
| `BL-UND-17` | `(Scheduled \| PreWarning \| Executing, FullOnly)` | `uninstall_and_clean_exit` | Cancels without active-timer warning; leaves `data_dir/icons/*.ico` & Desktop `.lnk` orphaned; `portable.flag` stays. |
| `BL-UND-18` | `(Scheduled \| PreWarning \| Executing, FullOnly)` | `apply_verified_update` | Blocks UI up to 120s, cancels active schedule unprompted, `lib.rs:552` deletes `.bak` inside 1.5s rollback probe. |
| `BL-UND-19` | `(Any, Transitioning FullOnly -> MiniOnly)` | Concurrent `show_main` (5 callers) or `CloseRequested("mini")` | Missing `mini_op_lock` → can produce Hidden-Idle Zombie or hide Main during `PreWarning`. |
| `BL-UND-20` | `(Startup, Any)` | Corrupt `session.json` or edited out-of-range `preferences.json` | Corrupt `session.json` deleted silently without notice; unsanitized `warning_seconds = 0` disables `PreWarning`. |
| `BL-UND-21` | `(Idle, FullOnly)` | `schedule_exact_time` across DST Spring-Forward / Fall-Back | ±1h rollover error (`Duration::days(1)` vs JS `setDate(+1)`); past-today DST gap fails valid tomorrow. |
| `BL-UND-22` | `(Idle, FullOnly)` | `check_for_update` returns `update_available=true` without `.sig`/checksums | Silent UI no-op (`MainView.tsx:624-670`). |
| `BL-UND-23` | `(Executed \| Failed, MiniOnly)` | Rendering & dismissal | Mini shows `--:--:--`; `Executed` keeps Mini open without notice; `Failed` destroys Mini via `show_main`. |

*Additional low/medium implementation drift noted (non-state-machine):* `MiniTimerView.tsx:54` renders raw English `snapshot.action` in VI mode; `MainView.tsx:845` displays `"Custom (hours : minutes) (min)"` for a minutes-only field while `parseCustomDurationSeconds` (`src/lib/time.ts:18-25`) is unused dead code; unhandled async rejections at `MainView.tsx:316, 556, 894, 905, 1091`.

---

## 5. Requirement–Test–Evidence Traceability Matrix

| Req / Rule ID | Source Doc | Implementation (`file:line`) | Automated Test | Recorded QA Evidence in Repo | Status / Known Gap |
|---|---|---|---|---|---|
| `D-001` Single Authoritative Timer & Non-Forced Default (`BL-INV-01`, `BL-INV-04`, `BL-DT-09A..B`) | `docs/D-001/02-adr-architecture.md` | `timer.rs:90-554`, `power.rs:46-66` | `t01`, `t02`, `t03`, `t07` | `cargo test` 20/20 PASS (`air-post-review-v2.0.3.md`) | **PARTIAL** (`schedule_exact_time(h,m)`, `schedule_duration` invalid bounds, `add_time` cap/errors, `update_preferences`, `dismiss_notice` have 0 unit tests) |
| `D-001` Verified OS Power Execution (`BL-INV-05`, `SEQ-PWR`) | `docs/D-001/04-implementation-test-plan.md` | `power.rs:81-200`, `lib.rs:449-466` | `t04_t05_t06` (`TimerEngine` only; **not** `PowerExecutor`) | Unchecked `e2e-owner-checklist-v2.0.1.md` (no `Sleep` item); `independent-review-v2.0.1.md` (**Master Self-Review**) | **UNVERIFIED / DRIFT** (`WindowsPowerExecutor` has 0 CI tests; `statusExecuting`/`statusExecuted` dead UI keys; `SetSuspendState` blocks until wake) |
| `D-001/D-003` Sleep/Hibernate/ClockJump/Crash Resilience (`BL-DT-10..15`, `BL-FORB-04`) | `docs/D-003/independent-review-v2.0.1.md` *(Master Self-Review)* | `timer.rs:407-519`, `persistence.rs:95-129` | `t08`, `t09`, `t10_t11`, `t19` | `cargo test` PASS (`air-post-review-v2.0.3.md`) | **BREACHED / GAP** (S0ix ambush, forward clock jump `>30s`, DST rollover/gap, corrupt `session.json`, cancel during `Executing`) |
| `D-003` Conflict Prevention & Single Instance (`BL-SM-02`, `BL-INV-07`) | `docs/D-003/independent-review-v2.0.1.md` *(Master Self-Review)* | `timer.rs:207-215, 301-309`, `lib.rs:560-562` | `t15` (`Scheduled` only) | AI-r `b91eb061` Scenario C (`26ms`) (`air-post-review-v2.0.3.md`) | **PARTIAL** (conflict while `PreWarning` & `Executing` untested) |
| `Portable-First` `portable.flag`, Startup OFF, Clean Wipe (`BL-DT-09C..D`) | Owner Spec (2026-12-07) | `persistence.rs:45-60, 95-156`, `system.rs:325-370`, `lib.rs:256-267` | `t12` (`wipe_all_data` only) | No independent AI-r live record in repo | **GAP / DRIFT** (`resolve_app_dir`, `set_startup_enabled`, `load_preferences` have 0 unit tests; `write_atomic` non-atomic; uninstall leaves `icons/` & Desktop `.lnk`) |
| `Quick Shortcut Manager` Opt-in, Preview, Ownership, Hibernate, No Reg Hack (`BL-DT-16..20`, `BL-FORB-05`) | Owner Spec (2026-12-07) | `shortcuts.rs:59-406`, `MainView.tsx:91, 446-612, 980-1060` | `t14`, `t18` | AI-r `e06d2043`, `b91eb061` (0 auto-created `.lnk` on launch) | **PARTIAL** (automated `.lnk` tests pass; live UI Create/Preview/Explorer flow not recorded by AI-r; sync PowerShell blocks UI; multi-ID icon leak) |
| `D-003` Signed Auto-Update (Ed25519, Anti-Downgrade, Launch-Probe Rollback) (`BL-DT-21..26`, `BL-FORB-06`) | `docs/D-003/signing-baseline.md` | `system.rs:75-323, 372-507`, `lib.rs:232-253, 552`, `scripts/sign-release.py` | `t13`, `t16`, `t17`, `t20`, `t21` | Local `v2.0.1` dry-run in `independent-review-v2.0.1.md` *(Master Self-Review)*; no live GitHub self-swap QA record in `docs/D-003/` | **BREACHED / GAP** (`lib.rs:552` deletes `.bak` inside 1.5s rollback probe; sync HTTP blocks UI; silent no-op if `.sig` missing; prerelease tag-mix laxity) |
| `Hotfix v2.0.2` Mini Deadlock & Single Scrollbar (`BL-FORB-02`, `BL-FORB-03`) | `docs/D-003/air-pre-audit-v2.0.2.md` | `lib.rs:97-167`, `MainView.tsx:201-208, 286, 339-342, 922-931`, `MiniTimerView.tsx`, `App.tsx`, `host.ts`, `i18n.ts`, `index.css`, `index.html`, `capabilities/default.json` | `t22`, Vitest `4/4` | AI-r `e06d2043` PASS (`air-post-review-v2.0.2.md`, 10 real screenshots) | **VERIFIED** |
| `Hotfix v2.0.3` Single-View (`mini XOR full`) & Idle Exit (`BL-INV-02`, `BL-INV-03`, `BL-DT-01..09`) | Owner Spec (`mini or full, One of the two, not both.`) | `lib.rs:68-208, 401-419, 575-615` | `t23` | AI-r `b91eb061` PASS (`air-post-review-v2.0.3.md`, Scenarios A–E + 3 screenshots; `0` survivors `185–479ms`) | **PARTIAL** (steady-state `mini XOR full` & Mini Idle exit verified; Tray menu, Main Idle on `v2.0.3`, `show_main` race, and `(TrayOnly, Idle)` remain gaps) |
