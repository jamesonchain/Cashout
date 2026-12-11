import { BorshAccountsCoder } from "@coral-xyz/anchor";
import { Connection, PublicKey } from "@solana/web3.js";
import { IDL, type RawTokenDepth } from "./idl.ts";

export { IDL };
export type { RawTokenDepth };

export const DEPTH_REGISTRY_PROGRAM_ID = new PublicKey(IDL.address);
/** Sale sizes in USD behind `haircutBps`, in order. */
export const HAIRCUT_SIZES_USD = [1_000, 5_000, 25_000, 100_000] as const;

const coder = new BorshAccountsCoder(IDL);
const DEPTH_SEED = Buffer.from("depth");

/** The same account with plain bigints and numbers. */
export type TokenDepth = {
  address: PublicKey;
  mint: PublicKey;
  updatedSlot: bigint;
  updatedUnix: bigint;
  spotPriceMicroUsd: bigint;
  haircutBps: [number, number, number, number];
  maxCleanExitUsd: bigint;
  confidence: number;
  flags: number;
  version: bigint;
  bump: number;
};

export function depthAddress(mint: PublicKey, programId: PublicKey = DEPTH_REGISTRY_PROGRAM_ID): PublicKey {
  return PublicKey.findProgramAddressSync([DEPTH_SEED, mint.toBytes()], programId)[0];
}

/** Decodes raw account data. Returns null when the discriminator or layout does not match. */
export function decodeDepth(address: PublicKey, data: Buffer): TokenDepth | null {
  let raw: RawTokenDepth;
  try {
    raw = coder.decode<RawTokenDepth>("TokenDepth", data);
  } catch {
    return null;
  }
  const haircut = raw.haircut_bps;
  if (haircut.length !== 4) return null;
  return {
    address,
    mint: raw.mint,
    updatedSlot: BigInt(raw.updated_slot.toString()),
    updatedUnix: BigInt(raw.updated_unix.toString()),
    spotPriceMicroUsd: BigInt(raw.spot_price_micro_usd.toString()),
    haircutBps: [haircut[0], haircut[1], haircut[2], haircut[3]],
    maxCleanExitUsd: BigInt(raw.max_clean_exit_usd.toString()),
    confidence: raw.confidence,
    flags: raw.flags,
    version: BigInt(raw.version.toString()),
    bump: raw.bump,
  };
}

/** Derives the depth PDA for a mint, reads it and decodes it. Null when no account exists. */
export async function readDepth(connection: Connection, mint: PublicKey, programId: PublicKey = DEPTH_REGISTRY_PROGRAM_ID): Promise<TokenDepth | null> {
  const address = depthAddress(mint, programId);
  const account = await connection.getAccountInfo(address);
  if (!account || !account.owner.equals(programId)) return null;
  return decodeDepth(address, account.data);
}

export type FreshnessOptions = {
  /** Maximum age in slots. Needs `currentSlot`. */
  maxAgeSlots?: number;
  currentSlot?: number | bigint;
  /** Maximum age in seconds against `now` (defaults to the local clock). */
  maxAgeSeconds?: number;
  now?: Date;
};

/** True when the account is within every limit given. With no limits it is never fresh. */
export function isFresh(depth: Pick<TokenDepth, "updatedSlot" | "updatedUnix">, options: FreshnessOptions): boolean {
  const checks: boolean[] = [];
  if (options.maxAgeSlots !== undefined) {
    if (options.currentSlot === undefined) throw new Error("isFresh: maxAgeSlots needs currentSlot");
    checks.push(BigInt(options.currentSlot) - depth.updatedSlot <= BigInt(options.maxAgeSlots));
  }
  if (options.maxAgeSeconds !== undefined) {
    const nowSeconds = BigInt(Math.floor((options.now ?? new Date()).getTime() / 1000));
    checks.push(nowSeconds - depth.updatedUnix <= BigInt(options.maxAgeSeconds));
  }
  return checks.length > 0 && checks.every(Boolean);
}

/** Haircut in percent for one of the four sale sizes. */
export function haircutPercent(depth: Pick<TokenDepth, "haircutBps">, sizeUsd: (typeof HAIRCUT_SIZES_USD)[number]): number {
  return depth.haircutBps[HAIRCUT_SIZES_USD.indexOf(sizeUsd)] / 100;
}
