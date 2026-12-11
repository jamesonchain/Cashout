import { ImageResponse } from "next/og";
import { APP_NAME } from "@/brand";

export const runtime = "edge";
export const alt = "Token exit estimate";
export const size = { width: 1200, height: 630 };
export const contentType = "image/png";

export default async function Image({ params }: { params: Promise<{ mint: string }> }) {
  const { mint } = await params;
  let value = "Live estimate unavailable"; let haircut = "";
  try { const response = await fetch(`${(process.env.API_INTERNAL_URL ?? process.env.NEXT_PUBLIC_API_URL ?? "http://localhost:8080").replace(/\/$/, "")}/v1/token/${encodeURIComponent(mint)}/exit?size_usd=1000`, { cache: "no-store" }); if (response.ok) { const data = await response.json() as { exit_usd: number; haircut_pct: number }; value = `$${data.exit_usd.toFixed(2)} take home`; haircut = `${data.haircut_pct.toFixed(2)}% haircut`; } } catch { /* render the honest unavailable state */ }
  return new ImageResponse(<div style={{ background: "#0B0D10", color: "#F4F1EA", width: "100%", height: "100%", display: "flex", flexDirection: "column", justifyContent: "space-between", padding: "70px", fontFamily: "Arial" }}><div style={{ display: "flex", color: "#8A93A0", fontSize: 24 }}>{APP_NAME} · TOKEN EXIT</div><div style={{ display: "flex", flexDirection: "column", gap: 24 }}><div style={{ display: "flex", fontSize: 76, letterSpacing: -4 }}>{value}</div><div style={{ display: "flex", color: "#FF5A4F", fontSize: 30 }}>{haircut}</div><div style={{ display: "flex", color: "#7C5CFF", fontSize: 28 }}>{mint.slice(0, 10)}…{mint.slice(-10)}</div></div><div style={{ display: "flex", color: "#8A93A0", fontSize: 20 }}>Estimates only. Not financial advice.</div></div>, size);
}
