export const API_URL = (process.env.NEXT_PUBLIC_API_URL ?? "http://localhost:8080").replace(/\/$/, "");
const API_TIMEOUT_MS = 8_000;
/**
 * Server side requests may use a private address (for example http://api:8080 inside Docker).
 * API_INTERNAL_URL is not NEXT_PUBLIC, so it never reaches the browser bundle.
 */
const SERVER_API_URL = (typeof window === "undefined" ? process.env.API_INTERNAL_URL ?? API_URL : API_URL).replace(/\/$/, "");

/** How a sale reaches dollars: directly, through another token, or both. */
export type ExitRoute = "direct" | "two_hop" | "direct_and_two_hop";

export type Deductions = { stuck_usd: number; fees_usd: number; price_impact_usd: number };

export type WalletToken = { mint: string; symbol: string | null; name: string | null; amount: number; decimals: number; paper_usd: number; take_home_usd: number; haircut_usd: number; stuck_usd: number; fees_usd: number; price_impact_usd: number; status: "priced" | "unpriced"; exit_route?: ExitRoute };
export type WalletData = { address: string; paper_total_usd: number; take_home_total_usd: number; deductions: Deductions; dust_count: number; unpriced_count: number; trapped_positions: WalletToken[]; tokens: WalletToken[]; total_positions: number; truncated_count: number; skipped?: { mint: string; symbol: string | null; reason: "timed_out" | "beyond_top_50" }[]; source: string };

export type ExitPoint = { size_usd: number; exit_usd: number; haircut_pct: number; stuck_usd: number; fees_usd: number; price_impact_usd: number };
export type TokenFlags = { lp_removed_24h_pct: number | null; thin_pool: boolean; single_pool_dependence: boolean; churn: boolean; pool_age_under_3_days: boolean; holder_concentration: boolean | null; mint_authority_active: boolean; freeze_authority_active: boolean; tokenized_stock: boolean };
export type PoolSummary = { pool_address: string; dex: string; pair: string; liquidity_usd: number; volume_24h_usd: number; depth_share_pct: number; created_at: string | null };
export type HolderDistribution = { top_10: number | null; rank_11_20: number | null; rank_21_40: number | null; rest: number | null };
export type ExitData = { mint: string; token_name: string; token_symbol: string; spot_price_usd: number; paper_usd: number; exit_usd: number; haircut_pct: number; deductions: Deductions; max_clean_exit_usd: number; largest_clean_exit_usd: number; total_liquidity_usd: number; curve_min_usd: number; curve_max_usd: number; curve: ExitPoint[]; time_to_exit_hours: number; slow_exit_take_home_usd: number; hourly_slice_usd: number; confidence: number; flags: TokenFlags; pools: PoolSummary[]; holder_count: number | null; top_10_holder_share: number | null; holder_distribution: HolderDistribution | null; exit_route?: ExitRoute; two_hop_route?: { via_mint: string; first_pool: string; second_pool: string } | null };
export type Trade = { tx_hash: string; kind: string; volume_usd: number | null; price_usd: number | null; block_timestamp: string };
export type TradesData = { mint: string; pool_address: string; trades: Trade[]; source: string };

export type AccuracySample = { mint: string; symbol: string | null; size_usd: number; predicted_exit_usd: number; quoted_exit_usd: number; error_bps: number; dex: string; quote_at: string };
export type Metric = { count: number; median_abs_error_bps: number; p90_abs_error_bps: number };
export type AccuracyData = { samples: number; median_abs_error_bps: number; p90_abs_error_bps: number; by_size_bucket: Record<string, Metric>; by_dex: Record<string, Metric>; last_run_at: string | null; period_start: string | null; period_end: string | null; samples_detail: AccuracySample[]; worst_samples: AccuracySample[]; latest_samples: AccuracySample[]; rejected_samples: number; rejection_reasons: Record<string, number>; next_cursor?: number | null; token_count?: number; day_count?: number; live_model?: { model: string; count: number; median_abs_error_bps: number; p90_abs_error_bps: number } };

export type ComparedMetric = { current: Metric; baseline: Metric };
export type ModelComparison = { samples: number; current: Metric; baseline: Metric; by_size_bucket: Record<string, ComparedMetric> };
export type ScoreGroup = { samples: number; enough_data: boolean; median_abs_error_bps: number | null; p90_abs_error_bps: number | null };
export type BreakdownData = { scoreboard?: { by_venue: [string, ScoreGroup][]; by_size_range: [string, ScoreGroup][] }; samples: number; overall: Metric; by_dex: Record<string, Metric>; by_pool_type: Record<string, Metric>; by_size_bucket: Record<string, Metric>; model_comparison: ModelComparison | null };

export type DiscoveryToken = { mint: string; symbol: string; name: string };

export class ApiError extends Error {
  constructor(public readonly status: number, public readonly code: string | null, message: string) {
    super(message);
    this.name = "ApiError";
  }
}

function timeoutInit(init?: RequestInit): RequestInit {
  return { ...init, signal: init?.signal ?? AbortSignal.timeout(API_TIMEOUT_MS) };
}

export async function getApi<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`${API_URL}${path}`, timeoutInit(init));
  if (!response.ok) {
    const body = (await response.json().catch(() => ({}))) as { code?: string };
    throw new ApiError(response.status, body.code ?? null, response.status === 429 ? "The API is busy. Try again in a minute." : "The data service did not return a result.");
  }
  return response.json() as Promise<T>;
}

/** Server side fetch that returns null instead of throwing, so pages can render an honest state. */
export function serverApiUrl(): string {
  return SERVER_API_URL;
}

export async function getApiOrNull<T>(path: string, revalidateSeconds = 0, timeoutMs = API_TIMEOUT_MS): Promise<T | null> {
  try {
    const options = revalidateSeconds > 0 ? { next: { revalidate: revalidateSeconds } } : { cache: "no-store" as const };
    const response = await fetch(`${SERVER_API_URL}${path}`, { ...options, signal: AbortSignal.timeout(timeoutMs) });
    return response.ok ? ((await response.json()) as T) : null;
  } catch {
    return null;
  }
}

export type OnChainDepth = { address: string; spot_price_micro_usd: number; haircut_bps: [number, number, number, number]; max_clean_exit_usd: number; confidence: number; flags: number; version: number; updated_slot: number; updated_unix: number };
export type RegistryToken = { mint: string; symbol: string | null; name: string | null; depth_address: string | null; last_confirmed: { signature: string; slot: number; updated_at: string } | null; last_attempt: { status: string; error: string | null; updated_at: string } | null; confirmed_updates: number; onchain: OnChainDepth | null };
export type KeeperStatus = { authority: string; balance_lamports: number; min_balance_lamports: number; low_balance: boolean; last_cycle_at: string; tracked: number; planned: number; skipped_unchanged: number; confirmed: number; failed: number; transactions: number; priority_fee_micro_lamports: number; last_error: string | null };
export type RegistryData = { program_id: string; cluster: string; haircut_sizes_usd: number[]; current_slot: number | null; read_at: string; onchain_error: string | null; tokens: RegistryToken[]; keeper: KeeperStatus | null; keeper_last_7_days?: { confirmed: number; failed: number } | null };
