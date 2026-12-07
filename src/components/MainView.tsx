import { useEffect, useState } from "react";
import {
  AlertTriangle,
  Clock,
  Globe,
  Moon,
  PictureInPicture2,
  Plus,
  Power,
  RotateCcw,
  Settings,
  Sun,
  X,
} from "lucide-react";
import { host } from "../lib/host";
import { t, type Language } from "../lib/i18n";
import { formatHms, formatLocalTime } from "../lib/time";
import type {
  NoticeKind,
  PowerAction,
  Preferences,
  ShortcutsStatus,
  SystemInfo,
  TimerSnapshot,
  UpdateInfo,
} from "../types/timer";

interface MainViewProps {
  snapshot: TimerSnapshot;
  onSnapshot: (s: TimerSnapshot) => void;
}

const PRESETS = [
  { label: "10m", minutes: 10 },
  { label: "15m", minutes: 15 },
  { label: "30m", minutes: 30 },
  { label: "1h", minutes: 60 },
  { label: "1h 30m", minutes: 90 },
  { label: "2h", minutes: 120 },
];

const ADD_PRESETS = [
  { label: "+5m", seconds: 300 },
  { label: "+10m", seconds: 600 },
  { label: "+15m", seconds: 900 },
  { label: "+30m", seconds: 1800 },
];

const RING_CIRCUMFERENCE = 2 * Math.PI * 100; // 628.32

/** H3 (RISK-03): Auto-close Settings & blocking modals so PreWarning/Executing/Failed cannot be hidden. */
export function shouldAutoCloseOverlays(status: TimerSnapshot["status"]): boolean {
  return status === "pre_warning" || status === "executing" || status === "failed";
}

/** H3 (RISK-07): Display active/executing snapshot.force while locked; preferences.force_shutdown only when unlocked. */
export function resolveHeaderForce(snapshot: TimerSnapshot): boolean {
  return isTimerLocked(snapshot.status) ? snapshot.force : snapshot.preferences.force_shutdown;
}

/** H3 (RISK-05 UI): Lock setup controls & action buttons during Scheduled, PreWarning, AND Executing. */
export function isTimerLocked(status: TimerSnapshot["status"]): boolean {
  return status === "scheduled" || status === "pre_warning" || status === "executing";
}

/** H3 (RISK-05 UI): Show 00:00:00 while Executing instead of setup preview minutes. */
export function resolveDisplayMs(snapshot: TimerSnapshot, setupPreviewMs: number): number {
  if (snapshot.status === "executing") return 0;
  if (snapshot.status === "scheduled" || snapshot.status === "pre_warning") {
    return snapshot.remaining_ms;
  }
  return setupPreviewMs;
}

/** H3 (RISK-05 UI): Activate statusExecuting and statusExecuted i18n keys instead of showing "Ready". */
export function resolveRingStatusKey(
  status: TimerSnapshot["status"]
):
  | "statusPreWarning"
  | "statusExecuting"
  | "statusExecuted"
  | "statusFailed"
  | "statusScheduled"
  | "statusIdle" {
  switch (status) {
    case "pre_warning":
      return "statusPreWarning";
    case "executing":
      return "statusExecuting";
    case "executed":
      return "statusExecuted";
    case "failed":
      return "statusFailed";
    case "scheduled":
      return "statusScheduled";
    default:
      return "statusIdle";
  }
}

function noticeText(lang: Language, kind: NoticeKind): string {
  switch (kind) {
    case "clock_adjusted":
      return t(lang, "noticeClockAdjusted");
    case "sleep_resume_detected":
      return t(lang, "noticeSleepResume");
    case "recovered_from_unexpected_exit":
      return t(lang, "noticeRecovered");
    case "execution_verified":
      return t(lang, "noticeVerified");
    case "execution_failed":
      return t(lang, "noticeFailed");
    case "cancelled":
      return t(lang, "noticeCancelled");
  }
}

export function MainView({ snapshot, onSnapshot }: MainViewProps) {
  const lang: Language = snapshot.preferences.language === "en" ? "en" : "vi";
  const isDark = snapshot.preferences.theme === "dark";
  const isActive = snapshot.status === "scheduled" || snapshot.status === "pre_warning";
  const isExecuting = snapshot.status === "executing";
  const isLocked = isTimerLocked(snapshot.status);
  const isWarn = snapshot.status === "pre_warning";
  const isFailed = snapshot.status === "failed";

  const [selectedAction, setSelectedAction] = useState<PowerAction>(snapshot.action);
  const [scheduleTab, setScheduleTab] = useState<"duration" | "exact">("duration");
  const [selectedMinutes, setSelectedMinutes] = useState<number>(30);
  const [exactTime, setExactTime] = useState("23:30");
  const [showSettings, setShowSettings] = useState(false);
  const [showConfirm, setShowConfirm] = useState(false);
  const [showUninstallConfirm, setShowUninstallConfirm] = useState(false);
  const [miniBusy, setMiniBusy] = useState(false);
  const [sysInfo, setSysInfo] = useState<SystemInfo | null>(null);
  const [shortcutsInfo, setShortcutsInfo] = useState<ShortcutsStatus | null>(null);
  const [selectedShortcuts, setSelectedShortcuts] = useState<Record<string, boolean>>({
    shutdown: true,
    restart: true,
    hibernate: false,
    schedule: true,
  });
  const [taskbarHelper, setTaskbarHelper] = useState(false);
  const [showShortcutPreview, setShowShortcutPreview] = useState(false);
  const [shortcutsBusy, setShortcutsBusy] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateBusy, setUpdateBusy] = useState(false);
  const [updateStatus, setUpdateStatus] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [nowClock, setNowClock] = useState(() => new Date().toLocaleTimeString());

  useEffect(() => {
    if (shouldAutoCloseOverlays(snapshot.status)) {
      setShowSettings(false);
      setShowConfirm(false);
      setShowShortcutPreview(false);
      setShowUninstallConfirm(false);
    }
  }, [snapshot.status]);

  useEffect(() => {
    if (showSettings) {
      host.getSystemInfo().then(setSysInfo).catch(() => {});
      host.getShortcutsStatus().then(setShortcutsInfo).catch(() => {});
    }
  }, [showSettings]);

  useEffect(() => {
    const id = window.setInterval(() => setNowClock(new Date().toLocaleTimeString()), 1000);
    return () => window.clearInterval(id);
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (showShortcutPreview) setShowShortcutPreview(false);
        else if (showUninstallConfirm) setShowUninstallConfirm(false);
        else if (showConfirm) setShowConfirm(false);
        else if (showSettings) setShowSettings(false);
      }
      if ((e.ctrlKey && e.key.toLowerCase() === "r") || e.key === "F5") {
        e.preventDefault();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [showSettings, showConfirm, showShortcutPreview, showUninstallConfirm]);

  const updatePref = async (patch: Partial<Preferences>) => {
    try {
      const next = await host.updatePreferences({ ...snapshot.preferences, ...patch });
      onSnapshot(next);
    } catch (err) {
      setErrorMsg(String(err));
    }
  };

  const setupPreviewMs = (() => {
    if (scheduleTab === "duration") {
      return Number.isFinite(selectedMinutes) && selectedMinutes > 0
        ? selectedMinutes * 60_000
        : 0;
    }
    const [hStr, mStr] = exactTime.split(":");
    const h = Number(hStr);
    const m = Number(mStr);
    if (!Number.isInteger(h) || !Number.isInteger(m)) return 0;
    const target = new Date();
    target.setHours(h, m, 0, 0);
    if (target.getTime() <= Date.now()) target.setDate(target.getDate() + 1);
    return target.getTime() - Date.now();
  })();

  const previewMs = resolveDisplayMs(snapshot, setupPreviewMs);

  const ringOffset = isActive
    ? RING_CIRCUMFERENCE *
      (1 - (snapshot.total_ms > 0 ? snapshot.remaining_ms / snapshot.total_ms : 0))
    : isExecuting || isFailed
    ? RING_CIRCUMFERENCE
    : 0;

  const confirmAndSchedule = async () => {
    setErrorMsg(null);
    setShowConfirm(false);
    try {
      if (scheduleTab === "duration") {
        if (!Number.isInteger(selectedMinutes) || selectedMinutes < 1 || selectedMinutes > 1440) {
          setErrorMsg(
            lang === "vi"
              ? "Thời lượng phải từ 1 đến 1440 phút."
              : "Duration must be between 1 and 1440 minutes."
          );
          return;
        }
        onSnapshot(await host.scheduleDuration(selectedAction, selectedMinutes * 60));
      } else {
        const [hStr, mStr] = exactTime.split(":");
        const h = Number(hStr);
        const m = Number(mStr);
        onSnapshot(await host.scheduleExactTime(selectedAction, h, m));
      }
    } catch (err) {
      setErrorMsg(String(err));
    }
  };

  const actionLabel = (act: PowerAction) =>
    act === "shutdown"
      ? t(lang, "actionShutdown")
      : act === "sleep"
      ? t(lang, "actionSleep")
      : t(lang, "actionRestart");

  const ringStrokeColor = isFailed
    ? "var(--danger)"
    : isWarn || isExecuting
    ? "var(--warn)"
    : "var(--accent)";

  return (
    <div
      className="h-screen overflow-hidden flex flex-col"
      style={{ background: "var(--bg)", color: "var(--text)" }}
    >
      {/* Top Bar */}
      <header
        className="shrink-0 flex items-center justify-between px-4 py-3 border-b"
        style={{ background: "var(--surface)", borderColor: "var(--line)" }}
      >
        <div className="flex items-center gap-2 min-w-0">
          <span
            className="w-7 h-7 rounded-lg border flex items-center justify-center shrink-0"
            style={{ borderColor: "var(--line)", color: "var(--accent)" }}
          >
            <Power className="w-4 h-4" />
          </span>
          <div className="min-w-0">
            <h1 className="text-sm font-semibold truncate leading-tight">
              {t(lang, "appTitle")}
            </h1>
            <p className="text-[11px] leading-tight" style={{ color: "var(--muted)" }}>
              {resolveHeaderForce(snapshot)
                ? t(lang, "forcedBadge")
                : t(lang, "nonForcedBadge")}
            </p>
          </div>
        </div>

        <div className="flex items-center gap-1.5">
          <button
            type="button"
            disabled={miniBusy}
            onClick={async () => {
              if (miniBusy) return;
              setMiniBusy(true);
              try {
                await host.toggleMiniWindow();
              } catch (err) {
                setErrorMsg(String(err));
              } finally {
                setMiniBusy(false);
              }
            }}
            aria-label={t(lang, "miniToggle")}
            title={t(lang, "miniToggle")}
            className="w-8 h-8 rounded-lg border flex items-center justify-center transition disabled:opacity-50"
            style={{ background: "var(--raised)", borderColor: "var(--line)" }}
          >
            <PictureInPicture2 className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={() => updatePref({ language: lang === "vi" ? "en" : "vi" })}
            aria-label={t(lang, "langLabel")}
            className="h-8 px-2 rounded-lg border flex items-center gap-1 text-xs font-semibold transition"
            style={{ background: "var(--raised)", borderColor: "var(--line)" }}
          >
            <Globe className="w-3.5 h-3.5" />
            {lang.toUpperCase()}
          </button>
          <button
            type="button"
            onClick={() => updatePref({ theme: isDark ? "light" : "dark" })}
            aria-label={t(lang, "themeLabel")}
            className="w-8 h-8 rounded-lg border flex items-center justify-center transition"
            style={{ background: "var(--raised)", borderColor: "var(--line)" }}
          >
            {isDark ? <Sun className="w-4 h-4" /> : <Moon className="w-4 h-4" />}
          </button>
          <button
            type="button"
            disabled={isExecuting}
            onClick={() => setShowSettings((v) => !v)}
            aria-label={t(lang, "settingsTitle")}
            className="w-8 h-8 rounded-lg border flex items-center justify-center transition disabled:opacity-45"
            style={{
              background: showSettings ? "var(--accent-soft)" : "var(--raised)",
              borderColor: showSettings ? "var(--accent)" : "var(--line)",
              color: showSettings ? "var(--accent)" : "var(--text)",
            }}
          >
            <Settings className="w-4 h-4" />
          </button>
        </div>
      </header>

      {/* Main Content (Single Scroll Container) */}
      <main className="flex-1 min-h-0 overflow-y-auto p-4 flex flex-col gap-3">
        {/* Notices */}
        {snapshot.notice && (
          <div
            role="status"
            className="px-3 py-2.5 rounded-lg border text-xs flex items-start justify-between gap-2"
            style={{
              background: "var(--surface)",
              borderColor:
                snapshot.notice.kind === "execution_failed"
                  ? "var(--danger)"
                  : snapshot.notice.kind === "execution_verified"
                  ? "var(--ok)"
                  : "var(--warn)",
              color:
                snapshot.notice.kind === "execution_failed"
                  ? "var(--danger)"
                  : snapshot.notice.kind === "execution_verified"
                  ? "var(--ok)"
                  : "var(--warn)",
            }}
          >
            <div className="space-y-0.5">
              <p className="font-semibold">{noticeText(lang, snapshot.notice.kind)}</p>
              {snapshot.notice.detail && (
                <p className="font-mono-tabular opacity-90 break-all">{snapshot.notice.detail}</p>
              )}
            </div>
            <button
              type="button"
              onClick={async () => onSnapshot(await host.dismissNotice())}
              aria-label={t(lang, "dismiss")}
              className="p-0.5 rounded shrink-0"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        )}

        {errorMsg && (
          <div
            className="px-3 py-2 rounded-lg border text-xs"
            style={{
              background: "var(--surface)",
              borderColor: "var(--danger)",
              color: "var(--danger)",
            }}
          >
            {errorMsg}
          </div>
        )}

        {showSettings ? (
          <section
            className="rounded-xl border p-4 space-y-4 shrink-0"
            style={{ background: "var(--surface)", borderColor: "var(--line)" }}
          >
            <div
              className="flex items-center justify-between pb-2 border-b"
              style={{ borderColor: "var(--line)" }}
            >
              <h2 className="text-sm font-semibold">{t(lang, "settingsTitle")}</h2>
              <button
                type="button"
                onClick={() => setShowSettings(false)}
                className="text-xs font-semibold"
                style={{ color: "var(--accent)" }}
              >
                {t(lang, "close")}
              </button>
            </div>

            <div>
              <label
                className="text-[11px] font-semibold uppercase tracking-wider block mb-1.5"
                style={{ color: "var(--muted)" }}
              >
                {t(lang, "warningLeadLabel")}
              </label>
              <div className="grid grid-cols-4 gap-2">
                {[15, 30, 60, 120].map((sec) => {
                  const selected = snapshot.preferences.warning_seconds === sec;
                  return (
                    <button
                      key={sec}
                      type="button"
                      onClick={() => updatePref({ warning_seconds: sec })}
                      className="py-2 rounded-lg text-xs font-semibold border transition"
                      style={{
                        background: selected ? "var(--accent-soft)" : "var(--raised)",
                        borderColor: selected ? "var(--accent)" : "var(--line)",
                        color: selected ? "var(--accent)" : "var(--text)",
                      }}
                    >
                      {sec}s
                    </button>
                  );
                })}
              </div>
            </div>

            <label className="flex items-start gap-2.5 cursor-pointer">
              <input
                type="checkbox"
                checked={snapshot.preferences.force_shutdown}
                onChange={(e) => updatePref({ force_shutdown: e.target.checked })}
                className="mt-0.5"
              />
              <div>
                <div className="text-xs font-semibold">{t(lang, "forceToggleLabel")}</div>
                <div className="text-xs" style={{ color: "var(--muted)" }}>
                  {t(lang, "forceToggleHint")}
                </div>
              </div>
            </label>

            <label className="flex items-start gap-2.5 cursor-pointer">
              <input
                type="checkbox"
                checked={snapshot.preferences.minimize_to_tray}
                onChange={(e) => updatePref({ minimize_to_tray: e.target.checked })}
                className="mt-0.5"
              />
              <div className="text-xs font-semibold">{t(lang, "trayToggleLabel")}</div>
            </label>

            <label className="flex items-start gap-2.5 cursor-pointer">
              <input
                type="checkbox"
                checked={sysInfo?.startup_enabled ?? false}
                onChange={async (e) => {
                  try {
                    const next = await host.setStartup(e.target.checked);
                    setSysInfo((prev) => (prev ? { ...prev, startup_enabled: next } : prev));
                  } catch (err) {
                    setErrorMsg(String(err));
                  }
                }}
                className="mt-0.5"
              />
              <div className="text-xs font-semibold">{t(lang, "startupToggleLabel")}</div>
            </label>

            {sysInfo && (
              <div
                className="p-2.5 rounded-lg border text-[11px] space-y-1"
                style={{ background: "var(--bg)", borderColor: "var(--line)", color: "var(--muted)" }}
              >
                <div className="flex justify-between">
                  <span>{t(lang, "portableModeLabel")}</span>
                  <span className="font-semibold" style={{ color: "var(--accent)" }}>
                    {sysInfo.is_portable ? t(lang, "modePortable") : t(lang, "modeStandalone")}
                  </span>
                </div>
                <div className="font-mono-tabular truncate" title={sysInfo.data_dir}>
                  {sysInfo.data_dir}
                </div>
              </div>
            )}

            <div className="pt-2 border-t space-y-2.5" style={{ borderColor: "var(--line)" }}>
              <div className="flex items-center justify-between">
                <span className="text-xs font-semibold">{t(lang, "shortcutsTitle")}</span>
                {shortcutsInfo && (
                  <span className="text-[11px] font-mono-tabular" style={{ color: "var(--accent)" }}>
                    {shortcutsInfo.installed_count}/
                    {shortcutsInfo.hibernate_available ? 4 : 3}
                  </span>
                )}
              </div>

              <div className="space-y-1.5">
                {(shortcutsInfo?.items ?? []).map((item) => {
                  const checked = !!selectedShortcuts[item.id] && item.available;
                  return (
                    <div
                      key={item.id}
                      className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg border text-xs"
                      style={{ background: "var(--bg)", borderColor: "var(--line)" }}
                    >
                      <label className="flex items-center gap-2 min-w-0 cursor-pointer flex-1">
                        <input
                          type="checkbox"
                          disabled={!item.available}
                          checked={checked}
                          onChange={(e) =>
                            setSelectedShortcuts((prev) => ({
                              ...prev,
                              [item.id]: e.target.checked,
                            }))
                          }
                        />
                        <span
                          className="w-2.5 h-2.5 rounded-full shrink-0"
                          style={{ background: item.accent_color }}
                        />
                        <div className="min-w-0">
                          <div className="font-semibold capitalize truncate">{item.id}</div>
                          <div
                            className="text-[10px] font-mono-tabular truncate"
                            style={{ color: "var(--muted)" }}
                          >
                            {item.command_preview}
                          </div>
                        </div>
                      </label>

                      <div className="flex items-center gap-1.5 shrink-0">
                        {item.exists && item.managed && (
                          <>
                            <span
                              className="text-[10px] font-semibold"
                              style={{ color: "var(--ok)" }}
                            >
                              {t(lang, "shortcutInstalled")}
                            </span>
                            <button
                              type="button"
                              disabled={shortcutsBusy}
                              aria-label={t(lang, "removeOne")}
                              title={t(lang, "removeOne")}
                              onClick={async () => {
                                setShortcutsBusy(true);
                                setErrorMsg(null);
                                try {
                                  setShortcutsInfo(await host.removeSingleShortcut(item.id));
                                } catch (err) {
                                  setErrorMsg(String(err));
                                } finally {
                                  setShortcutsBusy(false);
                                }
                              }}
                              className="p-1 rounded border"
                              style={{ borderColor: "var(--danger)", color: "var(--danger)" }}
                            >
                              <X className="w-3 h-3" />
                            </button>
                          </>
                        )}
                        {item.exists && !item.managed && (
                          <span className="text-[10px]" style={{ color: "var(--warn)" }}>
                            {t(lang, "shortcutExternal")}
                          </span>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>

              <label className="flex items-start gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={taskbarHelper}
                  onChange={(e) => setTaskbarHelper(e.target.checked)}
                  className="mt-0.5"
                />
                <span className="text-[11px]" style={{ color: "var(--muted)" }}>
                  {t(lang, "taskbarGuideToggle")}
                </span>
              </label>

              {taskbarHelper && (
                <div
                  className="p-2.5 rounded-lg border text-[11px] space-y-2"
                  style={{ background: "var(--bg)", borderColor: "var(--line)", color: "var(--muted)" }}
                >
                  <p>{t(lang, "taskbarGuideSteps")}</p>
                  <button
                    type="button"
                    onClick={() => host.openDesktopFolder()}
                    className="px-2.5 py-1 rounded border text-[11px] font-semibold"
                    style={{ background: "var(--raised)", borderColor: "var(--line)", color: "var(--text)" }}
                  >
                    {t(lang, "openDesktopFolderBtn")}
                  </button>
                </div>
              )}

              <div className="grid grid-cols-2 gap-2">
                <button
                  type="button"
                  disabled={
                    shortcutsBusy ||
                    !(shortcutsInfo?.items ?? []).some(
                      (i) => i.available && selectedShortcuts[i.id]
                    )
                  }
                  onClick={() => setShowShortcutPreview(true)}
                  className="py-2 rounded-lg text-xs font-semibold border transition disabled:opacity-50"
                  style={{
                    background: "var(--accent-soft)",
                    borderColor: "var(--accent)",
                    color: "var(--accent)",
                  }}
                >
                  {t(lang, "createShortcutsBtn")}
                </button>
                <button
                  type="button"
                  disabled={shortcutsBusy || (shortcutsInfo?.installed_count ?? 0) === 0}
                  onClick={async () => {
                    setShortcutsBusy(true);
                    setErrorMsg(null);
                    try {
                      setShortcutsInfo(await host.removeQuickShortcuts());
                    } catch (err) {
                      setErrorMsg(String(err));
                    } finally {
                      setShortcutsBusy(false);
                    }
                  }}
                  className="py-2 rounded-lg text-xs font-semibold border transition disabled:opacity-50"
                  style={{ background: "var(--raised)", borderColor: "var(--line)" }}
                >
                  {t(lang, "removeShortcutsBtn")}
                </button>
              </div>
              <p className="text-[11px]" style={{ color: "var(--muted)" }}>
                {t(lang, "shortcutsHint")}
              </p>
              {shortcutsInfo && !shortcutsInfo.hibernate_available && (
                <p className="text-[11px]" style={{ color: "var(--warn)" }}>
                  {t(lang, "hibernateUnavailable")}
                </p>
              )}
            </div>

            <div className="pt-2 border-t space-y-2" style={{ borderColor: "var(--line)" }}>
              <button
                type="button"
                disabled={updateBusy}
                onClick={async () => {
                  setUpdateBusy(true);
                  setUpdateStatus(null);
                  try {
                    const info = await host.checkForUpdate();
                    setUpdateInfo(info);
                    if (!info.update_available) {
                      setUpdateStatus(t(lang, "upToDateMsg"));
                    }
                  } catch (err) {
                    setUpdateStatus(String(err));
                  } finally {
                    setUpdateBusy(false);
                  }
                }}
                className="w-full py-2 rounded-lg text-xs font-semibold border transition disabled:opacity-50"
                style={{ background: "var(--raised)", borderColor: "var(--line)" }}
              >
                {updateBusy ? t(lang, "updatingBtn") : t(lang, "updateBtn")}
              </button>

              {updateInfo?.update_available &&
                updateInfo.download_url &&
                updateInfo.checksums_url &&
                updateInfo.signature_url &&
                updateInfo.asset_name && (
                  <button
                    type="button"
                    disabled={updateBusy}
                    onClick={async () => {
                      setUpdateBusy(true);
                      try {
                        await host.applyVerifiedUpdate(
                          updateInfo.download_url!,
                          updateInfo.checksums_url!,
                          updateInfo.signature_url!,
                          updateInfo.asset_name!
                        );
                      } catch (err) {
                        setUpdateStatus(String(err));
                        setUpdateBusy(false);
                      }
                    }}
                    className="w-full py-2 rounded-lg text-xs font-semibold border transition"
                    style={{
                      background: "var(--accent)",
                      color: "var(--accent-ink)",
                      borderColor: "var(--accent)",
                    }}
                  >
                    {t(lang, "installUpdateBtn")} (v{updateInfo.latest_version})
                  </button>
                )}

              {updateStatus && (
                <p className="text-[11px]" style={{ color: "var(--muted)" }}>
                  {updateStatus}
                </p>
              )}

              <button
                type="button"
                onClick={() => setShowUninstallConfirm(true)}
                className="w-full py-2 rounded-lg text-xs font-semibold border transition"
                style={{
                  background: "var(--raised)",
                  borderColor: "var(--danger)",
                  color: "var(--danger)",
                }}
              >
                {t(lang, "uninstallBtn")}
              </button>
            </div>
          </section>
        ) : (
          <section
            className="rounded-xl border p-4 flex-1 flex flex-col justify-between gap-3"
            style={{ background: "var(--surface)", borderColor: "var(--line)" }}
          >
            {/* 1. Action Segmented Control */}
            <div
              className="grid grid-cols-3 gap-1 p-1 rounded-lg border"
              style={{ background: "var(--bg)", borderColor: "var(--line)" }}
            >
              {(
                [
                  { id: "shutdown", Icon: Power },
                  { id: "sleep", Icon: Moon },
                  { id: "restart", Icon: RotateCcw },
                ] as const
              ).map(({ id, Icon }) => {
                const activeBtn = (isLocked ? snapshot.action : selectedAction) === id;
                return (
                  <button
                    key={id}
                    type="button"
                    disabled={isLocked}
                    onClick={() => setSelectedAction(id)}
                    aria-pressed={activeBtn}
                    className="flex items-center justify-center gap-1.5 py-2 px-1 rounded-md text-xs font-semibold border transition disabled:opacity-55"
                    style={{
                      background: activeBtn ? "var(--raised)" : "transparent",
                      borderColor: activeBtn ? "var(--line)" : "transparent",
                      color: activeBtn ? "var(--accent)" : "var(--muted)",
                    }}
                  >
                    <Icon className="w-3.5 h-3.5 shrink-0" />
                    <span className="truncate">{actionLabel(id)}</span>
                  </button>
                );
              })}
            </div>

            {/* 2. Focal Point: Circular Countdown Ring */}
            <div className="relative w-48 h-48 mx-auto grid place-items-center">
              <svg viewBox="0 0 220 220" className="absolute inset-0 w-full h-full -rotate-90">
                <circle
                  cx="110"
                  cy="110"
                  r="100"
                  fill="none"
                  stroke="var(--line)"
                  strokeWidth="4"
                />
                <circle
                  cx="110"
                  cy="110"
                  r="100"
                  fill="none"
                  stroke={ringStrokeColor}
                  strokeWidth="4"
                  strokeLinecap="round"
                  strokeDasharray={RING_CIRCUMFERENCE}
                  strokeDashoffset={ringOffset}
                  style={{ transition: "stroke-dashoffset 0.25s linear" }}
                />
              </svg>
              <div className="text-center z-10 px-2">
                <div
                  className="text-[10px] uppercase tracking-widest"
                  style={{ color: "var(--muted)" }}
                >
                  {isLocked
                    ? actionLabel(snapshot.action)
                    : scheduleTab === "exact"
                    ? t(lang, "modeExact")
                    : t(lang, "modeDuration")}
                </div>
                <div className="font-mono-tabular text-3xl font-semibold tracking-tight my-0.5">
                  {formatHms(previewMs)}
                </div>
                <div className="text-xs font-medium" style={{ color: ringStrokeColor }}>
                  {snapshot.status === "scheduled" && snapshot.target_epoch_ms
                    ? `${t(lang, "targetPrefix")} ${formatLocalTime(snapshot.target_epoch_ms)}`
                    : t(lang, resolveRingStatusKey(snapshot.status))}
                </div>
              </div>
            </div>

            {/* 3. Pre-Warning Banner */}
            {isWarn && (
              <div
                role="alert"
                className="px-3 py-2 rounded-lg border text-xs flex items-center gap-2"
                style={{ borderColor: "var(--warn)", color: "var(--warn)" }}
              >
                <AlertTriangle className="w-4 h-4 shrink-0" />
                <span>{t(lang, "preWarningBody")}</span>
              </div>
            )}

            {/* 4. Schedule Controls, Locked Executing Card, or Active Extend Controls */}
            {!isLocked ? (
              <div className="space-y-3">
                <div
                  className="flex border-b"
                  style={{ borderColor: "var(--line)" }}
                >
                  {(["duration", "exact"] as const).map((tab) => {
                    const activeTab = scheduleTab === tab;
                    return (
                      <button
                        key={tab}
                        type="button"
                        onClick={() => setScheduleTab(tab)}
                        className="flex-1 py-2 text-xs font-semibold border-b-2 transition"
                        style={{
                          borderColor: activeTab ? "var(--accent)" : "transparent",
                          color: activeTab ? "var(--accent)" : "var(--muted)",
                        }}
                      >
                        {tab === "duration" ? t(lang, "modeDuration") : t(lang, "modeExact")}
                      </button>
                    );
                  })}
                </div>

                {scheduleTab === "duration" ? (
                  <div className="space-y-2.5">
                    <div className="grid grid-cols-3 gap-2">
                      {PRESETS.map((p) => {
                        const sel = selectedMinutes === p.minutes;
                        return (
                          <button
                            key={p.minutes}
                            type="button"
                            onClick={() => setSelectedMinutes(p.minutes)}
                            className="py-2 rounded-lg text-xs font-semibold border transition"
                            style={{
                              background: sel ? "var(--accent-soft)" : "var(--raised)",
                              borderColor: sel ? "var(--accent)" : "var(--line)",
                              color: sel ? "var(--accent)" : "var(--text)",
                            }}
                          >
                            {p.label}
                          </button>
                        );
                      })}
                    </div>
                    <div className="flex items-center justify-between gap-2">
                      <label className="text-xs" style={{ color: "var(--muted)" }}>
                        {t(lang, "customLabel")} (min)
                      </label>
                      <input
                        type="number"
                        min={1}
                        max={1440}
                        value={selectedMinutes}
                        onChange={(e) => setSelectedMinutes(Number(e.target.value))}
                        className="w-24 px-2.5 py-1.5 rounded-lg border text-sm font-mono-tabular"
                        style={{ background: "var(--bg)", borderColor: "var(--line)" }}
                      />
                    </div>
                  </div>
                ) : (
                  <div className="flex items-center justify-between gap-2 py-2">
                    <label className="text-xs" style={{ color: "var(--muted)" }}>
                      {t(lang, "exactLabel")}
                    </label>
                    <input
                      type="time"
                      value={exactTime}
                      onChange={(e) => setExactTime(e.target.value)}
                      className="w-32 px-2.5 py-1.5 rounded-lg border text-sm font-mono-tabular"
                      style={{ background: "var(--bg)", borderColor: "var(--line)" }}
                    />
                  </div>
                )}

                <button
                  type="button"
                  onClick={() => setShowConfirm(true)}
                  disabled={previewMs <= 0}
                  className="w-full py-2.5 rounded-lg text-sm font-semibold border transition disabled:opacity-50"
                  style={{
                    background: "var(--accent)",
                    color: "var(--accent-ink)",
                    borderColor: "var(--accent)",
                  }}
                >
                  {t(lang, "scheduleBtn")} • {actionLabel(selectedAction)}
                </button>
              </div>
            ) : isExecuting ? (
              <div
                role="status"
                className="px-3 py-3 rounded-lg border text-xs font-semibold text-center"
                style={{
                  background: "var(--raised)",
                  borderColor: "var(--warn)",
                  color: "var(--warn)",
                }}
              >
                {t(lang, "statusExecuting")}
              </div>
            ) : (
              <div className="space-y-2.5">
                <div className="grid grid-cols-4 gap-2">
                  {ADD_PRESETS.map((p) => (
                    <button
                      key={p.seconds}
                      type="button"
                      onClick={async () => onSnapshot(await host.addTime(p.seconds))}
                      className="py-2 rounded-lg text-xs font-semibold border flex items-center justify-center gap-0.5 transition"
                      style={{ background: "var(--raised)", borderColor: "var(--line)" }}
                    >
                      <Plus className="w-3 h-3" />
                      {p.label.slice(1)}
                    </button>
                  ))}
                </div>
                <button
                  type="button"
                  onClick={async () => onSnapshot(await host.cancelTimer())}
                  className="w-full py-2.5 rounded-lg text-sm font-semibold border transition"
                  style={{
                    background: "var(--raised)",
                    borderColor: "var(--danger)",
                    color: "var(--danger)",
                  }}
                >
                  {t(lang, "cancelBtn")}
                </button>
              </div>
            )}
          </section>
        )}
      </main>

      {/* Footer */}
      <footer
        className="shrink-0 px-4 py-2 border-t flex items-center justify-between text-[11px]"
        style={{ background: "var(--surface)", borderColor: "var(--line)", color: "var(--muted)" }}
      >
        <span className="flex items-center gap-1.5 font-mono-tabular">
          <Clock className="w-3.5 h-3.5" />
          {nowClock}
        </span>
        <span>v2.0.4 • {t(lang, "offlineFooter")}</span>
      </footer>

      {/* Confirmation Dialog */}
      {showConfirm && (
        <div
          role="dialog"
          aria-modal="true"
          className="fixed inset-0 z-50 flex items-center justify-center p-4"
          style={{ background: "rgba(0,0,0,0.6)" }}
        >
          <div
            className="w-full max-w-xs rounded-xl border p-5 space-y-4"
            style={{ background: "var(--surface)", borderColor: "var(--line)" }}
          >
            <h3 className="text-base font-semibold">
              {t(lang, "scheduleBtn")} {actionLabel(selectedAction)}?
            </h3>
            <p className="text-xs leading-relaxed" style={{ color: "var(--muted)" }}>
              {formatHms(previewMs)} •{" "}
              {snapshot.preferences.force_shutdown
                ? t(lang, "forcedBadge")
                : t(lang, "nonForcedBadge")}
            </p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowConfirm(false)}
                className="px-3 py-1.5 rounded-lg text-xs font-semibold border"
                style={{ background: "var(--raised)", borderColor: "var(--line)" }}
              >
                {t(lang, "close")}
              </button>
              <button
                type="button"
                onClick={confirmAndSchedule}
                className="px-3.5 py-1.5 rounded-lg text-xs font-semibold border"
                style={{
                  background: "var(--accent)",
                  color: "var(--accent-ink)",
                  borderColor: "var(--accent)",
                }}
              >
                {t(lang, "startBtn")}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Shortcut Preview Dialog */}
      {showShortcutPreview && shortcutsInfo && (
        <div
          role="dialog"
          aria-modal="true"
          className="fixed inset-0 z-50 flex items-center justify-center p-4"
          style={{ background: "rgba(0,0,0,0.6)" }}
        >
          <div
            className="w-full max-w-sm rounded-xl border p-5 space-y-3"
            style={{ background: "var(--surface)", borderColor: "var(--line)" }}
          >
            <h3 className="text-sm font-semibold">{t(lang, "previewShortcutsTitle")}</h3>
            <p className="text-[11px] font-mono-tabular break-all" style={{ color: "var(--muted)" }}>
              {shortcutsInfo.desktop_dir}
            </p>
            <div className="space-y-1.5">
              {shortcutsInfo.items
                .filter((i) => i.available && selectedShortcuts[i.id])
                .map((item) => (
                  <div
                    key={item.id}
                    className="p-2 rounded-lg border text-xs flex items-center gap-2"
                    style={{ background: "var(--bg)", borderColor: "var(--line)" }}
                  >
                    <span
                      className="w-2.5 h-2.5 rounded-full shrink-0"
                      style={{ background: item.accent_color }}
                    />
                    <div className="min-w-0">
                      <div className="font-semibold truncate">{item.file_name}</div>
                      <div
                        className="text-[10px] font-mono-tabular truncate"
                        style={{ color: "var(--muted)" }}
                      >
                        {item.command_preview}
                      </div>
                    </div>
                  </div>
                ))}
            </div>
            <div className="flex justify-end gap-2 pt-2">
              <button
                type="button"
                onClick={() => setShowShortcutPreview(false)}
                className="px-3 py-1.5 rounded-lg text-xs font-semibold border"
                style={{ background: "var(--raised)", borderColor: "var(--line)" }}
              >
                {t(lang, "close")}
              </button>
              <button
                type="button"
                disabled={shortcutsBusy}
                onClick={async () => {
                  const ids = shortcutsInfo.items
                    .filter((i) => i.available && selectedShortcuts[i.id])
                    .map((i) => i.id);
                  setShortcutsBusy(true);
                  setShowShortcutPreview(false);
                  setErrorMsg(null);
                  try {
                    setShortcutsInfo(await host.applyQuickShortcuts(ids));
                  } catch (err) {
                    setErrorMsg(String(err));
                  } finally {
                    setShortcutsBusy(false);
                  }
                }}
                className="px-3.5 py-1.5 rounded-lg text-xs font-semibold border"
                style={{
                  background: "var(--accent)",
                  color: "var(--accent-ink)",
                  borderColor: "var(--accent)",
                }}
              >
                {t(lang, "applyShortcutsBtn")}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Uninstall / Clean Data Confirmation Dialog */}
      {showUninstallConfirm && (
        <div
          role="dialog"
          aria-modal="true"
          className="fixed inset-0 z-50 flex items-center justify-center p-4"
          style={{ background: "rgba(0,0,0,0.6)" }}
        >
          <div
            className="w-full max-w-xs rounded-xl border p-5 space-y-4"
            style={{ background: "var(--surface)", borderColor: "var(--line)" }}
          >
            <h3 className="text-base font-semibold" style={{ color: "var(--danger)" }}>
              {t(lang, "uninstallBtn")}
            </h3>
            <p className="text-xs leading-relaxed" style={{ color: "var(--muted)" }}>
              {t(lang, "uninstallConfirm")}
            </p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowUninstallConfirm(false)}
                className="px-3 py-1.5 rounded-lg text-xs font-semibold border"
                style={{ background: "var(--raised)", borderColor: "var(--line)" }}
              >
                {t(lang, "close")}
              </button>
              <button
                type="button"
                onClick={async () => {
                  try {
                    await host.uninstallAndCleanExit();
                  } catch (err) {
                    setShowUninstallConfirm(false);
                    setErrorMsg(String(err));
                  }
                }}
                className="px-3.5 py-1.5 rounded-lg text-xs font-semibold border"
                style={{
                  background: "var(--raised)",
                  borderColor: "var(--danger)",
                  color: "var(--danger)",
                }}
              >
                {t(lang, "uninstallBtn")}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
