"use client";

import Link from "next/link";
import { useEffect, useMemo, useState } from "react";
import { getApi, RegistryData, RegistryToken } from "@/app/components/api";
import { CopyButton, EmptyState, ErrorState } from "@/app/components/shared";
import { usePrefetchRoutes } from "@/app/components/use-prefetch-routes";
import { timeAgo } from "@/lib/accuracy";
import { shortAddress } from "@/lib/address";
import { compactMoney } from "@/lib/format";

const REFRESH_MS = 30_000;
const SIZES = ["$1K", "$5K", "$25K", "$100K"];

const SNIPPET = `import { Connection, PublicKey } from "@solana/web3.js";
// packages/sdk in the Cashout repository
import { readDepth, isFresh, haircutPercent } from "@cashout/sdk";

const connection = new Connection("https://api.devnet.solana.com");
const depth = await readDepth(connection, new PublicKey(mint));

if (!depth || !isFresh(depth, { maxAgeSeconds: 900 })) {
  throw new Error("No fresh depth for this collateral");
}
// Lend no more than the market can take back cleanly.
const cap = Number(depth.maxCleanExitUsd);
const haircut = haircutPercent(depth, 25_000); // percent lost selling $25K`;

function haircutTone(bps: number): string {
  return bps >= 1000 ? "bad" : bps >= 200 ? "mid" : "ok";
}

function ago(at: number, now: number | null): string {
  return now === null ? new Date(at).toISOString().slice(0, 16).replace("T", " ") : timeAgo(at, now);
}

function Row({ token, now }: { token: RegistryToken; now: number | null }) {
  const depth = token.onchain;
  const name = token.symbol ?? shortAddress(token.mint);
  return (
    <tr>
      <th scope="row">
        <Link href={`/token/${token.mint}`}><strong>{name}</strong><small>{token.name ?? shortAddress(token.mint, 6)}</small></Link>
      </th>
      {depth ? (
        <>
          {depth.haircut_bps.map((bps, index) => <td key={SIZES[index]} data-label={`Haircut ${SIZES[index]}`} className={`num haircut ${haircutTone(bps)}`}>{(bps / 100).toFixed(2)}%</td>)}
          <td data-label="Max clean exit" className="num">{compactMoney(depth.max_clean_exit_usd)}</td>
          <td data-label="Confidence" className="num">{depth.confidence}</td>
          <td data-label="Updated" className="num updated">{ago(depth.updated_unix * 1000, now)}</td>
          <td data-label="Account"><a href={`https://solscan.io/account/${depth.address}?cluster=devnet`} target="_blank" rel="noreferrer">Solscan</a></td>
        </>
      ) : (
        <td colSpan={8} className="missing">{token.last_attempt?.status === "failed" ? "Last write failed. No account yet." : "No onchain account yet."}</td>
      )}
    </tr>
  );
}

export function RegistryView({ initial }: { initial: RegistryData | null }) {
  const [data, setData] = useState(initial);
  const [failed, setFailed] = useState(false);
  // The clock starts after mount so server and client render the same text.
  const [now, setNow] = useState<number | null>(null);
  useEffect(() => {
    let active = true;
    const refresh = () => getApi<RegistryData>("/v1/registry").then((value) => { if (active) { setData(value); setFailed(false); } }).catch(() => { if (active) setFailed(true); });
    setNow(Date.now());
    const poll = window.setInterval(refresh, REFRESH_MS);
    const tick = window.setInterval(() => setNow(Date.now()), 1000);
    return () => { active = false; window.clearInterval(poll); window.clearInterval(tick); };
  }, []);
  const tokens = useMemo(() => [...(data?.tokens ?? [])].sort((left, right) => (right.onchain?.max_clean_exit_usd ?? -1) - (left.onchain?.max_clean_exit_usd ?? -1)), [data]);
  usePrefetchRoutes(tokens.map((token) => `/token/${token.mint}`));
  const live = tokens.filter((token) => token.onchain).length;
  const keeper = data?.keeper;
  return (
    <main className="registry-page">
      <header className="registry-header">
        <p className="eyebrow">Depth registry</p>
        <h1>Exit depth, written onchain for any program to read.</h1>
        <p className="lede">The devnet registry mirrors mainnet tokens with real mainnet depth data. A keeper refreshes it every five minutes and skips tokens that have not moved.</p>
        {data ? (
          <p className="registry-meta">
            <span className="num">{live}</span> accounts live on devnet
            {keeper ? <> · last keeper cycle {ago(Date.parse(keeper.last_cycle_at.replace(" ", "T").replace(/\+00$/, "Z")), now)}{keeper.low_balance ? " · keeper balance low, updates paused" : ""}</> : null}
            {data?.keeper_last_7_days ? <> · last 7 days: {data.keeper_last_7_days.confirmed.toLocaleString("en-US")} confirmed, {data.keeper_last_7_days.failed.toLocaleString("en-US")} failed</> : null}
            {" · "}program <a href={`https://solscan.io/account/${data.program_id}?cluster=devnet`} target="_blank" rel="noreferrer"><code>{shortAddress(data.program_id)}</code></a>
          </p>
        ) : null}
      </header>

      {!data ? (
        <ErrorState title="The registry could not load." message="The API did not answer, so no accounts are shown." onRetry={() => window.location.reload()} />
      ) : (
        <>
          {data.onchain_error ? <p className="thin-note" role="note">The API could not read devnet just now, so onchain values are missing. Last known write times still show.</p> : null}
          {failed ? <p className="thin-note" role="note">The last refresh failed. Showing data read at {new Date(data.read_at).toLocaleTimeString()}.</p> : null}
          {tokens.length ? (
            <section className="registry-table-wrap" aria-label="Registry accounts">
              <table className="registry-table">
                <thead>
                  <tr>
                    <th scope="col">Token</th>
                    {SIZES.map((size) => <th scope="col" key={size}>Sell {size}</th>)}
                    <th scope="col">Max clean exit</th>
                    <th scope="col">Confidence</th>
                    <th scope="col">Updated</th>
                    <th scope="col">Account</th>
                  </tr>
                </thead>
                <tbody>{tokens.map((token) => <Row key={token.mint} token={token} now={now} />)}</tbody>
              </table>
            </section>
          ) : (
            <EmptyState title="No tracked tokens yet." message="Accounts appear after the keeper's first confirmed write." />
          )}
        </>
      )}

      <section className="registry-explain">
        <div>
          <h2>How a lender or DAO reads it</h2>
          <ol>
            <li><b>Find the account.</b> Each token has one account at a fixed address derived from its mint, so any program can find it without asking us.</li>
            <li><b>Check it is fresh.</b> Every account carries the slot and time it was written. Refuse to act on anything older than your own limit.</li>
            <li><b>Size the risk.</b> The four haircuts say how much a 1K, 5K, 25K or 100K dollar sale would lose. Max clean exit is the largest sale that keeps at least 98 percent of spot.</li>
            <li><b>Act on it.</b> A lender caps a loan at the max clean exit. A DAO treasury sells in pieces no larger than it. A vault refuses deposits it could not unwind.</li>
          </ol>
          <p className="muted-copy">Values are estimates from indexed pools, not quotes. Price is stored in millionths of a dollar, so tokens worth less than that are left out.</p>
        </div>
        <div className="snippet">
          <div className="snippet-head"><span className="field-label">TypeScript</span><CopyButton value={SNIPPET} label="Copy" /></div>
          <pre><code>{SNIPPET}</code></pre>
        </div>
      </section>

      <p className="source-note">Read through the Cashout API from the devnet program. Depth computed from CoinGecko API pool data. Estimates only, not financial advice.{data?.current_slot ? ` Devnet slot ${data.current_slot.toLocaleString("en-US")}.` : ""}</p>
    </main>
  );
}
