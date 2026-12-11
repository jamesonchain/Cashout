import { BN, BorshAccountsCoder } from "@coral-xyz/anchor";
import { PublicKey } from "@solana/web3.js";
import { describe, expect, it } from "vitest";
import { IDL } from "./idl.ts";
import { DEPTH_REGISTRY_PROGRAM_ID, decodeDepth, depthAddress, haircutPercent, isFresh } from "./index.ts";

const VINE = new PublicKey("6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump");

async function encoded() {
  const coder = new BorshAccountsCoder(IDL);
  return coder.encode("TokenDepth", {
    mint: VINE,
    updated_slot: new BN(530959195),
    updated_unix: new BN(1_765_400_000),
    spot_price_micro_usd: new BN(6563),
    haircut_bps: [47, 115, 442, 1495],
    max_clean_exit_usd: new BN(10064),
    confidence: 50,
    flags: 0,
    version: new BN(5),
    bump: 255,
  });
}

describe("sdk", () => {
  it("uses the program id from the IDL and derives the live PDA", () => {
    expect(DEPTH_REGISTRY_PROGRAM_ID.toBase58()).toBe("4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ");
    // Observed on devnet: VINE's depth account.
    expect(depthAddress(VINE).toBase58()).toBe("63xK4zP5to9zuxJcpkL27PJZ4msAQ82ba1m2fUxeubxk");
  });

  it("decodes an account encoded from the IDL", async () => {
    const depth = decodeDepth(depthAddress(VINE), await encoded());
    expect(depth?.mint.equals(VINE)).toBe(true);
    expect(depth?.spotPriceMicroUsd).toBe(6563n);
    expect(depth?.haircutBps).toEqual([47, 115, 442, 1495]);
    expect(depth?.version).toBe(5n);
    expect(haircutPercent(depth!, 100_000)).toBe(14.95);
  });

  it("rejects foreign data", () => {
    expect(decodeDepth(VINE, Buffer.alloc(115))).toBeNull();
  });

  it("checks freshness by slots and seconds", () => {
    const depth = { updatedSlot: 1_000n, updatedUnix: 1_000_000n };
    expect(isFresh(depth, { maxAgeSlots: 150, currentSlot: 1_100 })).toBe(true);
    expect(isFresh(depth, { maxAgeSlots: 50, currentSlot: 1_100 })).toBe(false);
    expect(isFresh(depth, { maxAgeSeconds: 600, now: new Date(1_000_300_000) })).toBe(true);
    expect(isFresh(depth, { maxAgeSeconds: 600, now: new Date(1_000_900_000) })).toBe(false);
    expect(isFresh(depth, { maxAgeSlots: 150, currentSlot: 1_100, maxAgeSeconds: 60, now: new Date(1_000_300_000) })).toBe(false);
    expect(isFresh(depth, {})).toBe(false);
    expect(() => isFresh(depth, { maxAgeSlots: 10 })).toThrow();
  });
});
