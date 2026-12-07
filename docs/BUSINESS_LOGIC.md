# Business Logic Specification — Power Timer (`v2.0.4` Baseline)

- **Baseline Commit:** `1eec9fa` (`main`, audited code `113b010`, GitHub Release `v2.0.4` SHA-256 `26c5d240863dceb3e89b6c56dadab0fa2d32a853a24d421d967754d7bd5636a8`, `MAINTENANCE_MODE`)
- **Document Role:** Living Business Logic Specification & Factual Audit (**never legitimizes implementation quirks as Intended Behavior**; preserves all deferred `v2.0.3` findings honestly)
- **Epistemic Status Tags (Strictly Enforced):**
  - `VERIFIED`: Proven by automated test (`cargo test` / `vitest`) or recorded independent AI-r session (`e06d2043` on `v2.0.2`, `b91eb061` on `v2.0.3`, `cef00bf2` on `v2.0.4`) directly covering the exact path.
  - `PARTIAL`: Only a subset of branches/conditions is verified; uncovered branches are named explicitly.
  - `UNVERIFIED`: No recorded automated or independent AI-r proof in repo (note: `docs/D-003/independent-review-v2.0.1.md` is a **Master Self-Review**, and `docs/D-003/e2e-owner-checklist-v2.0.1.md` has unchecked `[ ]` boxes in repo).
  - `BREACHED / DRIFT`: Actual `v2.0.4` implementation violates or contradicts Intended Behavior (deferred under `MAINTENANCE_MODE`).

---

## 1. State Machines

### 1.1 `SM-TIMER` — Authoritative Timer Lifecycle (`src-tauri/src/timer.rs`)

> Solid arrows = intended transitions; labels marked `[ACTUAL-DRIFT]` = unintended transitions still reachable in `v2.0.4` (Tier 1 `v2.0.3` drifts for S0ix ambush, cancel-during-Executing, and stale-worker clobber closed by `H1`/`H4`).

```mermaid
stateDiagram-v2
    [*] --> Idle : Startup (clean or stale/corrupt session.json cleared with notice)
    Idle --> Scheduled : schedule_* (remaining > warning_s)
    Idle --> PreWarning : schedule_* (remaining <= warning_s)
    Idle --> Idle : [ACTUAL-DRIFT] cancel() sets Cancelled notice (deferred RISK-11)
    Scheduled --> Scheduled : tick / add_time / ClockJump / Sleep-Hibernate resume (rem >= 30s & > warn_s)
    Scheduled --> PreWarning : tick (rem <= warn_s) / Sleep-Hibernate-Stall wake (<30s or past target -> 30s grace) / ExactTime NTP past target (30s grace)
    PreWarning --> PreWarning : tick / small add_time / ClockJump / resume (<30s -> 30s grace)
    PreWarning --> Scheduled : add_time (new_rem > warn_s)
    PreWarning --> Executing : tick (remaining == 0, non-resumed)
    Scheduled --> Idle : cancel
    PreWarning --> Idle : cancel
    Executing --> Executed : complete_execution(matching gen, Ok(receipt))
    Executing --> Failed : complete_execution(matching gen, Err(error))
    Executed --> Idle : dismiss_notice / cancel
    Failed --> Idle : dismiss_notice / cancel
    Executed --> Scheduled : schedule_* (rem > warn_s)
    Executed --> PreWarning : schedule_* (rem <= warn_s)
    Failed --> Scheduled : schedule_* (rem > warn_s)
    Failed --> PreWarning : schedule_* (rem <= warn_s)
```

#### `SM-TIMER` Intended vs Actual vs Verified

| Rule ID | Transition / Edge Case | Intended Behavior | Actual Behavior (`v2.0.4` `file:line`) | Verification Status |
|---|---|---|---|---|
| `BL-SM-01` | Startup with stale or corrupt `session.json` | Reset to `Idle`, clear file, warn user of unclean exit; never auto-execute. | `timer.rs:97-115`, `persistence.rs:180-195` (`H5`): `SessionRecovery::{Valid, Corrupt}` clears `session.json` and emits `RecoveredFromUnexpectedExit` for BOTH valid stale and corrupt JSON. | **VERIFIED** (`t10_t11`, `t19`, `t27`, AI-r `cef00bf2` Scenario B `v204-corrupt-recovery.png`). |
| `BL-SM-02` | Schedule while `Scheduled` / `PreWarning` / `Executing` | Reject any conflicting schedule; preserve active state. | `timer.rs:228-236, 322-330`: rejects when `status == Executing` or `is_active()`. | **PARTIAL** (`t15` tests `Scheduled` only; `PreWarning` & `Executing` schedule conflict unit tests deferred in `RISK-19`). |
| `BL-SM-03` | `Scheduled` → `PreWarning` + UI focus | Enter `PreWarning` at `rem <= warning_s`; focus Main showing Pre-Warning banner, countdown, and Cancel CTA. | `timer.rs:455-580`, `lib.rs:527`, `MainView.tsx:53-55, 148-156` (`H3`): `useEffect([snapshot.status])` auto-closes `showSettings` and all 3 blocking `z-50` modals (`showConfirm`, `showShortcutPreview`, `showUninstallConfirm`) on `pre_warning \| executing \| failed`. | **VERIFIED** (`t04`, `t19`, Vitest `H3`, AI-r `cef00bf2` Scenario C `v204-prewarning-autoclosed-settings.png`). |
| `BL-SM-04` | `PreWarning` → `Executing` → `Executed` / `Failed` | Run OS command off UI thread; show `Executing` status; set `Executed` only on verified OS success; focus Main on `Failed`. | `timer.rs:562-620`, `lib.rs:529-552`, `power.rs:285-324`, `MainView.tsx:66-98, 761-999` (`H3`, `H4`): `SetSuspendState(0, 0, 0)` unconditional per ADR-001; `MainView.tsx` locks action/Settings buttons, renders `00:00:00`, activates `statusExecuting`/`statusExecuted`, and shows locked status card. *(Note: `SetSuspendState` inherently blocks worker until wake; `WindowsPowerExecutor` live OS call remains deferred in `RISK-19`.)* | **PARTIAL** (`t04_t05_t06`, `t26`, Vitest `H3`; `WindowsPowerExecutor` not invoked in CI — `RISK-19`). |
| `BL-SM-05` | `cancel()` & stale worker during `Executing` | Reject cancel during `Executing` and prevent stale workers from clobbering subsequent states. | `timer.rs:411-428, 581-620`, `lib.rs:415-428, 529-552, 604-619` (`H4`): `cancel()` returns `Err` when `Executing` before `cancel_os_shutdown()`; `exec_generation` + `complete_execution(gen, res) -> Option` ignores stale/duplicate completions without broadcasting. | **VERIFIED** (`t26`, `t04_t05_t06`, AI-r `cef00bf2` audit). |
| `BL-SM-06` | `Executed` / `Failed` dismissal & next schedule | Clear outcome cleanly on dismiss, cancel, or new schedule; display verified result while present. | `timer.rs:198-206`, `MainView.tsx:76-98, 830`: `MainView` now renders `statusExecuted` (`"OS Verified"`). **Deferred DRIFT (`RISK-16`):** `dismiss_notice` and `cancel` still retain `last_receipt`/`last_error`. | **PARTIAL** (`t04_t05_t06`, Vitest `H3`; `RISK-16` deferred). |
| `BL-SM-07` | `update_preferences` while `Scheduled` / `PreWarning` / `Executing` | Clamp/validate prefs; keep active/executing `force` immutable; reflect active `force` accurately in UI. | `timer.rs:188-196`, `MainView.tsx:58-60, 271` (`H3`, `H4`): `self.force` updated ONLY when `status == Idle`; header Force badge renders `resolveHeaderForce(snapshot)` (`snapshot.force` while `scheduled \| pre_warning \| executing`). | **VERIFIED** (`t26`, Vitest `H3`, AI-r `cef00bf2` Scenario C `v204-force-badge-truthful.png`). |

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
| `BL-WM-05` | Close Main/Mini, Tray Quit, or Uninstall while `Executing` | Guard in-flight OS call; never exit mid-OS-call. | `lib.rs:78-100, 160-242, 296-317, 666-714` (`H4`): Main `CloseRequested` prevents close; Mini close restores Main (`decide_mini_close_for_status`); `clean_exit`/Tray Quit focuses Main & aborts exit; `uninstall_and_clean_exit` rejects `Scheduled \| PreWarning \| Executing`. | **VERIFIED** (`t23`, `t28`, AI-r `cef00bf2` code audit + live uninstall rejection). |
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
| `BL-DT-09C` | `portable.flag` resolution & `write_atomic` & `load_preferences` | `portable.flag` beside EXE → `<exe_dir>/data`, else `%LOCALAPPDATA%\CountdownTimer`; crash-durable atomic write; sanitized prefs load. | `persistence.rs:10-43, 134-214` (`H5`): `write_atomic` uses `File::create` + `write_all` + `sync_all()` + Win32 `MoveFileExW(MOVEFILE_REPLACE_EXISTING \| MOVEFILE_WRITE_THROUGH)` without pre-delete; `load_preferences` runs `sanitize_preferences` (`warning_seconds` clamped `[10, 600]`, valid `theme`/`language`). | **PARTIAL** (`t27` + AI-r `cef00bf2` Scenario B verify `write_atomic` & `load_preferences`; `resolve_app_dir` unit test deferred in `RISK-19`). |
| `BL-DT-09D` | `uninstall_and_clean_exit` | Block while active/executing; remove Startup Run key, wipe ALL app data (incl. extracted icons/shortcuts), exit cleanly (`0` proc). | `lib.rs:296-317`, `persistence.rs:216-225` (`H4`/`H6`): now rejects `Scheduled \| PreWarning \| Executing` before modifying disk/startup/exiting. **Deferred DRIFT (`RISK-09`):** still leaves `data_dir/icons/*.ico` & Desktop `.lnk` shortcuts orphaned on uninstall. | **PARTIAL** (`t12`, `t28`, AI-r `cef00bf2` Scenario C live rejection; `RISK-09` icons/shortcuts deferred). |

### 2.3 `DT-RES` — Time Anomalies, Sleep/Hibernate & Crash Resilience (`src-tauri/src/timer.rs`, `power.rs`, `lib.rs`)

| Rule ID | Mode | Anomaly Condition | Intended Behavior | Actual Behavior (`v2.0.4`) | Verification Status |
|---|---|---|---|---|---|
| `BL-DT-10` | `Duration` | Pure clock jump (`\|wall_delta - mono_delta\| > 5s`, forward OR backward, no OS sleep) | Preserve monotonic remaining; recalculate `target_epoch_ms`; emit `ClockAdjusted`. | `power.rs:110-143`, `timer.rs:437-504` (`H1`): `os_resumed == false` routes ANY magnitude forward/backward NTP jump to `ClockAdjusted`, preserving monotonic remaining. | **VERIFIED** (`t08`, `t24 (d)`). |
| `BL-DT-11` | `Duration` | Sleep/Hibernate/S0ix (`os_resumed == true`) & `rem >= 30s` | Resync remaining to `target - now`; emit `SleepResumeDetected`. | `timer.rs:455-492` (`H1`): `os_resumed` evaluated outside `significant_jump`, covering both S4 Hibernate and S0ix (`drift_ms == 0`). | **VERIFIED** (`t19`, `t24 (b)`). |
| `BL-DT-12` | `Duration` / `ExactTime` | Sleep/Hibernate/S0ix/OS stall (`os_resumed == true`) & past target or `< 30s` remaining; OR `ExactTime` forward NTP past target | Never ambush-execute; grant **30s grace** in `PreWarning` (from both `Scheduled` & `PreWarning`). | `power.rs:70-232`, `lib.rs:480-525`, `timer.rs:455-555` (`H1`): Win32 `PowerRegisterSuspendResumeNotification` + `QueryUnbiasedInterruptTime` + `mono_delta_ms > 5_000` enforces 30s grace across `Scheduled` & `PreWarning` in both `Duration` & `ExactTime` (including sub-30s wake). | **VERIFIED** (`t09`, `t24`, AI-r `cef00bf2` `PowrProf.dll` ABI disassembly). |
| `BL-DT-13` | `ExactTime` | Clock jump (`> 5s`) or Sleep/Hibernate & `now < target` | Stay anchored to `target_epoch_ms`; emit accurate notice; demote `PreWarning` if moved backward; enforce 24h bound. | `timer.rs:514-555`: sleep/resume before target now emits `SleepResumeDetected` (`H1`). **Deferred DRIFT (`RISK-06`):** backward jump still lacks 24h cap & `PreWarning -> Scheduled` demotion. | **BREACHED / PARTIAL** (`RISK-06` deferred). |
| `BL-DT-14` | `ExactTime` | Local time across DST Spring-Forward / Fall-Back | Schedule exact wall-clock HH:MM tomorrow across DST; handle fold/gap gracefully. | **Deferred DRIFT (`RISK-06`):** `timer.rs:288-295` still uses `Duration::days(1)` & `from_local_datetime().single()`. | **BREACHED / UNVERIFIED** (`RISK-06` deferred). |
| `BL-DT-15` | Any | Process kill / OS Restart / corrupt `session.json` | Clear stale or corrupt `session.json`, boot in `Idle`, emit `RecoveredFromUnexpectedExit`. | `timer.rs:97-115`, `persistence.rs:180-195` (`H5`). | **VERIFIED** (`t10_t11`, `t19`, `t27`, AI-r `cef00bf2` Scenario B). |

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
| 5 | `BL-DT-25` | Backup `.bak` → atomic move → non-zero size → 1.5s launch probe → rollback on crash (delete `.bak` ONLY after probe exit `0`) | Restore `.bak` (`exit 2`, 5×500ms retry on lock) | `system.rs:265-322`, `lib.rs:643` (`H2`): startup cleanup deletes ONLY `.update.exe`; swap script deletes `.bak` ONLY inside `verify_launch == true` post-probe success; `:rollback` retries copy 5×500ms. | **VERIFIED** (`t17`, `t21`, `t25`, AI-r `cef00bf2` Scenario A + live 1100ms Windows file-lock retry proof). |
| — | `BL-DT-26` | Update UX & active-timer guard | Block update while active/executing; surface error if `.sig` missing; non-blocking HTTP. | `lib.rs:271-294` (`H6`): rejects `apply_verified_update` while `Scheduled \| PreWarning \| Executing`. **Deferred DRIFTS (`RISK-12` non-Tier-1):** sync HTTP timeouts (`15s`/`120s`), silent no-op if `.sig` missing, hardcoded UA `2.0.1`. | **PARTIAL** (`t28` verifies active-timer guard; UX/HTTP/UA deferred in `RISK-12`). |

---

## 3. Sequence & Activity Diagrams

### 3.1 `SEQ-PWR` — Verified OS Power Execution (`v2.0.4` Flow)

```mermaid
sequenceDiagram
    participant T as Ticker Thread (250ms)
    participant E as TimerEngine (Mutex)
    participant W as Worker Thread
    participant OS as Windows OS (shutdown.exe / PowrProf.dll)
    participant UI as Main / Mini UI

    T->>E: tick_with_resume(os_resumed) -> remaining_ms == 0
    E->>E: exec_generation += 1; status = Executing; clear session.json
    E-->>T: TickEffect::TriggerExecution(gen, action, force)
    T->>UI: broadcast_state(Executing) [Main locks UI, renders 00:00:00 & statusExecuting]
    T->>W: spawn(execute(action, force))
    alt Shutdown / Restart
        W->>OS: shutdown.exe /s|/r /t 0 [/f if force] (CREATE_NO_WINDOW)
        OS-->>W: ExitStatus + stdout/stderr
    else Sleep
        W->>OS: PowrProf.dll::SetSuspendState(0, 0, 0)
        Note over W,OS: Unconditional bForce=0 (ADR-001); blocks until wake
        OS-->>W: BOOLEAN (!=0 ok) / GetLastError()
    end
    W->>E: complete_execution(gen, Ok | Err) -> Option<TimerSnapshot>
    opt Some(snapshot) (matching generation only)
        E-->>W: Some(TimerSnapshot(Executed | Failed))
        W->>UI: broadcast_state(snapshot)
        opt status == Failed
            W->>UI: show_main() (closes Mini, auto-closes overlays; deferred RISK-10 lock)
        end
    end
```

### 3.2 `SEQ-UPD` — Signed Portable Auto-Update & Transactional Rollback (`v2.0.4` Flow)

```mermaid
flowchart TD
    A["User clicks Install Update (H6 guard rejects Scheduled/PreWarning/Executing)"] --> B{"Gates 1-2: Official URL + Same SemVer Tag + Target > Current?"}
    B -- No --> R["Reject (Zero Disk Write)"]
    B -- Yes --> C["Fetch SHA256SUMS.txt, .sig, .exe (120s timeout — deferred RISK-12 async)"]
    C --> D{"Gate 3: Ed25519 verify_strict (Pinned Pubkey)?"}
    D -- No --> R
    D -- Yes --> E{"Gate 4: PE 'MZ' (>=64B) + Exact SHA-256 Match?"}
    E -- No --> R
    E -- Yes --> F["Write CountdownTimer.update.exe -> Spawn swap .cmd -> clean_exit()"]
    F --> G{"Wait <=15s for PID exit + Staged exists + Copy target to .bak?"}
    G -- No --> FA[":fail_abort (exit 1): Delete staged, exit WITHOUT relaunch"]
    G -- Yes --> H["Move staged -> target + Size > 0?"]
    H -- No --> RB[":rollback (exit 2): 5x500ms retry restore .bak -> Delete staged -> Relaunch Old EXE"]
    H -- Yes --> P["Launch New EXE (startup cleans .update.exe ONLY; .bak preserved) + 1.5s Probe"]
    P --> Q{"Exit code != 0 or Spawn threw within 1.5s?"}
    Q -- No --> OK["Delete .bak -> Success (exit 0)"]
    Q -- Yes --> RB
```

---

## 4. Invariants, Forbidden States & Undefined `(State × Event)` Matrix

### 4.1 System Invariants (`BL-INV-*`)

| Rule ID | Invariant Statement | Intended | Actual (`v2.0.4`) | Verification Status |
|---|---|---|---|---|
| `BL-INV-01` | **Single Authoritative State:** Only Rust `Arc<Mutex<TimerEngine>>` mutates timer state; UI windows are pure projections. | Required | Enforced in Tauri runtime (`lib.rs`, `host.ts`; deferred `RISK-17`: `App.tsx:21` falls back to fake `Idle` snapshot if `getState()` IPC fails). | **PARTIAL** (live sync `e06d2043`, `b91eb061`, `cef00bf2`; IPC failure path **UNVERIFIED**). |
| `BL-INV-02` | **Single View (`mini XOR full`):** `main` and `mini` are never both visible simultaneously. | Required | Enforced at steady state (`lib.rs`); **Deferred DRIFT (`RISK-10`):** transient overlap during build & 5 unguarded `show_main` callers + `CloseRequested("mini")`. | **PARTIAL** (non-raced transitions: AI-r `b91eb061`, `cef00bf2` Scenario D; concurrent race **UNVERIFIED**). |
| `BL-INV-03` | **Zero Idle Process Tree:** Closing app at `Idle` leaves `0` `countdown-timer` and `0` child `msedgewebview2.exe` processes. | Required | `prepare_clean_shutdown` + `app.exit(0)`. **Deferred DRIFT (`RISK-11`):** Tray Cancel from `TrayOnly` creates `(TrayOnly, Idle)` keeping WebView2 alive indefinitely. | **PARTIAL** (AI-r `b91eb061`, `cef00bf2` verified `0` survivors across all Idle exits; `(TrayOnly, Idle)` deferred in `RISK-11`). |
| `BL-INV-04` | **Non-Forced Default:** Default Shutdown/Restart never passes `/f` or `/hybrid`. | Required | `Preferences::default().force_shutdown == false`; `shutdown_args(false)` omits `/f`; `SetSuspendState(0, 0, 0)` (`H4`); shortcuts omit `/f` & `/hybrid`. | **VERIFIED** (`t01`, `t07`, `t14`, `H4`). |
| `BL-INV-05` | **Verified OS Execution Only:** Never transition to `Executed` unless OS returns verified exit 0 / Win32 `TRUE`. | Required | `power.rs:235-324`, `timer.rs:581-620`, `MainView.tsx:76-98` (`H3`, `H4`): `exec_generation` guards completion; UI now renders `statusExecuting` & `statusExecuted`. **Deferred GAP (`RISK-19`):** `WindowsPowerExecutor` has 0 CI tests. | **PARTIAL** (`t04_t05_t06`, `t26`, Vitest `H3`; `WindowsPowerExecutor` **UNVERIFIED** in CI). |
| `BL-INV-06` | **Fail-Closed Signed Updates:** No EXE write/swap occurs without valid Ed25519 + anti-downgrade + SHA-256 + PE check + safe `.bak` rollback. | Required | `system.rs:265-322, 423-475`, `lib.rs:271-294` (`H2`, `H6`): `.bak` survives 1.5s probe + 5×500ms lock retry; active/executing updates blocked. **Deferred (`RISK-13`):** prerelease tag-mix laxity `BL-DT-21`. | **PARTIAL** (`t16`, `t17`, `t20`, `t21`, `t25`, `t28`, AI-r `cef00bf2` Scenario A + 1100ms lock-retry; `RISK-13` & live GitHub self-swap deferred). |
| `BL-INV-07` | **Single Instance:** Maximum 1 running `CountdownTimer` process at any time. | Required | `tauri_plugin_single_instance` (`lib.rs`). | **VERIFIED** (AI-r `b91eb061` Scenario C: 2nd exits in `26ms`). |
| `BL-INV-08` | **100% Offline-First Runtime:** Zero background network calls; strict CSP (`connect-src 'self'`). | Required | `tauri.conf.json:27`, `system.rs:372`. | **PARTIAL** (static code & CSP audit only; runtime network-capture deferred in `RISK-19`). |

### 4.2 Forbidden States (`BL-FORB-*`)

| Rule ID | Forbidden State | Intended Guard | Actual Status in `v2.0.4` |
|---|---|---|---|
| `BL-FORB-01` | Both `Countdown Timer` (Main) and `Countdown Mini` visible simultaneously. | Exclusive view transitions serialized under `mini_op_lock`. | **PARTIAL / DRIFT:** Steady state verified (`b91eb061`), but transient overlap at `lib.rs:124-130` & 5 unguarded `show_main` callers + `CloseRequested("mini")` race exist. |
| `BL-FORB-02` | Blank white unclosable Mini window (WebView2 deadlock `wry#583`). | Off-thread `spawn_blocking` build + theme `background_color` + Close/`Esc`/`Alt+F4`. | **VERIFIED** (AI-r `e06d2043`, `b91eb061`). |
| `BL-FORB-03` | Nested double scrollbar inside Settings panel. | `h-screen overflow-hidden`, single `<main>` scroll container, unbound Settings `<section>`, `color-scheme`. | **VERIFIED** (AI-r `e06d2043` 4 Settings screenshots on `v2.0.2`; layout code unchanged in `v2.0.3`). |
| `BL-FORB-04` | Immediate ambush shutdown on wake from Sleep/Hibernate/S0ix or OS stall without 30s grace. | Win32 `PowerRegisterSuspendResumeNotification` + `QueryUnbiasedInterruptTime` + `mono_delta_ms > 5_000` enforcing 30s grace (`H1`). | **VERIFIED (`v2.0.4`):** `t09`, `t24`, AI-r `cef00bf2` `PowrProf.dll` ABI disassembly. |
| `BL-FORB-05` | Overwriting or deleting user-owned Desktop shortcuts lacking `[PowerTimer-Managed]`. | `is_managed_shortcut()` check before every write/delete (`shortcuts.rs:175-199`). | **VERIFIED** (`t18`; minor multi-ID icon leak on abort `BL-DT-18` deferred in `RISK-15`). |
| `BL-FORB-06` | Unverified, downgraded, or crashing update leaving user with broken/unverified binary. | 5-gate crypto verifier + `.bak` launch-probe rollback (`.bak` deleted ONLY after 1.5s probe exit `0`, `:rb_copy` 5×500ms retry, `H2`). | **VERIFIED (`v2.0.4`):** `t16`, `t17`, `t20`, `t21`, `t25`, AI-r `cef00bf2` Scenario A + 1100ms lock-retry proof *(live GitHub self-swap remains manual)*. |

### 4.3 Undefined `(State × Event)` Catalog (`BL-UND-01..23`)

All 23 pairs below are **unspecified in prior specs** and exhibit accidental/conflicting behavior in `v2.0.3`:

| ID | State (`SM-TIMER`, `SM-WINDOW`) | Event / Trigger | Actual `v2.0.3` Accidental Behavior |
|---|---|---|---|
| `BL-UND-01` | `(Executing, Any)` | `cancel_timer` / Tray `Cancel` | `v2.0.3`: forced `Idle` while worker ran. **`v2.0.4` (`H4`):** Rejected (`Err`) before `cancel_os_shutdown()` — **MITIGATED** (`t26`). |
| `BL-UND-02` | `(Scheduled, Any)` after cancel in `Executing` | Stale worker finishes `complete_execution()` | `v2.0.3`: clobbered active schedule. **`v2.0.4` (`H4`):** `exec_generation` returns `None` — **MITIGATED** (`t26`). |
| `BL-UND-03` | `(Executing, FullOnly \| MiniOnly)` | Main/Mini `×`, `Esc`, `Alt+F4`, Tray `Quit`, Uninstall | `v2.0.3`: exited mid-OS-call. **`v2.0.4` (`H4`):** All 4 exit/uninstall paths blocked while `Executing` — **MITIGATED** (`t23`, `t28`). |
| `BL-UND-04` | `(Executing, FullOnly)` | View rendering & Schedule click | `v2.0.3`: rendered `"Ready"` + setup panel. **`v2.0.4` (`H3`):** Locked UI, `00:00:00`, `statusExecuting`, Settings disabled — **MITIGATED** (Vitest `H3`). |
| `BL-UND-05` | `(Executing [Sleep], Any)` | PC enters Sleep & wakes hours later | `v2.0.3`: passed `force` to `SetSuspendState` & unguarded worker. **`v2.0.4` (`H4`):** `SetSuspendState(0, 0, 0)` + `exec_generation` — **MITIGATED** (`t26`; OS blocking until wake inherent to Win32 API). |
| `BL-UND-06` | `(Scheduled \| PreWarning, Any)` | S0ix Modern Standby or OS stall past deadline (`drift <= 5s`) | `v2.0.3`: jumped to `Executing` with 0s grace. **`v2.0.4` (`H1`):** OS resume/stall detection grants 30s grace — **MITIGATED** (`t24`). |
| `BL-UND-07` | `(Scheduled [Duration], Any)` | Forward wall-clock jump `> 30s` (no sleep) | `v2.0.3`: slashed to 30s `PreWarning`. **`v2.0.4` (`H1`):** `os_resumed=false` preserves monotonic remaining (`ClockAdjusted`) — **MITIGATED** (`t24`). |
| `BL-UND-08` | `(Scheduled \| PreWarning [ExactTime], Any)` | Backward clock jump (large or across `warning_s`) | Remaining can exceed 24h (`ringOffset < 0`); `PreWarning` never demotes to `Scheduled` (**DEFERRED `RISK-06`**). |
| `BL-UND-09` | `(Scheduled [ExactTime], Any)` | Sleep/Hibernate resume *before* target | `v2.0.3`: emitted `ClockAdjusted`. **`v2.0.4` (`H1`):** `os_resumed=true` emits `SleepResumeDetected` (remaining `RISK-06` DST/backward items deferred). |
| `BL-UND-10` | `(PreWarning, FullOnly \| TrayOnly)` with Settings/modal open | `EnteredPreWarning` → `show_main()` | `v2.0.3`: stayed behind Settings/modal. **`v2.0.4` (`H3`):** Auto-closes Settings & all 3 `z-50` modals — **MITIGATED** (AI-r `cef00bf2` `v204-prewarning-autoclosed-settings.png`). |
| `BL-UND-11` | `(Scheduled \| PreWarning, TrayOnly)` | Tray `Cancel Schedule` | Leaves app hidden in `(TrayOnly, Idle)` holding ~177 MB WebView2 RAM indefinitely. |
| `BL-UND-12` | `(Executing [Sleep], TrayOnly)` | `SetSuspendState` returns `Ok` on wake | Leaves app hidden in `(TrayOnly, Executed)` (`show_main` only called on `Failed`). |
| `BL-UND-13` | `(Idle \| Executed \| Failed, Any)` | Tray `Cancel Schedule` | Spawns `shutdown.exe /a` and injects phantom `Cancelled` notice (retains old `last_receipt`/`last_error`). |
| `BL-UND-14` | `(Idle \| Executing \| Executed \| Failed, Any)` | Tray `Quick +5m` / `Quick +15m` | Returns `Err` internally, silently ignored (`lib.rs:502, 511`). |
| `BL-UND-15` | `(Scheduled \| PreWarning, Any)` | `add_time` near 24h cap / `extra == 0` / in `ExactTime` | Silently clamps to 24h (`Ok`), non-saturating `extra * 1000`, up to +250ms stale-tick drift per click. |
| `BL-UND-16` | `(Scheduled \| PreWarning \| Executing, FullOnly)` | `update_preferences` (`warning_s`, `force`, `tray`) | **`v2.0.4` (`H3`, `H4`):** `self.force` immutable outside `Idle` and header renders truthful `snapshot.force` — **MITIGATED** (`t26`, AI-r `cef00bf2` `v204-force-badge-truthful.png`). *(Lowering `warning_s` does not demote `PreWarning`.)* |
| `BL-UND-17` | `(Scheduled \| PreWarning \| Executing, FullOnly)` | `uninstall_and_clean_exit` | **`v2.0.4` (`H4`, `H6`):** Blocked while active/executing (`t28`, AI-r `cef00bf2` Scenario C). **DEFERRED (`RISK-09`):** `data_dir/icons/*.ico` & Desktop `.lnk` cleanup on idle uninstall. |
| `BL-UND-18` | `(Scheduled \| PreWarning \| Executing, FullOnly)` | `apply_verified_update` | **`v2.0.4` (`H2`, `H6`):** Blocked while active/executing (`t28`) and `.bak` preserved until 1.5s probe passes (`t25`, AI-r `cef00bf2` Scenario A). **DEFERRED (`RISK-12` UX):** sync HTTP timeout when Idle. |
| `BL-UND-19` | `(Any, Transitioning FullOnly -> MiniOnly)` | Concurrent `show_main` (5 callers) or `CloseRequested("mini")` | Missing `mini_op_lock` → can produce Hidden-Idle Zombie or hide Main during `PreWarning` (**DEFERRED `RISK-10`**). |
| `BL-UND-20` | `(Startup, Any)` | Corrupt `session.json` or edited out-of-range `preferences.json` | **`v2.0.4` (`H5`):** Corrupt `session.json` emits `RecoveredFromUnexpectedExit`; `load_preferences` clamps `warning_seconds` `[10, 600]` & validates theme/lang — **MITIGATED** (`t27`, AI-r `cef00bf2` Scenario B). |
| `BL-UND-21` | `(Idle, FullOnly)` | `schedule_exact_time` across DST Spring-Forward / Fall-Back | ±1h rollover error (`Duration::days(1)` vs JS `setDate(+1)`); past-today DST gap fails valid tomorrow. |
| `BL-UND-22` | `(Idle, FullOnly)` | `check_for_update` returns `update_available=true` without `.sig`/checksums | Silent UI no-op (`MainView.tsx:624-670`). |
| `BL-UND-23` | `(Executed \| Failed, MiniOnly)` | Rendering & dismissal | Mini shows `--:--:--`; `Executed` keeps Mini open without notice; `Failed` destroys Mini via `show_main`. |

*Additional low/medium implementation drift noted (non-state-machine):* `MiniTimerView.tsx:54` renders raw English `snapshot.action` in VI mode; `MainView.tsx:845` displays `"Custom (hours : minutes) (min)"` for a minutes-only field while `parseCustomDurationSeconds` (`src/lib/time.ts:18-25`) is unused dead code; unhandled async rejections at `MainView.tsx:316, 556, 894, 905, 1091`.

---

## 5. Requirement–Test–Evidence Traceability Matrix

| Req / Rule ID | Source Doc | Implementation (`file:line`) | Automated Test | Recorded QA Evidence in Repo | Status / Known Gap |
|---|---|---|---|---|---|
| `D-001` Single Authoritative Timer & Non-Forced Default (`BL-INV-01`, `BL-INV-04`, `BL-DT-09A..B`) | `docs/D-001/02-adr-architecture.md` | `timer.rs:97-620`, `power.rs:46-66` | `t01`, `t02`, `t03`, `t07`, `t26` | `cargo test` 25/25 PASS (`air-post-review-v2.0.4.md`) | **PARTIAL** (`update_preferences` Force guard verified in `t26`; `schedule_exact_time(h,m)`, `add_time` bounds, `dismiss_notice` deferred in `RISK-19`) |
| `D-001` Verified OS Power Execution (`BL-INV-05`, `SEQ-PWR`) | `docs/D-001/04-implementation-test-plan.md` | `power.rs:235-324`, `lib.rs:529-552`, `MainView.tsx:76-98` | `t04_t05_t06`, `t26`, Vitest `H3` (`TimerEngine` + UI; **not** `PowerExecutor`) | AI-r `cef00bf2` (`air-post-review-v2.0.4.md`) | **PARTIAL** (`statusExecuting`/`statusExecuted` & `exec_generation` verified; `WindowsPowerExecutor` live OS CI test deferred in `RISK-19`) |
| `D-001/D-003` Sleep/Hibernate/ClockJump/Crash Resilience (`BL-DT-10..15`, `BL-FORB-04`) | `docs/D-003/risk-register-and-hotfix-proposal-v2.0.3.md` | `power.rs:70-232`, `timer.rs:437-581`, `persistence.rs:134-214`, `lib.rs:480-525` | `t08`, `t09`, `t10_t11`, `t19`, `t24`, `t26`, `t27` | AI-r `cef00bf2` PASS (`PowrProf.dll` ABI disassembly + Scenario B `v204-corrupt-recovery.png`) | **PARTIAL** (S0ix/stall, forward NTP, corrupt `session.json`, cancel-in-`Executing` **VERIFIED**; DST/backward-cap `RISK-06` deferred) |
| `D-003` Conflict Prevention & Single Instance (`BL-SM-02`, `BL-INV-07`) | `docs/D-003/independent-review-v2.0.1.md` *(Master Self-Review)* | `timer.rs:228-236, 322-330`, `lib.rs` | `t15` (`Scheduled` only) | AI-r `b91eb061` Scenario C (`26ms`) (`air-post-review-v2.0.3.md`) | **PARTIAL** (conflict while `PreWarning` & `Executing` unit tests deferred in `RISK-19`) |
| `Portable-First` `portable.flag`, Startup OFF, Clean Wipe (`BL-DT-09C..D`) | Owner Spec (2026-12-07) | `persistence.rs:10-43, 134-225`, `system.rs:325-370`, `lib.rs:296-317` | `t12`, `t27`, `t28` | AI-r `cef00bf2` Scenarios B & C (`air-post-review-v2.0.4.md`) | **PARTIAL** (`write_atomic` + `load_preferences` + active uninstall block **VERIFIED**; `resolve_app_dir`/`set_startup_enabled` tests `RISK-19` & `icons/`/`.lnk` cleanup `RISK-09` deferred) |
| `Quick Shortcut Manager` Opt-in, Preview, Ownership, Hibernate, No Reg Hack (`BL-DT-16..20`, `BL-FORB-05`) | Owner Spec (2026-12-07) | `shortcuts.rs:59-406`, `MainView.tsx:446-612, 980-1060` | `t14`, `t18` | AI-r `e06d2043`, `b91eb061` (0 auto-created `.lnk` on launch) | **PARTIAL** (automated `.lnk` tests pass; live UI Create/Preview/Explorer, sync PowerShell & multi-ID icon leak deferred in `RISK-15`) |
| `D-003` Signed Auto-Update (Ed25519, Anti-Downgrade, Launch-Probe Rollback) (`BL-DT-21..26`, `BL-FORB-06`) | `docs/D-003/signing-baseline.md` | `system.rs:75-322, 372-507`, `lib.rs:271-294, 643`, `scripts/sign-release.py` | `t13`, `t16`, `t17`, `t20`, `t21`, `t25`, `t28` | AI-r `cef00bf2` PASS (`air-post-review-v2.0.4.md` Scenario A + 1100ms `:rb_copy` lock retry) + GitHub Release `v2.0.4` Ed25519 verify | **PARTIAL** (`.bak` rollback lifecycle & active-timer guard **VERIFIED**; sync HTTP/missing `.sig` UX/UA `RISK-12` & prerelease tag-mix `RISK-13` deferred) |
| `Hotfix v2.0.2` Mini Deadlock & Single Scrollbar (`BL-FORB-02`, `BL-FORB-03`) | `docs/D-003/air-pre-audit-v2.0.2.md` | `lib.rs:97-167`, `MainView.tsx:201-208, 286, 339-342, 922-931`, `MiniTimerView.tsx`, `App.tsx`, `host.ts`, `i18n.ts`, `index.css`, `index.html`, `capabilities/default.json` | `t22`, Vitest `4/4` | AI-r `e06d2043` PASS (`air-post-review-v2.0.2.md`, 10 real screenshots) | **VERIFIED** |
| `Hotfix v2.0.3` Single-View (`mini XOR full`) & Idle Exit (`BL-INV-02`, `BL-INV-03`, `BL-DT-01..09`) | Owner Spec (`mini or full, One of the two, not both.`) | `lib.rs:68-208, 401-419, 575-615` | `t23` | AI-r `b91eb061` PASS (`air-post-review-v2.0.3.md`, Scenarios A–E + 3 screenshots; `0` survivors `185–479ms`) & AI-r `cef00bf2` Scenario D (`v204-mini-only.png`) | **PARTIAL** (steady-state `mini XOR full` & Mini Idle exit verified; Tray menu, `show_main` race `RISK-10`, and `(TrayOnly, Idle)` `RISK-11` remain deferred) |
| `Hotfix v2.0.4` Tier 1 Safety Fixes `H1–H6` (`RISK-01..05, 07, 08, 12 [guard]`, `BL-SM-01,03,05,07`, `BL-WM-05`, `BL-DT-10..12,15,25`, `BL-FORB-04,06`) | `docs/D-003/risk-register-and-hotfix-proposal-v2.0.3.md` (Manager Approved `2026-12-07`) | `power.rs:70-232,285-324`, `timer.rs:88-115,188-196,411-620`, `lib.rs:78-100,160-242,271-317,415-428,480-556,604-619,643,666-714`, `system.rs:265-322`, `persistence.rs:10-43,134-214`, `MainView.tsx:51-159,198-286,331-345,761-999,1157-1167` | `t24`, `t25`, `t26`, `t27`, `t28` (Rust `25/25`), Vitest `H3` (`7/7`), pre-fix RED proof (`hotfix-v2.0.4-traceability-and-red-green.md`) | AI-r `cef00bf2` PASS (`air-post-review-v2.0.4.md`, `PowrProf.dll` ABI disassembly, 1100ms `:rb_copy` lock-retry test, Scenarios A–D + 4 live screenshots on Release Binary SHA-256 `26c5d240...36a8`, `0` survivors) | **VERIFIED** (all 7 closed risks `RISK-01..05, 07, 08` + `RISK-12` active-timer guard verified; deferred risks `RISK-06, 09..11, 12 [UX/HTTP/UA], 13..19` preserved honestly) |
