// guarded_vault demo on devnet.
// Reads a token's depth from the registry, opens a vault for it if needed, makes one deposit
// worth 80 percent of the max clean exit (accepted) and tries one worth 150 percent (refused
// in simulation, so no fee is paid for it).
//
// Run: node --experimental-strip-types --no-warnings scripts/guarded_vault_demo.ts [mint]
// Env: REGISTRY_RPC_URL (devnet), SOLANA_RPC_URL (mainnet, read only for decimals),
//      ANCHOR_WALLET (depositor keypair path). No URL or key is printed.
import * as anchor from "@coral-xyz/anchor";
import { readFileSync } from "node:fs";
import { readDepth, isFresh } from "../packages/sdk/src/index.ts";

const mint = new anchor.web3.PublicKey(process.argv[2] ?? "6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump");
const devnet = new anchor.web3.Connection(process.env.REGISTRY_RPC_URL ?? "https://api.devnet.solana.com", "confirmed");
const mainnet = new anchor.web3.Connection(process.env.SOLANA_RPC_URL ?? "https://api.mainnet-beta.solana.com", "confirmed");
const walletPath = process.env.ANCHOR_WALLET;
if (!walletPath) throw new Error("Set ANCHOR_WALLET to the depositor keypair path.");
const payer = anchor.web3.Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(walletPath, "utf8"))));
const provider = new anchor.AnchorProvider(devnet, new anchor.Wallet(payer), { commitment: "confirmed" });
const vaultIdl = JSON.parse(readFileSync("target/idl/guarded_vault.json", "utf8"));
const program = new anchor.Program(vaultIdl, provider);
const MAX_DEPTH_AGE_SECS = 7_200;

const depth = await readDepth(devnet, mint);
if (!depth) throw new Error(`No registry account for ${mint.toBase58()} on devnet.`);
if (!isFresh(depth, { maxAgeSeconds: MAX_DEPTH_AGE_SECS })) {
  console.log("The depth account is older than two hours. Run one keeper cycle, then rerun the demo.");
  process.exit(1);
}
const parsed = await mainnet.getParsedAccountInfo(mint);
const decimals = (parsed.value?.data as { parsed?: { info?: { decimals?: number } } })?.parsed?.info?.decimals;
if (decimals === undefined) throw new Error("Could not read decimals for this mint on mainnet.");

const spot = Number(depth.spotPriceMicroUsd) / 1e6;
const clean = Number(depth.maxCleanExitUsd);
console.log(`Token ${mint.toBase58()}: spot ${spot} USD, max clean exit ${clean} USD, depth updated slot ${depth.updatedSlot}.`);

const [vault] = anchor.web3.PublicKey.findProgramAddressSync([Buffer.from("vault"), mint.toBuffer()], program.programId);
const [position] = anchor.web3.PublicKey.findProgramAddressSync([Buffer.from("position"), vault.toBuffer(), payer.publicKey.toBuffer()], program.programId);
if (!(await devnet.getAccountInfo(vault))) {
  const signature = await program.methods.initializeVault(new anchor.BN(MAX_DEPTH_AGE_SECS)).accounts({ vault, mint, authority: payer.publicKey, systemProgram: anchor.web3.SystemProgram.programId }).rpc();
  console.log(`Opened vault ${vault.toBase58()}: https://solscan.io/tx/${signature}?cluster=devnet`);
}

function rawAmount(usd: number): anchor.BN {
  const whole = usd / spot;
  return new anchor.BN(BigInt(Math.floor(whole * 10 ** decimals)).toString());
}
const accounts = { vault, mint, depth: depth.address, position, depositor: payer.publicKey, systemProgram: anchor.web3.SystemProgram.programId };

const small = rawAmount(clean * 0.8);
const signature = await program.methods.deposit(small, decimals).accounts(accounts).rpc();
console.log(`Accepted: deposit worth about ${(clean * 0.8).toFixed(0)} USD. https://solscan.io/tx/${signature}?cluster=devnet`);

const large = rawAmount(clean * 1.5);
try {
  await program.methods.deposit(large, decimals).accounts(accounts).simulate();
  console.log("Unexpected: the large deposit was accepted in simulation.");
  process.exit(1);
} catch (error) {
  // The error name appears in the program logs of the simulation, not always in the message.
  const logs = (error as { simulationResponse?: { logs?: string[] } }).simulationResponse?.logs ?? [];
  const text = `${String(error)} ${logs.join(" ")}`;
  console.log(`Refused: deposit worth about ${(clean * 1.5).toFixed(0)} USD. ${text.includes("DepositTooLarge") ? "DepositTooLarge: the deposit is worth more than the market can take back cleanly." : "Refused for another reason; see the program logs."}`);
}
