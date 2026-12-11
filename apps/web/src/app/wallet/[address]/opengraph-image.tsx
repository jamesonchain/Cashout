import { ImageResponse } from "next/og";
import { APP_NAME } from "@/brand";

export const runtime = "edge";
export const alt = "Wallet payslip";
export const size = { width: 1200, height: 630 };
export const contentType = "image/png";

export default async function Image({ params }: { params: Promise<{ address: string }> }) {
  const { address } = await params;
  let paper = "Live estimate unavailable"; let takeHome = ""; let haircut = "";
  try { const response = await fetch(`${(process.env.API_INTERNAL_URL ?? process.env.NEXT_PUBLIC_API_URL ?? "http://localhost:8080").replace(/\/$/, "")}/v1/wallet/${encodeURIComponent(address)}`, { cache: "no-store" }); if (response.ok) { const data = await response.json() as { paper_total_usd: number; take_home_total_usd: number }; paper = `$${data.paper_total_usd.toFixed(2)} paper value`; takeHome = `$${data.take_home_total_usd.toFixed(2)} take home`; haircut = `${data.paper_total_usd > 0 ? ((data.paper_total_usd - data.take_home_total_usd) / data.paper_total_usd * 100).toFixed(2) : "0.00"}% haircut`; } } catch { /* render the honest unavailable state */ }
  return new ImageResponse(<div style={{ background: "#0B0D10", color: "#F4F1EA", width: "100%", height: "100%", display: "flex", flexDirection: "column", justifyContent: "space-between", padding: "70px", fontFamily: "Arial" }}><div style={{ display: "flex", color: "#8A93A0", fontSize: 24 }}>{APP_NAME} · WALLET PAYSLIP</div><div style={{ display: "flex", flexDirection: "column", gap: 20 }}><div style={{ display: "flex", fontSize: 64, letterSpacing: -4 }}>{paper}</div><div style={{ display: "flex", color: "#4FC3A1", fontSize: 44 }}>{takeHome}</div><div style={{ display: "flex", color: "#FF5A4F", fontSize: 28 }}>{haircut}</div><div style={{ display: "flex", color: "#7C5CFF", fontSize: 28 }}>{address.slice(0, 8)}…{address.slice(-8)}</div></div><div style={{ display: "flex", color: "#8A93A0", fontSize: 20 }}>Estimates only. Not financial advice.</div></div>, size);
}
