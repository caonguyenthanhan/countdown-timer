import { describe, expect, it } from "vitest";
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
  it("has identical keys in both Vietnamese and English dictionaries", () => {
    const viKeys = Object.keys(translations.vi).sort();
    const enKeys = Object.keys(translations.en).sort();
    expect(viKeys).toEqual(enKeys);
  });
});
