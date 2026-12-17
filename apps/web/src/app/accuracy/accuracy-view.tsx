"use client";

import Link from "next/link";
import { useEffect, useMemo, useState } from "react";
import type { AccuracyData } from "@/app/components/api";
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

export function AccuracyView({ data }: { data: AccuracyData }) {
  const runs = useMemo(() => groupRuns(data.samples_detail), [data.samples_detail]);
  const bins = useMemo(() => binByTime(data.samples_detail, 5), [data.samples_detail]);
  const days = useMemo(() => new Set(data.samples_detail.map((sample) => utcDay(parseTime(sample.quote_at)))).size, [data.samples_detail]);
  const tokens = useMemo(() => new Set(data.samples_detail.map((sample) => sample.mint)).size, [data.samples_detail]);
  usePrefetchRoutes(data.worst_samples.map((sample) => `/token/${sample.mint}`));
  const sizeRows: BarRow[] = Object.entries(data.by_size_bucket).sort(([left], [right]) => sizeOrder(left, right)).map(([label, metric]) => ({ label: `${label} sale`, count: metric.count, median: metric.median_abs_error_bps, p90: metric.p90_abs_error_bps }));
  const dexRows: BarRow[] = Object.entries(data.by_dex).sort(([, left], [, right]) => right.count - left.count).map(([label, metric]) => ({ label, count: metric.count, median: metric.median_abs_error_bps, p90: metric.p90_abs_error_bps }));
  const lastRun = data.last_run_at ? parseTime(data.last_run_at) : null;
  const thin = data.samples < 1000 || runs.length < 7 || days < 7;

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
        <h1>Half our estimates land within {bpsInWords(data.median_abs_error_bps)} of a real Jupiter quote.</h1>
        <p className="lede">Nine in ten land within {bpsInWords(data.p90_abs_error_bps)}. The other one in ten misses by more, mostly on large sales of thin tokens. Every miss is below.</p>
      </header>

      <p className="data-sources">Quote data: Jupiter quotes, requested by Cashout at the moment of each prediction. Predictions: the Cashout engine on CoinGecko pool data.</p>

      <section className="score-row" aria-label="Headline numbers">
        <div><span className="field-label">Median error</span><strong className="num">{Math.round(data.median_abs_error_bps)}<small className="unit">bps</small></strong></div>
        <div><span className="field-label">P90 error</span><strong className="num">{Math.round(data.p90_abs_error_bps)}<small className="unit">bps</small></strong></div>
        <div><span className="field-label">Accepted samples</span><strong className="num">{data.samples.toLocaleString("en-US")}</strong><small>{tokens} tokens</small></div>
        <div><span className="field-label">Last run</span><strong className="timer">{lastRun ? <LiveTimer at={lastRun} /> : "Never"}</strong><small>{data.period_start && data.period_end ? `Covers ${data.period_start.slice(0, 16)} to ${data.period_end.slice(11, 16)} UTC` : "No period yet"}</small></div>
      </section>

      {thin ? (
        <p className="thin-note" role="note">
          This is thin data. {data.samples.toLocaleString("en-US")} samples from {runs.length} {runs.length === 1 ? "run" : "runs"} on {days} {days === 1 ? "day" : "days"}{runs.length > 1 ? ", and the runs share many of the same tokens" : ""}. Read it as an early check, not a track record. {data.rejected_samples ? `${data.rejected_samples} more samples were rejected: ${Object.entries(data.rejection_reasons).map(([reason, count]) => `${count} ${REASONS[reason] ?? reason.replaceAll("_", " ")}`).join("; ")}.` : ""}
        </p>
      ) : null}

      <section className="chart-card" aria-labelledby="scatter-title">
        <div className="chart-head"><h2 id="scatter-title">Prediction against Jupiter quote</h2><span>Log scales. The dashed line is a perfect match.</span></div>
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
