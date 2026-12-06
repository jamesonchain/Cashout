import type { Metadata } from "next";
import { APP_NAME } from "@/brand";
import { TokenView } from "@/app/components/product";

export function generateMetadata(): Metadata { return { title: `${APP_NAME} token exit`, description: "Simulate a Solana token exit against indexed liquidity." }; }
export default async function TokenPage({ params }: { params: Promise<{ mint: string }> }) { const { mint } = await params; return <TokenView mint={mint} />; }
