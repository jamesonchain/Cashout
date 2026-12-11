"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import { parseTime, timeAgo } from "@/lib/accuracy";
import { shortAddress } from "@/lib/address";
import { bps, money, wholeMoney } from "@/lib/format";
import { AccuracyData, AccuracySample, getApi } from "./api";

function Item({ sample }: { sample: AccuracySample }) {
  return (
    <span className="strip-item">
      <b>{sample.symbol ?? shortAddress(sample.mint)}</b>
      <span className="num">{wholeMoney(sample.size_usd)}</span>
      <span>we said <span className="num">{money(sample.predicted_exit_usd)}</span></span>
      <span>Jupiter <span className="num">{money(sample.quoted_exit_usd)}</span></span>
      <span className="err">{bps(sample.error_bps)}</span>
    </span>
  );
}

/** The latest 20 accuracy samples from the API. Refreshes every minute. Shows nothing if empty. */
export function LiveStrip() {
  const [samples, setSamples] = useState<AccuracySample[]>([]);
  const [lastRun, setLastRun] = useState<number | null>(null);
  const [now, setNow] = useState<number | null>(null);
  useEffect(() => {
    let active = true;
    const load = () => getApi<AccuracyData>("/v1/accuracy").then((data) => {
      if (!active) return;
      setSamples(data.latest_samples);
      setLastRun(data.last_run_at ? parseTime(data.last_run_at) : null);
    }).catch(() => undefined);
    void load();
    setNow(Date.now());
    const refresh = window.setInterval(load, 60_000);
    const tick = window.setInterval(() => setNow(Date.now()), 1000);
    return () => { active = false; window.clearInterval(refresh); window.clearInterval(tick); };
  }, []);
  // Reserve the strip's height before data arrives so the hero below never shifts.
  if (!samples.length) return <div className="live-strip live-strip-placeholder" aria-hidden="true" />;
  return (
    <section className="live-strip" aria-label="Latest predictions checked against Jupiter quotes">
      <span className="live-strip-label">
        Latest checks against Jupiter{lastRun && now ? `, run ${timeAgo(lastRun, now)}` : ""}. <Link href="/accuracy">See all</Link>
      </span>
      <div className="live-strip-track" tabIndex={0} aria-label="Latest samples, scrolls slowly. Hover or focus to pause.">
        <div className="live-strip-row">
          {samples.map((sample) => <Item key={`a${sample.mint}${sample.size_usd}${sample.quote_at}`} sample={sample} />)}
          <span aria-hidden="true" style={{ display: "contents" }}>
            {samples.map((sample) => <Item key={`b${sample.mint}${sample.size_usd}${sample.quote_at}`} sample={sample} />)}
          </span>
        </div>
      </div>
    </section>
  );
}
