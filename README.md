# Cashout

Your bag's payslip. What it says it is worth, minus what the market will actually pay.

Cashout is an analytics product for long tail Solana liquidity. It estimates the difference between paper value and take home value using CoinGecko market data, Solana account data, and Jupiter quotes.

Data by [CoinGecko API](https://www.coingecko.com/en/api). Cashout uses Solana for wallet data and the depth registry planned for later stages.

## Local setup
Copy `.env.example` to `.env`, add server credentials, then run `pnpm install` and `pnpm dev`. `docker compose up` starts local Postgres and Redis services.

Estimates only. Not financial advice.
