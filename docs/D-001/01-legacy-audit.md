# Deliverable 1 — Legacy Audit with Code Evidence (D-001)

- **Baseline Branch:** `main` (commit `72dfdd0`)
- **Audit Target:** `countdown-timer` v1.0.0 (Next.js 14.0.3 + Electron 28.3.3)
- **Date:** 2026-12-07

---

## 1. Executive Summary

The legacy `countdown-timer` v1.0.0 repository is a v0-generated Next.js 14 static export wrapped in Electron 28. While it successfully builds a 114.9 MB NSIS Windows installer (`dist/Đồng hồ đếm ngược tắt máy Setup 1.0.0.exe`), **the desktop shutdown functionality is completely non-functional end-to-end**, violates Electron security best practices, depends on an external online GIF URL, lacks verified OS execution feedback, and ships ~35 unused npm packages and 45 unused UI components.

---

## 2. Critical Findings & Code Evidence

### F-01 [CRITICAL] Broken Electron ↔ Renderer IPC Bridge (Shutdown Never Executes)
1. **Wrong entry route loaded:** `electron/main.js` (lines 19–25) loads `../out/index.html` (Next.js route `/`, i.e., `app/page.tsx`):
   ```js
   const startUrl = process.env.ELECTRON_START_URL || url.format({
     pathname: path.join(__dirname, '../out/index.html'),
     protocol: 'file:',
     slashes: true
   });
   ```
   In `app/page.tsx` (lines 34–37), timer expiry only triggers a browser alert:
   ```tsx
   } else if (remainingTime === 0) {
     // In a real application, this would trigger the shutdown
     alert("Shutdown would occur now in a desktop application")
   }
   ```
2. **Preload script never attached & IPC handlers missing:** `electron/preload.js` (lines 3–6) exposes `window.electronAPI` via `contextBridge` calling `ipcRenderer.invoke('shutdown-computer', seconds)` and `ipcRenderer.invoke('cancel-shutdown')`. However, `electron/main.js` (lines 12–15) never sets `preload` in `webPreferences`, never imports `ipcMain`, and instead defines `global.shutdownComputer` / `global.cancelShutdown` (lines 48–74). Consequently, `window.electronAPI` in `app/desktop/page.tsx` (lines 57, 103) is always `undefined`.
3. **Orphaned fallback module:** `lib/electron-integration.ts` (lines 4–55) uses `window.require("child_process")` but is never imported anywhere in the project.

### F-02 [CRITICAL] Unverified OS Execution & False-Positive Success Reporting
- `electron/main.js` (lines 54–55) calls asynchronous `exec(command)` without a callback or exit-code check and immediately returns `true`.
- `lib/electron-integration.ts` (lines 15–22) returns `true` synchronously before the `exec` callback executes.
- `app/desktop/page.tsx` (lines 56–62) calls `window.electronAPI.shutdownComputer(1)` without `await` or error handling, then unconditionally executes `setIsShutdownScheduled(true)` — displaying `"Đang tắt máy"` even if the OS command fails or `window.electronAPI` does not exist.
- On the `"Đang tắt máy"` screen (`app/desktop/page.tsx`, lines 132–145), there is **no Cancel button**, trapping the user.

### F-03 [HIGH] Electron Security Anti-Pattern
- `electron/main.js` (lines 12–15) enables `nodeIntegration: true` and `contextIsolation: false`, exposing Node.js directly to renderer content while contradicting `electron/preload.js`'s `contextBridge` design.

### F-04 [HIGH] Fragile Client-Side Timer State (No Authoritative Source, Drift & Sleep/Clock Vulnerability)
- Both `app/page.tsx` (lines 27–42) and `app/desktop/page.tsx` (lines 48–68) decrement React state with `setTimeout(..., 1000)`.
- Timer state lives solely inside the renderer process; closing the window or reloading loses state with no recovery or tray persistence.
- No handling for Windows sleep/resume, NTP/manual system clock jumps, or unexpected process termination.

### F-05 [HIGH] Offline-First Violation
- `app/desktop/page.tsx` (lines 123–128) loads a remote background GIF from `https://hebbkx1anhila5yf.public.blob.vercel-storage.com/background-hGNYoroE8CnMoI2eJwps8W5rPjlbES.gif`. Offline desktop environments suffer broken background requests.

### F-06 [MEDIUM] Severe Resource & Dependency Bloat
- **Installer size:** `dist/Đồng hồ đếm ngược tắt máy Setup 1.0.0.exe` = **120,435,927 bytes (114.86 MB)** (bundled Chromium + Node.js runtime for a single 450×600 timer card).
- **UI component bloat:** 48 shadcn/ui components in `components/ui/`; only 3 (`button.tsx`, `card.tsx`, `dialog.tsx`) are imported.
- **Dependency bloat:** `package.json` includes `recharts`, `framer-motion`, `embla-carousel-react`, `cmdk`, `vaul`, `react-day-picker`, `react-hook-form`, `react-resizable-panels`, `sonner`, `input-otp`, and 28 `@radix-ui/*` packages — ~90% unused.
- **Duplicate/dead files:** `hooks/use-mobile.tsx` and `hooks/use-toast.ts` duplicate `components/ui/use-mobile.tsx` and `components/ui/use-toast.ts`; `styles/globals.css` is unused (`app/layout.tsx` imports `app/globals.css`).

### F-07 [MEDIUM] Missing Core Utility Capabilities
- Only supports preset durations (10m–2h) for Shutdown; no Sleep, Restart, custom duration, or exact-time scheduling.
- No System Tray, no floating mini timer, no pre-execution warning window, no Light/Dark toggle (hardcoded `defaultTheme="dark"`), no EN/VI localization (Vietnamese-only hardcoded strings), no auto-update or signed release pipeline.

---

## 3. Baseline Metrics Snapshot (Legacy v1.0.0)

| Metric | Legacy v1.0.0 Measured Value |
|---|---|
| Windows NSIS Installer Size | **114.86 MB** (120,435,927 bytes) |
| Runtime Engine | Electron 28.3.3 (Chromium + Node.js) |
| `package.json` Direct Dependencies | 48 packages |
| Source Files (`components/ui/*`) | 48 files (only 3 used = 6.25% utilization) |
| Offline-First Compliance | Fail (remote Vercel Blob GIF) |
| Verified OS Shutdown Execution | Fail (broken IPC + unverified `exec`) |
