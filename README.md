# Power Timer / Countdown Timer 2.0

Lightweight, reliable, **100% offline-first** Windows power management utility built with **Tauri v2 (Rust)** + **Vite / React 18 / TypeScript / Tailwind CSS 3**, styled with the **Quiet Mint** visual baseline.

## Key Features

- **Power Actions:** Shutdown (non-forced default — omits `/f` unless explicitly enabled), Sleep (native Win32 `PowrProf.dll::SetSuspendState`), Restart (non-forced default).
- **Scheduling Modes:** Quick presets (`10m, 15m, 30m, 1h, 1h 30m, 2h`), custom duration (`1–1440 min`), and exact-time scheduling (`HH:MM`).
- **Single Authoritative Timer State:** Rust `TimerEngine` is the single writer; main window, floating mini timer, and System Tray stay synchronized via events.
- **Resilience & Safety:**
  - Verified OS execution (never reports success without verified exit code / Win32 return value).
  - Handles system sleep/resume and clock jumps safely (30s grace pre-warning instead of ambush execution).
  - Atomic session persistence (`%LOCALAPPDATA%\CountdownTimer\session.json`) with safe crash/force-kill recovery.
- **Desktop Ergonomics:** System Tray with live tooltip & quick actions, always-on-top Floating Mini Timer, configurable Pre-Execution Warning, Light/Dark themes (Quiet Mint), EN/VI localization.
- **Offline-First:** Zero cloud, zero telemetry, zero remote fonts or images.

## Development & Verification

```powershell
npm install
npm run check                                      # TypeScript strict check
npm test                                           # Frontend Vitest suite
cargo test --manifest-path src-tauri/Cargo.toml    # Rust authoritative engine & power tests
npm run tauri dev                                  # Run desktop app in dev mode
npm run tauri build                                # Build release .exe + NSIS installer
```

## D-001 Modernization Deliverables

- [01 — Legacy Audit with Code Evidence](docs/D-001/01-legacy-audit.md)
- [02 — Architecture Decision Record (ADR)](docs/D-001/02-adr-architecture.md)
- [03 — Interactive UI Prototype](docs/D-001/03-ui-prototype.html) & [Quiet Mint UI/UX Kit](countdown-timer-ui-kit.html)
- [04 — Implementation & Test Plan](docs/D-001/04-implementation-test-plan.md)
- [06 — Resource Benchmarks & Independent Review Report](docs/D-001/06-benchmarks-and-review.md)
- [Release & Auto-Update Security Guide](docs/D-001/release-guide.md)
