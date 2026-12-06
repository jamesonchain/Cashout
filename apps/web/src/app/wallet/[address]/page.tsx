import type { Metadata } from "next";
import { APP_NAME } from "@/brand";
import { WalletView } from "@/app/components/product";

export function generateMetadata(): Metadata { return { title: `${APP_NAME} wallet payslip`, description: "See paper value, deductions, and estimated take home value for a Solana wallet." }; }
export default async function WalletPage({ params }: { params: Promise<{ address: string }> }) { const { address } = await params; return <WalletView address={address} />; }
