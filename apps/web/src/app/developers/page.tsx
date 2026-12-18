import { COINGECKO_API_URL } from "@/app/components/nav-items";
import type { Metadata } from "next";
import Link from "next/link";
import { APP_NAME } from "@/brand";
import { API_URL, serverApiUrl } from "@/app/components/api";
import { CopyButton } from "@/app/components/shared";

export const metadata: Metadata = {
  title: `${APP_NAME} developers`,
  description: "Read Cashout exit estimates and onchain depth data.",
  openGraph: { title: `${APP_NAME} developers`, description: "Read Cashout exit estimates and onchain depth data." },
  twitter: { card: "summary_large_image", title: `${APP_NAME} developers`, description: "Read Cashout exit estimates and onchain depth data." },
};

const EXAMPLE_MINT = "6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump";
const endpoints = [
  ["GET /v1/token/{mint}", "Name, symbol and spot price"],
  ["GET /v1/token/{mint}/exit?size_usd=1000", "One sale estimate"],
  ["GET /v1/token/{mint}/curve?size_usd=1000", "Exit curve"],
  ["GET /v1/token/{mint}/trades", "Recent pool trades"],
  ["GET /v1/wallet/{address}", "Wallet payslip"],
  ["GET /v1/accuracy", "Jupiter comparison"],
  ["GET /v1/accuracy/breakdown", "Error by DEX, pool type and size"],
  ["GET /v1/discovery", "Tracked tokens"],
  ["GET /v1/registry", "Onchain depth records"],
] as const;

type Example = {
  token_symbol: string;
  paper_usd: number;
  exit_usd: number;
  haircut_pct: number;
  deductions: { price_impact_usd: number; fees_usd: number; stuck_usd: number };
  confidence: number;
};

async function readExample(): Promise<Example | null> {
  try {
    const response = await fetch(`${serverApiUrl()}/v1/token/${EXAMPLE_MINT}/exit?size_usd=1000`, { next: { revalidate: 3600 } });
    if (!response.ok) return null;
    const data = (await response.json()) as Example;
    return { token_symbol: data.token_symbol, paper_usd: data.paper_usd, exit_usd: data.exit_usd, haircut_pct: data.haircut_pct, deductions: data.deductions, confidence: data.confidence };
  } catch {
    return null;
  }
}

function exampleJson(example: Example | null): string {
  return example ? JSON.stringify(example, null, 2) : "The API did not return an example during this build.";
}

export default async function DevelopersPage() {
  const example = await readExample();
  const request = `curl "${API_URL}/v1/token/${EXAMPLE_MINT}/exit?size_usd=1000"`;
  const sdk = `import { Connection, PublicKey } from "@solana/web3.js";
import { readDepth } from "@cashout/sdk";

const connection = new Connection(RPC_URL);
const depth = await readDepth(connection, new PublicKey(MINT));`;
  return (
    <main className="product-shell">
      <header className="product-header"><Link className="back-link" href="/">← Back to home</Link><p className="eyebrow">Developers</p><h1>The API in plain words.</h1><p className="header-lede">Ask what a token or wallet may take home after price impact, pool fees and stuck value. Responses are JSON and estimates are not orders.</p></header>
      <section className="code-panel"><div className="code-heading"><span className="field-label">Real request</span><CopyButton value={request} /></div><pre><code>{request}</code></pre><p className="muted-copy">This uses the public VINE mint and a 1,000 USD sale size.</p></section>
      <section className="endpoint-list" aria-labelledby="endpoint-title"><div className="section-head"><h2 id="endpoint-title">Main endpoints</h2><a href={`${API_URL}/docs`} target="_blank" rel="noreferrer">OpenAPI docs</a></div>{endpoints.map(([endpoint, description]) => <div className="endpoint-row" key={endpoint}><code>{endpoint}</code><span>{description}</span></div>)}</section>
      <section className="code-panel"><div className="code-heading"><span className="field-label">Real trimmed response</span><span className="muted-copy">Fetched from the API at build time</span></div><pre><code>{exampleJson(example)}</code></pre></section>
      <section className="developer-grid"><div className="code-panel"><div className="code-heading"><span className="field-label">SDK</span><CopyButton value={sdk} /></div><pre><code>{sdk}</code></pre><p className="muted-copy">The client derives the depth PDA, reads the account and returns null when no account exists. The haircut array is ordered for 1,000, 5,000, 25,000 and 100,000 USD.</p></div><div className="developer-notes"><h2>Registry and limits</h2><p>Program id: <code>4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ</code></p><p><a href="https://solscan.io/account/4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ?cluster=devnet" target="_blank" rel="noreferrer">View the devnet program on Solscan</a></p><p>Requests are limited to 120 per IP per minute. Cache responses, handle 429, and never treat an estimate as an executable quote.</p><CopyButton value="4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ" label="Copy program id" /></div></section>
      <footer className="product-footer">Powered by <a href={COINGECKO_API_URL} target="_blank" rel="noreferrer">CoinGecko API</a>. Estimates only. Not financial advice.</footer>
    </main>
  );
}
