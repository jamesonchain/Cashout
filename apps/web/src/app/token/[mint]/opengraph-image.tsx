import { ImageResponse } from "next/og";
import { APP_NAME } from "@/brand";

export const runtime = "edge";
export const alt = "Token exit estimate";
export const size = { width: 1200, height: 630 };
export const contentType = "image/png";

export default async function Image({ params }: { params: Promise<{ mint: string }> }) {
  const { mint } = await params;
  let paper = "$1,000.00"; let value = "Estimate unavailable"; let haircut = ""; let deductions = { price_impact_usd: 0, fees_usd: 0, stuck_usd: 0 };
  try { const response = await fetch(`${(process.env.API_INTERNAL_URL ?? process.env.NEXT_PUBLIC_API_URL ?? "http://localhost:8080").replace(/\/$/, "")}/v1/token/${encodeURIComponent(mint)}/exit?size_usd=1000`, { cache: "no-store" }); if (response.ok) { const data = await response.json() as { paper_usd: number; exit_usd: number; haircut_pct: number; deductions: typeof deductions }; paper = `$${data.paper_usd.toFixed(2)}`; value = `$${data.exit_usd.toFixed(2)}`; haircut = `${data.haircut_pct.toFixed(2)}% haircut`; deductions = data.deductions; } } catch { /* render the honest unavailable state */ }
  const stamp = (label: string, amount: number) => <div style={{ display: "flex", flexDirection: "column", gap: 6, border: "2px solid #C4382E", color: "#C4382E", padding: "10px 14px", transform: "rotate(-2deg)" }}><div style={{ display: "flex", fontSize: 13, letterSpacing: 1 }}>{label.toUpperCase()}</div><div style={{ display: "flex", fontSize: 19 }}>${amount.toFixed(2)}</div></div>;
  return new ImageResponse(<div style={{ background: "#0B0D10", color: "#F4F1EA", width: "100%", height: "100%", display: "flex", flexDirection: "column", justifyContent: "space-between", padding: "54px 70px", fontFamily: "Arial" }}><div style={{ display: "flex", color: "#8A93A0", fontSize: 24 }}>{APP_NAME} · TOKEN EXIT</div><div style={{ display: "flex", background: "#F4F1EA", color: "#111418", padding: "28px 34px", flexDirection: "column", gap: 18, borderRadius: 4 }}><div style={{ display: "flex", justifyContent: "space-between", fontSize: 20, color: "#6F6A62" }}><span>PAPER VALUE</span><span>{paper}</span></div><div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", borderTop: "1px solid #DCD5C8", paddingTop: 18 }}><span style={{ display: "flex", color: "#198B70", fontSize: 18 }}>TAKE HOME</span><span style={{ display: "flex", color: "#198B70", fontSize: 50 }}>{value}</span></div><div style={{ display: "flex", gap: 18 }}>{stamp("Price impact", deductions.price_impact_usd)}{stamp("Pool fees", deductions.fees_usd)}{stamp("Stuck value", deductions.stuck_usd)}</div></div><div style={{ display: "flex", justifyContent: "space-between", color: "#8A93A0", fontSize: 20 }}><span>{mint.slice(0, 10)}…{mint.slice(-10)}</span><span style={{ color: "#FF5A4F" }}>{haircut}</span></div><div style={{ display: "flex", color: "#8A93A0", fontSize: 18 }}>Estimates only. Not financial advice.</div></div>, size);
}
