"use client";

import { CoinGeckoAttribution } from "@/app/components/coingecko-attribution";
import { useEffect, useMemo, useState } from "react";
import { API_URL, ExitData, getApi, HolderDistribution, Trade, TradesData } from "@/app/components/api";
import { AddressChip, CopyButton, EmptyState, ErrorState, FlagBadge } from "@/app/components/shared";
import { timeAgo } from "@/lib/accuracy";
import { compactMoney, dexName, money, percent, price, sharePercent } from "@/lib/format";
import { flagViews, windowEstimate } from "@/lib/token";
import { Simulator } from "./simulator";

const PROBLEMS: Record<string, { title: string; message: string }> = {
  invalid_mint: { title: "That is not a Solana mint.", message: "The address does not decode to a 32 byte Solana public key. Check for a missing or extra character." },
  unknown_token: { title: "CoinGecko does not list this token.", message: "This address is not a token CoinGecko tracks on Solana. It may be a wallet, a new token or a non token account." },
  unpriced_token: { title: "CoinGecko has no price for this token.", message: "Without a price there is no paper value, so we show no estimate rather than a guess." },
  no_pool_depth: { title: "No pool depth is indexed for this token.", message: "CoinGecko returned no pool with usable liquidity, so there is nothing to sell into that we can see." },
  unavailable: { title: "We could not read this token right now.", message: "The data service did not answer. Try again in a moment." },
};

/** The problem as a header and message, for a page that is already streaming. */
export function TokenProblemBody({ mint, code }: { mint: string; code: string }) {
  const problem = PROBLEMS[code] ?? PROBLEMS.unavailable;
  return (
    <>
      <header className="token-header">
        <p className="eyebrow">Token exit</p>
        <h1>{problem.title}</h1>
        {code !== "invalid_mint" ? <AddressChip address={mint} /> : null}
      </header>
      <ErrorState title={problem.title} message={problem.message} onRetry={code === "unavailable" ? () => window.location.reload() : undefined} />
    </>
  );
}

export function TokenProblem({ mint, code }: { mint: string; code: string }) {
  return <main className="token-page"><TokenProblemBody mint={mint} code={code} /></main>;
}

/** A failed exit read below a header that rendered: only the message, no second title. */
export function TokenExitProblem({ code }: { code: string }) {
  const problem = PROBLEMS[code] ?? PROBLEMS.unavailable;
  return <ErrorState title={problem.title} message={problem.message} onRetry={code === "unavailable" ? () => window.location.reload() : undefined} />;
}

const WINDOWS = [
  { hours: 0, label: "Now" },
  { hours: 1, label: "1 hour" },
  { hours: 6, label: "6 hours" },
  { hours: 24, label: "24 hours" },
];

function TimeWindows({ data, size }: { data: ExitData; size: number }) {
  const [hours, setHours] = useState(0);
  const estimate = windowEstimate(data.curve, size, hours, data.hourly_slice_usd);
  const now = windowEstimate(data.curve, size, 0, data.hourly_slice_usd);
  const gain = estimate.takeHome - now.takeHome;
  return (
    <section className="windows" aria-labelledby="windows-title">
      <div className="sim-head">
        <h2 id="windows-title">Take your time</h2>
        <div className="chips" role="radiogroup" aria-label="Exit time window">
          {WINDOWS.map((window) => (
            <button key={window.hours} type="button" role="radio" aria-checked={hours === window.hours} className={hours === window.hours ? "active" : ""} onClick={() => setHours(window.hours)}>{window.label}</button>
          ))}
        </div>
      </div>
      <div className="window-result">
        <div>
          <span className="field-label">{hours === 0 ? "Sell it all now" : `Sell over ${estimate.slices} hours`}</span>
          <strong className="num gain">{money(estimate.takeHome)}</strong>
          <small>{hours === 0 ? `One sale of ${money(size)}.` : `${estimate.slices} sales of ${money(estimate.slice)}, ${gain >= 0 ? `${money(gain)} more` : `${money(-gain)} less`} than selling now.`}</small>
        </div>
        <p className="assumption">
          {hours === 0
            ? "Selling now uses only the liquidity that is there this moment."
            : "This assumes the pools refill between hourly sales and the price does not drift, which real markets rarely promise."}{" "}
          {Number.isFinite(estimate.overCap) && hours > 0 && estimate.overCap > 1 ? `Each sale would also be ${estimate.overCap.toFixed(1)} times our ten percent of hourly volume guide, so read it as a best case. Staying under the guide takes about ${estimate.hoursUnderCap.toLocaleString("en-US")} hours.` : null}
        </p>
      </div>
    </section>
  );
}

const POOLS_SHOWN = 6;

function Pools({ data }: { data: ExitData }) {
  if (!data.pools.length) return null;
  return (
    <section className="pools" aria-labelledby="pools-title">
      <div className="sim-head"><h2 id="pools-title">Pools</h2><span>{money(data.total_liquidity_usd)} indexed liquidity</span></div>
      <table className="pools-table">
        <thead><tr><th scope="col">Dex</th><th scope="col">Pair</th><th scope="col">Liquidity</th><th scope="col">24h volume</th><th scope="col">Depth share</th></tr></thead>
        <tbody>
          {data.pools.slice(0, POOLS_SHOWN).map((pool) => (
            <tr key={pool.pool_address}>
              <th scope="row"><a href={`https://solscan.io/account/${pool.pool_address}`} target="_blank" rel="noreferrer">{dexName(pool.dex)}</a></th>
              <td data-label="Pair">{pool.pair}</td>
              <td data-label="Liquidity" className="num">{compactMoney(pool.liquidity_usd)}</td>
              <td data-label="24h volume" className="num">{compactMoney(pool.volume_24h_usd)}</td>
              <td data-label="Depth share" className="share"><span className="share-bar" aria-hidden="true"><i style={{ width: `${Math.min(100, pool.depth_share_pct)}%` }} /></span><span className="num">{sharePercent(pool.depth_share_pct)}</span></td>
            </tr>
          ))}
        </tbody>
      </table>
      <CoinGeckoAttribution className="cg-pools" />
      {data.pools.length > POOLS_SHOWN ? <p className="chart-note">{data.pools.length - POOLS_SHOWN} smaller pools hold the remaining {sharePercent(data.pools.slice(POOLS_SHOWN).reduce((sum, pool) => sum + pool.depth_share_pct, 0))} of depth.</p> : null}
    </section>
  );
}

const HOLDER_PARTS: { key: keyof HolderDistribution; label: string }[] = [
  { key: "top_10", label: "Top 10" },
  { key: "rank_11_20", label: "11 to 20" },
  { key: "rank_21_40", label: "21 to 40" },
  { key: "rest", label: "Everyone else" },
];

function Holders({ data }: { data: ExitData }) {
  const distribution = data.holder_distribution;
  return (
    <section className="holders" aria-labelledby="holders-title">
      <div className="sim-head"><h2 id="holders-title">Who holds it</h2><span>{data.holder_count !== null ? `${data.holder_count.toLocaleString("en-US")} holders` : "Holder count not reported"}</span></div>
      {distribution && HOLDER_PARTS.every((part) => distribution[part.key] !== null) ? (
        <>
          <div className="holder-bar" role="img" aria-label={HOLDER_PARTS.map((part) => `${part.label} hold ${percent(distribution[part.key] ?? 0)}`).join(", ")}>
            {HOLDER_PARTS.map((part, index) => <span key={part.key} className={`seg seg-${index}`} style={{ width: `${distribution[part.key]}%` }} />)}
          </div>
          <ul className="holder-legend">
            {HOLDER_PARTS.map((part, index) => <li key={part.key}><i className={`seg-${index}`} />{part.label}<span className="num">{percent(distribution[part.key] ?? 0)}</span></li>)}
          </ul>
        </>
      ) : <p className="chart-note">CoinGecko returned no holder distribution for this token.</p>}
    </section>
  );
}

type TradeSource = "connecting" | "stream" | "polling" | "offline";

function LiveTrades({ mint, symbol }: { mint: string; symbol: string }) {
  const [trades, setTrades] = useState<Trade[]>([]);
  const [source, setSource] = useState<TradeSource>("connecting");
  const [now, setNow] = useState<number | null>(null);
  useEffect(() => {
    let active = true;
    let streamed = false;
    let poll: number | undefined;
    const accept = (list: Trade[]) => { if (active && Array.isArray(list)) setTrades(list.slice(0, 12)); };
    const startPolling = () => {
      if (poll !== undefined || !active) return;
      setSource("polling");
      const run = () => getApi<TradesData>(`/v1/token/${encodeURIComponent(mint)}/trades`).then((data) => accept(data.trades)).catch(() => { if (active) setSource("offline"); });
      void run();
      poll = window.setInterval(run, 5000);
    };
    let socket: WebSocket | null = null;
    try {
      socket = new WebSocket(`${API_URL.replace(/^http/, "ws")}/v1/token/${encodeURIComponent(mint)}/stream`);
      socket.onmessage = (event) => {
        try {
          const message = JSON.parse(String(event.data)) as { type?: string; trades?: Trade[] };
          if (message.type === "trades" && message.trades) {
            streamed = true;
            if (poll !== undefined) { window.clearInterval(poll); poll = undefined; }
            setSource("stream");
            accept(message.trades);
          }
        } catch { /* ignore malformed frames */ }
      };
      socket.onerror = () => startPolling();
      socket.onclose = () => { if (active) startPolling(); };
    } catch {
      startPolling();
    }
    // If no trades arrive over the stream within six seconds, poll every five.
    const fallback = window.setTimeout(() => { if (!streamed) startPolling(); }, 6000);
    setNow(Date.now());
    const tick = window.setInterval(() => setNow(Date.now()), 1000);
    return () => {
      active = false;
      window.clearTimeout(fallback);
      window.clearInterval(tick);
      if (poll !== undefined) window.clearInterval(poll);
      socket?.close();
    };
  }, [mint]);
  const label = { connecting: "Connecting", stream: "Live over the API stream", polling: "Polling every five seconds", offline: "Trade feed unavailable" }[source];
  return (
    <section className="trades" aria-labelledby="trades-title">
      <div className="sim-head"><h2 id="trades-title">Live trades</h2><span className={`feed feed-${source}`}><i aria-hidden="true" />{label}</span></div>
      {trades.length ? (
        <ol className="trade-list" aria-live="polite">
          {trades.map((trade) => (
            <li key={trade.tx_hash}>
              <span className={`kind ${trade.kind === "sell" ? "sell" : "buy"}`}>{trade.kind === "sell" ? "Sell" : "Buy"}</span>
              <span className="num">{trade.volume_usd !== null ? money(trade.volume_usd) : "No value"}</span>
              <span className="num muted">{trade.price_usd !== null ? `${price(trade.price_usd)} per ${symbol}` : ""}</span>
              <a className="muted" href={`https://solscan.io/tx/${trade.tx_hash}`} target="_blank" rel="noreferrer">{now === null ? trade.block_timestamp.slice(11, 19) : timeAgo(Date.parse(trade.block_timestamp), now)}</a>
            </li>
          ))}
        </ol>
      ) : source === "offline" ? (
        <EmptyState title="No trades to show." message="Neither the stream nor the trades endpoint answered. Nothing is filled in." />
      ) : (
        <p className="chart-note">Waiting for the first trades from the deepest pool.</p>
      )}
    </section>
  );
}

function TokenShareRow({ data }: { data: ExitData }) {
  const [url, setUrl] = useState(`/token/${data.mint}`);
  useEffect(() => setUrl(window.location.href), []);
  const text = `A ${money(1000)} ${data.token_symbol} sale may take home ${money(data.exit_usd)} after a ${percent(data.haircut_pct)} haircut.`;
  const intent = `https://x.com/intent/tweet?text=${encodeURIComponent(text)}&url=${encodeURIComponent(url)}`;
  return <div className="share-row"><a className="share-button" href={intent} target="_blank" rel="noreferrer">Share on X</a><CopyButton value={url} label="Copy link" /></div>;
}

export type TokenSummary = Pick<ExitData, "mint" | "token_name" | "token_symbol" | "spot_price_usd">;

/** Name, symbol and spot price render first; confidence and flags stream into their slots. */
export function TokenHeader({ summary, confidence, flags }: { summary: TokenSummary; confidence: React.ReactNode; flags: React.ReactNode }) {
  return (
    <header className="token-header">
      <p className="eyebrow">Token exit</p>
      <h1>{summary.token_name} <span>{summary.token_symbol}</span></h1>
      <div className="token-meta">
        <span className="spot"><span className="field-label">Spot</span><span className="num">{price(summary.spot_price_usd)}</span></span>
        <AddressChip address={summary.mint} />
        {confidence}
      </div>
      <CoinGeckoAttribution />
      {flags}
    </header>
  );
}

export function TokenConfidence({ data }: { data: ExitData }) {
  return <span className="muted-copy">Confidence {data.confidence} of 100</span>;
}

const ROUTE_NOTES: Record<string, { label: string; detail: string }> = {
  two_hop: { label: "Two hop exit", detail: "No pool pays out SOL or dollars directly, so the sale goes through another token first, then into SOL or dollars." },
  direct_and_two_hop: { label: "Two hop exit", detail: "Part of a large sale may go through another token first, where that path is deeper than the direct pools." },
};

export function TokenFlags({ data }: { data: ExitData }) {
  const flags = useMemo(() => flagViews(data.flags), [data.flags]);
  const route = data.exit_route ? ROUTE_NOTES[data.exit_route] : undefined;
  return (
    <div className="flag-row" aria-label="Risk flags">
      {route ? <FlagBadge label={route.label} tone="neutral" detail={route.detail} /> : null}
      {flags.map((flag) => <FlagBadge key={flag.label} label={flag.label} tone={flag.tone} detail={flag.detail} />)}
    </div>
  );
}

/** The size slider, exit curve and time windows share one sale size. */
export function TokenExit({ data }: { data: ExitData }) {
  const [size, setSize] = useState(() => Math.min(1000, data.curve[data.curve.length - 1]?.size_usd ?? 1000));
  return (
    <>
      <Simulator data={data} size={size} onSize={setSize} />
      <TimeWindows data={data} size={size} />
    </>
  );
}

export function TokenDetails({ data }: { data: ExitData }) {
  return (
    <>
      <div className="token-grid">
        <Pools data={data} />
        <Holders data={data} />
      </div>
      <LiveTrades mint={data.mint} symbol={data.token_symbol} />
      <TokenShareRow data={data} />
      <p className="source-note">Pools, prices, holders and trades from CoinGecko API. Authorities checked on Solana mainnet. Estimates only, not a quote.</p>
    </>
  );
}
