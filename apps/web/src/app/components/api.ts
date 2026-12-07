export const API_URL = (process.env.NEXT_PUBLIC_API_URL ?? "http://localhost:8080").replace(/\/$/, "");

export type WalletToken = { mint: string; symbol: string | null; name: string | null; amount: number; paper_usd: number; take_home_usd: number; haircut_usd: number; status: "priced" | "unpriced" };
export type WalletData = { address: string; paper_total_usd: number; take_home_total_usd: number; deductions: { stuck_usd: number; fees_usd: number; price_impact_usd: number }; dust_count: number; unpriced_count: number; trapped_positions: WalletToken[]; tokens: WalletToken[]; total_positions: number; truncated_count: number; source: string };
export type ExitPoint = { size_usd: number; exit_usd: number; haircut_pct: number };
export type ExitData = { mint: string; token_name: string; token_symbol: string; spot_price_usd: number; paper_usd: number; exit_usd: number; haircut_pct: number; deductions: { stuck_usd: number; fees_usd: number; price_impact_usd: number }; max_clean_exit_usd: number; curve: ExitPoint[]; time_to_exit_hours: number; slow_exit_take_home_usd: number; confidence: number; flags: Record<string, boolean | number>; pools: { dex: string; pair: string; liquidity_usd: number; volume_24h_usd: number; depth_share_pct: number }[]; holder_count: number | null; top_10_holder_share: number | null };
export type AccuracySample = { mint: string; size_usd: number; predicted_exit_usd: number; quoted_exit_usd: number; error_bps: number; dex: string; quote_at: string };
export type AccuracyData = { samples: number; median_abs_error_bps: number; p90_abs_error_bps: number; by_size_bucket: Record<string, { count: number; median_abs_error_bps: number; p90_abs_error_bps: number }>; by_dex: Record<string, { count: number; median_abs_error_bps: number; p90_abs_error_bps: number }>; last_run_at: string | null; period_start: string | null; period_end: string | null; samples_detail: AccuracySample[] };

export async function getApi<T>(path: string): Promise<T> {
  const response = await fetch(`${API_URL}${path}`);
  if (!response.ok) throw new Error("The data service did not return a result.");
  return response.json() as Promise<T>;
}
