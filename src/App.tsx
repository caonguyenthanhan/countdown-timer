import { useEffect, useState } from "react";
import { MainView } from "./components/MainView";
import { MiniTimerView } from "./components/MiniTimerView";
import { host } from "./lib/host";
import type { TimerSnapshot } from "./types/timer";

export function App() {
  const [snapshot, setSnapshot] = useState<TimerSnapshot | null>(null);
  const isMini = host.isMiniWindow();

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;

    host
      .getState()
      .then((initial) => {
        if (active) setSnapshot(initial);
      })
      .catch(() => {
        if (active) setSnapshot(host.getFallbackSnapshot());
      });

    host
      .subscribeState((next) => {
        if (active) setSnapshot(next);
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});

    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, []);

  useEffect(() => {
    if (!isMini || snapshot) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        host.closeMiniWindow().catch(() => {});
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isMini, snapshot]);

  useEffect(() => {
    if (!snapshot) return;
    const root = document.documentElement;
    root.dataset.theme = snapshot.preferences.theme;
    root.classList.toggle("dark", snapshot.preferences.theme === "dark");
    root.lang = snapshot.preferences.language;
  }, [snapshot?.preferences.theme, snapshot?.preferences.language]);

  if (!snapshot) {
    return (
      <div
        className="h-screen w-screen overflow-hidden flex items-center justify-center text-xs"
        style={{ background: "var(--bg)", color: "var(--muted)" }}
      >
        Loading...
      </div>
    );
  }

  return isMini ? (
    <MiniTimerView snapshot={snapshot} onSnapshot={setSnapshot} />
  ) : (
    <MainView snapshot={snapshot} onSnapshot={setSnapshot} />
  );
}
