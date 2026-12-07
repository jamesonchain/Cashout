import Link from "next/link";
import { APP_NAME } from "@/brand";
import { NavSearch } from "./nav-search";

export function AppShell({ children }: { children: React.ReactNode }) {
  return <div className="app-chrome"><header className="chrome-header"><Link className="wordmark" href="/">{APP_NAME}</Link><nav className="chrome-links" aria-label="Main navigation"><Link href="/">Home</Link><Link href="/accuracy">Accuracy</Link><Link href="/registry">Registry</Link><Link href="/developers">Developers</Link><Link href="/about">About</Link></nav><NavSearch /></header>{children}<footer className="chrome-footer"><span>Estimates only. Not financial advice.</span><span>Data by <a href="https://www.coingecko.com/en/api" rel="noreferrer">CoinGecko API</a></span><span className="api-status"><span aria-hidden="true" /> API status</span></footer></div>;
}
