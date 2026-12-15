/**
 * "Price data provided by" with the official CoinGecko combination mark, unmodified, from the
 * CoinGecko brand kit (public/brand/coingecko). Placed next to data that comes from CoinGecko.
 * `on` picks the official variant for the background: white wordmark on dark, dark on light.
 */
export const COINGECKO_URL = "https://www.coingecko.com/?utm_source=cashout&utm_medium=referral";

export function CoinGeckoAttribution({ on = "dark", className = "" }: { on?: "dark" | "light"; className?: string }) {
  const src = on === "dark" ? "/brand/coingecko/CG-Lockup.svg" : "/brand/coingecko/CG-Lockup-2.svg";
  return (
    <p className={`cg-attribution ${className}`}>
      <span>Price data provided by</span>
      <a href={COINGECKO_URL} target="_blank" rel="noreferrer" aria-label="CoinGecko">
        {/* eslint-disable-next-line @next/next/no-img-element -- the official SVG is served as is */}
        <img src={src} alt="CoinGecko" width={73} height={16} />
      </a>
    </p>
  );
}
