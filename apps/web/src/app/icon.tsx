import { APP_NAME } from "@/brand";
import { ImageResponse } from "next/og";

export const size = { width: 64, height: 64 };
export const contentType = "image/png";
export default function Icon() { const letter = APP_NAME.slice(0, 1).toUpperCase(); return new ImageResponse(<div style={{ width: "100%", height: "100%", display: "flex", alignItems: "center", justifyContent: "center", borderRadius: 14, background: "#F4F1EA", color: "#111418", fontFamily: "Arial", fontSize: 38, fontWeight: 700 }}>{letter}</div>, size); }
