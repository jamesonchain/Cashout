import type { FlagTone } from "@/app/components/shared";

export type WalletTokenLike = { mint: string; status: "priced" | "unpriced"; paper_usd: number; haircut_usd: number; stuck_usd: number };

/** SOL, USDC and USDT carry no haircut by product rule. Mirrors the API constant list. */
export const NO_HAIRCUT_MINTS = new Set([
  "So11111111111111111111111111111111111111112",
  "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
  "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
]);

export function haircutPct(token: Pick<WalletTokenLike, "paper_usd" | "haircut_usd">): number {
  return token.paper_usd > 0 ? (token.haircut_usd / token.paper_usd) * 100 : 0;
}

/** A plain label for each priced position, derived only from the numbers the API returned. */
export function positionFlag(token: WalletTokenLike): { label: string; tone: FlagTone } {
  if (NO_HAIRCUT_MINTS.has(token.mint)) return { label: "No haircut by rule", tone: "neutral" };
  if (token.stuck_usd > 0.005) return { label: "Stuck value", tone: "warning" };
  const pct = haircutPct(token);
  if (pct >= 10) return { label: "Heavy impact", tone: "warning" };
  if (pct >= 2) return { label: "Some impact", tone: "caution" };
  return { label: "Clean exit", tone: "neutral" };
}

/** Priced positions, biggest dollar haircut first, ties by paper value. */
export function sortByHaircut<T extends WalletTokenLike>(tokens: T[]): T[] {
  return tokens
    .filter((token) => token.status === "priced")
    .sort((left, right) => right.haircut_usd - left.haircut_usd || right.paper_usd - left.paper_usd);
}
