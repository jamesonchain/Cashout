"use client";

import { CoinGeckoAttribution } from "@/app/components/coingecko-attribution";
import gsap from "gsap";
import { ScrollTrigger } from "gsap/ScrollTrigger";
import Link from "next/link";
import { RefObject, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AccuracyData, getApi, RegistryData } from "@/app/components/api";
import { shortAddress } from "@/lib/address";
import { bps, bpsInWords, compactMoney, money, percent } from "@/lib/format";
import { priceVersusExit } from "@/lib/melt";
import { interpolate, SLIDER_STEPS, sizeFromSlider, sliderFromSize } from "@/lib/token";
import type { DemoData } from "./data";

gsap.registerPlugin(ScrollTrigger);
const useIsoLayoutEffect = typeof window === "undefined" ? useEffect : useLayoutEffect;

/** Pins `scene` and scrubs the timeline that `build` fills. Does nothing under reduced motion. */
function usePinnedScene(scene: RefObject<HTMLElement | null>, reduced: boolean, ready: boolean, build: (timeline: gsap.core.Timeline) => void, deps: unknown[]) {
  useIsoLayoutEffect(() => {
    if (reduced || !ready || !scene.current) return;
    const element = scene.current;
    // Pin only when the scene fits on screen; a taller scene would hide its own content while
    // pinned, so it scrubs in place instead. Pinned scenes fill the viewport (the `pinned` class).
    const fits = element.scrollHeight <= window.innerHeight * 0.92;
    if (fits) element.classList.add("pinned");
    const context = gsap.context(() => {
      const timeline = gsap.timeline({
        scrollTrigger: fits
          ? { trigger: element, start: "top top", end: "+=120%", pin: true, scrub: 0.6, invalidateOnRefresh: true }
          : { trigger: element, start: "top 75%", end: "bottom 60%", scrub: 0.6, invalidateOnRefresh: true },
      });
      build(timeline);
    }, scene);
    // Scenes pin when their data arrives, in any order. Re-sort and refresh so every trigger
    // accounts for the pin spacing of the scenes above it.
    ScrollTrigger.sort();
    ScrollTrigger.refresh();
    return () => {
      context.revert();
      element.classList.remove("pinned");
      ScrollTrigger.refresh();
    };
  }, [reduced, ready, ...deps]);
}

/** Scene 1: the price a token shows against what a sale of it really pays. */
function ProblemScene({ demo, reduced }: { demo: DemoData; reduced: boolean }) {
  const scene = useRef<HTMLElement>(null);
  const exitBar = useRef<HTMLDivElement>(null);
  const exitValue = useRef<HTMLSpanElement>(null);
  const lostValue = useRef<HTMLSpanElement>(null);
  const curveMax = demo.depth.curve[demo.depth.curve.length - 1]?.size_usd ?? 25_000;
  const result = useMemo(() => priceVersusExit(demo.depth.curve, Math.min(25_000, curveMax)), [demo.depth.curve, curveMax]);
  const share = result.size > 0 ? (result.exit / result.size) * 100 : 0;
  usePinnedScene(scene, reduced, true, (timeline) => {
    const state = { share: 100 };
    timeline.fromTo(state, { share: 100 }, {
      share,
      ease: "power2.inOut",
      onUpdate: () => {
        if (exitBar.current) exitBar.current.style.width = `${state.share}%`;
        const exit = (result.size * state.share) / 100;
        if (exitValue.current) exitValue.current.textContent = money(exit);
        if (lostValue.current) lostValue.current.textContent = `−${money(result.size - exit)}`;
      },
    });
  }, [share, result.size]);
  return (
    <div className="pin-wrap">
      <section ref={scene} className="story-scene problem" aria-labelledby="problem-title">
        <p className="eyebrow">01 The problem</p>
        <h2 id="problem-title">The price says one thing. <span>The exit says another.</span></h2>
        <p className="story-lede">Selling {money(result.size)} of {demo.depth.token_symbol} at the screen price, against what the pools would actually pay right now.</p>
        <div className="bars" role="img" aria-label={`Price value ${money(result.size)}. Real exit ${money(result.exit)}. Lost ${money(result.lost)}, ${percent(result.lostPct)}.`}>
          <div className="bar-row"><span className="bar-label">Price says</span><div className="bar-track"><div className="bar price" style={{ width: "100%" }} /></div><b className="num">{money(result.size)}</b></div>
          <div className="bar-row"><span className="bar-label">Exit pays</span><div className="bar-track"><div className="bar gap" /><div ref={exitBar} className="bar exit" style={{ width: reduced ? `${share}%` : "100%" }} /></div><b className="num gain"><span ref={exitValue}>{money(reduced ? result.exit : result.size)}</span></b></div>
          <p className="bar-lost">The market keeps <span ref={lostValue} className="num deduction">−{money(reduced ? result.lost : 0)}</span>, {percent(result.lostPct)} of the sale.</p>
        </div>
        <CoinGeckoAttribution className="cg-bars" />
      </section>
    </div>
  );
}

/** Scene 2: a working mini simulator over the same curve. */
function SimulatorScene({ demo, reduced }: { demo: DemoData; reduced: boolean }) {
  const scene = useRef<HTMLElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const path = useRef<SVGPathElement>(null);
  const curve = demo.depth.curve;
  const min = curve[0]?.size_usd ?? 10;
  const max = curve[curve.length - 1]?.size_usd ?? 1_000_000;
  const [size, setSize] = useState(() => Math.min(10_000, max));
  const at = interpolate(curve, size);
  const width = 600;
  const height = 220;
  const x = (value: number) => (Math.log(value / min) / Math.log(max / min)) * width;
  // The vertical scale spans this token's own range of exit rates, so the fall is visible.
  const lowest = Math.min(...curve.map((point) => point.exit_usd / point.size_usd));
  const floor = Math.max(0, lowest - (1 - lowest) * 0.08);
  const y = (rate: number) => 8 + (1 - (rate - floor) / (1 - floor || 1)) * (height - 16);
  const d = useMemo(() => curve.map((point, index) => `${index ? "L" : "M"}${x(point.size_usd).toFixed(1)},${y(point.exit_usd / point.size_usd).toFixed(1)}`).join(""), [curve]); // eslint-disable-line react-hooks/exhaustive-deps
  usePinnedScene(scene, reduced, true, (timeline) => {
    const length = path.current?.getTotalLength() ?? 1000;
    if (path.current) gsap.set(path.current, { strokeDasharray: length, strokeDashoffset: length });
    timeline.fromTo(panel.current, { clipPath: "circle(40% at 50% 50%)" }, { clipPath: "circle(75% at 50% 50%)", ease: "power2.out", duration: 0.5 })
      .to(path.current, { strokeDashoffset: 0, ease: "none", duration: 0.5 }, 0.15);
  }, [d]);
  return (
    <div className="pin-wrap">
      <section ref={scene} className="story-scene simulator-scene" aria-labelledby="sim-scene-title">
        <p className="eyebrow">02 Try it</p>
        <h2 id="sim-scene-title">Drag the size. <span>Watch the rate fall.</span></h2>
        <div ref={panel} className="mini-sim">
          <svg viewBox={`0 0 ${width} ${height}`} className="mini-curve" role="img" aria-label={`Exit rate for ${demo.depth.token_symbol} from ${compactMoney(min)} to ${compactMoney(max)}`}>
            <line x1="0" x2={width} y1={y(1)} y2={y(1)} className="mini-paper" />
            <path ref={path} d={d} className="mini-path" />
            <circle cx={x(at.size)} cy={y(at.size > 0 ? at.exit / at.size : 1)} r="7" className="mini-dot" />
          </svg>
          <label className="sr-only" htmlFor="mini-slider">Sale size</label>
          <input id="mini-slider" type="range" min={0} max={SLIDER_STEPS} value={sliderFromSize(size, min, max)} onChange={(event) => setSize(sizeFromSlider(Number(event.target.value), min, max))} aria-valuetext={`${money(size)} sale, you get ${money(at.exit)}`} />
          <div className="mini-numbers">
            <div><span className="field-label">Sell</span><b className="num">{money(at.size)}</b></div>
            <div><span className="field-label">You get</span><b className="num gain">{money(at.exit)}</b></div>
            <div><span className="field-label">Haircut</span><b className="num deduction">{percent(at.haircutPct, 2)}</b></div>
          </div>
          <Link className="story-link" href={`/token/${demo.depth.mint}`}>Open the full {demo.depth.token_symbol} simulator</Link>
        </div>
      </section>
    </div>
  );
}

/** Scene 3: predictions meet real Jupiter quotes. */
function AccuracyScene({ reduced }: { reduced: boolean }) {
  const scene = useRef<HTMLElement>(null);
  const [data, setData] = useState<AccuracyData | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => { getApi<AccuracyData>("/v1/accuracy").then(setData).catch(() => setFailed(true)); }, []);
  const points = useMemo(() => {
    const samples = (data?.samples_detail ?? []).filter((sample) => sample.predicted_exit_usd > 0 && sample.quoted_exit_usd > 0).slice(-160);
    const values = samples.flatMap((sample) => [sample.predicted_exit_usd, sample.quoted_exit_usd]);
    const low = Math.log(Math.min(...values) * 0.8);
    const high = Math.log(Math.max(...values) * 1.2);
    const scale = (value: number) => (Math.log(value) - low) / (high - low);
    return samples.map((sample) => ({ x: scale(sample.predicted_exit_usd), predicted: scale(sample.predicted_exit_usd), quoted: scale(sample.quoted_exit_usd), key: `${sample.mint}${sample.size_usd}${sample.quote_at}` }));
  }, [data]);
  usePinnedScene(scene, reduced, points.length > 0, (timeline) => {
    const dots = gsap.utils.toArray<SVGCircleElement>(".acc-dot");
    timeline.fromTo(dots, { attr: { cy: (index: number) => 300 - points[index].predicted * 280 } }, { attr: { cy: (index: number) => 300 - points[index].quoted * 280 }, ease: "power3.inOut", stagger: { each: 0.004, from: "random" } });
  }, [points]);
  return (
    <div className="pin-wrap">
      <section ref={scene} className="story-scene accuracy-scene" aria-labelledby="acc-scene-title">
        <p className="eyebrow">03 Checked</p>
        <h2 id="acc-scene-title">Every prediction meets a real quote.</h2>
        {data ? (
          <>
            <p className="story-lede">Each dot starts where we predicted and moves to what Jupiter actually quoted at the same moment. Half land within {bpsInWords(data.median_abs_error_bps)}.</p>
            <div className="acc-layout">
              <svg viewBox="0 0 300 300" className="acc-plot" role="img" aria-label={`${points.length} recent samples. Median error ${bps(data.median_abs_error_bps)}, p90 ${bps(data.p90_abs_error_bps)}.`}>
                <line x1="0" y1="300" x2="300" y2="0" className="acc-diagonal" />
                {points.map((point) => <circle key={point.key} className="acc-dot" cx={point.x * 300} cy={300 - (reduced ? point.quoted : point.predicted) * 280} r="3" />)}
              </svg>
              <dl className="acc-numbers">
                <div><dt>Median error</dt><dd className="num">{Math.round(data.median_abs_error_bps)}<small>bps</small></dd></div>
                <div><dt>P90 error</dt><dd className="num">{Math.round(data.p90_abs_error_bps)}<small>bps</small></dd></div>
                <div><dt>Samples</dt><dd className="num">{data.samples.toLocaleString("en-US")}</dd></div>
              </dl>
            </div>
            <Link className="story-link" href="/accuracy">See every miss on the scoreboard</Link>
          </>
        ) : <p className="story-lede">{failed ? "The accuracy service did not answer, so no score is shown." : "Loading the latest checks."}</p>}
      </section>
    </div>
  );
}

/** Scene 4: the onchain registry, one tile per live account. */
function RegistryScene({ reduced }: { reduced: boolean }) {
  const scene = useRef<HTMLElement>(null);
  const [data, setData] = useState<RegistryData | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => { getApi<RegistryData>("/v1/registry").then(setData).catch(() => setFailed(true)); }, []);
  const live = useMemo(() => (data?.tokens ?? []).filter((token) => token.onchain).sort((left, right) => (left.onchain?.haircut_bps[3] ?? 0) - (right.onchain?.haircut_bps[3] ?? 0)), [data]);
  usePinnedScene(scene, reduced, live.length > 0, (timeline) => {
    timeline.fromTo(".reg-tile", { rotateX: -55, autoAlpha: 0.35, transformOrigin: "50% 0%" }, { rotateX: 0, autoAlpha: 1, ease: "back.out(1.6)", stagger: { each: 0.02, grid: "auto", from: "start" } });
  }, [live.length]);
  return (
    <div className="pin-wrap">
      <section ref={scene} className="story-scene registry-scene" aria-labelledby="reg-scene-title">
        <p className="eyebrow">04 Onchain</p>
        <h2 id="reg-scene-title">{live.length ? <><span className="num">{live.length}</span> tokens, readable by any program.</> : "Depth, readable by any program."}</h2>
        {data ? (
          <>
            <p className="story-lede">A keeper writes each token&apos;s haircuts and max clean exit to a Solana devnet program every five minutes. Lighter tiles lose less on a 100K dollar sale.</p>
            <div className="reg-grid" role="list" aria-label="Registry accounts">
              {live.map((token) => {
                const haircut = (token.onchain?.haircut_bps[3] ?? 0) / 100;
                // Two bands so text always clears 4.5 to 1: light tiles with dark text under a 50
                // percent haircut, dark tiles with light text above it.
                const alpha = haircut < 50 ? 0.92 - haircut * 0.0074 : 0.38 - (haircut - 50) * 0.006;
                return (
                  <a key={token.mint} role="listitem" className="reg-tile" href={`https://solscan.io/account/${token.onchain?.address}?cluster=devnet`} target="_blank" rel="noreferrer" style={{ background: `rgba(244,241,234,${alpha.toFixed(2)})`, color: haircut < 50 ? "#111418" : "#f4f1ea" }} title={`${token.symbol ?? shortAddress(token.mint)}: ${percent(haircut)} haircut on 100K dollars`}>
                    <span>{token.symbol ?? shortAddress(token.mint)}</span>
                  </a>
                );
              })}
            </div>
            <p className="story-foot"><a href={`https://solscan.io/account/${data.program_id}?cluster=devnet`} target="_blank" rel="noreferrer">Program {shortAddress(data.program_id)} on Solscan</a> · <Link href="/registry">Read the registry</Link></p>
          </>
        ) : <p className="story-lede">{failed ? "The registry did not answer, so no accounts are shown." : "Reading the devnet registry."}</p>}
      </section>
    </div>
  );
}

export function Story({ demo, reduced }: { demo: DemoData; reduced: boolean }) {
  return (
    <div className={`story ${reduced ? "story-static" : ""}`}>
      <ProblemScene demo={demo} reduced={reduced} />
      <SimulatorScene demo={demo} reduced={reduced} />
      <AccuracyScene reduced={reduced} />
      <RegistryScene reduced={reduced} />
    </div>
  );
}
