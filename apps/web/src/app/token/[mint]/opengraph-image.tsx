import { ImageResponse } from "next/og";
import { APP_NAME } from "@/brand";

export const runtime = "edge";
export const alt = "Token exit estimate";
export const size = { width: 1200, height: 630 };
export const contentType = "image/png";

export default async function Image({ params }: { params: Promise<{ mint: string }> }) {
  const { mint } = await params;
  return new ImageResponse(<div style={{ background: "#0B0D10", color: "#F4F1EA", width: "100%", height: "100%", display: "flex", flexDirection: "column", justifyContent: "space-between", padding: "70px", fontFamily: "Arial" }}><div style={{ color: "#8A93A0", fontSize: 24 }}>{APP_NAME} · TOKEN EXIT</div><div style={{ display: "flex", flexDirection: "column", gap: 24 }}><div style={{ fontSize: 76, letterSpacing: -4 }}>See what the market may pay.</div><div style={{ color: "#7C5CFF", fontSize: 28 }}>{mint.slice(0, 10)}…{mint.slice(-10)}</div></div><div style={{ color: "#8A93A0", fontSize: 20 }}>Estimates only. Not financial advice.</div></div>, size);
}
