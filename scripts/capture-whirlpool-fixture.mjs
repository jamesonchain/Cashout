// Records a real Whirlpool, the tick arrays around its price and direct Jupiter quotes taken at the
// same moment, as a test fixture for crates/clmm.
//
// Usage: node scripts/capture-whirlpool-fixture.mjs <pool> <inputMint> <amount> [amount...]
// Reads from FIXTURE_RPC_URL, or the public mainnet RPC. Writes crates/clmm/fixtures/whirlpool-<pool>.json.
import { PublicKey } from "@solana/web3.js";
import { writeFileSync } from "node:fs";

const WHIRLPOOL_PROGRAM = new PublicKey("whirLbMiicVdio4qvUfM5KAg6Ct8VwpYzGff3uctyCc");
const RPC = process.env.FIXTURE_RPC_URL ?? "https://api.mainnet-beta.solana.com";
const [pool, inputMint, ...amounts] = process.argv.slice(2);
if (!pool || !inputMint || !amounts.length) {
  console.error("Usage: node scripts/capture-whirlpool-fixture.mjs <pool> <inputMint> <amount> [amount...]");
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
// Offsets from programs/whirlpool/src/state/whirlpool.rs, after the 8 byte discriminator.
const tickSpacing = data.readUInt16LE(41);
const tickCurrent = data.readInt32LE(81);
const mintA = new PublicKey(data.subarray(101, 133)).toBase58();
const mintB = new PublicKey(data.subarray(181, 213)).toBase58();
const span = 88 * tickSpacing;
const currentStart = Math.floor(tickCurrent / span) * span;
const starts = [];
for (let offset = -6; offset <= 6; offset += 1) starts.push(currentStart + offset * span);
const addresses = starts.map((start) => PublicKey.findProgramAddressSync([Buffer.from("tick_array"), new PublicKey(pool).toBuffer(), Buffer.from(String(start))], WHIRLPOOL_PROGRAM)[0].toBase58());
const arrays = await rpc("getMultipleAccounts", [addresses, { encoding: "base64", commitment: "confirmed" }]);
const outputMint = inputMint === mintA ? mintB : mintA;
const quotes = [];
for (const amount of amounts) {
  const url = `https://lite-api.jup.ag/swap/v1/quote?inputMint=${inputMint}&outputMint=${outputMint}&amount=${amount}&dexes=Whirlpool&onlyDirectRoutes=true&slippageBps=50`;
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
  program: WHIRLPOOL_PROGRAM.toBase58(),
  slot: poolInfo.context.slot,
  pool_data: poolInfo.value.data[0],
  tick_arrays: starts.map((start, index) => ({ start_tick_index: start, address: addresses[index], data: arrays.value[index]?.data[0] ?? null })),
  quotes,
};
const path = `crates/clmm/fixtures/whirlpool-${pool}.json`;
writeFileSync(path, `${JSON.stringify(fixture, null, 1)}\n`);
console.log(`Wrote ${path}: slot ${fixture.slot}, ${fixture.tick_arrays.filter((array) => array.data).length} tick arrays, ${quotes.length} quotes.`);
