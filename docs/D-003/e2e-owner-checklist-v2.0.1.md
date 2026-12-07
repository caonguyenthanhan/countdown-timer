# D-003 — Owner E2E Verification Checklist (`v2.0.1` QA Candidate)

- **Branch:** `release/v2.0.1-stabilization` (not merged, not published)
- **Target Binary:** `src-tauri/target/release/countdown-timer.exe` (`v2.0.1`)
- **Precondition:** Close any running `v2.0.0` instance first so Single Instance tests `v2.0.1`.

---

## 1. Portable-First & Single Instance
- [ ] **P-01 Standalone launch:** Double-click `countdown-timer.exe` directly from any folder → opens within ~1s, Dark Quiet Mint UI, Vietnamese default, zero installer prompts.
- [ ] **P-02 `portable.flag` mode:** Place empty `portable.flag` beside EXE, open Settings → confirm Storage Mode shows `Portable (portable.flag)` and path points to `<exe_dir>\data`. Remove `portable.flag` → reverts to `%LOCALAPPDATA%\CountdownTimer`.
- [ ] **P-03 Single Instance:** While `countdown-timer.exe` is running, double-click EXE a second time → existing window focuses, Task Manager shows exactly **1** `countdown-timer.exe` process.
- [ ] **P-04 Clean Exit at Idle:** With no active timer, click window `×` → wait 3s → verify in Task Manager / PowerShell (`Get-Process countdown-timer`) that **0** `countdown-timer.exe` AND **0** orphaned child `msedgewebview2.exe` remain.

## 2. Core Timer, Conflicts & Physical Power Execution
- [ ] **T-01 Quick Preset & Mini Timer:** Select `10m`, confirm dialog → ring counts down smoothly; toggle Mini button → always-on-top mini timer stays synced; test `+5m` and `Cancel`.
- [ ] **T-02 Exact-Time Schedule:** Switch to `At time (HH:MM)`, schedule 2 minutes ahead → target time matches local clock, cancel cleanly.
- [ ] **T-03 Pre-Execution Warning:** Set warning to `15s` in Settings, schedule `1m` (or custom 1 min) → verify amber warning banner appears at `00:00:15` and main window comes to foreground; click `Cancel`.
- [ ] **T-04 Physical Sleep Test:** Schedule `Sleep` (1 min, non-forced) → confirm PC enters Sleep cleanly; wake PC → app shows verified OS status (no false error).
- [ ] **T-05 Physical Restart / Shutdown Test (Optional / Non-Critical Session):** Save all open work, schedule `Restart` (non-forced default) → verify OS restarts cleanly (apps with unsaved work are allowed to prompt since `/f` is omitted by default).
- [ ] **T-06 Sleep/Resume Safety:** Schedule `Shutdown` for `2m`, manually put PC to Sleep for `3m`, wake PC → verify app does **NOT** ambush-shutdown immediately; enters 30s `Pre-Warning` grace window with Sleep/Resume notice.

## 3. Optional Quick Shortcut Manager, Taskbar & Hibernate
- [ ] **S-01 No Auto-Creation:** On fresh first launch, verify **0** Power Timer shortcuts were auto-created on Desktop.
- [ ] **S-02 Hibernate Check:** Open Settings → Quick Shortcut Manager → verify Hibernate checkbox reflects OS availability (`powercfg /a`) without modifying Windows power config.
- [ ] **S-03 Preview & Selective Creation:** Check `Shutdown` + `Schedule`, click **Preview & Create / Update** → inspect exact `.lnk` names & commands (`shutdown.exe /s /t 0` — no `/f`, no `/hybrid`) → Confirm → verify 2 Quiet Mint icons appear on Desktop.
- [ ] **S-04 Manual Taskbar Pinning:** Enable Taskbar helper toggle (confirm it was OFF by default) → click **Open Desktop Folder** → right-click `Power Timer - Schedule.lnk` → *Pin to taskbar* → verify pinned icon works (zero Registry hack).
- [ ] **S-05 Per-Shortcut & Full Removal:** Click `×` on 1 shortcut → only that shortcut removed. Click **Remove All** → remaining app shortcuts removed, user's own Desktop shortcuts untouched.

## 4. Startup, Uninstall & Signed Auto-Update
- [ ] **U-01 Startup Default OFF:** Open Settings → confirm **Start with Windows** is unchecked by default. Toggle ON → verify `HKCU\...\Run\CountdownTimer` appears; toggle OFF → verify key is removed cleanly.
- [ ] **U-02 Signed Auto-Update Readiness:** Click **Check for Updates (GitHub)** → verifies response against `v2.0.0` (which has no `.sig` and is older than `2.0.1`) → reports up-to-date and never downloads unsigned binary.
- [ ] **U-03 DPI Spot-Check:** Verify layout readability at 100%, 125%, and 150% Windows display scaling (no clipped buttons, Settings scrolls cleanly).
- [ ] **U-04 Clean Uninstall:** Click **Clear Data & Remove Windows Startup** → confirm dialog → verify data folder & Run key cleared and process exits cleanly.

---

## Owner Acceptance Sign-Off
- [ ] All critical E2E checks passed on real Windows hardware.
- [ ] Approved to upload `POWER_TIMER_SIGNING_PRIVATE_KEY` (from `%USERPROFILE%\.power-timer-signing\ed25519_private_seed.hex`) to GitHub Secrets, merge `release/v2.0.1-stabilization` into `main`, and publish signed `v2.0.1` release.
