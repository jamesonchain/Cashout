"use client";

import { useEffect, useState } from "react";
import { API_URL } from "./api";

type Status = { state: "checking" } | { state: "up" | "down"; checkedAt: Date };

/** Pings the API health route every 60 seconds and says plainly what it found. */
export function ApiStatus() {
  const [status, setStatus] = useState<Status>({ state: "checking" });
  useEffect(() => {
    let active = true;
    let idleHandle: number | undefined;
    let startTimer: number | undefined;
    const check = async () => {
      let up = false;
      try {
        const controller = new AbortController();
        const timer = window.setTimeout(() => controller.abort(), 5000);
        up = (await fetch(`${API_URL}/healthz`, { signal: controller.signal, cache: "no-store" })).ok;
        window.clearTimeout(timer);
      } catch {
        up = false;
      }
      if (active) setStatus({ state: up ? "up" : "down", checkedAt: new Date() });
    };
    const start = () => { void check(); };
    if (typeof window.requestIdleCallback === "function") idleHandle = window.requestIdleCallback(start, { timeout: 1500 });
    else startTimer = window.setTimeout(start, 800);
    const interval = window.setInterval(check, 60_000);
    return () => { active = false; if (idleHandle !== undefined) window.cancelIdleCallback(idleHandle); if (startTimer !== undefined) window.clearTimeout(startTimer); window.clearInterval(interval); };
  }, []);
  const time = status.state === "checking" ? "" : status.checkedAt.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return (
    <span className={`api-status ${status.state}`} aria-live="polite">
      <span aria-hidden="true" className="status-light" />
      {status.state === "checking" ? "Checking the API" : status.state === "up" ? `API online, checked ${time}` : `API not reachable, checked ${time}`}
    </span>
  );
}
