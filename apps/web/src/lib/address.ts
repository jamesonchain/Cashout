const ALPHABET = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
const INDEX = new Map([...ALPHABET].map((char, index) => [char, index]));

export type AddressKind = "wallet" | "token";

/** Decodes base58 to bytes. Returns null for any character outside the alphabet. */
export function decodeBase58(value: string): Uint8Array | null {
  const bytes: number[] = [];
  for (const char of value) {
    const digit = INDEX.get(char);
    if (digit === undefined) return null;
    let carry = digit;
    for (let index = 0; index < bytes.length; index += 1) {
      carry += bytes[index] * 58;
      bytes[index] = carry & 0xff;
      carry >>= 8;
    }
    while (carry > 0) {
      bytes.push(carry & 0xff);
      carry >>= 8;
    }
  }
  for (const char of value) {
    if (char !== "1") break;
    bytes.push(0);
  }
  return Uint8Array.from(bytes.reverse());
}

/** A Solana public key is base58 that decodes to exactly 32 bytes. */
export function isSolanaAddress(value: string): boolean {
  const trimmed = value.trim();
  if (trimmed.length < 32 || trimmed.length > 44) return false;
  return decodeBase58(trimmed)?.length === 32;
}

export function shortAddress(address: string, size = 4): string {
  return address.length <= size * 2 + 1 ? address : `${address.slice(0, size)}…${address.slice(-size)}`;
}

export function routeFor(kind: AddressKind, address: string): string {
  return `/${kind}/${encodeURIComponent(address)}`;
}

type Fetcher = (input: string) => Promise<{ ok: boolean; json(): Promise<unknown> }>;

/** Asks the API whether an address is a token mint or a wallet. */
export async function resolveAddress(apiUrl: string, address: string, fetcher: Fetcher = fetch): Promise<AddressKind> {
  const response = await fetcher(`${apiUrl}/v1/resolve/${encodeURIComponent(address)}`);
  if (!response.ok) throw new Error("resolve failed");
  const body = (await response.json()) as { kind?: unknown };
  if (body.kind === "token" || body.kind === "wallet") return body.kind;
  throw new Error("resolve returned an unknown kind");
}
