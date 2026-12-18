// Records a real Meteora DLMM pair, the bin arrays around its active bin, the block time and
// direct Jupiter quotes taken at the same moment, as a test fixture for crates/clmm.
//
// Usage: node scripts/capture-dlmm-fixture.mjs <lbPair> <inputMint> <amount> [amount...]
// Reads from FIXTURE_RPC_URL, or the public mainnet RPC. Writes crates/clmm/fixtures/dlmm-<lbPair>.json.
import { PublicKey } from "@solana/web3.js";
import { writeFileSync } from "node:fs";

const PROGRAM = new PublicKey("LBUZKhRxPF3XUpBCjp4YzTKgLccjZhTSDM9YuVaPwxo");
const RPC = process.env.FIXTURE_RPC_URL ?? "https://api.mainnet-beta.solana.com";
const [pair, inputMint, ...amounts] = process.argv.slice(2);
if (!pair || !inputMint || !amounts.length) {
  console.error("Usage: node scripts/capture-dlmm-fixture.mjs <lbPair> <inputMint> <amount> [amount...]");
  process.exit(2);
}

async function rpc(method, params) {
  const response = await fetch(RPC, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) });
  const body = await response.json();
  if (body.error) throw new Error(`${method}: ${body.error.message}`);
  return body.result;
}

const pairInfo = await rpc("getAccountInfo", [pair, { encoding: "base64", commitment: "confirmed" }]);
const data = Buffer.from(pairInfo.value.data[0], "base64");
// Offsets from the LbPair layout in idls/dlmm.json (repr C, no implicit padding).
const activeId = data.readInt32LE(76);
const mintX = new PublicKey(data.subarray(88, 120)).toBase58();
const mintY = new PublicKey(data.subarray(120, 152)).toBase58();
const activeIndex = Math.floor(activeId / 70);
const indexes = [];
for (let offset = -6; offset <= 6; offset += 1) indexes.push(activeIndex + offset);
// Seeds: "bin_array", the pair and the index as an eight byte little endian integer.
const addresses = indexes.map((index) => {
  const seed = Buffer.alloc(8);
  seed.writeBigInt64LE(BigInt(index));
  return PublicKey.findProgramAddressSync([Buffer.from("bin_array"), new PublicKey(pair).toBuffer(), seed], PROGRAM)[0].toBase58();
});
const arrays = await rpc("getMultipleAccounts", [addresses, { encoding: "base64", commitment: "confirmed" }]);
const blockTime = await rpc("getBlockTime", [pairInfo.context.slot]);
const outputMint = inputMint === mintX ? mintY : mintX;
const quotes = [];
for (const amount of amounts) {
  const url = `https://lite-api.jup.ag/swap/v1/quote?inputMint=${inputMint}&outputMint=${outputMint}&amount=${amount}&dexes=Meteora%20DLMM&onlyDirectRoutes=true&slippageBps=50`;
  const quote = await (await fetch(url)).json();
  const route = quote.routePlan ?? [];
  if (route.length !== 1 || route[0].swapInfo.ammKey !== pair) {
    console.error(`Jupiter did not route ${amount} through ${pair} alone; skipping that amount.`);
    continue;
  }
  quotes.push({ input_mint: inputMint, amount_in: amount, amount_out: quote.outAmount, context_slot: quote.contextSlot });
}
const fixture = {
  pair,
  program: PROGRAM.toBase58(),
  slot: pairInfo.context.slot,
  block_time: blockTime,
  pair_data: pairInfo.value.data[0],
  bin_arrays: indexes.map((index, position) => ({ index, address: addresses[position], data: arrays.value[position]?.data[0] ?? null })),
  quotes,
};
const path = `crates/clmm/fixtures/dlmm-${pair}.json`;
writeFileSync(path, `${JSON.stringify(fixture, null, 1)}\n`);
console.log(`Wrote ${path}: slot ${fixture.slot}, ${fixture.bin_arrays.filter((array) => array.data).length} bin arrays, ${quotes.length} quotes.`);
