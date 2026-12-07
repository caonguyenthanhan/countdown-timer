import { useEffect } from "react";
import { Ban, Maximize2, Plus, Power, X } from "lucide-react";
import { host } from "../lib/host";
import { t, type Language } from "../lib/i18n";
import { formatHms } from "../lib/time";
import type { TimerSnapshot } from "../types/timer";

interface MiniTimerViewProps {
  snapshot: TimerSnapshot;
  onSnapshot: (s: TimerSnapshot) => void;
}

export function MiniTimerView({ snapshot, onSnapshot }: MiniTimerViewProps) {
  const lang: Language = snapshot.preferences.language === "en" ? "en" : "vi";
  const isActive = snapshot.status === "scheduled" || snapshot.status === "pre_warning";
  const isWarn = snapshot.status === "pre_warning";

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        host.closeMiniWindow().catch(() => {});
      }
      if ((e.ctrlKey && e.key.toLowerCase() === "r") || e.key === "F5") {
        e.preventDefault();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  return (
    <div
      onMouseDown={(e) => {
        if ((e.target as HTMLElement).closest("button")) return;
        host.startDragging().catch(() => {});
      }}
      className="h-screen w-screen overflow-hidden px-3 py-2 flex items-center justify-between gap-2 border rounded-lg cursor-move"
      style={{
        background: "var(--raised)",
        borderColor: isWarn ? "var(--warn)" : "var(--line)",
        color: "var(--text)",
      }}
    >
      <div className="min-w-0">
        <div
          className="flex items-center gap-1 text-[10px] font-semibold uppercase tracking-wider"
          style={{ color: isWarn ? "var(--warn)" : "var(--muted)" }}
        >
          <Power
            className="w-3 h-3 shrink-0"
            style={{ color: isWarn ? "var(--warn)" : "var(--accent)" }}
          />
          <span className="truncate">{snapshot.action}</span>
        </div>
        <div className="font-mono-tabular text-xl font-semibold leading-tight">
          {isActive ? formatHms(snapshot.remaining_ms) : "--:--:--"}
        </div>
      </div>

      <div className="flex items-center gap-1 shrink-0">
        {isActive && (
          <>
            <button
              type="button"
              onClick={async () => {
                try {
                  onSnapshot(await host.addTime(300));
                } catch {}
              }}
              className="px-2 py-1 rounded-md border text-xs font-semibold flex items-center gap-0.5"
              style={{ background: "var(--surface)", borderColor: "var(--line)" }}
              title="+5m"
            >
              <Plus className="w-3 h-3" />
              5m
            </button>
            <button
              type="button"
              onClick={async () => {
                try {
                  onSnapshot(await host.cancelTimer());
                } catch {}
              }}
              aria-label={t(lang, "cancelBtn")}
              title={t(lang, "cancelBtn")}
              className="p-1.5 rounded-md border"
              style={{
                background: "var(--surface)",
                borderColor: "var(--danger)",
                color: "var(--danger)",
              }}
            >
              <Ban className="w-3.5 h-3.5" />
            </button>
          </>
        )}
        <button
          type="button"
          onClick={() => host.showMainWindow().catch(() => {})}
          aria-label={t(lang, "expandMain")}
          title={t(lang, "expandMain")}
          className="p-1.5 rounded-md border"
          style={{
            background: "var(--surface)",
            borderColor: "var(--line)",
            color: "var(--muted)",
          }}
        >
          <Maximize2 className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          onClick={() => host.closeMiniWindow().catch(() => {})}
          aria-label={t(lang, "closeMini")}
          title={t(lang, "closeMini")}
          className="p-1.5 rounded-md border"
          style={{
            background: "var(--surface)",
            borderColor: "var(--line)",
            color: "var(--muted)",
          }}
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  );
}
