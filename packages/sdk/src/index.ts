import { Connection, PublicKey } from "@solana/web3.js";

export const DEPTH_REGISTRY_PROGRAM_ID = new PublicKey("4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ");
const DEPTH_SEED = Buffer.from("depth");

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
  version: number;
  bump: number;
};

export function depthAddress(mint: PublicKey): PublicKey {
  return PublicKey.findProgramAddressSync([DEPTH_SEED, mint.toBytes()], DEPTH_REGISTRY_PROGRAM_ID)[0];
}

function readU64(data: Buffer, offset: number): bigint { return data.readBigUInt64LE(offset); }

export async function readDepth(connection: Connection, mint: PublicKey): Promise<TokenDepth | null> {
  const address = depthAddress(mint);
  const account = await connection.getAccountInfo(address);
  if (!account || account.owner.toBase58() !== DEPTH_REGISTRY_PROGRAM_ID.toBase58() || account.data.length < 8 + 32 + 8 + 8 + 8 + 8 + 8 + 1 + 2 + 1 + 1) return null;
  const data = account.data;
  let offset = 8;
  const storedMint = new PublicKey(data.subarray(offset, offset + 32)); offset += 32;
  const updatedSlot = readU64(data, offset); offset += 8;
  const updatedUnix = data.readBigInt64LE(offset); offset += 8;
  const spotPriceMicroUsd = readU64(data, offset); offset += 8;
  const haircutBps: [number, number, number, number] = [data.readUInt16LE(offset), data.readUInt16LE(offset + 2), data.readUInt16LE(offset + 4), data.readUInt16LE(offset + 6)]; offset += 8;
  const maxCleanExitUsd = readU64(data, offset); offset += 8;
  const confidence = data.readUInt8(offset); offset += 1;
  const flags = data.readUInt16LE(offset); offset += 2;
  const version = data.readUInt8(offset); offset += 1;
  const bump = data.readUInt8(offset);
  return { address, mint: storedMint, updatedSlot, updatedUnix, spotPriceMicroUsd, haircutBps, maxCleanExitUsd, confidence, flags, version, bump };
}
