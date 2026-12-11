import type { CurvePoint } from "./token";
import { interpolate } from "./token";

export type WalletSummary = { paper_total_usd: number; take_home_total_usd: number; deductions: { price_impact_usd: number; fees_usd: number; stuck_usd: number } };

export type MeltStep = { key: "price_impact_usd" | "fees_usd" | "stuck_usd"; label: string; explain: string; amount: number; before: number; after: number };

const STEPS: { key: MeltStep["key"]; label: string; explain: string }[] = [
  { key: "price_impact_usd", label: "Price impact", explain: "Selling pushes the price down." },
  { key: "fees_usd", label: "Pool fees", explain: "Pools keep a cut of every swap." },
  { key: "stuck_usd", label: "Stuck value", explain: "No pool can take this part at a fair price." },
];

/**
 * The three deductions in melt order, each with the running total before and after it. The last
 * `after` is forced to the API's take home so rounding never leaves the number off by a cent.
 */
export function meltSteps(wallet: WalletSummary): MeltStep[] {
  let running = wallet.paper_total_usd;
  return STEPS.map((step, index) => {
    const amount = Math.max(0, wallet.deductions[step.key] ?? 0);
    const before = running;
    running = index === STEPS.length - 1 ? wallet.take_home_total_usd : running - amount;
    return { ...step, amount, before, after: running };
  });
}

/** Exit rate (exit over size, 1 is a clean sale) at `samples` evenly spaced log sizes. */
export function ribbonRates(curve: CurvePoint[], samples: number): number[] {
  if (curve.length < 2 || samples < 2) return Array.from({ length: Math.max(samples, 0) }, () => 1);
  const low = Math.log(curve[0].size_usd);
  const high = Math.log(curve[curve.length - 1].size_usd);
  return Array.from({ length: samples }, (_, index) => {
    const size = Math.exp(low + ((high - low) * index) / (samples - 1));
    const estimate = interpolate(curve, size);
    return Math.min(1, Math.max(0, estimate.exit / size));
  });
}

/** Ribbon half width at melt progress `progress` (0 to 1): full at the start, the exit rate at the end. */
export function ribbonWidth(rate: number, progress: number, base: number): number {
  const p = Math.min(1, Math.max(0, progress));
  return base * (1 - p * (1 - rate));
}

/** Price value against real exit for one sale size, clamped to the curve's range. */
export function priceVersusExit(curve: CurvePoint[], size: number): { size: number; exit: number; lost: number; lostPct: number } {
  const at = interpolate(curve, size);
  return { size: at.size, exit: at.exit, lost: at.size - at.exit, lostPct: at.size > 0 ? ((at.size - at.exit) / at.size) * 100 : 0 };
}

/**
 * Formats `value` in the exact shape of `template` (a formatted final value), padding with
 * leading zeros. With tabular figures the counter keeps one width from zero to the end.
 */
export function odometer(template: string, value: number): string {
  const cents = template.includes(".");
  const digits = String(Math.round(Math.max(0, value) * (cents ? 100 : 1)));
  const slots = template.replace(/\D/g, "").length;
  const padded = digits.length >= slots ? digits.slice(-slots) : digits.padStart(slots, "0");
  let index = 0;
  return template.replace(/\d/g, () => padded[index++] ?? "0");
}
