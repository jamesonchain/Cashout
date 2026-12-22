"use client";

import Link from "next/link";
import { useEffect, useMemo, useState } from "react";
import type { AccuracyData, BreakdownData, ModelComparison, ScoreGroup } from "@/app/components/api";
import { EmptyState } from "@/app/components/shared";
import { usePrefetchRoutes } from "@/app/components/use-prefetch-routes";
import { binByTime, groupRuns, parseTime, sizeOrder, timeAgo } from "@/lib/accuracy";
import { shortAddress } from "@/lib/address";
import { bps, bpsInWords, money, wholeMoney } from "@/lib/format";
import { BarChart, BarRow, ScatterChart, TimeChart } from "./charts";

const REASONS: Record<string, string> = {
  engine_formula_corrected_before_stage3_completion: "taken before an engine formula fix and kept out of the score",
  snapshot_quote_gap_above_15_seconds: "the pool snapshot and the quote were more than 15 seconds apart",
};

function LiveTimer({ at }: { at: number }) {
  const [now, setNow] = useState<number | null>(null);
  useEffect(() => {
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  return <time dateTime={new Date(at).toISOString()} className="num">{now === null ? new Date(at).toISOString().slice(0, 16).replace("T", " ") : timeAgo(at, now)}</time>;
}

const WORDS = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "All ten"];

/** Describes the worst samples from their own sizes, dexes and repeats. */
function worstSummary(samples: AccuracyData["worst_samples"]): string {
  if (!samples.length) return "";
  const count = (values: string[]) => [...values.reduce((map, value) => map.set(value, (map.get(value) ?? 0) + 1), new Map<string, number>())].sort((left, right) => right[1] - left[1]);
  const [topSize, sizeCount] = count(samples.map((sample) => wholeMoney(sample.size_usd)))[0];
  const [topDex, dexCount] = count(samples.map((sample) => sample.dex))[0];
  const repeated = count(samples.map((sample) => sample.mint)).filter(([, times]) => times > 1).length;
  const word = (value: number) => (value === samples.length && samples.length === 10 ? WORDS[10] : WORDS[value] ?? String(value));
  return `${word(sizeCount)} of the worst are ${topSize} sales and ${word(dexCount).toLowerCase()} routed through ${topDex}. Large sales of thin tokens miss most, because liquidity moves between our snapshot and the quote and Jupiter can route through pools we do not index.${repeated ? ` ${word(repeated)} ${repeated === 1 ? "token appears" : "tokens appear"} twice because both runs sampled ${repeated === 1 ? "it" : "them"}.` : ""}`;
}

function utcDay(time: number): string {
  return new Date(time).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
}

type Steps = { exitPairs: ModelComparison | null; onchain: ModelComparison | null };

function ErrorTable({ title, groups, order }: { title: string; groups: Record<string, { count: number; median_abs_error_bps: number; p90_abs_error_bps: number }>; order?: (left: string, right: string) => number }) {
  const rows = Object.entries(groups).sort(order ? ([a], [b]) => order(a, b) : ([, a], [, b]) => b.count - a.count);
  return (
    <table className="error-table">
      <caption>{title}</caption>
      <thead><tr><th scope="col">Group</th><th scope="col">Samples</th><th scope="col">Median</th><th scope="col">p90</th></tr></thead>
      <tbody>{rows.map(([label, metric]) => <tr key={label}><th scope="row">{label}</th><td className="num">{metric.count.toLocaleString("en-US")}</td><td className="num">{Math.round(metric.median_abs_error_bps)} bps</td><td className="num">{Math.round(metric.p90_abs_error_bps)} bps</td></tr>)}</tbody>
    </table>
  );
}

function GroupTable({ title, rows }: { title: string; rows: [string, ScoreGroup][] }) {
  return (
    <table className="error-table">
      <caption>{title}</caption>
      <thead><tr><th scope="col">Group</th><th scope="col">Samples</th><th scope="col">Median</th><th scope="col">p90</th></tr></thead>
      <tbody>
        {rows.map(([label, group]) => (
          <tr key={label}>
            <th scope="row">{label}</th>
            <td className="num">{group.samples.toLocaleString("en-US")}</td>
            {group.enough_data && group.median_abs_error_bps !== null && group.p90_abs_error_bps !== null
              ? <><td className="num">{Math.round(group.median_abs_error_bps)} bps</td><td className="num">{Math.round(group.p90_abs_error_bps)} bps</td></>
              : <td colSpan={2} className="muted">Not enough data</td>}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function StepTable({ title, step }: { title: string; step: ModelComparison }) {
  const sizes = Object.entries(step.by_size_bucket).sort(([a], [b]) => sizeOrder(a, b));
  const cell = (value: number) => `${Math.round(value)} bps`;
  return (
    <table className="error-table">
      <caption>{title}</caption>
      <thead><tr><th scope="col">Size</th><th scope="col">Samples</th><th scope="col">Median before</th><th scope="col">Median now</th><th scope="col">p90 before</th><th scope="col">p90 now</th></tr></thead>
      <tbody>
        <tr><th scope="row">All sizes</th><td className="num">{step.samples.toLocaleString("en-US")}</td><td className="num">{cell(step.baseline.median_abs_error_bps)}</td><td className="num">{cell(step.current.median_abs_error_bps)}</td><td className="num">{cell(step.baseline.p90_abs_error_bps)}</td><td className="num">{cell(step.current.p90_abs_error_bps)}</td></tr>
        {sizes.map(([size, pair]) => <tr key={size}><th scope="row">{size}</th><td className="num">{pair.current.count.toLocaleString("en-US")}</td><td className="num">{cell(pair.baseline.median_abs_error_bps)}</td><td className="num">{cell(pair.current.median_abs_error_bps)}</td><td className="num">{cell(pair.baseline.p90_abs_error_bps)}</td><td className="num">{cell(pair.current.p90_abs_error_bps)}</td></tr>)}
      </tbody>
    </table>
  );
}

export function AccuracyView({ data, current = null, steps = { exitPairs: null, onchain: null } }: { data: AccuracyData; current?: BreakdownData | null; steps?: Steps }) {
  // The headline is the live model when it has samples; every model's figure stays beside it.
  const headline = data.live_model && data.live_model.count > 0 ? data.live_model : { count: data.samples, median_abs_error_bps: data.median_abs_error_bps, p90_abs_error_bps: data.p90_abs_error_bps };
  const runs = useMemo(() => groupRuns(data.samples_detail), [data.samples_detail]);
  const bins = useMemo(() => binByTime(data.samples_detail, 5), [data.samples_detail]);
  // samples_detail is the newest page only, so whole-scoreboard counts come from the API.
  const pageDays = useMemo(() => new Set(data.samples_detail.map((sample) => utcDay(parseTime(sample.quote_at)))).size, [data.samples_detail]);
  const pageTokens = useMemo(() => new Set(data.samples_detail.map((sample) => sample.mint)).size, [data.samples_detail]);
  const days = data.day_count ?? pageDays;
  const tokens = data.token_count ?? pageTokens;
  usePrefetchRoutes(data.worst_samples.map((sample) => `/token/${sample.mint}`));
  const sizeRows: BarRow[] = Object.entries(data.by_size_bucket).sort(([left], [right]) => sizeOrder(left, right)).map(([label, metric]) => ({ label: `${label} sale`, count: metric.count, median: metric.median_abs_error_bps, p90: metric.p90_abs_error_bps }));
  const dexRows: BarRow[] = Object.entries(data.by_dex).sort(([, left], [, right]) => right.count - left.count).map(([label, metric]) => ({ label, count: metric.count, median: metric.median_abs_error_bps, p90: metric.p90_abs_error_bps }));
  const lastRun = data.last_run_at ? parseTime(data.last_run_at) : null;
  const thin = data.samples < 1000 || days < 7;

  if (!data.samples) {
    return (
      <main className="accuracy-page">
        <header className="accuracy-header"><p className="eyebrow">Accuracy</p><h1>Can you trust the number?</h1></header>
        <EmptyState title="No accepted samples yet." message="The scoreboard fills in after the calibration job records a prediction and a Jupiter quote taken at the same moment." />
      </main>
    );
  }

  return (
    <main className="accuracy-page">
      <header className="accuracy-header">
        <p className="eyebrow">Accuracy</p>
        <h1>Half our estimates land within {bpsInWords(headline.median_abs_error_bps)} of a real Jupiter quote.</h1>
        <p className="lede">Nine in ten land within {bpsInWords(headline.p90_abs_error_bps)}. The other one in ten misses by more, mostly on large sales of thin tokens. Every miss is below.</p>
      </header>

      <p className="data-sources">Quote data: Jupiter quotes, requested by Cashout at the moment of each prediction. Predictions: the Cashout engine on CoinGecko pool data.</p>

      <section className="score-row" aria-label="Headline numbers">
        <div><span className="field-label">Median error, live model</span><strong className="num">{Math.round(headline.median_abs_error_bps)}<small className="unit">bps</small></strong><small>{headline.count.toLocaleString("en-US")} samples</small></div>
        <div><span className="field-label">P90 error, live model</span><strong className="num">{Math.round(headline.p90_abs_error_bps)}<small className="unit">bps</small></strong><small>All models: median {Math.round(data.median_abs_error_bps)}, p90 {Math.round(data.p90_abs_error_bps)} bps</small></div>
        <div><span className="field-label">Accepted samples</span><strong className="num">{data.samples.toLocaleString("en-US")}</strong><small>{tokens} tokens</small></div>
        <div><span className="field-label">Last run</span><strong className="timer">{lastRun ? <LiveTimer at={lastRun} /> : "Never"}</strong><small>{data.period_start && data.period_end ? `Covers ${data.period_start.slice(0, 16)} to ${data.period_end.slice(0, 16)} UTC` : "No period yet"}</small></div>
      </section>

      {thin ? (
        <p className="thin-note" role="note">
          This is thin data. {data.samples.toLocaleString("en-US")} samples from {tokens} tokens on {days} {days === 1 ? "day" : "days"}, and the runs share many of the same tokens. Read it as an early check, not a track record. {data.rejected_samples ? `${data.rejected_samples} more samples were rejected: ${Object.entries(data.rejection_reasons).map(([reason, count]) => `${count} ${REASONS[reason] ?? reason.replaceAll("_", " ")}`).join("; ")}.` : ""}
        </p>
      ) : null}

      <section className="chart-card" aria-labelledby="scatter-title">
        <div className="chart-head"><h2 id="scatter-title">Prediction against Jupiter quote</h2><span>The latest {data.samples_detail.length} samples. Log scales; the dashed line is a perfect match.</span></div>
        <ScatterChart samples={data.samples_detail} />
      </section>

      <div className="chart-pair">
        <section className="chart-card" aria-labelledby="size-title">
          <div className="chart-head"><h2 id="size-title">Error by sale size</h2><span>Median bar, p90 shade, in bps</span></div>
          <BarChart rows={sizeRows} />
        </section>
        <section className="chart-card" aria-labelledby="dex-title">
          <div className="chart-head"><h2 id="dex-title">Error by dex</h2><span>Where Jupiter routed the sale</span></div>
          <BarChart rows={dexRows} />
        </section>
      </div>

      {current && current.samples ? (
        <section className="chart-card" aria-labelledby="now-title">
          <div className="chart-head"><h2 id="now-title">The current model, median and p90</h2><span>{current.samples.toLocaleString("en-US")} samples since the last model change</span></div>
          {current.scoreboard ? (
            <div className="table-pair">
              <GroupTable title="By venue of the main pool" rows={current.scoreboard.by_venue} />
              <GroupTable title="By sale size" rows={current.scoreboard.by_size_range} />
            </div>
          ) : (
            <div className="table-pair">
              <ErrorTable title="By sale size" groups={current.by_size_bucket} order={sizeOrder} />
              <ErrorTable title="By main pool" groups={current.by_dex} />
            </div>
          )}
          <p className="chart-readout">Groups with fewer than 20 samples show their count only.</p>
        </section>
      ) : null}

      {steps.exitPairs || steps.onchain ? (
        <section className="chart-card" aria-labelledby="changed-title">
          <div className="chart-head"><h2 id="changed-title">What changed</h2><span>Each change scored against the old model on the same quotes</span></div>
          <p className="chart-readout">First, the engine stopped counting pools that pair a token with another small token, such as new launches quoted in it. Selling into those buys that other token, not dollars. Second, Orca, Raydium CLMM and Meteora DLMM pools are now read from their live ticks and bins, and PumpSwap pools from their live reserves and fee tier, and the sale is simulated on them instead of assuming an even spread of liquidity and one fee.</p>
          <div className="table-pair">
            {steps.exitPairs ? <StepTable title="Only SOL and dollar pools count" step={steps.exitPairs} /> : null}
            {steps.onchain ? <StepTable title="Pools read onchain, against the constant product curve" step={steps.onchain} /> : null}
          </div>
        </section>
      ) : null}

      <section className="chart-card" aria-labelledby="time-title">
        <div className="chart-head"><h2 id="time-title">Error over time</h2><span>Five minute windows. Dot is the median, ring is p90.</span></div>
        <TimeChart bins={bins} />
        {bins.length < 6 ? <p className="chart-readout">Only {bins.length} windows so far, so there is no trend to read yet.</p> : null}
      </section>

      <section className="worst" aria-labelledby="worst-title">
        <div className="chart-head"><h2 id="worst-title">The ten worst samples</h2><span>Shown in full</span></div>
        <table className="worst-table">
          <thead><tr><th scope="col">Token</th><th scope="col">Sale</th><th scope="col">We said</th><th scope="col">Jupiter quoted</th><th scope="col">Error</th><th scope="col">Dex</th></tr></thead>
          <tbody>
            {data.worst_samples.map((sample) => (
              <tr key={`${sample.mint}-${sample.size_usd}-${sample.quote_at}`}>
                <th scope="row"><Link href={`/token/${sample.mint}`}>{sample.symbol ?? shortAddress(sample.mint)}</Link></th>
                <td data-label="Sale" className="num">{wholeMoney(sample.size_usd)}</td>
                <td data-label="We said" className="num">{money(sample.predicted_exit_usd)}</td>
                <td data-label="Jupiter quoted" className="num">{money(sample.quoted_exit_usd)}</td>
                <td data-label="Error" className="num miss">{bps(sample.error_bps)}</td>
                <td data-label="Dex">{sample.dex}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <p className="chart-readout">{worstSummary(data.worst_samples)}</p>
      </section>

      <section className="how" aria-labelledby="how-title">
        <h2 id="how-title">How we measure</h2>
        <ol>
          <li>We take a fresh pool snapshot from CoinGecko and ask the engine what a 100, 1,000 or 10,000 dollar sale would return.</li>
          <li>At the same moment we ask Jupiter for a real quote to sell that amount for USDT.</li>
          <li>We publish the gap in basis points. If the snapshot and the quote are more than 15 seconds apart, the sample is rejected and counted, not hidden.</li>
        </ol>
        <p>Nothing is tuned to make the score look better. Jupiter returned not tradable for the USDC route during the run, so quotes use USDT.</p>
      </section>
    </main>
  );
}
