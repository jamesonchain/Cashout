// Records a real Raydium CLMM pool, its AmmConfig, the tick arrays around its price and direct
// Jupiter quotes taken at the same moment, as a test fixture for crates/clmm.
//
// Usage: node scripts/capture-raydium-clmm-fixture.mjs <pool> <inputMint> <amount> [amount...]
// Reads from FIXTURE_RPC_URL, or the public mainnet RPC. Writes crates/clmm/fixtures/raydium-clmm-<pool>.json.
import { PublicKey } from "@solana/web3.js";
import { writeFileSync } from "node:fs";

const PROGRAM = new PublicKey("CAMMCzo5YL8w4VFF8KVHrK22GGUsp5VTaW7grrKgrWqK");
const RPC = process.env.FIXTURE_RPC_URL ?? "https://api.mainnet-beta.solana.com";
const [pool, inputMint, ...amounts] = process.argv.slice(2);
if (!pool || !inputMint || !amounts.length) {
  console.error("Usage: node scripts/capture-raydium-clmm-fixture.mjs <pool> <inputMint> <amount> [amount...]");
  process.exit(2);
}

async function rpc(method, params) {
  const response = await fetch(RPC, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) });
  const body = await response.json();
  if (body.error) throw new Error(`${method}: ${body.error.message}`);
  return body.result;
}

const poolInfo = await rpc("getAccountInfo", [pool, { encoding: "base64", commitment: "confirmed" }]);
const data = Buffer.from(poolInfo.value.data[0], "base64");
// Offsets from programs/amm/src/states/pool.rs (packed, after the 8 byte discriminator).
const ammConfig = new PublicKey(data.subarray(9, 41)).toBase58();
const mint0 = new PublicKey(data.subarray(73, 105)).toBase58();
const mint1 = new PublicKey(data.subarray(105, 137)).toBase58();
const tickSpacing = data.readUInt16LE(235);
const tickCurrent = data.readInt32LE(269);
const span = 60 * tickSpacing;
const currentStart = Math.floor(tickCurrent / span) * span;
const starts = [];
for (let offset = -8; offset <= 8; offset += 1) starts.push(currentStart + offset * span);
// Seeds: "tick_array", the pool and the start tick as four big endian bytes.
const addresses = starts.map((start) => {
  const seed = Buffer.alloc(4);
  seed.writeInt32BE(start);
  return PublicKey.findProgramAddressSync([Buffer.from("tick_array"), new PublicKey(pool).toBuffer(), seed], PROGRAM)[0].toBase58();
});
const accounts = await rpc("getMultipleAccounts", [[ammConfig, ...addresses], { encoding: "base64", commitment: "confirmed" }]);
const outputMint = inputMint === mint0 ? mint1 : mint0;
const quotes = [];
for (const amount of amounts) {
  const url = `https://lite-api.jup.ag/swap/v1/quote?inputMint=${inputMint}&outputMint=${outputMint}&amount=${amount}&dexes=Raydium%20CLMM&onlyDirectRoutes=true&slippageBps=50`;
  const quote = await (await fetch(url)).json();
  const route = quote.routePlan ?? [];
  if (route.length !== 1 || route[0].swapInfo.ammKey !== pool) {
    console.error(`Jupiter did not route ${amount} through ${pool} alone; skipping that amount.`);
    continue;
  }
  quotes.push({ input_mint: inputMint, amount_in: amount, amount_out: quote.outAmount, context_slot: quote.contextSlot });
}
const fixture = {
  pool,
  program: PROGRAM.toBase58(),
  slot: poolInfo.context.slot,
  pool_data: poolInfo.value.data[0],
  amm_config: ammConfig,
  amm_config_data: accounts.value[0]?.data[0] ?? null,
  tick_arrays: starts.map((start, index) => ({ start_tick_index: start, address: addresses[index], data: accounts.value[index + 1]?.data[0] ?? null })),
  quotes,
};
const path = `crates/clmm/fixtures/raydium-clmm-${pool}.json`;
writeFileSync(path, `${JSON.stringify(fixture, null, 1)}\n`);
console.log(`Wrote ${path}: slot ${fixture.slot}, ${fixture.tick_arrays.filter((array) => array.data).length} tick arrays, ${quotes.length} quotes.`);
