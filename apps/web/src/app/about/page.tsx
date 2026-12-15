import { COINGECKO_API_URL } from "@/app/components/nav-items";
import type { Metadata } from "next";
import Link from "next/link";
import { APP_NAME } from "@/brand";

export const metadata: Metadata = { title: `About ${APP_NAME}`, description: "How the Cashout Solana payslip estimate works and what it cannot see.", openGraph: { title: `About ${APP_NAME}`, description: "How the Cashout Solana payslip estimate works and what it cannot see." }, twitter: { card: "summary_large_image", title: `About ${APP_NAME}`, description: "How the Cashout Solana payslip estimate works and what it cannot see." } };

export default function AboutPage() {
  return (
    <main className="product-shell">
      <header className="product-header"><Link className="back-link" href="/">← Back to home</Link><p className="eyebrow">About and methodology</p><h1>A clearer number for a hard exit.</h1><p className="header-lede">The price on the screen is the last trade. Cashout estimates what indexed pools may return after fees, price impact and value that cannot clear the market.</p></header>
      <section className="prose-grid">
        <article><h2>The problem</h2><p>Paper value assumes every token can sell at the last price. Long tail Solana pools often cannot absorb a real sale at that price. Cashout shows the gap before you click a swap.</p></article>
        <article><h2>How the payslip works</h2><p>Paper value is the position size multiplied by the current spot price. Take home is the engine result from indexed pools.</p><p>There are three deductions. Price impact is the value lost as the sale moves through the pool. Pool fees are the fee charged on the sellable part. Stuck value is the part above the sellable limit. Together they equal paper value minus take home.</p></article>
        <article><h2>Worked example</h2><p>A captured public wallet snapshot had <strong>$144,787.91</strong> of paper value and <strong>$115,205.20</strong> of estimated take home.</p><p>The payslip stamped <strong>$29,307.16</strong> for price impact, <strong>$275.54</strong> for pool fees and less than one cent for stuck value. The total haircut was <strong>$29,582.71</strong>, or <strong>20.4%</strong>. This is a real saved response, not a made up example. It was captured on 11 December 2026 and can change as pools change.</p></article>
        <article><h2>What the flags mean</h2><p>Flags sit beside the number and are never added to deductions. Thin pool means indexed liquidity is low. Single pool dependence means one pool carries most depth. Churn means recent volume is high relative to liquidity. Holder concentration means the top holders own a large share. Recent pool, mint authority and freeze authority flags describe upstream conditions.</p></article>
        <article><h2>What we cannot see</h2><p>CoinGecko does not index every pool or every liquidity event. The engine approximates concentrated liquidity with effective depth. Liquidity can move between snapshots. Holder data and authority data can be missing. Results are estimates, not executable quotes and not financial advice.</p></article>
        <article><h2>Which source feeds which number</h2><p>The CoinGecko token price endpoint feeds spot price and identity. The CoinGecko pools endpoint feeds reserves, liquidity, volume, pool count and the exit curve. CoinGecko token info feeds holder and authority fields. Solana RPC confirms account state. The Jupiter quote endpoint feeds the public accuracy comparison.</p></article>
      </section>
      <section className="worked-example"><h2>Estimates only</h2><p>Every number is a point in time. A displayed take home value is useful for a decision, but it is not a promise that a route will fill at that amount.</p></section>
      <footer className="product-footer">Powered by <a href={COINGECKO_API_URL} target="_blank" rel="noreferrer">CoinGecko API</a>. Estimates only. Not financial advice.</footer>
    </main>
  );
}
