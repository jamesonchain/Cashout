import type { FlagTone } from "@/app/components/shared";

export type CurvePoint = { size_usd: number; exit_usd: number; haircut_pct: number; stuck_usd: number; fees_usd: number; price_impact_usd: number };
export type Estimate = { size: number; exit: number; haircutPct: number; stuck: number; fees: number; impact: number };

/**
 * Exit at any size, interpolated in log size between the API's curve points. Below the first
 * point the first point's rates scale linearly; above the last point the size is clamped.
 */
export function interpolate(curve: CurvePoint[], size: number): Estimate {
  if (!curve.length || !(size > 0)) return { size: Math.max(0, size), exit: 0, haircutPct: 0, stuck: 0, fees: 0, impact: 0 };
  const first = curve[0];
  const last = curve[curve.length - 1];
  const point = (exit: number, stuck: number, fees: number, impact: number, at: number): Estimate => ({ size: at, exit, stuck, fees, impact, haircutPct: at > 0 ? ((at - exit) / at) * 100 : 0 });
  if (size <= first.size_usd) {
    const ratio = size / first.size_usd;
    return point(first.exit_usd * ratio, first.stuck_usd * ratio, first.fees_usd * ratio, first.price_impact_usd * ratio, size);
  }
  if (size >= last.size_usd) return point(last.exit_usd, last.stuck_usd, last.fees_usd, last.price_impact_usd, last.size_usd);
  let low = 0;
  let high = curve.length - 1;
  while (high - low > 1) {
    const mid = (low + high) >> 1;
    if (curve[mid].size_usd <= size) low = mid; else high = mid;
  }
  const a = curve[low];
  const b = curve[high];
  const t = (Math.log(size) - Math.log(a.size_usd)) / (Math.log(b.size_usd) - Math.log(a.size_usd));
  const mix = (left: number, right: number) => left + (right - left) * t;
  const fraction = (pointValue: number, at: number) => pointValue / at;
  // Interpolate rates, not dollars, so the result scales with the exact size.
  return point(
    mix(fraction(a.exit_usd, a.size_usd), fraction(b.exit_usd, b.size_usd)) * size,
    mix(fraction(a.stuck_usd, a.size_usd), fraction(b.stuck_usd, b.size_usd)) * size,
    mix(fraction(a.fees_usd, a.size_usd), fraction(b.fees_usd, b.size_usd)) * size,
    mix(fraction(a.price_impact_usd, a.size_usd), fraction(b.price_impact_usd, b.size_usd)) * size,
    size,
  );
}

export const SLIDER_STEPS = 1000;

/** Slider position 0..SLIDER_STEPS to a size on a log scale from min to max. */
export function sizeFromSlider(position: number, min: number, max: number): number {
  return min * (max / min) ** (Math.min(SLIDER_STEPS, Math.max(0, position)) / SLIDER_STEPS);
}

export function sliderFromSize(size: number, min: number, max: number): number {
  if (size <= min) return 0;
  if (size >= max) return SLIDER_STEPS;
  return Math.round((Math.log(size / min) / Math.log(max / min)) * SLIDER_STEPS);
}

/** Snaps to the largest clean exit when the slider is within `tolerance` in log terms. */
export function snapToClean(size: number, clean: number, tolerance = 0.035): number {
  return clean > 0 && Math.abs(Math.log(size) - Math.log(clean)) < tolerance ? clean : size;
}

export type WindowEstimate = { hours: number; slices: number; slice: number; takeHome: number; overCap: number; hoursUnderCap: number };

/**
 * Selling in equal hourly slices over `hours`, assuming pools refill between slices. `overCap`
 * is how many times larger each slice is than the ten percent of hourly volume rule.
 */
export function windowEstimate(curve: CurvePoint[], size: number, hours: number, hourlySlice: number): WindowEstimate {
  const slices = Math.max(1, Math.round(hours));
  const slice = size / slices;
  const takeHome = hours <= 0 ? interpolate(curve, size).exit : interpolate(curve, slice).exit * slices;
  return {
    hours,
    slices: hours <= 0 ? 1 : slices,
    slice: hours <= 0 ? size : slice,
    takeHome,
    overCap: hourlySlice > 0 ? slice / hourlySlice : Number.POSITIVE_INFINITY,
    hoursUnderCap: hourlySlice > 0 ? Math.ceil(size / hourlySlice) : Number.POSITIVE_INFINITY,
  };
}

export type TokenFlagsLike = { lp_removed_24h_pct: number | null; thin_pool: boolean; single_pool_dependence: boolean; churn: boolean; pool_age_under_3_days: boolean; holder_concentration: boolean | null; mint_authority_active: boolean; freeze_authority_active: boolean; tokenized_stock: boolean };
export type FlagView = { label: string; tone: FlagTone; detail: string };

/** Raised flags first, then neutral notes. Thresholds match docs/METHODOLOGY.md. */
export function flagViews(flags: TokenFlagsLike): FlagView[] {
  const raised: FlagView[] = [];
  const notes: FlagView[] = [];
  if (flags.lp_removed_24h_pct !== null && flags.lp_removed_24h_pct > 0) raised.push({ label: `LP removed recently, ${flags.lp_removed_24h_pct.toFixed(1)}%`, tone: "warning", detail: "Liquidity was pulled from this token's pools in the last 24 hours." });
  if (flags.thin_pool) raised.push({ label: "Thin pool", tone: "warning", detail: "Less than 50,000 dollars of liquidity across all indexed pools." });
  if (flags.single_pool_dependence) raised.push({ label: "Single pool dependence", tone: "caution", detail: "One pool holds at least 80 percent of the liquidity. If it moves, the exit moves." });
  if (flags.churn) raised.push({ label: "Churn", tone: "caution", detail: "24 hour volume is more than five times the liquidity. Depth can change fast." });
  if (flags.pool_age_under_3_days) raised.push({ label: "Young pool", tone: "caution", detail: "The deepest pool is less than three days old." });
  if (flags.holder_concentration) raised.push({ label: "Holder concentration", tone: "caution", detail: "The top ten holders own more than half the supply." });
  const authority = [flags.mint_authority_active ? "mint" : null, flags.freeze_authority_active ? "freeze" : null].filter(Boolean).join(" and ");
  if (authority && flags.tokenized_stock) notes.push({ label: `Issuer ${authority} authority`, tone: "neutral", detail: "Tokenized stock issuers keep these authorities to meet their legal duties. That is expected here." });
  else if (authority) raised.push({ label: `Active ${authority} authority`, tone: "warning", detail: `Someone can still ${flags.mint_authority_active ? "mint new supply" : ""}${flags.mint_authority_active && flags.freeze_authority_active ? " and " : ""}${flags.freeze_authority_active ? "freeze holder accounts" : ""}.` });
  if (flags.lp_removed_24h_pct === null) notes.push({ label: "LP removal not tracked", tone: "neutral", detail: "CoinGecko does not track liquidity events for these pools, so we cannot say whether liquidity was pulled." });
  if (flags.holder_concentration === null) notes.push({ label: "Holder data unavailable", tone: "neutral", detail: "CoinGecko returned no holder distribution for this token." });
  if (!raised.length) notes.unshift({ label: "No risk flags raised", tone: "neutral", detail: "None of the checks we run tripped for this token." });
  return [...raised, ...notes];
}
