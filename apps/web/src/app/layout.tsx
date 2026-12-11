import type { Metadata } from "next";
import { GeistSans } from "geist/font/sans";
import { GeistMono } from "geist/font/mono";
import { APP_NAME } from "@/brand";
import "./globals.css";
import "./product.css";
import "./polish.css";
import "./shell.css";
import "./wallet.css";
import "./token.css";
import "./accuracy.css";
import "./info-pages.css";
import "./registry.css";
import "./home.css";
import { AppShell } from "./components/app-shell";
export const metadata: Metadata = { metadataBase: new URL(process.env.NEXT_PUBLIC_SITE_URL ?? "http://localhost:3000"), title: { default: `${APP_NAME} | Your bag's payslip`, template: `%s | ${APP_NAME}` }, description: "See what your Solana bag may actually cash out for.", openGraph: { type: "website", siteName: APP_NAME, title: `${APP_NAME} | Your bag's payslip`, description: "See what your Solana bag may actually cash out for." }, twitter: { card: "summary_large_image", title: `${APP_NAME} | Your bag's payslip`, description: "See what your Solana bag may actually cash out for." } };
export default function RootLayout({ children }: Readonly<{ children: React.ReactNode }>) { return <html lang="en" className={`${GeistSans.variable} ${GeistMono.variable}`}><body><AppShell>{children}</AppShell></body></html>; }
