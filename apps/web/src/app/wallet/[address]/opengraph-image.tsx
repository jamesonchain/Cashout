import { ImageResponse } from "next/og";
import { APP_NAME } from "@/brand";

export const runtime = "edge";
export const alt = "Wallet payslip";
export const size = { width: 1200, height: 630 };
export const contentType = "image/png";

export default async function Image({ params }: { params: Promise<{ address: string }> }) {
  const { address } = await params;
  return new ImageResponse(<div style={{ background: "#0B0D10", color: "#F4F1EA", width: "100%", height: "100%", display: "flex", flexDirection: "column", justifyContent: "space-between", padding: "70px", fontFamily: "Arial" }}><div style={{ color: "#8A93A0", fontSize: 24 }}>{APP_NAME} · WALLET PAYSLIP</div><div style={{ display: "flex", flexDirection: "column", gap: 24 }}><div style={{ fontSize: 76, letterSpacing: -4 }}>What may your bag take home?</div><div style={{ color: "#4FC3A1", fontSize: 30 }}>{address.slice(0, 8)}…{address.slice(-8)}</div></div><div style={{ color: "#8A93A0", fontSize: 20 }}>Estimates only. Not financial advice.</div></div>, size);
}
