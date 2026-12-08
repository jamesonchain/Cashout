import { describe, expect, it } from "vitest";
import { decodeBase58, isSolanaAddress, resolveAddress, routeFor, shortAddress } from "./address";

const WALLET = "3mKhPedngVXxE6t9Gox6xgkigu2w2WutqVVKSd7kRpeH";
const MINT = "6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump";
const SYSTEM = "11111111111111111111111111111111";

describe("address", () => {
  it("accepts real 32 byte keys", () => {
    expect(isSolanaAddress(WALLET)).toBe(true);
    expect(isSolanaAddress(MINT)).toBe(true);
    expect(isSolanaAddress(` ${MINT} `)).toBe(true);
    expect(decodeBase58(SYSTEM)?.length).toBe(32);
  });

  it("rejects bad characters and wrong lengths", () => {
    expect(isSolanaAddress(`${WALLET.slice(0, -1)}0`)).toBe(false);
    expect(isSolanaAddress("hello")).toBe(false);
    expect(isSolanaAddress(`${MINT}${MINT}`)).toBe(false);
    expect(isSolanaAddress("1111111111111111111111111111111")).toBe(false);
  });

  it("shortens and routes", () => {
    expect(shortAddress(WALLET)).toBe("3mKh…RpeH");
    expect(routeFor("token", MINT)).toBe(`/token/${MINT}`);
  });

  it("resolves through the API and refuses unknown answers", async () => {
    const ok = (body: unknown) => async () => ({ ok: true, json: async () => body });
    await expect(resolveAddress("http://api", MINT, ok({ kind: "token" }))).resolves.toBe("token");
    await expect(resolveAddress("http://api", WALLET, ok({ kind: "wallet" }))).resolves.toBe("wallet");
    await expect(resolveAddress("http://api", WALLET, ok({ kind: "nft" }))).rejects.toThrow();
    await expect(resolveAddress("http://api", WALLET, async () => ({ ok: false, json: async () => ({}) }))).rejects.toThrow();
  });
});
