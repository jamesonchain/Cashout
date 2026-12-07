import type { Metadata } from "next";
import { APP_NAME } from "@/brand";
import { WalletView } from "@/app/components/product";
import { API_URL, WalletData } from "@/app/components/api";

export function generateMetadata(): Metadata { return { title: `${APP_NAME} wallet payslip`, description: "See paper value, deductions, and estimated take home value for a Solana wallet." }; }
const base58 = /^[1-9A-HJ-NP-Za-km-z]+$/;
function validAddress(address: string) { return base58.test(address) && address.length >= 32 && address.length <= 44; }
async function readWallet(address: string): Promise<WalletData | null> {
  if (!validAddress(address)) return null;
  try {
    const response = await fetch(`${API_URL}/v1/wallet/${encodeURIComponent(address)}`, { cache: "no-store" });
    return response.ok ? await response.json() as Promise<WalletData> : null;
  } catch { return null; }
}
export default async function WalletPage({ params }: { params: Promise<{ address: string }> }) { const { address } = await params; return <WalletView address={address} initialData={await readWallet(address)} />; }
