"use client";

import { CoinGeckoAttribution } from "@/app/components/coingecko-attribution";
import type { gsap } from "gsap";
import { FormEvent, MutableRefObject, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ApiError, getApi, WalletData } from "@/app/components/api";
import { isSolanaAddress, shortAddress } from "@/lib/address";
import { money } from "@/lib/format";
import { meltSteps, odometer, WalletSummary } from "@/lib/melt";
import type { DemoData } from "./data";
import { useGsap } from "./gsap-loader";
import { Ribbon } from "./ribbon";


const useIsoLayoutEffect = typeof window === "undefined" ? useEffect : useLayoutEffect;
const COUNT_UP_SECONDS = 1.2;
// The server renders the real paper value. If the page hydrates later than this after the first
// paint, the reader has already seen the number, so it stays instead of dropping back to zero.
const LATE_HYDRATION_MS = 1_000;

/**
 * In Geist Mono a comma or point takes a full digit cell, so "$139,891" read as "$139 , 891".
 * Separators get a narrowing span. The input is always our own formatted number: anything that
 * is not a digit, "$", "," or "." is dropped, so nothing else can reach the HTML.
 */
export function counterHtml(text: string): string {
  return [...text]
    .filter((char) => /[0-9$.,]/.test(char))
    .map((char) => (char === "," || char === "." ? `<span class="sep">${char}</span>` : char))
    .join("");
}

type Shown = { wallet: WalletSummary & { address: string }; source: DemoData["source"] };

function sourceText(source: DemoData["source"], address: string): string {
  if (source.kind === "live") return `Live from the Cashout API for wallet ${shortAddress(address)}.`;
  const day = new Date(source.capturedAt).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
  return `${source.label} ${shortAddress(address)}, taken ${day}. The live API was not used for this view.`;
}

export function Melt({ demo, progressRef, reduced }: { demo: DemoData; progressRef: MutableRefObject<number>; reduced: boolean }) {
  const [shown, setShown] = useState<Shown>({ wallet: demo.wallet, source: demo.source });
  const [address, setAddress] = useState("");
  const [formState, setFormState] = useState<"idle" | "invalid" | "loading" | "error" | "rate-limited" | "empty">("idle");
  const steps = useMemo(() => meltSteps(shown.wallet), [shown.wallet]);
  const scene = useRef<HTMLElement>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const counter = useRef<HTMLSpanElement>(null);
  const counterValue = useRef({ value: demo.wallet.paper_total_usd });
  const stampAnchors = useRef<(HTMLDivElement | null)[]>([]);
  const stamps = useRef<(HTMLDivElement | null)[]>([]);
  const rowAnchors = useRef<(HTMLDivElement | null)[]>([]);
  const rows = useRef<(HTMLDivElement | null)[]>([]);
  const totalRow = useRef<HTMLDivElement>(null);
  const hint = useRef<HTMLParagraphElement>(null);
  const timeline = useRef<gsap.core.Timeline | null>(null);
  const replaying = useRef(false);
  const lib = useGsap(!reduced);
  // First paint shows the real paper value from the server, never placeholder zeros. While it
  // counts, the counter keeps the shape of that value, so its width never changes.
  const template = useRef(money(demo.wallet.paper_total_usd));
  const takeHome = useRef(demo.wallet.take_home_total_usd);
  const [counterText, setCounterText] = useState(() => (reduced ? money(demo.wallet.take_home_total_usd) : template.current));

  const write = (value: number) => {
    counterValue.current.value = value;
    // On the final take home, show the exact figure without odometer padding.
    const landed = Math.abs(value - takeHome.current) < 0.005;
    if (counter.current) counter.current.innerHTML = counterHtml(landed ? money(value) : odometer(template.current, value));
  };

  // Build the melt timeline from the shown wallet. Scroll or a replay drives its progress.
  useIsoLayoutEffect(() => {
    if (reduced || !scene.current || !lib) return;
    const { gsap, ScrollTrigger } = lib;
    const context = gsap.context(() => {
      const offset = (index: number) => {
        const from = stampAnchors.current[index]?.getBoundingClientRect();
        const to = rowAnchors.current[index]?.getBoundingClientRect();
        return from && to ? { x: to.left - from.left, y: to.top + to.height / 2 - (from.top + from.height / 2) } : { x: 0, y: 0 };
      };
      const tl = gsap.timeline({
        paused: true,
        onUpdate: () => { progressRef.current = tl.progress(); },
      });
      if (hint.current) tl.to(hint.current, { autoAlpha: 0, duration: 0.15 }, 0.02);
      steps.forEach((step, index) => {
        const at = 0.15 + index * 1;
        const stamp = stamps.current[index];
        const row = rows.current[index];
        if (!stamp || !row) return;
        tl.fromTo(stamp, { autoAlpha: 0, scale: 1.7, rotate: -8, x: 0, y: 0 }, { autoAlpha: 1, scale: 1, rotate: -3, duration: 0.28, ease: "back.out(3)", immediateRender: false }, at)
          .to(stamp, { keyframes: { x: [-5, 5, -3, 2, 0] }, duration: 0.16, ease: "none" }, at + 0.28)
          .to(stamp, { x: () => offset(index).x, y: () => offset(index).y, scale: 0.55, autoAlpha: 0, duration: 0.42, ease: "power2.in" }, at + 0.5)
          .fromTo(row, { autoAlpha: 0, x: 24 }, { autoAlpha: 1, x: 0, duration: 0.2, ease: "power2.out", immediateRender: false }, at + 0.85)
          .fromTo(counterValue.current, { value: step.before }, { value: step.after, duration: 0.6, ease: "power1.inOut", immediateRender: false, onUpdate: () => write(counterValue.current.value) }, at + 0.3);
      });
      const end = 0.15 + steps.length;
      tl.to(counter.current, { color: "#4FC3A1", textShadow: "0 0 36px rgba(79,195,161,.55)", duration: 0.25 }, end)
        .to(counter.current, { textShadow: "0 0 0 rgba(79,195,161,0)", duration: 0.45 }, end + 0.25)
        .fromTo(totalRow.current, { autoAlpha: 0, y: 12 }, { autoAlpha: 1, y: 0, duration: 0.3, immediateRender: false }, end);
      timeline.current = tl;
      ScrollTrigger.create({
        trigger: scene.current,
        start: "top top",
        end: "+=200%",
        pin: true,
        invalidateOnRefresh: true,
        onRefresh: () => tl.invalidate(),
        onUpdate: (self) => {
          if (!replaying.current) gsap.to(tl, { progress: self.progress, duration: 0.45, ease: "power2.out", overwrite: true });
        },
      });
    }, scene);
    // GSAP loads after first paint, so the story's triggers may exist already: re-sort and
    // refresh so they account for this pin's spacing.
    ScrollTrigger.sort();
    ScrollTrigger.refresh();
    return () => {
      context.revert();
      timeline.current = null;
    };
  }, [reduced, steps, lib]);

  // Count up from zero to the paper value as soon as the page is interactive. This needs no
  // GSAP, so it never waits for the motion chunk to download.
  useEffect(() => {
    if (reduced) return;
    const paint = performance.getEntriesByName("first-contentful-paint")[0]?.startTime ?? 0;
    if (performance.now() - paint > LATE_HYDRATION_MS) return;
    const target = shown.wallet.paper_total_usd;
    let frame = 0;
    let started: number | null = null;
    const step = (time: number) => {
      started ??= time;
      const t = Math.min(1, (time - started) / (COUNT_UP_SECONDS * 1000));
      write(target * (1 - (1 - t) * (1 - t)));
      if (t < 1) frame = requestAnimationFrame(step);
    };
    write(0);
    frame = requestAnimationFrame(step);
    return () => { cancelAnimationFrame(frame); write(target); };
    // Only the first mount counts up; replays run their own sequence.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reduced]);

  useEffect(() => {
    if (reduced) setCounterText(money(shown.wallet.take_home_total_usd));
  }, [reduced, shown.wallet.take_home_total_usd]);

  async function replayWith(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const value = address.trim();
    if (!isSolanaAddress(value)) { setFormState("invalid"); return; }
    setFormState("loading");
    let wallet: WalletData;
    try {
      wallet = await getApi<WalletData>(`/v1/wallet/${encodeURIComponent(value)}`);
    } catch (error) {
      setFormState(error instanceof ApiError && error.status === 429 ? "rate-limited" : "error");
      return;
    }
    if (wallet.paper_total_usd <= 0) { setFormState("empty"); return; }
    setFormState("idle");
    template.current = money(wallet.paper_total_usd);
    takeHome.current = wallet.take_home_total_usd;
    replaying.current = true;
    setShown({ wallet, source: { kind: "live" } });
  }

  // After a new wallet renders, rebuild runs; then replay: count up, then melt over time.
  useEffect(() => {
    if (!replaying.current || reduced || !lib) return;
    const { gsap } = lib;
    const tl = timeline.current;
    if (!tl) return;
    if (counter.current) gsap.set(counter.current, { color: "", textShadow: "none" });
    tl.progress(0);
    write(0);
    const sequence = gsap.timeline({ onComplete: () => { replaying.current = false; } });
    sequence.to(counterValue.current, { value: shown.wallet.paper_total_usd, duration: COUNT_UP_SECONDS, ease: "power2.out", onUpdate: () => write(counterValue.current.value) })
      .to(tl, { progress: 1, duration: 3.6, ease: "none" }, "+=0.3");
    return () => { sequence.kill(); };
  }, [shown, reduced, lib]);

  const ledger = [
    { label: "Paper value", value: money(shown.wallet.paper_total_usd), tone: "" },
    ...steps.map((step) => ({ label: step.label, value: `−${money(step.amount)}`, tone: "deduction" })),
  ];

  return (
    // GSAP wraps a pinned element in a spacer; this wrapper keeps React's own DOM order intact.
    <div className="pin-wrap" ref={wrap}>
    <section ref={scene} className={`melt ${reduced ? "melt-static" : ""}`} aria-labelledby="melt-title" data-source={shown.source.kind} data-address={shown.wallet.address} data-paper={shown.wallet.paper_total_usd.toFixed(2)} data-take-home={shown.wallet.take_home_total_usd.toFixed(2)}>
      {/* The ribbon is the demo wallet's biggest holding: its width follows that token's real exit rate. */}
      <Ribbon curve={demo.depth.curve} progressRef={progressRef} reduced={reduced} />
      <div className="melt-grid">
        <div className="melt-stage">
          <p className="eyebrow" id="melt-title">A payslip for a Solana bag</p>
          <p className="melt-caption">{reduced ? "Take home" : "Paper value, then what the market keeps"}</p>
          <span ref={counter} className={`melt-number ${reduced ? "landed" : ""}`} aria-live="off" dangerouslySetInnerHTML={{ __html: counterHtml(counterText) }} />
          <span className="sr-only">Paper value {money(shown.wallet.paper_total_usd)}. Take home {money(shown.wallet.take_home_total_usd)}.</span>
          <div className="melt-stamps" aria-hidden="true">
            {steps.map((step, index) => (
              <div key={step.key} className="stamp-anchor" ref={(element) => { stampAnchors.current[index] = element; }}>
                <div className="stamp" ref={(element) => { stamps.current[index] = element; }}>
                  <span>{step.label}</span>
                  <b>−{money(step.amount)}</b>
                </div>
              </div>
            ))}
          </div>
          {!reduced ? <p ref={hint} className="melt-hint" aria-hidden="true">Scroll to cash out</p> : null}
          <p className="ribbon-note">Behind the number: the depth of {demo.depth.token_symbol}, the biggest holding. It thins where a bigger sale loses more.</p>
        </div>
        <aside className="melt-ledger" aria-label="Payslip ledger">
          <div className="ledger-head"><span>Payslip</span><span>{shortAddress(shown.wallet.address)}</span></div>
          <div className="ledger-row base"><span>{ledger[0].label}</span><b className="num">{ledger[0].value}</b></div>
          {steps.map((step, index) => (
            <div key={step.key} className="ledger-slot" ref={(element) => { rowAnchors.current[index] = element; }}>
              <div className="ledger-row" ref={(element) => { rows.current[index] = element; }} title={step.explain}>
                <span>{step.label}</span><b className="num deduction">−{money(step.amount)}</b>
              </div>
            </div>
          ))}
          <div className="ledger-row total" ref={totalRow}><span>Take home</span><b className="num gain">{money(shown.wallet.take_home_total_usd)}</b></div>
          <p className="ledger-source">{sourceText(shown.source, shown.wallet.address)}</p>
          <CoinGeckoAttribution className="cg-ledger" />
          <form className="melt-form" onSubmit={replayWith}>
            <label htmlFor="wallet-address">Check any Solana wallet</label>
            <div className="melt-input">
              <input id="wallet-address" value={address} onChange={(event) => { setAddress(event.target.value); setFormState("idle"); }} placeholder="Paste a wallet address" autoComplete="off" spellCheck={false} aria-invalid={formState === "invalid"} aria-describedby="melt-form-status" />
              <button type="submit" disabled={formState === "loading"}>{formState === "loading" ? "Reading" : "Cash out"}</button>
            </div>
            <p id="melt-form-status" className="melt-form-status" aria-live="polite">
              {formState === "invalid" ? "That is not a Solana address." : formState === "error" ? "The API did not answer. Try again." : formState === "rate-limited" ? "The API is busy. Try again in a minute." : formState === "empty" ? "That wallet holds nothing we can price." : ""}
            </p>
          </form>
        </aside>
      </div>
    </section>
    </div>
  );
}
