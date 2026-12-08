"use client";

import { motion, useReducedMotion } from "motion/react";
import { useEffect, useId, useRef, useState } from "react";
import { shortAddress } from "@/lib/address";

const DIGITS = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

function Digit({ digit, instant }: { digit: number; instant: boolean }) {
  return (
    <span className="digit">
      <motion.span
        className="digit-strip"
        initial={false}
        animate={{ y: `${-digit * 10}%` }}
        transition={instant ? { duration: 0 } : { type: "spring", stiffness: 210, damping: 28 }}
      >
        {DIGITS.map((value) => <span key={value}>{value}</span>)}
      </motion.span>
    </span>
  );
}

/**
 * Rolling digits with tabular figures. When the value changes it flashes the gain or loss
 * colour for 400 ms. Under reduced motion the digits change instantly.
 */
export function AnimatedNumber({ value, format, className = "", flash = true }: { value: number; format: (value: number) => string; className?: string; flash?: boolean }) {
  const reduce = useReducedMotion() ?? false;
  const previous = useRef(value);
  const [tone, setTone] = useState<"up" | "down" | null>(null);
  useEffect(() => {
    if (value === previous.current) return;
    const direction = value > previous.current ? "up" : "down";
    previous.current = value;
    if (!flash) return;
    setTone(direction);
    const timer = window.setTimeout(() => setTone(null), 400);
    return () => window.clearTimeout(timer);
  }, [value, flash]);
  const text = format(value);
  const chars = [...text];
  return (
    <span className={`animated-number ${tone ? `flash-${tone}` : ""} ${className}`}>
      <span className="sr-only">{text}</span>
      <span aria-hidden="true" className="digits">
        {chars.map((char, index) => {
          const key = chars.length - index;
          return /\d/.test(char) ? <Digit key={key} digit={Number(char)} instant={reduce} /> : <span key={`s${key}`} className={`digit-static${char === "," || char === "." ? " punct" : ""}`}>{char}</span>;
        })}
      </span>
    </span>
  );
}

export function Skeleton({ className = "", width }: { className?: string; width?: string }) {
  return <span className={`skeleton ${className}`} style={width ? { width } : undefined} aria-hidden="true" />;
}

export function ErrorState({ title = "We could not load this view.", message = "The data service did not answer. Try again in a moment.", onRetry }: { title?: string; message?: string; onRetry?: () => void }) {
  return (
    <div className="state-panel" role="alert">
      <strong>{title}</strong>
      <p>{message}</p>
      {onRetry ? <button className="quiet-button" type="button" onClick={onRetry}>Try again</button> : null}
    </div>
  );
}

export function EmptyState({ title, message, children }: { title: string; message: string; children?: React.ReactNode }) {
  return (
    <div className="state-panel empty">
      <strong>{title}</strong>
      <p>{message}</p>
      {children}
    </div>
  );
}

export function CopyButton({ value, label = "Copy", className = "" }: { value: string; label?: string; className?: string }) {
  const [copied, setCopied] = useState(false);
  async function copy() {
    try {
      await navigator.clipboard.writeText(value);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    } catch {
      setCopied(false);
    }
  }
  return (
    <button className={`quiet-button ${className}`} type="button" onClick={copy} aria-live="polite">
      {copied ? "Copied" : label}
    </button>
  );
}

export function AddressChip({ address, cluster }: { address: string; cluster?: "devnet" }) {
  const solscan = `https://solscan.io/account/${encodeURIComponent(address)}${cluster ? `?cluster=${cluster}` : ""}`;
  return (
    <span className="address-chip">
      <code title={address}>{shortAddress(address)}</code>
      <CopyButton value={address} label="Copy" className="chip-button" />
      <a className="chip-link" href={solscan} target="_blank" rel="noreferrer">Solscan</a>
    </span>
  );
}

export type FlagTone = "neutral" | "caution" | "warning";

export function FlagBadge({ label, tone = "neutral", detail }: { label: string; tone?: FlagTone; detail?: string }) {
  return (
    <span className={`flag-badge ${tone}`}>
      <span className="flag-dot" aria-hidden="true" />
      {label}
      {detail ? <Tooltip label={label}>{detail}</Tooltip> : null}
    </span>
  );
}

/** Opens on hover, keyboard focus or tap. Escape closes it. */
export function Tooltip({ label, children }: { label: string; children: React.ReactNode }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const root = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (event: KeyboardEvent | PointerEvent) => {
      if (event instanceof KeyboardEvent ? event.key === "Escape" : !root.current?.contains(event.target as Node)) setOpen(false);
    };
    window.addEventListener("keydown", close);
    window.addEventListener("pointerdown", close);
    return () => {
      window.removeEventListener("keydown", close);
      window.removeEventListener("pointerdown", close);
    };
  }, [open]);
  return (
    <span ref={root} className={`tooltip ${open ? "open" : ""}`} onMouseEnter={() => setOpen(true)} onMouseLeave={() => setOpen(false)}>
      <button className="tooltip-trigger" type="button" aria-label={`Explain ${label}`} aria-describedby={open ? id : undefined} aria-expanded={open} onClick={() => setOpen(true)} onFocus={(event) => { if (event.currentTarget.matches(":focus-visible")) setOpen(true); }} onBlur={() => setOpen(false)}>
        ?
      </button>
      <span className="tooltip-content" role="tooltip" id={id}>{children}</span>
    </span>
  );
}
