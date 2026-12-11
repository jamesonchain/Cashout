import fixture from "@/fixtures/demo-wallet.json";
import type { ExitPoint, WalletData } from "@/app/components/api";
import { serverApiUrl } from "@/app/components/api";

export type DemoDepth = { mint: string; token_symbol: string; token_name: string; spot_price_usd: number; largest_clean_exit_usd: number; total_liquidity_usd: number; curve: ExitPoint[] };
export type DemoData = {
  wallet: Pick<WalletData, "address" | "paper_total_usd" | "take_home_total_usd" | "deductions" | "total_positions">;
  depth: DemoDepth;
  source: { kind: "live" } | { kind: "snapshot"; label: string; capturedAt: string };
};

// The page regenerates in the background every five minutes, so visitors never wait on this.
const TIMEOUT_MS = 15_000;

async function getJson<T>(path: string): Promise<T | null> {
  try {
    const response = await fetch(`${serverApiUrl()}${path}`, { signal: AbortSignal.timeout(TIMEOUT_MS), next: { revalidate: 300 } });
    return response.ok ? ((await response.json()) as T) : null;
  } catch {
    return null;
  }
}

export function snapshot(): DemoData {
  return {
    wallet: fixture.wallet,
    depth: fixture.depth,
    source: { kind: "snapshot", label: fixture.label, capturedAt: fixture.captured_at },
  };
}

/**
 * The demo wallet's live payslip and its biggest holding's depth curve. Falls back to the saved,
 * labelled snapshot when DEMO_WALLET is unset, holds nothing priced, or the API is slow.
 */
export async function loadDemo(): Promise<DemoData> {
  const address = process.env.DEMO_WALLET?.trim();
  if (!address) return snapshot();
  const wallet = await getJson<WalletData>(`/v1/wallet/${encodeURIComponent(address)}`);
  const top = wallet?.tokens.filter((token) => token.status === "priced").sort((left, right) => right.paper_usd - left.paper_usd)[0];
  if (!wallet || !top || wallet.paper_total_usd <= 0) return snapshot();
  const size = Math.max(1000, Math.round(top.paper_usd));
  const exit = await getJson<DemoDepth & { curve: ExitPoint[] }>(`/v1/token/${encodeURIComponent(top.mint)}/exit?size_usd=${size}`);
  if (!exit?.curve?.length) return snapshot();
  return {
    wallet: { address: wallet.address, paper_total_usd: wallet.paper_total_usd, take_home_total_usd: wallet.take_home_total_usd, deductions: wallet.deductions, total_positions: wallet.total_positions },
    depth: { mint: exit.mint, token_symbol: exit.token_symbol, token_name: exit.token_name, spot_price_usd: exit.spot_price_usd, largest_clean_exit_usd: exit.largest_clean_exit_usd, total_liquidity_usd: exit.total_liquidity_usd, curve: exit.curve },
    source: { kind: "live" },
  };
}
