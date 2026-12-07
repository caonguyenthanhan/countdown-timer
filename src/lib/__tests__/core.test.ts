import { describe, expect, it } from "vitest";
import {
  isTimerLocked,
  resolveDisplayMs,
  resolveHeaderForce,
  resolveRingStatusKey,
  shouldAutoCloseOverlays,
} from "../../components/MainView";
import type { TimerSnapshot } from "../../types/timer";
import { detectMiniWindow } from "../host";
import { translations } from "../i18n";
import { formatHms, parseCustomDurationSeconds } from "../time";

describe("formatHms", () => {
  it("formats milliseconds into HH:MM:SS cleanly", () => {
    expect(formatHms(0)).toBe("00:00:00");
    expect(formatHms(1000)).toBe("00:00:01");
    expect(formatHms(65_000)).toBe("00:01:05");
    expect(formatHms(3_661_000)).toBe("01:01:01");
  });
});

describe("parseCustomDurationSeconds", () => {
  it("validates bounds (1m..24h)", () => {
    expect(parseCustomDurationSeconds(0, 0)).toBeNull();
    expect(parseCustomDurationSeconds(25, 0)).toBeNull();
    expect(parseCustomDurationSeconds(0, 25)).toBe(1500);
    expect(parseCustomDurationSeconds(1, 30)).toBe(5400);
  });
});

describe("i18n EN/VI parity", () => {
  it("has identical keys in both Vietnamese and English dictionaries including closeMini", () => {
    const viKeys = Object.keys(translations.vi).sort();
    const enKeys = Object.keys(translations.en).sort();
    expect(viKeys).toEqual(enKeys);
    expect(translations.vi.closeMini).toBeTruthy();
    expect(translations.en.closeMini).toBeTruthy();
  });
});

describe("detectMiniWindow", () => {
  it("prioritizes Tauri window label and supports query fallback", () => {
    expect(detectMiniWindow("mini", "")).toBe(true);
    expect(detectMiniWindow("main", "?window=mini")).toBe(false);
    expect(detectMiniWindow(null, "?window=mini")).toBe(true);
    expect(detectMiniWindow(null, "")).toBe(false);
  });
});

function makeSnap(overrides: Partial<TimerSnapshot> = {}): TimerSnapshot {
  return {
    status: "idle",
    action: "shutdown",
    mode: null,
    force: false,
    remaining_ms: 0,
    total_ms: 0,
    target_epoch_ms: null,
    warning_seconds: 60,
    notice: null,
    last_receipt: null,
    last_error: null,
    preferences: {
      warning_seconds: 60,
      force_shutdown: false,
      minimize_to_tray: true,
      theme: "dark",
      language: "vi",
    },
    ...overrides,
  };
}

describe("H3 UI safety contracts (RISK-03, RISK-07, RISK-05 UI)", () => {
  it("auto-closes Settings and blocking modals on pre_warning, executing, and failed", () => {
    expect(shouldAutoCloseOverlays("pre_warning")).toBe(true);
    expect(shouldAutoCloseOverlays("executing")).toBe(true);
    expect(shouldAutoCloseOverlays("failed")).toBe(true);
    expect(shouldAutoCloseOverlays("idle")).toBe(false);
    expect(shouldAutoCloseOverlays("scheduled")).toBe(false);
    expect(shouldAutoCloseOverlays("executed")).toBe(false);
  });

  it("displays truthful snapshot.force while scheduled, pre_warning, or executing (RISK-07)", () => {
    // Active forced shutdown even after preferences.force_shutdown toggled OFF
    for (const status of ["scheduled", "pre_warning", "executing"] as const) {
      const snap = makeSnap({
        status,
        force: true,
        preferences: {
          warning_seconds: 60,
          force_shutdown: false,
          minimize_to_tray: true,
          theme: "dark",
          language: "vi",
        },
      });
      expect(resolveHeaderForce(snap)).toBe(true);
    }
    // Idle reflects preferences.force_shutdown
    const idleSnap = makeSnap({
      status: "idle",
      force: false,
      preferences: {
        warning_seconds: 60,
        force_shutdown: true,
        minimize_to_tray: true,
        theme: "dark",
        language: "vi",
      },
    });
    expect(resolveHeaderForce(idleSnap)).toBe(true);
  });

  it("locks controls, displays 00:00:00, and activates statusExecuting/statusExecuted keys (RISK-05 UI)", () => {
    const execSnap = makeSnap({ status: "executing", remaining_ms: 0 });
    expect(isTimerLocked("executing")).toBe(true);
    expect(resolveDisplayMs(execSnap, 1_800_000)).toBe(0);
    expect(resolveRingStatusKey("executing")).toBe("statusExecuting");
    expect(resolveRingStatusKey("executed")).toBe("statusExecuted");
    expect(resolveRingStatusKey("pre_warning")).toBe("statusPreWarning");
    expect(resolveRingStatusKey("failed")).toBe("statusFailed");
    expect(resolveRingStatusKey("idle")).toBe("statusIdle");
  });
});
