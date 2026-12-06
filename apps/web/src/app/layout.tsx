import type { Metadata } from "next";
import { APP_NAME } from "@/brand";
import "./globals.css";
import "./product.css";
export const metadata: Metadata = { title: `${APP_NAME} | Your bag's payslip`, description: "See what your Solana bag may actually cash out for." };
export default function RootLayout({ children }: Readonly<{ children: React.ReactNode }>) { return <html lang="en"><body>{children}</body></html>; }
