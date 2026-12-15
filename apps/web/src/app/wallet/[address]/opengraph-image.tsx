import { serverApiUrl } from "@/app/components/api";
import { ImageResponse } from "next/og";
import { APP_NAME } from "@/brand";

export const runtime = "edge";
export const alt = "Wallet payslip";
export const size = { width: 1200, height: 630 };
export const contentType = "image/png";

export default async function Image({ params }: { params: Promise<{ address: string }> }) {
  const { address } = await params;
  let paper = "Estimate unavailable"; let takeHome = ""; let haircut = ""; let deductions = { price_impact_usd: 0, fees_usd: 0, stuck_usd: 0 };
  try { const response = await fetch(`${serverApiUrl()}/v1/wallet/${encodeURIComponent(address)}`, { cache: "no-store" }); if (response.ok) { const data = await response.json() as { paper_total_usd: number; take_home_total_usd: number; deductions: typeof deductions }; paper = `$${data.paper_total_usd.toFixed(2)}`; takeHome = `$${data.take_home_total_usd.toFixed(2)}`; haircut = `${data.paper_total_usd > 0 ? ((data.paper_total_usd - data.take_home_total_usd) / data.paper_total_usd * 100).toFixed(2) : "0.00"}% haircut`; deductions = data.deductions; } } catch { /* render the honest unavailable state */ }
  const stamp = (label: string, value: number) => <div style={{ display: "flex", flexDirection: "column", gap: 8, border: "2px solid #C4382E", color: "#C4382E", padding: "12px 16px", transform: "rotate(-2deg)" }}><div style={{ display: "flex", fontSize: 14, letterSpacing: 1 }}>{label.toUpperCase()}</div><div style={{ display: "flex", fontSize: 22 }}>${value.toFixed(2)}</div></div>;
  return new ImageResponse(<div style={{ background: "#0B0D10", color: "#F4F1EA", width: "100%", height: "100%", display: "flex", flexDirection: "column", justifyContent: "space-between", padding: "54px 70px", fontFamily: "Arial" }}><div style={{ display: "flex", color: "#8A93A0", fontSize: 24 }}>{APP_NAME} · WALLET PAYSLIP</div><div style={{ display: "flex", background: "#F4F1EA", color: "#111418", padding: "28px 34px", flexDirection: "column", gap: 20, borderRadius: 4 }}><div style={{ display: "flex", justifyContent: "space-between", fontSize: 20, color: "#6F6A62" }}><span>PAPER VALUE</span><span>{paper}</span></div><div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", borderTop: "1px solid #DCD5C8", paddingTop: 18 }}><span style={{ display: "flex", color: "#198B70", fontSize: 18 }}>TAKE HOME</span><span style={{ display: "flex", color: "#198B70", fontSize: 50 }}>{takeHome}</span></div><div style={{ display: "flex", gap: 18 }}>{stamp("Price impact", deductions.price_impact_usd)}{stamp("Pool fees", deductions.fees_usd)}{stamp("Stuck value", deductions.stuck_usd)}</div></div><div style={{ display: "flex", justifyContent: "space-between", color: "#8A93A0", fontSize: 20 }}><span>{address.slice(0, 8)}…{address.slice(-8)}</span><span style={{ color: "#FF5A4F" }}>{haircut}</span></div><div style={{ display: "flex", color: "#8A93A0", fontSize: 18 }}>Estimates only. Not financial advice.</div></div>, size);
}
