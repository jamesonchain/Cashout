import type { Metadata } from "next";
import { getApiOrNull, RegistryData } from "@/app/components/api";
import { RegistryView } from "./registry-view";

export const metadata: Metadata = { title: "Depth registry", description: "Onchain exit depth for Solana tokens, readable by any program or DAO.", openGraph: { title: "Cashout depth registry", description: "Onchain exit depth for Solana tokens, readable by any program or DAO." }, twitter: { card: "summary_large_image", title: "Cashout depth registry", description: "Onchain exit depth for Solana tokens, readable by any program or DAO." } };

export default async function RegistryPage() {
  const data = await getApiOrNull<RegistryData>("/v1/registry");
  return <RegistryView initial={data} />;
}
