import type { PowerAction, Preferences, TimerSnapshot } from "../types/timer";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

const DEFAULT_SNAPSHOT: TimerSnapshot = {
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
    theme: "dark",
    language: "vi",
    warning_seconds: 60,
    force_shutdown: false,
    minimize_to_tray: true,
  },
};

let browserState: TimerSnapshot = { ...DEFAULT_SNAPSHOT };
const browserListeners = new Set<(s: TimerSnapshot) => void>();

function emitBrowser() {
  browserListeners.forEach((cb) => cb({ ...browserState }));
}

export const host = {
  isDesktop: isTauriRuntime,

  async getState(): Promise<TimerSnapshot> {
    if (!isTauriRuntime()) return { ...browserState };
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<TimerSnapshot>("get_state");
  },

  async subscribeState(cb: (snapshot: TimerSnapshot) => void): Promise<() => void> {
    if (!isTauriRuntime()) {
      browserListeners.add(cb);
      return () => browserListeners.delete(cb);
    }
    const { listen } = await import("@tauri-apps/api/event");
    const unlisten = await listen<TimerSnapshot>("timer:state", (ev) => cb(ev.payload));
    return unlisten;
  },

  async scheduleDuration(
    action: PowerAction,
    durationSeconds: number,
    force?: boolean
  ): Promise<TimerSnapshot> {
    if (!isTauriRuntime()) {
      const ms = durationSeconds * 1000;
      browserState = {
        ...browserState,
        status: durationSeconds <= browserState.preferences.warning_seconds ? "pre_warning" : "scheduled",
        action,
        mode: "duration",
        force: force ?? browserState.preferences.force_shutdown,
        remaining_ms: ms,
        total_ms: ms,
        target_epoch_ms: Date.now() + ms,
        notice: null,
      };
      emitBrowser();
      return browserState;
    }
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<TimerSnapshot>("schedule_duration", {
      action,
      durationSeconds,
      force: force ?? null,
    });
  },

  async scheduleExactTime(
    action: PowerAction,
    hour: number,
    minute: number,
    force?: boolean
  ): Promise<TimerSnapshot> {
    if (!isTauriRuntime()) {
      const now = new Date();
      const target = new Date();
      target.setHours(hour, minute, 0, 0);
      if (target.getTime() <= now.getTime()) target.setDate(target.getDate() + 1);
      const ms = target.getTime() - now.getTime();
      browserState = {
        ...browserState,
        status: "scheduled",
        action,
        mode: "exact_time",
        force: force ?? browserState.preferences.force_shutdown,
        remaining_ms: ms,
        total_ms: ms,
        target_epoch_ms: target.getTime(),
        notice: null,
      };
      emitBrowser();
      return browserState;
    }
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<TimerSnapshot>("schedule_exact_time", {
      action,
      hour,
      minute,
      force: force ?? null,
    });
  },

  async addTime(extraSeconds: number): Promise<TimerSnapshot> {
    if (!isTauriRuntime()) {
      const addMs = extraSeconds * 1000;
      browserState = {
        ...browserState,
        remaining_ms: browserState.remaining_ms + addMs,
        target_epoch_ms: (browserState.target_epoch_ms ?? Date.now()) + addMs,
      };
      emitBrowser();
      return browserState;
    }
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<TimerSnapshot>("add_time", { extraSeconds });
  },

  async cancelTimer(): Promise<TimerSnapshot> {
    if (!isTauriRuntime()) {
      browserState = {
        ...browserState,
        status: "idle",
        mode: null,
        remaining_ms: 0,
        total_ms: 0,
        target_epoch_ms: null,
      };
      emitBrowser();
      return browserState;
    }
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<TimerSnapshot>("cancel_timer");
  },

  async updatePreferences(preferences: Preferences): Promise<TimerSnapshot> {
    if (!isTauriRuntime()) {
      browserState = {
        ...browserState,
        preferences,
        warning_seconds: preferences.warning_seconds,
      };
      emitBrowser();
      return browserState;
    }
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<TimerSnapshot>("update_preferences", { preferences });
  },

  async dismissNotice(): Promise<TimerSnapshot> {
    if (!isTauriRuntime()) {
      browserState = { ...browserState, notice: null };
      emitBrowser();
      return browserState;
    }
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<TimerSnapshot>("dismiss_notice");
  },

  async toggleMiniWindow(): Promise<boolean> {
    if (!isTauriRuntime()) return false;
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke<boolean>("toggle_mini_window");
  },

  async showMainWindow(): Promise<void> {
    if (!isTauriRuntime()) return;
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("show_main_window");
  },

  async startDragging(): Promise<void> {
    if (!isTauriRuntime()) return;
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    await getCurrentWindow().startDragging();
  },
};
