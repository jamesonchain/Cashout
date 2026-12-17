import { createServer } from "node:http";
import { readFileSync } from "node:fs";
const fixture = JSON.parse(readFileSync(new URL("../src/fixtures/demo-wallet.json", import.meta.url), "utf8"));
const wallet = fixture.wallet;
const depth = fixture.depth;
const mint = depth.mint;
const point = depth.curve.find((item) => item.size_usd >= 1000) ?? depth.curve[0];
const exit = {
  mint,
  token_name: depth.token_name,
  token_symbol: depth.token_symbol,
  spot_price_usd: 0.006640854271,
  paper_usd: point.size_usd,
  exit_usd: point.exit_usd,
  haircut_pct: point.haircut_pct,
  deductions: { stuck_usd: point.stuck_usd, fees_usd: point.fees_usd, price_impact_usd: point.price_impact_usd },
  max_clean_exit_usd: depth.largest_clean_exit_usd,
  largest_clean_exit_usd: depth.largest_clean_exit_usd,
  total_liquidity_usd: depth.total_liquidity_usd,
  curve_min_usd: depth.curve[0].size_usd,
  curve_max_usd: depth.curve.at(-1).size_usd,
  curve: depth.curve,
  time_to_exit_hours: 0,
  slow_exit_take_home_usd: point.exit_usd,
  hourly_slice_usd: point.size_usd,
  confidence: 80,
  flags: { lp_removed_24h_pct: null, thin_pool: false, single_pool_dependence: false, churn: false, pool_age_under_3_days: false, holder_concentration: null, mint_authority_active: false, freeze_authority_active: false, tokenized_stock: false },
  pools: [],
  holder_count: null,
  top_10_holder_share: null,
  holder_distribution: null,
};

const json = (response, value, status = 200) => {
  const body = JSON.stringify(value);
  response.writeHead(status, { "content-type": "application/json", "access-control-allow-origin": "*" });
  response.end(body);
};

const server = createServer((request, response) => {
  const url = new URL(request.url, "http://127.0.0.1:8080");
  if (url.pathname === "/healthz") return json(response, { status: "ok" });
  if (url.pathname === `/v1/wallet/${wallet.address}`) return json(response, wallet);
  if (/^\/v1\/token\/[^/]+$/.test(url.pathname)) return json(response, { mint: exit.mint, token_name: exit.token_name, token_symbol: exit.token_symbol, spot_price_usd: exit.spot_price_usd });
  if (url.pathname.startsWith("/v1/token/") && url.pathname.endsWith("/exit")) return json(response, exit);
  if (url.pathname.startsWith("/v1/token/") && url.pathname.endsWith("/curve")) return json(response, { mint, curve: depth.curve });
  if (url.pathname.startsWith("/v1/token/") && url.pathname.endsWith("/trades")) return json(response, { mint, pool_address: "mock", trades: [], source: "fixture" });
  if (url.pathname.startsWith("/v1/token/") && url.pathname.endsWith("/stream")) return json(response, { error: "websocket unavailable in fixture server" }, 400);
  if (url.pathname === "/v1/accuracy") return json(response, { samples: 0, median_abs_error_bps: 0, p90_abs_error_bps: 0, by_size_bucket: {}, by_dex: {}, last_run_at: null, period_start: null, period_end: null, samples_detail: [], worst_samples: [], latest_samples: [], rejected_samples: 0, rejection_reasons: {} });
  if (url.pathname === "/v1/discovery") return json(response, []);
  if (url.pathname === "/v1/registry") return json(response, { program_id: "4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ", cluster: "devnet", haircut_sizes_usd: [1000, 5000, 25000, 100000], current_slot: null, read_at: new Date().toISOString(), onchain_error: null, tokens: [], keeper: null });
  if (url.pathname.startsWith("/v1/resolve/")) return json(response, { kind: "wallet" });
  return json(response, { error: "not found" }, 404);
});

server.listen(8080, "127.0.0.1");
process.on("SIGTERM", () => server.close(() => process.exit(0)));
