"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useState } from "react";
import { APP_NAME } from "@/brand";
import { ApiStatus } from "./api-status";
import { CommandPalette } from "./command-palette";
import { GITHUB_URL, NAV_ITEMS } from "./nav-items";
import { NavSearch } from "./nav-search";

export function AppShell({ children }: { children: React.ReactNode }) {
  const pathname = usePathname();
  const [paletteOpen, setPaletteOpen] = useState(false);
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
      <a className="skip-link" href="#main">Skip to content</a>
      <header className="chrome-header">
        <Link className="wordmark" href="/">{APP_NAME}</Link>
        <nav className="chrome-links" aria-label="Main navigation">
          {NAV_ITEMS.map((item) => {
            const current = item.href === "/" ? pathname === "/" : pathname.startsWith(item.href);
            return <Link key={item.href} href={item.href} aria-current={current ? "page" : undefined}>{item.label}</Link>;
          })}
        </nav>
        <NavSearch onOpenPalette={() => setPaletteOpen(true)} />
      </header>
      <div id="main">{children}</div>
      <footer className="chrome-footer">
        <span>Data by <a href="https://www.coingecko.com/en/api" target="_blank" rel="noreferrer">CoinGecko API</a></span>
        <span>Estimates only. Not financial advice.</span>
        <a href={GITHUB_URL} target="_blank" rel="noreferrer">GitHub</a>
        <ApiStatus />
      </footer>
      <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} />
    </div>
  );
}
