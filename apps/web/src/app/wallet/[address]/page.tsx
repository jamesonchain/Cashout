import type { Metadata } from "next";
import { APP_NAME } from "@/brand";
import { getApiOrNull, WalletData } from "@/app/components/api";
import { isSolanaAddress } from "@/lib/address";
import { WalletInvalid, WalletUnavailable, WalletView } from "./wallet-view";

export function generateMetadata({ params }: { params: Promise<{ address: string }> }): Promise<Metadata> {
  return params.then(({ address }) => ({
    title: `${APP_NAME} wallet payslip`,
    description: "Paper value, deductions and estimated take home value for a Solana wallet.",
    openGraph: { title: `${APP_NAME} wallet payslip`, description: "Paper value, deductions and estimated take home value for a Solana wallet.", images: [`/wallet/${encodeURIComponent(address)}/opengraph-image`] },
    twitter: { card: "summary_large_image", title: `${APP_NAME} wallet payslip`, description: "Paper value, deductions and estimated take home value for a Solana wallet.", images: [`/wallet/${encodeURIComponent(address)}/opengraph-image`] },
  }));
}

export default async function WalletPage({ params }: { params: Promise<{ address: string }> }) {
  const { address } = await params;
  const decoded = decodeURIComponent(address);
  if (!isSolanaAddress(decoded)) return <WalletInvalid address={decoded} />;
  const data = await getApiOrNull<WalletData>(`/v1/wallet/${encodeURIComponent(decoded)}`);
  if (!data) return <WalletUnavailable address={decoded} />;
  return <WalletView address={decoded} data={data} />;
}
