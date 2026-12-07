import type { Metadata } from "next";
import { APP_NAME } from "@/brand";
import { TokenView } from "@/app/components/product";
import { API_URL, ExitData } from "@/app/components/api";

export function generateMetadata(): Metadata { return { title: `${APP_NAME} token exit`, description: "Simulate a Solana token exit against indexed liquidity." }; }
async function readExit(mint: string): Promise<ExitData | null> { try { const response = await fetch(`${API_URL}/v1/token/${encodeURIComponent(mint)}/exit?size_usd=1000`, { cache: "no-store" }); return response.ok ? await response.json() as Promise<ExitData> : null; } catch { return null; } }
export default async function TokenPage({ params }: { params: Promise<{ mint: string }> }) { const { mint } = await params; return <TokenView mint={mint} initialData={await readExit(mint)} />; }
