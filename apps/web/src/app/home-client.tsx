"use client";

import { useReducedMotion } from "motion/react";
import Link from "next/link";
import { useEffect, useRef, useState } from "react";
import { DiscoveryToken, getApi } from "./components/api";
import { LiveStrip } from "./components/live-strip";
import type { DemoData } from "./home/data";
import { Melt } from "./home/melt";
import { Story } from "./home/story";

export default function HomeClient({ pitch, demo }: { pitch: string; demo: DemoData }) {
  const reduced = useReducedMotion() ?? false;
  const progress = useRef(0);
  const [discovery, setDiscovery] = useState<DiscoveryToken[]>([]);
  useEffect(() => {
    getApi<DiscoveryToken[]>("/v1/discovery").then((tokens) => setDiscovery(tokens.slice(0, 5))).catch(() => undefined);
  }, []);
  return (
    <main className="site-shell home">
      <h1 className="sr-only">{pitch} What the market may actually pay.</h1>
      <LiveStrip />
      <Melt demo={demo} progressRef={progress} reduced={reduced} />
      <Story demo={demo} reduced={reduced} />
      <section className="discovery" id="how">
        <div><p className="eyebrow">What is moving</p><h2>Start with the market.</h2></div>
        <div className="token-strip">
          {discovery.length ? discovery.map((token) => <Link className="token-chip" href={`/token/${token.mint}`} key={token.mint}><span>{token.symbol || "Token"}</span><small>{token.name}</small><b>View exit</b></Link>) : <p className="muted-copy">Discovery data will appear when the index has fresh tokens.</p>}
        </div>
      </section>
    </main>
  );
}
