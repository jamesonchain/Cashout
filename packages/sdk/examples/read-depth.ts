// Reads one token's depth from the devnet registry.
// Run: pnpm --filter @cashout/sdk example [mint]
// Uses the public devnet RPC unless REGISTRY_RPC_URL is set. Prints no URL.
import { Connection, PublicKey } from "@solana/web3.js";
import { HAIRCUT_SIZES_USD, haircutPercent, isFresh, readDepth } from "../src/index.ts";

const mint = new PublicKey(process.argv[2] ?? "6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump");
const connection = new Connection(process.env.REGISTRY_RPC_URL ?? "https://api.devnet.solana.com", "confirmed");

const depth = await readDepth(connection, mint);
if (!depth) {
  console.log(`No registry account for ${mint.toBase58()}.`);
  process.exit(0);
}
const slot = await connection.getSlot();
console.log(`Account ${depth.address.toBase58()} for mint ${depth.mint.toBase58()}`);
console.log(`Spot price ${Number(depth.spotPriceMicroUsd) / 1e6} USD, max clean exit ${depth.maxCleanExitUsd} USD, confidence ${depth.confidence}`);
for (const size of HAIRCUT_SIZES_USD) console.log(`  Selling ${size} USD: ${haircutPercent(depth, size)}% haircut`);
console.log(`Updated ${new Date(Number(depth.updatedUnix) * 1000).toISOString()} at slot ${depth.updatedSlot}, version ${depth.version}`);
console.log(`Fresh within 15 minutes: ${isFresh(depth, { maxAgeSeconds: 900 })}. Within 2,500 slots: ${isFresh(depth, { maxAgeSlots: 2_500, currentSlot: slot })}.`);
