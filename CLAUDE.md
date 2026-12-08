# Cashout standing rules

Project: Cashout, a payslip for a Solana bag. Paper value minus price impact, pool fees and stuck value equals take home value. Entry for the Long Tail Solana hackathon (CoinGecko API x Superteam), Analytics, Data and Media track. Deadline 15 Dec 2026 23:59 UTC.

## Secrets
1. Never read, print, log or commit .env, API keys, DATABASE_URL, REDIS_URL or any keypair file. Use .env.example for names only.
2. Keys stay on the server. Nothing secret may reach the web bundle. A leaked CoinGecko key disqualifies the entry.
3. Keypairs live outside the repo. The keeper path is KEEPER_KEYPAIR_PATH.
4. SOLANA_RPC_URL is mainnet and is for reads. REGISTRY_RPC_URL is devnet and is for registry writes.
5. Program id on devnet: 4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ. Never regenerate the program keypair. Never deploy to mainnet unless James says so.

## Data
6. No mock data and no fake numbers. Every number on screen comes from the API or from a labelled fixture used only as a fallback.
7. Never guess API fields. Read the real response first.

## Copy and design
8. UI copy: plain words, short sentences, no dashes of any kind, no hype, no emoji.
9. Dark graphite app, warm paper cards, numbers are the hero. Geist for text, Geist Mono with tabular figures for numbers. Green #4FC3A1 only for take home and good changes. Red for deductions. Do not copy the CoinGecko Builder Kit look.
10. Every data page footer shows "Data by CoinGecko API" linked to CoinGecko, plus an estimates only note.
11. Respect prefers-reduced-motion everywhere with a calm static fallback. Keyboard accessible. Readable at 390 px wide.

## Code
12. Strict TypeScript. Rust is clippy clean with no unwrap outside tests. Tests for new modules.
13. After every sub step: run the relevant tests, update PROGRESS.md honestly, then git add -A, commit with a clear message, and git push origin main. Run gitleaks before each push.
14. Visual check: after a page is built, run the app, take Playwright screenshots at 1440 and 390 px wide into docs/screenshots, look at them, and fix spacing, overflow, contrast and anything that looks like a template before committing.
15. Never invent results in reports. If something failed or was skipped, say so.
