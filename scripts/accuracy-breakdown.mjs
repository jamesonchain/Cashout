// Prints median and p90 error by DEX, pool type and size bucket from the Cashout API.
//
// Usage: node scripts/accuracy-breakdown.mjs [api base url]
// The URL defaults to CASHOUT_API_URL, then the public production API. No key is needed.
import { bySize, formatBias, formatComparison, formatTable } from "./lib/breakdown-table.mjs";

const base = (process.argv[2] ?? process.env.CASHOUT_API_URL ?? "https://cashoutweb-production.up.railway.app").replace(/\/$/, "");
const response = await fetch(`${base}/v1/accuracy/breakdown`, { signal: AbortSignal.timeout(20_000) });
if (!response.ok) {
  console.error(`The API answered ${response.status} for /v1/accuracy/breakdown.`);
  process.exit(1);
}
const data = await response.json();
console.log(`${data.samples} accepted samples, ${data.samples_with_main_pool} with a recorded main pool.`);
console.log(`Overall: median ${Math.round(data.overall.median_abs_error_bps)} bps, p90 ${Math.round(data.overall.p90_abs_error_bps)} bps.\n`);
console.log(formatTable("By pool type", data.by_pool_type));
console.log();
console.log(formatTable("By size", data.by_size_bucket, bySize));
console.log();
console.log(formatTable("By DEX", data.by_dex));
for (const [poolType, sizes] of Object.entries(data.by_pool_type_and_size)) {
  console.log();
  console.log(formatTable(`${poolType} by size`, sizes, bySize));
}
for (const [poolType, sizes] of Object.entries(data.bias_by_pool_type_and_size ?? {})) {
  console.log();
  console.log(formatBias(`${poolType} bias (positive: estimate above the quote)`, sizes));
}
if (data.model_comparison) {
  console.log();
  console.log(formatComparison(data.model_comparison));
}
