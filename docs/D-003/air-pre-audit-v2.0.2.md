# AI-r Independent Pre-Implementation Root-Cause Audit — Hotfix `v2.0.2`

- **Auditor:** AI-r (Independent Adversarial Reviewer — Read-Only Audit)
- **Workspace:** `d:\desktop\countdown-timer`
- **Branch / Base Commit:** `hotfix/v2.0.2` @ `5c0d9b4` (`Merge release/v2.0.1-stabilization (2b03613)`)
- **Pinned Runtime Stack Verified (`src-tauri/Cargo.lock`):** `tauri 2.13.0`, `tauri-runtime-wry 2.13.0`, `wry 0.58.2`, `tao 0.38.0`, `@tauri-apps/api ^2.5.0`
- **Evidence Inspected Directly:**
  - Application source files (`src-tauri/src/lib.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src/App.tsx`, `src/components/MiniTimerView.tsx`, `src/components/MainView.tsx`, `src/lib/host.ts`, `src/index.css`, `index.html`, `dist-web/assets/*.css`, `src-tauri/gen/schemas/acl-manifests.json`)
  - Exact compiled Tauri/WRY crate sources in local Cargo registry (`tauri-2.13.0`, `tauri-runtime-wry-2.13.0`, `wry-0.58.2`)
  - Owner Bug 1 screenshot: `C:/Users/LIGHTKING/.gemini/antigravity/brain/1fb8392e-5701-405c-8b86-0e661690a5d2/.user_uploaded/media_1796631174573_559ca241.png`
  - Owner Bug 2 screenshot: `C:/Users/LIGHTKING/.gemini/antigravity/brain/1fb8392e-5701-405c-8b86-0e661690a5d2/.user_uploaded/media_1796631225944_903d25d8.png`
- **Why `v2.0.1` Missed Both Defects:** `docs/D-003/independent-review-v2.0.1.md` only automated Rust unit tests (18 tests), 3 pure-JS helper tests (`src/lib/__tests__/core.test.ts`), and idle-exit `WM_CLOSE` process teardown — **zero live Release Binary UI click-through tests** were executed for Mini Mode toggle or Settings scroll layout.

---

## 1. Bug 1 — Mini Window Stuck as Blank White Rectangle & Unclosable

**Owner Screenshot Verification (`media_1796631174573_559ca241.png`):** Shows a solid bright-white, borderless, Windows-11-rounded `~268×84` rectangle floating always-on-top over desktop icons (VS Code, ETAP, PSCAD), with zero HTML rendered and zero window controls.

### 1.1 Primary Root Cause — Windows WebView2 Re-Entrant Deadlock in Synchronous Command (`CRITICAL`)

- **Locations:**
  - `src-tauri/src/lib.rs:297-300`:
    ```rust
    #[tauri::command]
    fn toggle_mini_window(app: AppHandle) -> bool {
        toggle_mini(&app)
    }
    ```
  - `src-tauri/src/lib.rs:56-76`: `toggle_mini()` synchronously executes `WebviewWindowBuilder::new(app, "mini", ...).visible(true).build()`.
- **Proven Exact Failure Chain (from compiled `tauri 2.13.0` / `tauri-runtime-wry 2.13.0` / `wry 0.58.2`):**
  1. `toggle_mini_window` is declared as a **synchronous** `#[tauri::command]` (missing `async`). In Tauri v2, synchronous commands run inline on the calling IPC thread; on Windows WebView2, IPC callbacks (`WebResourceRequested` at `wry-0.58.2/src/webview2/mod.rs:1151` and `WebMessageReceived`) execute on the **main UI thread**.
  2. `WebviewWindowBuilder::build()` calls `Context::create_window()` (`tauri-runtime-wry-2.13.0/src/lib.rs:305-340`). Because `current_thread().id() == self.main_thread_id`, `send_user_message()` (`tauri-runtime-wry-2.13.0/src/lib.rs:261-278`) bypasses the event queue and invokes `handle_user_message(Message::CreateWindow)` **synchronously on the main thread**.
  3. Inside `fn create_window()` (`tauri-runtime-wry-2.13.0/src/lib.rs:4739-4840`), `tao` creates and immediately displays the native Win32 `HWND` (`.visible(true)`, `.decorations(false)`, `.always_on_top(true)`, `.skip_taskbar(true)` at `src-tauri/src/lib.rs:68-72`) at **line 4739** — **before** WebView2 is created at **line 4819**. That bare Win32 `HWND` paints solid white with Windows 11 rounded corners (matching Bug 1's screenshot verbatim).
  4. Immediately afterward, `create_webview()` enters `wry`'s `create_controller()` (`wry-0.58.2/src/webview2/mod.rs:420-471`), calls `CreateCoreWebView2ControllerWithOptions(...)`, and blocks on `webview2_com::wait_with_pump(rx)?` (**line 470**).
  5. Because this call is **re-entrant inside WebView2's own UI-thread IPC callback**, WebView2 deadlocks (`tauri-2.13.0/src/webview/webview_window.rs:58-59`, `wry#583`: *"On Windows, this function deadlocks when used in a synchronous command and event handlers. You should use `async` commands and separate threads when creating windows."*): `CreateCoreWebView2ControllerCompletedHandler` waits for the outer IPC callback to unwind, which can never unwind while `wait_with_pump(rx)` waits for the handler.
  6. **Why the window becomes completely unclosable:** Because `create_window()` never returns:
     - `windows.0.borrow_mut().insert(window_id, webview)` (`tauri-runtime-wry-2.13.0/src/lib.rs:4165`) is **never executed**.
     - `self.windows_lock().insert(window.label(), window)` (`tauri-2.13.0/src/manager/window.rs:116-117`) is **never executed**.
     - Consequently, `app.get_webview_window("mini")` returns **`None` permanently**. Re-clicking the Mini icon, clicking Tray → `"Toggle Mini Timer"`, or even `prepare_clean_shutdown()` (`src-tauri/src/lib.rs:94-96`) cannot find or destroy the orphaned white `HWND`, which has no titlebar close button (`decorations(false)`), no taskbar entry (`skip_taskbar(true)`), and sits permanently pinned above all windows (`always_on_top(true)`).

### 1.2 Primary Root Cause — Tray Menu `"mini"` Handler Runs Synchronously on Main Thread Holding Menu Mutex (`CRITICAL`)

- **Locations:**
  - `src-tauri/src/lib.rs:377-381`:
    ```rust
    .on_menu_event(|app, event| match event.id.as_ref() {
        "show" => show_main(app),
        "mini" => {
            toggle_mini(app);
        }
    ```
  - Verified in `tauri-2.13.0/src/app.rs:2957-2968`: `EventLoopMessage::MenuEvent` runs directly on the **main event loop thread** **while holding `app_handle.manager.menu.global_event_listeners.lock().unwrap()`**.
- **Defect:** Invoking `WebviewWindowBuilder::build()` synchronously inside `on_menu_event` directly violates Tauri's Windows WebView2 threading contract (`webview_window.rs:58-59`) and pumps Win32 messages via `wait_with_pump(rx)` while holding a non-reentrant `std::sync::Mutex` on `global_event_listeners` (causing deadlock if a menu event re-enters).
- **Required Fix:** Both `toggle_mini_window` (`async fn` command, running on Tokio pool) and the tray `"mini"` handler (spawning off the main thread via `tauri::async_runtime::spawn` / `std::thread::spawn`) MUST execute `WebviewWindowBuilder::build()` **off the main UI thread**, serialized by a toggle guard/lock so rapid double-clicks cannot race two concurrent `WebviewWindowBuilder` calls for label `"mini"` (`WindowLabelAlreadyExists`).

### 1.3 Contributing Root Cause — `MiniTimerView` Has Zero Close-Mini or Escape Affordance (`HIGH`)

Even **after** fixing the WebView2 deadlock so Mini renders cleanly, the user STILL cannot close Mini from inside the Mini window:
- **Locations:**
  - `src/components/MiniTimerView.tsx:43-82`:
    - When `isActive === false` (`idle` — e.g., when Owner accidentally clicked the Mini toggle), the **only** button rendered is `Maximize2` (`lines 72-81`), which calls `host.showMainWindow()` (`src-tauri/src/lib.rs:48-54`) and leaves the Mini window open!
    - When `isActive === true`, the `X` button (`lines 56-69`) calls `host.cancelTimer()` — it cancels the countdown schedule, **not** the Mini window!
    - There is **no Close Mini button** anywhere in `MiniTimerView.tsx`.
    - There is **no `Escape` key handler** (`keydown` listener) to dismiss the Mini window (nor `Ctrl+R`/`F5` reload guard like `MainView.tsx:119-121`).
  - `src/lib/host.ts:181-191`: Only exposes `toggleMiniWindow()` (non-idempotent — rapid double-click on a Close button calling `toggle` would close and immediately re-open Mini!) and `showMainWindow()`. Missing an idempotent `closeMiniWindow()` backed by a `close_mini_window` command.
  - `src-tauri/src/lib.rs:67`: `.inner_size(268.0, 84.0)` is too narrow once a dedicated Close Mini button is added alongside `+5m`, Cancel Timer, and Expand Main (`24px` padding + `~96px` `HH:MM:SS` + `8px` gap + `~148px` for 4 buttons = `~276px` required → recommend `~300.0 x 84.0` so buttons never clip/overflow, plus `overflow-hidden` on `MiniTimerView.tsx:23`).
  - **Button Semantics Hygiene:** Do NOT render two identical `X` icons side-by-side in active mode (one for Cancel Schedule, one for Close Mini). Use a distinct icon/tooltip for Cancel Schedule (e.g., `Ban` / `Square` / `OctagonX` with `aria-label` & `title` `"Hủy lịch"` / `"Cancel Schedule"`) and `X` exclusively for Close Mini (`"Đóng cửa sổ Mini"` / `"Close Mini"`).

### 1.4 Contributing Root Cause — Tauri v2 Capabilities Audit (`MEDIUM`)

- **Locations:** `src-tauri/capabilities/default.json:5-12`, verified against `src-tauri/gen/schemas/acl-manifests.json`:
  - `"windows": ["main", "mini"]` correctly covers `"mini"`.
  - `"core:default"` grants `core:event:default` (`allow-listen` for `timer:state`) and `core:window:default` (**read-only getters ONLY** — verified in `acl-manifests.json`).
  - **Missing Permission:** `"core:window:allow-close"` is **NOT** in `default.json`. While custom app Rust commands (`close_mini_window`) are permitted for local windows without `core:window:allow-close`, adding `"core:window:allow-close"` ensures any frontend `getCurrentWindow().close()` fallback is never denied by Tauri's ACL.

### 1.5 Verified Non-Cause vs Defense-in-Depth Hardening (`WebviewUrl`, `on_window_event`, White Flash, IPC Error Handling)

- **`WebviewUrl::App("index.html?window=mini".into())` Asset Resolution (`src-tauri/src/lib.rs:64`, `src/App.tsx:9-11`):**
  - **Direct Code Verification:** In `tauri 2.13.0`, `manager/webview.rs:485-490` joins `index.html?window=mini` onto `http://tauri.localhost/`, and `protocol/tauri.rs:150-157` strips `?` and `#` before calling `manager.get_asset("/index.html", ...)`. Thus query-string asset lookup is **NOT** the root cause of the blank white screen (the WebView2 deadlock is).
  - **Defense-in-Depth Improvement:** Relying solely on `window.location.search` (`src/App.tsx:9-11`) is brittle across reloads or URL normalization. Switching to clean `WebviewUrl::App("index.html".into())` and detecting Mini via Tauri's authoritative pre-injected window label (`window.__TAURI_INTERNALS__?.metadata?.currentWindow?.label === "mini"` / `getCurrentWindow().label === "mini"`) with `?window=mini` retained as browser-dev fallback eliminates query-string dependence entirely.
- **`on_window_event` for `"mini"` (`src-tauri/src/lib.rs:453-473`):**
  - Verified against `tauri-runtime-wry-2.13.0/src/lib.rs:4446-4465`: `on_window_event` only intercepts `CloseRequested` when `window.label() == "main"`. For `"mini"`, `CloseRequested` (e.g., `Alt+F4` or `win.close()`) closes `"mini"` cleanly and does **NOT** trigger `RunEvent::ExitRequested` even when `"main"` is hidden in the tray, because `"main"` still exists in `windows`.
  - Verified against `tauri-runtime-wry-2.13.0/src/lib.rs:2179-2190`: both `win.close()` and `win.destroy()` enqueue asynchronously via `proxy.send_event(...)`, so `prepare_clean_shutdown()` destroying `"mini"` inside `"main"`'s `CloseRequested` is `RefCell`-safe.
  - Note: in `toggle_mini` (`src-tauri/src/lib.rs:74`), `built.is_ok()` silently swallows `WebviewWindowBuilder::build()` errors instead of returning `Result<bool, String>`.
- **White Flash & Unhandled IPC Rejection (`src-tauri/src/lib.rs:61-73`, `src/App.tsx:17-25,41-50`, `index.html:8`):**
  - `WebviewWindowBuilder` sets `.visible(true)` without `.background_color(...)`, causing WebView2 and the Win32 `HWND` to flash white before React paints. Setting `.background_color(...)` (supported directly on `WebviewWindowBuilder` at `tauri-2.13.0/src/webview/webview_window.rs:1292-1295`) to match the active theme (`#202c27` dark / `#e9f0ec` light) eliminates the white flash.
  - `index.html:8` applies Tailwind utility classes `bg-slate-50 text-slate-900 dark:bg-slate-950 dark:text-slate-50` on `<body>`. Verified in `dist-web/assets/index-*.css` that `@layer utilities` (`bg-slate-50` `#f8fafc`) **overrides** `@layer base { body { background-color: var(--bg); } }` (`src/index.css:41-46`), forcing an initial white flash before JS sets `.dark`, and painting blue-black `#020617` instead of Quiet Mint `#101614` in dark mode.
  - `src/App.tsx:17-25` has no `.catch()` on `host.getState()` / `host.subscribeState()`. A rejected IPC leaves any window permanently frozen on `"Loading..."` with no Escape/close action.
  - `src/components/MiniTimerView.tsx:21`: `host.startDragging()` lacks `.catch(() => {})`.

---

## 2. Bug 2 — Double Nested Scrollbars Inside Settings Frame

**Owner Screenshot Verification (`media_1796631225944_903d25d8.png`):** Clearly shows TWO vertical scrollbars simultaneously in Dark mode inside the `440×640` window:
1. An **outer viewport scrollbar** spanning the entire window height (from `<header>` to `<footer>`) with a ~95% thumb (small ~3–15px overflow).
2. An **inner bright-white scrollbar** inside the Settings `<section>` card with a ~45% thumb, crowding right-aligned text (`"Đóng"` and `"3/4"`).

### 2.1 Primary Root Cause — Unbounded Outer `min-h-screen` + Broken Magic-Number `max-h-[calc(100vh-120px)]` (`CRITICAL`)

- **Locations:**
  - `src-tauri/tauri.conf.json:17-20`: default window `"width": 440, "height": 640`, `"minWidth": 380, "minHeight": 540`.
  - `src/components/MainView.tsx:199-202`:
    ```tsx
    <div className="min-h-screen flex flex-col" ...>
    ```
    Using `min-h-screen` allows the root shell to expand taller than `100vh`, triggering the browser/WebView2 document scrollbar (`html`/`body`).
  - `src/components/MainView.tsx:274`:
    ```tsx
    <main className="flex-1 p-4 flex flex-col gap-3">
    ```
    Adds `32px` vertical padding (`p-4`), lacks `min-h-0`, and is not bounded to viewport height.
  - `src/components/MainView.tsx:327-330`:
    ```tsx
    <section className="rounded-xl border p-4 space-y-4 overflow-y-auto max-h-[calc(100vh-120px)]">
    ```
- **Exact Pixel Arithmetic Reproducing the Screenshot:**
  - `<header>` (`MainView.tsx:204-207`, `py-3` + `32px` buttons + `1px` border): **`~57px`**
  - `<main>` vertical padding (`MainView.tsx:274`, `p-4`): **`32px`**
  - `<footer>` (`MainView.tsx:910-919`, `py-2` + text/icon + `1px` border): **`~34px`**
  - **Total chrome outside `<section>` = `57 + 32 + 34 = ~123px`** (and **`~195px`** whenever `snapshot.notice` or `errorMsg` at `MainView.tsx:276-324` is rendered!).
  - Settings content height is `~780–900px`, so `<section>` hits its full `max-h-[calc(100vh-120px)]` cap AND spawns its own **inner** scrollbar.
  - **Total document height = `123px + (100vh - 120px) = 100vh + 3px`** (and up to `100vh + 75px` with a notice banner, or larger under 125%/150% Windows DPI scaling).
  - That `+3px` to `+75px` excess overflows `<body>` and spawns the **outer** scrollbar (with the ~95% thumb seen in `media_1796631225944_903d25d8.png`), which in turn narrows the viewport by `~17px` and squeezes Settings content horizontally.

### 2.2 Secondary Root Cause — Missing `color-scheme` Causes Bright-White Scrollbar in Dark Mode (`HIGH`)

- **Location:** `src/index.css:5-38`
- **Defect:** Neither `:root, html[data-theme="dark"]` nor `html[data-theme="light"]` sets `color-scheme`. WebView2 defaults to `color-scheme: normal` (light), rendering a stark white light-mode scrollbar track (and light native inputs) inside the Dark-mode Quiet Mint `#18211e` surface — directly visible in Bug 2's screenshot.
- **Required Fix:** Add `color-scheme: dark;` to `:root, html[data-theme="dark"]` and `color-scheme: light;` to `html[data-theme="light"]` in `src/index.css` (plus lock `html, body, #root { height: 100%; overflow: hidden; }`).

### 2.3 Adversarial Regression Check — Main Timer View at `minHeight: 540` & With Notices (`HIGH`)

- **Location:** `src/components/MainView.tsx:681-905` + `src-tauri/tauri.conf.json:20` (`minHeight: 540`).
- **Trap to Avoid:** At `minHeight: 540`, available height between `<header>` (`57px`) and `<footer>` (`34px`) is `449px`, while the Main Timer `<section>` needs `~521px` (and `~600px` with Notice + Pre-Warning banners).
- **Structural Solution (Single-Scroll-Container Architecture):**
  - Lock root shell (`MainView.tsx:200`): `h-screen overflow-hidden flex flex-col` (plus `html, body, #root { height: 100%; overflow: hidden; }` in `src/index.css`).
  - Pin `<header>` (`MainView.tsx:205`) and `<footer>` (`MainView.tsx:911`) with `shrink-0`.
  - Make `<main>` (`MainView.tsx:274`) the **single** scroll container: `flex-1 min-h-0 overflow-y-auto p-4 flex flex-col gap-3`.
  - **Remove** both `overflow-y-auto` and `max-h-[calc(100vh-120px)]` from the Settings `<section>` (`MainView.tsx:328`) so Settings expands cleanly inside `<main>` with **strictly ONE scrollbar**, zero magic-number height subtraction, and no inner-card right-edge text crowding (`"Đóng"` / `"3/4"`).
  - On the Main Timer view: at default `440×640` idle it fits cleanly with **0 scrollbars** (or 1 cleanly if notice banners appear); at `minHeight: 540` `<main>` smoothly scrolls with **1 scrollbar** so the primary CTA button (`Đặt lịch` / `Hủy lịch`) is **never clipped or unreachable**.

---

## 3. Exact Minimal Fix Scope (Strict Hotfix Discipline — Zero New Features)

### Allowed File Changes (Strictly 2 Bugs + Version Metadata Alignment)

| File | Exact Scoped Change |
|---|---|
| `src-tauri/src/lib.rs` | 1. Make `toggle_mini_window` an **`async fn`** command (returns `Result<bool, String>`) and add idempotent `async fn close_mini_window(app: AppHandle) -> Result<(), String>` (registered in `invoke_handler`).<br>2. Offload tray `"mini"` menu handler off the main thread (`tauri::async_runtime::spawn` / `std::thread::spawn`).<br>3. Add concurrency guard (e.g., `Mutex<()>` or `AtomicBool` in `AppState` / static) around mini window open/close to prevent rapid double-click creation races.<br>4. Use `WebviewUrl::App("index.html".into())`, theme-matched `.background_color(...)`, and `.inner_size(300.0, 84.0)` (preventing 4-button clipping).<br>5. Keep `on_window_event` allowing `"mini"` close cleanly without app exit. |
| `src-tauri/capabilities/default.json` | Add `"core:window:allow-close"` to `permissions` for `["main", "mini"]`. |
| `src/lib/host.ts` | Add `closeMiniWindow(): Promise<void>` invoking `"close_mini_window"`; add sync helper `isMiniWindow(): boolean` checking Tauri window label (`__TAURI_INTERNALS__?.metadata?.currentWindow?.label === "mini"`) with `?window=mini` fallback. |
| `src/App.tsx` | Use `host.isMiniWindow()` instead of query-param-only detection; add `.catch()` fallback on `getState()` / `subscribeState()` so UI cannot hang silently on `"Loading..."`; keep Escape-to-close working even if Mini is still loading. |
| `src/components/MiniTimerView.tsx` | Add dedicated Close Mini button (`X` icon, calls `host.closeMiniWindow()`), distinguish Cancel Schedule button icon/tooltip clearly in active mode (e.g., `Ban` / `Square`), add `Escape` key handler to close Mini + `Ctrl+R`/`F5` reload prevention, add `overflow-hidden`, and `.catch(() => {})` on `host.startDragging()`. |
| `src/lib/i18n.ts` | Add EN/VI key pair for Close Mini button aria-label/tooltip (e.g., `closeMini`: `"Đóng Mini"` / `"Close Mini"`), maintaining strict EN/VI key parity. |
| `src/components/MainView.tsx` | Change outer wrapper `min-h-screen` → `h-screen overflow-hidden`; add `shrink-0` to `<header>` and `<footer>`; change `<main>` to `flex-1 min-h-0 overflow-y-auto p-4 flex flex-col gap-3`; remove `overflow-y-auto max-h-[calc(100vh-120px)]` from Settings `<section>`; guard Mini toggle button against double-click while in flight; update footer version label to `v2.0.2` when bumping version. |
| `src/index.css` | Set `color-scheme: dark` on `:root, html[data-theme="dark"]` and `color-scheme: light` on `html[data-theme="light"]`; add `html, body, #root { height: 100%; overflow: hidden; }`. |
| `index.html` | Remove conflicting Tailwind utility color classes (`bg-slate-50 text-slate-900 dark:bg-slate-950 dark:text-slate-50`) from `<body>` so `@layer base` `var(--bg)`/`var(--text)` renders immediately without white flash. |
| `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `package.json` | Version metadata bump `2.0.1` → `2.0.2` (only if targeting `v2.0.2` build; must stay 100% consistent with `MainView.tsx:918`). |
| `src/lib/__tests__/core.test.ts` (and Rust tests in `src-tauri/src/`) | Add targeted regression tests covering new i18n key parity, `isMiniWindow()` label/query detection, and Rust mini-window/config invariants. |

### Strictly Forbidden (Automatic REJECT Triggers for Scope Creep)
- NO changes to `src-tauri/src/timer.rs`, `src-tauri/src/power.rs`, `src-tauri/src/shortcuts.rs`, `src-tauri/src/system.rs`, `src-tauri/src/persistence.rs` (zero power/updater/shortcut refactors).
- NO new features (no custom mini themes, no position persistence, no new settings options, no layout redesign of the Timer screen).
- NO merge to `main`, NO git tag, NO GitHub Release publish prior to AI-r PASS + Owner acceptance.

---

## 4. Mandatory Change Scope ↔ Test Coverage & Post-Hotfix Verification Contract

AI-r will enforce EVERY row below before granting `VERDICT: PASS`. Any unverified modified path = automatic `VERDICT: REJECT`.

### 4.1 Change Scope ↔ Test Coverage Matrix

| Modified Execution Path | Automated Verification Required | Live Compiled Release Binary Verification Required (AI-r Executed) |
|---|---|---|
| `toggle_mini_window` (`async fn`) + `WebviewWindowBuilder` off-main-thread + theme background color | `cargo test` passes (0 warnings); `npm run build` + `npm run tauri build` succeeds (0 warnings) | **LIVE-MINI-1:** Click Mini toggle button in Main header (Idle, Dark mode) → Mini renders **Quiet Mint dark UI** (`--:--:--`, action label, Expand & Close buttons) in `< 2s`, **ZERO blank white hang**, Main window remains responsive. |
| `MiniTimerView` Close button + `close_mini_window` + `Escape` + `Alt+F4` + `core:window:allow-close` | `tsc --noEmit` (0 errors); Vitest EN/VI i18n parity & `isMiniWindow()` unit tests PASS | **LIVE-MINI-2:** Close Mini via (a) Mini's `×` Close button, (b) `Escape` key while Mini focused, (c) clicking Main's Mini toggle again, and (d) `Alt+F4` while Mini focused → Mini closes cleanly every time; Main stays alive; rapid Open → Close → Open (×3) produces **0 errors & 0 stuck windows**. |
| Tray menu `"mini"` handler (off-main-thread spawn) | Code audit confirming non-blocking spawn off main event loop thread | **LIVE-MINI-3:** Trigger Mini open & close cleanly; verify Mini syncs live countdown with Main during active `10m` schedule (`+5m` from Mini updates Main, Cancel Schedule from Mini cancels timer without leaving orphaned Mini, Close Mini while Main hidden in tray does NOT kill app). |
| `MiniTimerView` layout width (`300×84`), active 4-button row, Light & Dark theme, `overflow-hidden` | Visual inspection of compiled Release Binary screenshots | **LIVE-MINI-4:** Capture real Windows screenshots of Mini in **Idle (Dark)**, **Active countdown with 4 buttons (Dark)**, and **Idle/Active (Light)** → confirm zero clipping, zero text truncation, zero scrollbars inside Mini, zero white flash artifact. |
| `MainView` single-scroll shell (`h-screen overflow-hidden`, `<main>` `flex-1 min-h-0 overflow-y-auto`, Settings `<section>` unbound) | DOM/CSS audit verifying zero nested `overflow-y-auto` and zero `max-h-[calc(100vh-...)]` | **LIVE-SET-1:** Open Settings in Release Binary at default `440×640` (Dark & Light) → **strictly 1 vertical scrollbar** (zero outer double scrollbar), `"Đóng"` and `"3/4"` cleanly padded with zero clipping, header & footer stay pinned while scrolling to top and bottom (Uninstall button fully reachable). |
| `src/index.css` `color-scheme: dark/light` + `index.html` body class cleanup | Compiled CSS inspection + live screenshots | **LIVE-SET-2:** Verify Settings scrollbar renders **dark-themed** in Dark mode (no bright-white track) and **light-themed** in Light mode; verify expanded Taskbar Helper inside Settings still has **strictly 1 scrollbar**. |
| Main Timer View regression check at `minHeight: 540` & `440×640` | Live resize verification + screenshot | **LIVE-REG-1:** Resize Release Binary to `380×540` on Main Timer view and Settings view → verify **0 clipped CTA buttons**, **≤ 1 scrollbar**, and clean idle exit (**`0` surviving `countdown-timer` / `msedgewebview2.exe` processes**). |
| Version consistency (`v2.0.2`) & unchanged core guarantees | `cargo test` (all 18+ tests PASS), `npm test` PASS, `git diff --stat` scope check | **LIVE-REG-2:** Confirm footer shows `v2.0.2` matching binary version; confirm **0** unintended diffs outside allowlist and **0** auto-created Desktop shortcuts. |

### 4.2 Mandatory Real Windows Screenshot Artifacts for Post-Hotfix Gate

AI-r will capture and directly inspect real Windows screenshots of the compiled Release Binary (`src-tauri/target/release/countdown-timer.exe`) covering at minimum:
1. `mini-idle-dark.png` — Mini window open in Idle Dark mode (proving rendered UI, Close Mini button visible, not blank white).
2. `mini-active-dark.png` — Mini window open during Active countdown (proving synced timer + all 4 controls unclipped & unambiguous).
3. `mini-light.png` — Mini window in Light mode.
4. `settings-dark-top.png` & `settings-dark-bottom.png` — Settings panel in Dark mode at `440×640` (proving **strictly 1 dark-styled scrollbar**, zero nested scrollbar, pinned header/footer, bottom Uninstall button reachable).
5. `settings-light.png` — Settings panel in Light mode (proving strictly 1 light-styled scrollbar).
6. `main-min-size.png` — Main Timer view at `380×540` minimum size (proving no clipped CTA button and no double scrollbar).

### 4.3 Unconditional Reject Rules
AI-r will issue **`VERDICT: REJECT`** if ANY of the following occurs:
- Any synchronous `WebviewWindowBuilder::build()` remains on the main thread (either in `#[tauri::command]` or in `on_menu_event`).
- Any screenshot shows a blank white Mini window, clipped Mini buttons, two scrollbars in Settings, a bright-white scrollbar in Dark mode, or a clipped CTA at `380×540`.
- Mini cannot be closed via its own Close button, `Escape`, `Alt+F4`, or Main toggle, or rapid toggle leaves an orphan/error.
- Closing Main at Idle leaves `> 0` surviving processes.
- Any out-of-scope file modification or unrequested feature creep appears in `git diff`.
