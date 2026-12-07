"use client";

import { useEffect, useRef, useState } from "react";

export function AnimatedNumber({ value, formatter }: { value: number; formatter: (value: number) => string }) {
  const [display, setDisplay] = useState(value);
  const previous = useRef(value);
  useEffect(() => {
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (reduced) { setDisplay(value); return; }
    const start = previous.current;
    const delta = value - start;
    const started = performance.now();
    let frame = 0;
    const tick = (now: number) => {
      const progress = Math.min(1, (now - started) / 650);
      const next = start + delta * (1 - Math.pow(1 - progress, 3));
      setDisplay(next);
      previous.current = next;
      if (progress < 1) frame = window.requestAnimationFrame(tick);
    };
    frame = window.requestAnimationFrame(tick);
    return () => window.cancelAnimationFrame(frame);
  }, [value]);
  return <span className="animated-number" aria-live="polite">{formatter(display)}</span>;
}

export function Skeleton({ className = "" }: { className?: string }) { return <span className={`skeleton ${className}`} aria-hidden="true" />; }
export function ErrorState({ message = "We could not load this view." }: { message?: string }) { return <div className="state-panel" role="alert"><strong>{message}</strong><p>Check the connection and try again.</p></div>; }
export function EmptyState({ title, message }: { title: string; message: string }) { return <div className="state-panel"><strong>{title}</strong><p>{message}</p></div>; }

export function CopyButton({ value, label = "Copy" }: { value: string; label?: string }) {
  const [copied, setCopied] = useState(false);
  async function copy() { await navigator.clipboard.writeText(value); setCopied(true); window.setTimeout(() => setCopied(false), 1400); }
  return <button className="quiet-button" type="button" onClick={copy}>{copied ? "Copied" : label}</button>;
}

export function AddressChip({ address }: { address: string }) {
  return <span className="address-chip"><code>{address.slice(0, 4)}…{address.slice(-4)}</code><CopyButton value={address} label="Copy address" /><a href={`https://solscan.io/account/${encodeURIComponent(address)}`} target="_blank" rel="noreferrer">Solscan</a></span>;
}

export function FlagBadge({ label, tone = "neutral" }: { label: string; tone?: "neutral" | "caution" | "warning" }) { return <span className={`flag-badge ${tone}`}>{label}</span>; }
export function Tooltip({ label, children }: { label: string; children: React.ReactNode }) { return <span className="tooltip"><button className="tooltip-trigger" type="button" aria-label={`Explain ${label}`}>?</button><span className="tooltip-content" role="tooltip">{children}</span></span>; }
