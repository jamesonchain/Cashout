// Records a real PumpSwap pool, its two token vaults, the base mint, the fee program's FeeConfig
// and direct Jupiter quotes taken at the same moment, as a test fixture for crates/clmm.
//
// Usage: node scripts/capture-pumpswap-fixture.mjs <pool> <amount> [amount...]   (amounts of the base token, raw)
// Reads from FIXTURE_RPC_URL, or the public mainnet RPC. Writes crates/clmm/fixtures/pumpswap-<pool>.json.
import { PublicKey } from "@solana/web3.js";
import { writeFileSync } from "node:fs";

const AMM = new PublicKey("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA");
const FEES = new PublicKey("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ");
const RPC = process.env.FIXTURE_RPC_URL ?? "https://api.mainnet-beta.solana.com";
const [pool, ...amounts] = process.argv.slice(2);
if (!pool || !amounts.length) {
  console.error("Usage: node scripts/capture-pumpswap-fixture.mjs <pool> <amount> [amount...]");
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
// Borsh Pool from idl/pump_amm.json of github.com/pump-fun/pump-public-docs.
const baseMint = new PublicKey(data.subarray(43, 75)).toBase58();
const quoteMint = new PublicKey(data.subarray(75, 107)).toBase58();
const baseVault = new PublicKey(data.subarray(139, 171)).toBase58();
const quoteVault = new PublicKey(data.subarray(171, 203)).toBase58();
// FeeConfig seeds: "fee_config" and the PumpSwap program id, under the fee program.
const feeConfig = PublicKey.findProgramAddressSync([Buffer.from("fee_config"), AMM.toBuffer()], FEES)[0].toBase58();
const accounts = await rpc("getMultipleAccounts", [[baseVault, quoteVault, baseMint, feeConfig], { encoding: "base64", commitment: "confirmed" }]);
const quotes = [];
for (const amount of amounts) {
  const url = `https://lite-api.jup.ag/swap/v1/quote?inputMint=${baseMint}&outputMint=${quoteMint}&amount=${amount}&dexes=Pump.fun%20Amm&onlyDirectRoutes=true&slippageBps=50`;
  const quote = await (await fetch(url)).json();
  const route = quote.routePlan ?? [];
  if (route.length !== 1 || route[0].swapInfo.ammKey !== pool) {
    console.error(`Jupiter did not route ${amount} through ${pool} alone; skipping that amount.`);
    continue;
  }
  quotes.push({ input_mint: baseMint, amount_in: amount, amount_out: quote.outAmount, context_slot: quote.contextSlot });
}
const fixture = {
  pool,
  program: AMM.toBase58(),
  slot: poolInfo.context.slot,
  pool_data: poolInfo.value.data[0],
  base_vault: baseVault,
  base_vault_data: accounts.value[0]?.data[0] ?? null,
  quote_vault: quoteVault,
  quote_vault_data: accounts.value[1]?.data[0] ?? null,
  base_mint: baseMint,
  base_mint_data: accounts.value[2]?.data[0] ?? null,
  fee_config: feeConfig,
  fee_config_data: accounts.value[3]?.data[0] ?? null,
  quotes,
};
const path = `crates/clmm/fixtures/pumpswap-${pool}.json`;
writeFileSync(path, `${JSON.stringify(fixture, null, 1)}\n`);
console.log(`Wrote ${path}: slot ${fixture.slot}, ${quotes.length} quotes, fee config ${fixture.fee_config_data ? "found" : "missing"}.`);
