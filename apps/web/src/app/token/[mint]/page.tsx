import type { Metadata } from "next";
import { APP_NAME } from "@/brand";
import { ExitData, serverApiUrl } from "@/app/components/api";
import { isSolanaAddress } from "@/lib/address";
import { TokenProblem, TokenView } from "./token-view";

export function generateMetadata({ params }: { params: Promise<{ mint: string }> }): Promise<Metadata> {
  return params.then(({ mint }) => ({
    title: `${APP_NAME} token exit`,
    description: "Drag a sale size and see what the market may pay for a Solana token.",
    openGraph: { title: `${APP_NAME} token exit`, description: "Drag a sale size and see what the market may pay for a Solana token.", images: [`/token/${encodeURIComponent(mint)}/opengraph-image`] },
    twitter: { card: "summary_large_image", title: `${APP_NAME} token exit`, description: "Drag a sale size and see what the market may pay for a Solana token.", images: [`/token/${encodeURIComponent(mint)}/opengraph-image`] },
  }));
}

type Result = { data: ExitData } | { code: string };

/** Reads the exit once. Keeps the API's error code so the page can say what went wrong. */
async function readExit(mint: string): Promise<Result> {
  try {
    const response = await fetch(`${serverApiUrl()}/v1/token/${encodeURIComponent(mint)}/exit?size_usd=1000`, { cache: "no-store", signal: AbortSignal.timeout(8_000) });
    if (response.ok) return { data: (await response.json()) as ExitData };
    const body = (await response.json().catch(() => ({}))) as { code?: string };
    return { code: body.code ?? "unavailable" };
  } catch {
    return { code: "unavailable" };
  }
}

export default async function TokenPage({ params }: { params: Promise<{ mint: string }> }) {
  const { mint } = await params;
  const decoded = decodeURIComponent(mint);
  if (!isSolanaAddress(decoded)) return <TokenProblem mint={decoded} code="invalid_mint" />;
  const result = await readExit(decoded);
  if ("code" in result) return <TokenProblem mint={decoded} code={result.code} />;
  return <TokenView data={result.data} />;
}
