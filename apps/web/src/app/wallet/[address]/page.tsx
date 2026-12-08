import type { Metadata } from "next";
import { APP_NAME } from "@/brand";
import { getApiOrNull, WalletData } from "@/app/components/api";
import { isSolanaAddress } from "@/lib/address";
import { WalletInvalid, WalletUnavailable, WalletView } from "./wallet-view";

export function generateMetadata(): Metadata {
  return { title: `${APP_NAME} wallet payslip`, description: "Paper value, deductions and estimated take home value for a Solana wallet." };
}

export default async function WalletPage({ params }: { params: Promise<{ address: string }> }) {
  const { address } = await params;
  const decoded = decodeURIComponent(address);
  if (!isSolanaAddress(decoded)) return <WalletInvalid address={decoded} />;
  const data = await getApiOrNull<WalletData>(`/v1/wallet/${encodeURIComponent(decoded)}`);
  if (!data) return <WalletUnavailable address={decoded} />;
  return <WalletView address={decoded} data={data} />;
}
