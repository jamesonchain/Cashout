const usd2 = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", minimumFractionDigits: 2, maximumFractionDigits: 2 });
const usd0 = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
// minimumFractionDigits is explicit: Node and Chrome disagree on the default for compact currency,
// which made server and browser render "$10.0" and "$10" and broke hydration.
const compact = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", notation: "compact", minimumFractionDigits: 0, maximumFractionDigits: 1 });

function finite(value: number): number {
  return Number.isFinite(value) ? value : 0;
}

/** Dollars with cents below 100,000, whole dollars above. */
export function money(value: number): string {
  const safe = finite(value);
  return Math.abs(safe) >= 100_000 ? usd0.format(safe) : usd2.format(safe);
}

export function wholeMoney(value: number): string {
  return usd0.format(finite(value));
}

export function compactMoney(value: number): string {
  return compact.format(finite(value));
}

/** Token prices keep significant digits for very small values. */
export function price(value: number): string {
  const safe = finite(value);
  if (safe === 0) return "$0";
  if (Math.abs(safe) >= 1) return usd2.format(safe);
  return `$${safe.toPrecision(4)}`;
}

export function percent(value: number, digits = 1): string {
  return `${finite(value).toFixed(digits)}%`;
}

export function bps(value: number): string {
  return `${Math.round(finite(value)).toLocaleString("en-US")} bps`;
}

/** Plain words for a basis point error, for headlines. */
export function bpsInWords(value: number): string {
  const pct = finite(value) / 100;
  return pct < 1 ? `${pct.toFixed(2)} percent` : `${pct.toFixed(1)} percent`;
}

const DEX_NAMES: Record<string, string> = {
  raydium: "Raydium",
  "raydium-clmm": "Raydium CLMM",
  "raydium-cp": "Raydium CP",
  "raydium-launchlab": "Raydium LaunchLab",
  "pump-fun": "Pump.fun",
  pumpswap: "PumpSwap",
  meteora: "Meteora",
  "meteora-dlmm": "Meteora DLMM",
  "meteora-damm-v2": "Meteora DAMM v2",
  orca: "Orca",
  fluxbeam: "FluxBeam",
  lifinity: "Lifinity",
};

/** Readable dex name from a CoinGecko dex id, without dashes. */
export function dexName(id: string): string {
  return DEX_NAMES[id] ?? id.split(/[-_]/).filter(Boolean).map((part) => part[0].toUpperCase() + part.slice(1)).join(" ");
}

/** Percent that never claims an exact zero for a positive share. */
export function sharePercent(value: number): string {
  return value > 0 && value < 0.05 ? "under 0.1%" : percent(value);
}
