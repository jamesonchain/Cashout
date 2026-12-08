const usd2 = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", minimumFractionDigits: 2, maximumFractionDigits: 2 });
const usd0 = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const compact = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", notation: "compact", maximumFractionDigits: 1 });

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
