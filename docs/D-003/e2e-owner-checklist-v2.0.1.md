# D-003 — Mandatory Owner E2E Acceptance Checklist (`v2.0.1`)

- **Branch:** `release/v2.0.1-stabilization` (isolated — **NOT merged, NOT published**)
- **Owner Portable QA Folder:** `D:\desktop\PowerTimer-v2.0.1-QA\CountdownTimer-v2.0.1-win-x64.exe`
- **Precondition:** Close any running `v2.0.0` instance first; save all important work before running physical power tests.

---

## A. Mandatory Power & Schedule E2E (BẮT BUỘC — 4/4 Must Pass)

### 1. Schedule (Mở giao diện, hẹn giờ Duration & Exact-Time, xung đột lịch)
- [ ] **E2E-SCH-1:** Open `CountdownTimer-v2.0.1-win-x64.exe` → verify launch < 1s, Quiet Mint UI, Light/Dark & EN/VI switch cleanly.
- [ ] **E2E-SCH-2:** Create Desktop `Schedule` shortcut via Settings → Quick Shortcut Manager (after reviewing Preview) → double-click `Power Timer - Schedule.lnk` → opens/focuses Power Timer window (Single Instance: only **1** process running).
- [ ] **E2E-SCH-3:** Start a `10m` Duration countdown → toggle Floating Mini Timer → click `+5m` → verify both Main & Mini stay synced → cancel cleanly.
- [ ] **E2E-SCH-4:** Switch to `At time (HH:MM)` → schedule 2 minutes ahead → verify target time matches local clock → cancel cleanly.

### 2. Active Schedule Behavior on Close Window, Hibernate & Restart
- [ ] **E2E-ACT-1 (Close Window while Active — Tray ON):** Start a `10m` schedule with *Minimize to System Tray* ON → click `×` → verify window hides to tray, tray tooltip keeps counting down, clicking tray restores active window.
- [ ] **E2E-ACT-2 (Close Window while Active — Tray OFF):** Uncheck *Minimize to System Tray*, start a `10m` schedule, click `×` → verify schedule cancels cleanly and **0** processes survive.
- [ ] **E2E-ACT-3 (Active Schedule Across Hibernate):** Start a `10m` Shutdown schedule → trigger Windows Hibernate for ~2 min → wake PC → verify `Sleep/resume detected` notice appears and remaining time resyncs accurately (~8m remaining; never desyncs; if past deadline enters safe 30s Pre-Warning grace window, never ambush-executes).
- [ ] **E2E-ACT-4 (Active Schedule Across Restart):** Start a `10m` Shutdown schedule → manually restart Windows → after reboot, launch `CountdownTimer-v2.0.1-win-x64.exe` → verify app starts cleanly in `Idle` with `Previous session ended unexpectedly` notice and does **NOT** auto-execute stale shutdown.

### 3. Hibernate (BẮT BUỘC — Shortcut trực tiếp & không đổi power config)
- [ ] **E2E-HIB-1:** In Settings → Quick Shortcut Manager, verify Hibernate availability matches `powercfg /a` (read-only; Windows power settings untouched).
- [ ] **E2E-HIB-2:** Create `Power Timer - Hibernate.lnk` (Preview confirms `shutdown.exe /h`, no `/f`, no `/hybrid`) → double-click shortcut → confirm Windows enters Hibernate directly without launching Power Timer → wake PC cleanly.

### 4. Restart (BẮT BUỘC — Non-forced default)
- [ ] **E2E-RST-1 (Scheduled Restart):** Open Notepad with unsaved text (or close critical apps) → schedule `Restart` (1 min, default **non-forced** — verify `/f` toggle is OFF) → confirm Pre-Warning appears → let timer hit `00:00:00` → confirm Windows initiates clean non-forced Restart (and verify OS confirmed execution).
- [ ] **E2E-RST-2 (Quick Restart Shortcut):** Create `Power Timer - Restart.lnk` (`shutdown.exe /r /t 0`, no `/f`) → double-click → confirm immediate full Restart without launching Power Timer.

### 5. Shutdown (BẮT BUỘC — Full Shutdown, Non-forced default)
- [ ] **E2E-SHD-1 (Scheduled Shutdown):** Schedule `Shutdown` (1 min, default **non-forced**) → verify Pre-Warning window brings app to focus → let timer reach `00:00:00` → confirm Windows executes full non-forced Shutdown.
- [ ] **E2E-SHD-2 (Quick Shutdown Shortcut):** Create `Power Timer - Shutdown.lnk` (`shutdown.exe /s /t 0`, no `/f`, no `/hybrid`) → double-click → confirm immediate full Shutdown without launching Power Timer.

---

## B. Desktop / Taskbar Shortcuts, Idle Exit & Portable Hygiene
- [ ] **E2E-HYG-1:** Confirm **0** Desktop shortcuts auto-created on first run.
- [ ] **E2E-HYG-2:** Verify Taskbar helper is **OFF** by default; turn ON → click *Open Desktop Folder* → right-click `Power Timer - Schedule.lnk` → *Pin to taskbar* → verify pinned icon works (no Registry hack).
- [ ] **E2E-HYG-3:** Delete 1 shortcut via `×` button, then click *Remove All* → verify all Power Timer shortcuts deleted and all user-owned Desktop shortcuts untouched.
- [ ] **E2E-HYG-4:** Close app at `Idle` → verify in Task Manager that **0** `CountdownTimer` and **0** child `msedgewebview2.exe` remain (WebView2 idle RAM accepted because zero processes survive exit).
- [ ] **E2E-HYG-5:** Verify `portable.flag` placed beside EXE switches Storage Mode to `Portable (portable.flag)` (`./data`).
- [ ] **E2E-HYG-6:** Verify **Start with Windows** defaults to **OFF**; test toggle ON/OFF and test **Clear Data & Remove Windows Startup**.

---

## C. Signing Baseline & Final Owner Sign-Off
- [ ] **E2E-SIG-1:** Back up `%USERPROFILE%\.power-timer-signing\ed25519_private_seed.hex` to Password Manager + offline encrypted media (see `docs/D-003/signing-baseline.md`).
- [ ] **E2E-SIG-2:** Upload the 64-hex seed to GitHub Secret `POWER_TIMER_SIGNING_PRIVATE_KEY`.
- [ ] **OWNER ACCEPTANCE:** All mandatory E2E items above verified on real Windows hardware → approve merge of `release/v2.0.1-stabilization` into `main` and publishing signed GitHub Release `v2.0.1`.
