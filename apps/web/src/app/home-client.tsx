"use client";

import { FormEvent, useEffect, useMemo, useState } from "react";
import Link from "next/link";

type WalletToken = { mint: string; symbol: string | null; name: string | null; paper_usd: number; take_home_usd: number; haircut_usd: number; status: "priced" | "unpriced" };
type WalletResponse = { paper_total_usd: number; take_home_total_usd: number; deductions: { stuck_usd: number; fees_usd: number; price_impact_usd: number }; dust_count: number; unpriced_count: number; tokens: WalletToken[] };
type AccuracyResponse = { samples: number; median_abs_error_bps: number; p90_abs_error_bps: number };
type DiscoveryToken = { mint: string; symbol: string; name: string };
type Props = { appName: string; pitch: string; demoWallet: string };

const apiUrl = process.env.NEXT_PUBLIC_API_URL ?? "http://localhost:8080";
const money = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 2 });
function formatMoney(value: number) { return money.format(Number.isFinite(value) ? value : 0); }
function formatBps(value: number) { return `${Math.round(value).toLocaleString("en-US")} bps`; }
function apiPath(path: string) { return `${apiUrl.replace(/\/$/, "")}${path}`; }

export default function HomeClient({ appName, pitch, demoWallet }: Props) {
  const [address, setAddress] = useState(demoWallet);
  const [submittedAddress, setSubmittedAddress] = useState(demoWallet);
  const [wallet, setWallet] = useState<WalletResponse | null>(null);
  const [walletState, setWalletState] = useState<"idle" | "loading" | "ready" | "error">(demoWallet ? "loading" : "idle");
  const [accuracy, setAccuracy] = useState<AccuracyResponse | null>(null);
  const [discovery, setDiscovery] = useState<DiscoveryToken[]>([]);

  useEffect(() => {
    let active = true;
    Promise.all([
      fetch(apiPath("/v1/accuracy")).then((response) => (response.ok ? response.json() : null)),
      fetch(apiPath("/v1/discovery")).then((response) => (response.ok ? response.json() : [])),
    ]).then(([accuracyData, discoveryData]) => {
      if (!active) return;
      setAccuracy(accuracyData);
      setDiscovery(Array.isArray(discoveryData) ? discoveryData.slice(0, 5) : []);
    }).catch(() => undefined);
    return () => { active = false; };
  }, []);

  useEffect(() => {
    if (!submittedAddress) return;
    let active = true;
    setWalletState("loading");
    fetch(apiPath(`/v1/wallet/${encodeURIComponent(submittedAddress)}`))
      .then((response) => { if (!response.ok) throw new Error("wallet request failed"); return response.json() as Promise<WalletResponse>; })
      .then((data) => { if (!active) return; setWallet(data); setWalletState("ready"); })
      .catch(() => { if (active) setWalletState("error"); });
    return () => { active = false; };
  }, [submittedAddress]);

  const haircut = useMemo(() => !wallet || wallet.paper_total_usd <= 0 ? 0 : ((wallet.paper_total_usd - wallet.take_home_total_usd) / wallet.paper_total_usd) * 100, [wallet]);
  function submit(event: FormEvent<HTMLFormElement>) { event.preventDefault(); if (address.trim()) setSubmittedAddress(address.trim()); }

  return (
    <main className="site-shell">
      <div className="depth-field" aria-hidden="true"><span /><span /><span /><span /></div>
      <nav className="top-nav" aria-label="Main navigation"><Link className="wordmark" href="/">{appName}</Link><div className="nav-links"><a href="#how">How it works</a><a href="#accuracy">Accuracy</a><a href="#about">About</a></div><span className="status-dot">Live market data</span></nav>
      <section className="hero-grid"><div className="hero-copy"><p className="eyebrow">A payslip for your Solana bag</p><h1>{pitch}<br /><span>What the market may actually pay.</span></h1><p className="hero-lede">Paper value is only the top line. See the fees, price impact, and trapped value before you try to leave.</p><form className="wallet-form" onSubmit={submit}><label htmlFor="wallet-address">Check any Solana wallet</label><div className="input-row"><input id="wallet-address" value={address} onChange={(event) => setAddress(event.target.value)} placeholder="Paste a wallet address" autoComplete="off" /><button type="submit">Read the payslip</button></div></form></div><div className="hero-note"><span className="note-mark">01</span><p>Last trade price is a headline. Cash out value is a plan.</p></div></section>
      <section className="payslip-wrap" aria-live="polite" aria-label="Wallet payslip preview"><div className="paper-card"><div className="paper-top"><span>{appName} wallet report</span><span>{walletState === "ready" ? "Live estimate" : "Preview"}</span></div>{walletState === "loading" ? <div className="loading-block"><span /><span /><span /></div> : walletState === "error" ? <div className="empty-block"><strong>We could not read that wallet.</strong><p>Check the address and try again. The API never fills gaps with guessed data.</p></div> : wallet ? <><div className="report-total"><div><span className="field-label">Paper value</span><strong>{formatMoney(wallet.paper_total_usd)}</strong></div><div className="report-arrow">→</div><div><span className="field-label take-home-label">Take home</span><strong className="take-home-number">{formatMoney(wallet.take_home_total_usd)}</strong></div></div><div className="deduction-list"><div><span>Market deductions</span><strong className="red-number">−{formatMoney(wallet.paper_total_usd - wallet.take_home_total_usd)}</strong></div><div><span>Haircut</span><strong>{haircut.toFixed(2)}%</strong></div><div><span>Dust positions</span><strong>{wallet.dust_count}</strong></div></div></> : <div className="empty-block"><strong>Your payslip starts here.</strong><p>Paste a Solana wallet above to see paper value fall to take home value.</p></div>}<div className="paper-foot"><span>Estimates only</span><span>Data by CoinGecko API</span></div></div></section>
      <section className="proof-row" id="accuracy"><div className="section-intro"><p className="eyebrow">Built on observed exits</p><h2>Trust the number<br /><span>because we check it.</span></h2></div><div className="metric-card"><span className="field-label">Median error</span><strong>{accuracy ? formatBps(accuracy.median_abs_error_bps) : "Loading"}</strong><p>{accuracy ? `${accuracy.samples.toLocaleString("en-US")} real Jupiter comparisons` : "Live accuracy data"}</p></div><div className="metric-card"><span className="field-label">P90 error</span><strong>{accuracy ? formatBps(accuracy.p90_abs_error_bps) : "Loading"}</strong><p>Published without tuning</p></div></section>
      <section className="discovery" id="how"><div><p className="eyebrow">What is moving</p><h2>Start with the market.</h2></div><div className="token-strip">{discovery.length ? discovery.map((token) => <a className="token-chip" href={`/token/${token.mint}`} key={token.mint}><span>{token.symbol || "Token"}</span><small>{token.name}</small><b>View exit</b></a>) : <p className="muted-copy">Discovery data will appear when the index has fresh tokens.</p>}</div></section>
      <section className="principles" id="about"><div className="principle-number">02</div><div><p className="eyebrow">The simple version</p><h2>Paper value<br />minus the market.</h2></div><p>Cashout estimates what a sale may return from indexed liquidity. Risk flags sit beside the number. They are never hidden inside the deduction.</p></section>
      <footer className="site-footer"><span>Estimates only. Not financial advice.</span><span>Data by <a href="https://www.coingecko.com/en/api" rel="noreferrer">CoinGecko API</a></span><span>{appName} uses Solana account data.</span></footer>
    </main>
  );
}
