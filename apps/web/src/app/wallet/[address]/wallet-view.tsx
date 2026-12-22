"use client";

import { CoinGeckoAttribution } from "@/app/components/coingecko-attribution";
import { COINGECKO_API_URL } from "@/app/components/nav-items";

import { motion, useReducedMotion } from "motion/react";
import Link from "next/link";
import { useEffect, useMemo, useState } from "react";
import type { WalletData, WalletToken } from "@/app/components/api";
import { AddressChip, AnimatedNumber, CopyButton, EmptyState, ErrorState, FlagBadge, Tooltip } from "@/app/components/shared";
import { shortAddress } from "@/lib/address";
import { money, percent } from "@/lib/format";
import { haircutPct, positionFlag, sortByHaircut } from "@/lib/wallet";

const DEDUCTIONS = [
  { key: "price_impact_usd", label: "Price impact", explain: "Your sale pushes the price down as it works through each pool." },
  { key: "fees_usd", label: "Pool fees", explain: "Each pool keeps a small cut of every swap." },
  { key: "stuck_usd", label: "Stuck value", explain: "The part no pool can take at a fair price right now." },
] as const;

const FIRST_STAMP_MS = 700;
const STAMP_GAP_MS = 520;

function WalletHeader({ address }: { address: string }) {
  return (
    <header className="wallet-header">
      <p className="eyebrow">Wallet payslip</p>
      <h1>What this bag may take home.</h1>
      <AddressChip address={address} />
    </header>
  );
}

export function WalletInvalid({ address }: { address: string }) {
  return (
    <main className="wallet-page">
      <header className="wallet-header">
        <p className="eyebrow">Wallet payslip</p>
        <h1>That is not a Solana address.</h1>
      </header>
      <ErrorState title="We cannot read this address." message={`"${address.slice(0, 60)}" does not decode to a 32 byte Solana public key. Check for a missing or extra character and try again.`} />
    </main>
  );
}

export function WalletUnavailable({ address }: { address: string }) {
  return (
    <main className="wallet-page">
      <WalletHeader address={address} />
      <ErrorState title="We could not read this wallet right now." message="The holdings or price service did not answer. Nothing is shown rather than a guess." onRetry={() => window.location.reload()} />
    </main>
  );
}

function shareText(data: WalletData): string {
  const cut = data.paper_total_usd > 0 ? ((data.paper_total_usd - data.take_home_total_usd) / data.paper_total_usd) * 100 : 0;
  return `My Solana bag shows ${money(data.paper_total_usd)} on paper. After price impact, pool fees and stuck value, about ${money(data.take_home_total_usd)} comes home. A ${percent(cut)} haircut.`;
}

function Payslip({ data }: { data: WalletData }) {
  const reduce = useReducedMotion() ?? false;
  // Server and first client render agree on stage 0; the effect then plays or skips the sequence.
  const [stage, setStage] = useState(0);
  const [today, setToday] = useState("");
  useEffect(() => setToday(new Date().toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" })), []);
  useEffect(() => {
    if (reduce) { setStage(DEDUCTIONS.length + 1); return; }
    setStage(0);
    const timers = Array.from({ length: DEDUCTIONS.length + 1 }, (_, index) => window.setTimeout(() => setStage(index + 1), FIRST_STAMP_MS + index * STAMP_GAP_MS));
    return () => timers.forEach((timer) => window.clearTimeout(timer));
  }, [reduce, data]);
  const landed = stage > DEDUCTIONS.length;
  const shown = DEDUCTIONS.slice(0, Math.min(stage, DEDUCTIONS.length)).reduce((sum, item) => sum + data.deductions[item.key], 0);
  const running = landed ? data.take_home_total_usd : data.paper_total_usd - shown;
  const totalCut = data.paper_total_usd - data.take_home_total_usd;
  return (
    <section className="payslip" aria-label="Wallet payslip">
      <div className="payslip-head">
        <span>Cashout payslip</span>
        <span>{today}</span>
      </div>
      <div className="payslip-body">
        <dl className="payslip-lines">
          <div className="line paper-line">
            <dt>Paper value</dt>
            <dd className="num">{money(data.paper_total_usd)}</dd>
          </div>
          {DEDUCTIONS.map((item, index) => {
            const visible = stage > index;
            return (
              <motion.div
                key={item.key}
                className="line deduction-line"
                initial={false}
                animate={visible ? { opacity: 1, scale: 1, rotate: 0 } : { opacity: 0, scale: 1.3, rotate: -3 }}
                transition={reduce ? { duration: 0 } : { type: "spring", stiffness: 520, damping: 15 }}
                aria-hidden={!visible}
              >
                <dt>{item.label}<Tooltip label={item.label}>{item.explain}</Tooltip></dt>
                <dd className="num deduction">−{money(data.deductions[item.key])}</dd>
              </motion.div>
            );
          })}
          <div className="line total-line">
            <dt>Total deductions</dt>
            <dd className="num deduction">−{money(totalCut)} <small>{data.paper_total_usd > 0 ? percent((totalCut / data.paper_total_usd) * 100) : "0.0%"}</small></dd>
          </div>
        </dl>
        <div className={`payslip-total ${landed ? "landed" : ""}`}>
          <span className="total-label">Take home</span>
          <AnimatedNumber value={running} format={money} flash={false} className="total-number" />
          <p className="total-note">{landed ? "Estimated from indexed pools. Not a quote." : "Counting the deductions."}</p>
        </div>
      </div>
      <div className="payslip-foot">
        <span>Estimates only</span>
        <span>Powered by <a href={COINGECKO_API_URL} target="_blank" rel="noreferrer">CoinGecko API</a></span>
      </div>
    </section>
  );
}

function TrappedStrip({ tokens }: { tokens: WalletToken[] }) {
  if (!tokens.length) return null;
  return (
    <section className="trapped" aria-labelledby="trapped-title">
      <h2 id="trapped-title">Most trapped</h2>
      <div className="trapped-grid">
        {tokens.map((token) => (
          <Link className="trapped-card" href={`/token/${token.mint}`} key={token.mint}>
            <span className="trapped-symbol">{token.symbol || shortAddress(token.mint)}</span>
            <span className="num deduction">−{money(token.haircut_usd)}</span>
            <small>{percent(haircutPct(token))} of {money(token.paper_usd)} on paper</small>
          </Link>
        ))}
      </div>
    </section>
  );
}

function Positions({ tokens }: { tokens: WalletToken[] }) {
  const sorted = useMemo(() => sortByHaircut(tokens), [tokens]);
  if (!sorted.length) return null;
  return (
    <section className="positions" aria-labelledby="positions-title">
      <div className="section-head">
        <h2 id="positions-title">Positions</h2>
        <span>Sorted by biggest haircut</span>
      </div>
      <table className="positions-table">
        <thead>
          <tr><th scope="col">Token</th><th scope="col">Paper value</th><th scope="col">Take home</th><th scope="col">Haircut</th><th scope="col">Flags</th></tr>
        </thead>
        <tbody>
          {sorted.map((token) => {
            const flag = positionFlag(token);
            return (
              <tr key={token.mint}>
                <th scope="row">
                  <Link href={`/token/${token.mint}`}>
                    <strong>{token.symbol || shortAddress(token.mint)}</strong>
                    <small>{token.name || shortAddress(token.mint, 6)}{token.exit_route && token.exit_route !== "direct" ? " · Two hop exit" : ""}</small>
                  </Link>
                </th>
                <td data-label="Paper value" className="num">{money(token.paper_usd)}</td>
                <td data-label="Take home" className="num take-home">{money(token.take_home_usd)}</td>
                <td data-label="Haircut" className="num">{percent(haircutPct(token))}</td>
                <td data-label="Flags"><FlagBadge label={flag.label} tone={flag.tone} /></td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </section>
  );
}

function Notes({ data }: { data: WalletData }) {
  const unpriced = data.tokens.filter((token) => token.status === "unpriced");
  const listed = unpriced.slice(0, 12);
  return (
    <section className="wallet-notes" aria-label="Notes">
      <div>
        <h3>Skipped as dust</h3>
        <p><span className="num">{data.dust_count}</span> {data.dust_count === 1 ? "position" : "positions"} under one dollar left out.</p>
      </div>
      <div>
        <h3>No haircut by rule</h3>
        <p>Stablecoins and SOL carry no haircut. Their markets are deep enough that a wallet sized sale moves them very little.</p>
      </div>
      {(data.skipped?.length ?? 0) > 0 || data.truncated_count > 0 ? (
        <div>
          <h3>Large wallet</h3>
          <p>
            Valued the top 50 positions by value.{" "}
            {(() => {
              const beyond = data.skipped?.filter((item) => item.reason === "beyond_top_50").length ?? data.truncated_count;
              const slow = data.skipped?.filter((item) => item.reason === "timed_out").length ?? 0;
              return `${beyond ? `${beyond} smaller ${beyond === 1 ? "position was" : "positions were"} not valued. ` : ""}${slow ? `${slow} ${slow === 1 ? "position" : "positions"} took too long to price. ` : ""}They are not in the totals.`;
            })()}
          </p>
        </div>
      ) : null}
      <div className="unpriced">
        <h3>Unpriced tokens <span className="num">{data.unpriced_count}</span></h3>
        {unpriced.length ? (
          <>
            <p>CoinGecko has no price for these, so they add nothing to paper value. We do not guess one.</p>
            <ul>{listed.map((token) => <li key={token.mint}><a href={`https://solscan.io/token/${token.mint}`} target="_blank" rel="noreferrer">{token.symbol || "Unknown"} <code>{shortAddress(token.mint)}</code></a></li>)}</ul>
            {unpriced.length > listed.length ? <p className="more">And {unpriced.length - listed.length} more in the listed set.</p> : null}
          </>
        ) : <p>Every listed token has a price.</p>}
      </div>
    </section>
  );
}

function ShareRow({ data, address }: { data: WalletData; address: string }) {
  const [url, setUrl] = useState(`/wallet/${address}`);
  useEffect(() => setUrl(window.location.href), []);
  const intent = `https://x.com/intent/tweet?text=${encodeURIComponent(shareText(data))}&url=${encodeURIComponent(url)}`;
  return (
    <div className="share-row">
      <a className="share-button" href={intent} target="_blank" rel="noreferrer">Share on X</a>
      <CopyButton value={url} label="Copy link" />
    </div>
  );
}

export function WalletView({ address, data }: { address: string; data: WalletData }) {
  const empty = data.total_positions === 0 && data.paper_total_usd <= 0;
  return (
    <main className="wallet-page">
      <WalletHeader address={address} />
      {empty ? (
        <EmptyState title="This wallet holds nothing we can value." message={`No priced positions above one dollar.${data.dust_count ? ` ${data.dust_count} dust ${data.dust_count === 1 ? "position was" : "positions were"} skipped.` : ""}${data.unpriced_count ? ` ${data.unpriced_count} ${data.unpriced_count === 1 ? "token has" : "tokens have"} no CoinGecko price.` : ""}`}>
          <p className="muted-copy">Holdings come from {data.source}.</p>
        </EmptyState>
      ) : (
        <>
          <Payslip data={data} />
          <CoinGeckoAttribution className="cg-below-payslip" />
          <ShareRow data={data} address={address} />
          <TrappedStrip tokens={data.trapped_positions} />
          <Positions tokens={data.tokens} />
          <Notes data={data} />
          <p className="source-note">Holdings from {data.source}. Prices and pools from CoinGecko API. Estimates only, not financial advice.</p>
        </>
      )}
    </main>
  );
}
