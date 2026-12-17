import type { Metadata } from "next";
import { Suspense } from "react";
import { APP_NAME } from "@/brand";
import { ExitData, serverApiUrl } from "@/app/components/api";
import { isSolanaAddress } from "@/lib/address";
import { DetailsSkeleton, ExitSkeleton, FlagsSkeleton, HeaderSkeleton } from "./skeletons";
import { TokenConfidence, TokenDetails, TokenExit, TokenExitProblem, TokenFlags, TokenHeader, TokenProblem, TokenProblemBody, TokenSummary } from "./token-view";

export function generateMetadata({ params }: { params: Promise<{ mint: string }> }): Promise<Metadata> {
  return params.then(({ mint }) => ({
    title: `${APP_NAME} token exit`,
    description: "Drag a sale size and see what the market may pay for a Solana token.",
    openGraph: { title: `${APP_NAME} token exit`, description: "Drag a sale size and see what the market may pay for a Solana token.", images: [`/token/${encodeURIComponent(mint)}/opengraph-image`] },
    twitter: { card: "summary_large_image", title: `${APP_NAME} token exit`, description: "Drag a sale size and see what the market may pay for a Solana token.", images: [`/token/${encodeURIComponent(mint)}/opengraph-image`] },
  }));
}

type Result<T> = { data: T } | { code: string };

/** The API's answers are cached for 60 seconds. Keeps the API's error code so the page can say what went wrong. */
async function read<T>(path: string): Promise<Result<T>> {
  try {
    const response = await fetch(`${serverApiUrl()}${path}`, { next: { revalidate: 60 }, signal: AbortSignal.timeout(8_000) });
    if (response.ok) return { data: (await response.json()) as T };
    const body = (await response.json().catch(() => ({}))) as { code?: string };
    return { code: body.code ?? "unavailable" };
  } catch {
    return { code: "unavailable" };
  }
}

// Codes the header already explains; the sections below it then stay empty.
const HEADER_CODES = new Set(["unknown_token", "unpriced_token"]);

async function Header({ mint, summary, exit }: { mint: string; summary: Promise<Result<TokenSummary>>; exit: Promise<Result<ExitData>> }) {
  let head = await summary;
  // An API without the summary route, or a slow one: take the header from the exit read.
  if ("code" in head && !HEADER_CODES.has(head.code)) head = await exit;
  if ("code" in head) return <TokenProblemBody mint={mint} code={head.code} />;
  return (
    <TokenHeader
      summary={head.data}
      confidence={<Suspense fallback={null}><ExitPart exit={exit} render={(data) => <TokenConfidence data={data} />} /></Suspense>}
      flags={<Suspense fallback={<FlagsSkeleton />}><ExitPart exit={exit} render={(data) => <TokenFlags data={data} />} /></Suspense>}
    />
  );
}

async function ExitPart({ exit, render, problem = false }: { exit: Promise<Result<ExitData>>; render: (data: ExitData) => React.ReactNode; problem?: boolean }) {
  const result = await exit;
  if ("code" in result) return problem && !HEADER_CODES.has(result.code) ? <TokenExitProblem code={result.code} /> : null;
  return render(result.data);
}

export default async function TokenPage({ params }: { params: Promise<{ mint: string }> }) {
  const { mint } = await params;
  const decoded = decodeURIComponent(mint);
  if (!isSolanaAddress(decoded)) return <TokenProblem mint={decoded} code="invalid_mint" />;
  const encoded = encodeURIComponent(decoded);
  // Both reads start now and stream into their own blocks: the header needs one cached
  // CoinGecko call, the exit curve, pools and holders need three.
  const summary = read<TokenSummary>(`/v1/token/${encoded}`);
  const exit = read<ExitData>(`/v1/token/${encoded}/exit?size_usd=1000`);
  return (
    <main className="token-page">
      <Suspense fallback={<HeaderSkeleton />}><Header mint={decoded} summary={summary} exit={exit} /></Suspense>
      <Suspense fallback={<ExitSkeleton />}><ExitPart exit={exit} problem render={(data) => <TokenExit data={data} />} /></Suspense>
      <Suspense fallback={<DetailsSkeleton />}><ExitPart exit={exit} render={(data) => <TokenDetails data={data} />} /></Suspense>
    </main>
  );
}
