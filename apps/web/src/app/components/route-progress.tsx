"use client";

import { usePathname } from "next/navigation";
import { useEffect, useState } from "react";

/** The internal path a click on this anchor would open, or null when it opens nothing new. */
function internalTarget(event: MouseEvent): string | null {
  if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return null;
  const anchor = (event.target as Element | null)?.closest?.("a[href]");
  if (!(anchor instanceof HTMLAnchorElement) || anchor.target === "_blank" || anchor.hasAttribute("download")) return null;
  const url = new URL(anchor.href, window.location.href);
  if (url.origin !== window.location.origin) return null;
  const next = url.pathname + url.search;
  return next === window.location.pathname + window.location.search ? null : next;
}

/**
 * A thin bar at the top that starts on the click itself, so every internal link answers at once
 * even while the next page is still rendering on the server. It finishes when the path changes.
 */
export function RouteProgress() {
  const pathname = usePathname();
  const [active, setActive] = useState(false);
  useEffect(() => {
    const onClick = (event: MouseEvent) => { if (internalTarget(event)) setActive(true); };
    document.addEventListener("click", onClick, true);
    return () => document.removeEventListener("click", onClick, true);
  }, []);
  useEffect(() => { setActive(false); }, [pathname]);
  useEffect(() => {
    if (!active) return;
    // Never leave the bar running if a navigation is abandoned.
    const stop = window.setTimeout(() => setActive(false), 15_000);
    return () => window.clearTimeout(stop);
  }, [active]);
  return <div className={`route-progress ${active ? "active" : ""}`} role="progressbar" aria-hidden={!active} aria-label="Loading page" />;
}
