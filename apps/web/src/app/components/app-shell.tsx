"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useState } from "react";
import { APP_NAME } from "@/brand";
import { ApiStatus } from "./api-status";
import dynamic from "next/dynamic";

// The palette and its motion code load on first use, not on every page view.
const CommandPalette = dynamic(() => import("./command-palette").then((module) => module.CommandPalette), { ssr: false });
import { COINGECKO_API_URL, GITHUB_URL, NAV_ITEMS } from "./nav-items";
import { NavSearch } from "./nav-search";
import { RouteProgress } from "./route-progress";

export function AppShell({ children }: { children: React.ReactNode }) {
  const pathname = usePathname();
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [paletteLoaded, setPaletteLoaded] = useState(false);
  useEffect(() => { if (paletteOpen) setPaletteLoaded(true); }, [paletteOpen]);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setPaletteOpen((open) => !open);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return (
    <div className="app-chrome">
      <RouteProgress />
      <a className="skip-link" href="#main">Skip to content</a>
      <header className="chrome-header">
        <Link className="wordmark" href="/">{APP_NAME}</Link>
        <nav className="chrome-links" aria-label="Main navigation">
          {/* Prefetch stays on (the default): static routes prefetch in full, dynamic routes down to
              their loading.tsx, so a click shows the next page or its loading state at once. */}
          {NAV_ITEMS.map((item) => {
            const current = item.href === "/" ? pathname === "/" : pathname.startsWith(item.href);
            return <Link key={item.href} href={item.href} aria-current={current ? "page" : undefined}>{item.label}</Link>;
          })}
        </nav>
        <NavSearch onOpenPalette={() => setPaletteOpen(true)} />
      </header>
      <div id="main">{children}</div>
      <footer className="chrome-footer">
        <span>Powered by <a href={COINGECKO_API_URL} target="_blank" rel="noreferrer">CoinGecko API</a></span>
        <span>Estimates only. Not financial advice.</span>
        <a href={GITHUB_URL} target="_blank" rel="noreferrer">GitHub</a>
        <ApiStatus />
      </footer>
      {paletteLoaded ? <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} /> : null}
    </div>
  );
}
