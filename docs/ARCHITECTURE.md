# Architecture

## Runtime flow

The browser talks only to the Axum API. The API validates every mint, wallet address, and requested size before it calls an upstream service. CoinGecko market data is cached in Redis with an in memory fallback and identical requests are coalesced. Computed exit responses are intentionally short lived because pool depth changes.

The wallet path reads fungible assets through Helius DAS when configured. It falls back to standard Solana RPC for SPL Token accounts and always reads native SOL from `getBalance`. CoinGecko prices are requested in batches of 30. The API skips dust below one dollar, returns unpriced assets explicitly, and runs priced positions through the same engine used by token pages.

The worker has two independent responsibilities. The calibration job compares engine estimates to Jupiter quotes and stores accepted and rejected samples. The keeper reads current stored pool snapshots, calculates the four registry haircuts, and signs `upsert_depth` instructions only when `KEEPER_ENABLED=true`.

## Trust boundaries

- `COINGECKO_API_KEY`, `HELIUS_API_KEY`, database credentials, Redis credentials, and keeper keypairs remain server side.
- Solana account data and token metadata are untrusted input and are validated before use.
- The registry keeper is disabled by default and never creates or loads a keypair automatically.
- No user transaction is signed by the web app.

## Storage

Postgres stores token metadata, pool snapshots, liquidity events, calibration samples, and registry update records. Redis stores short lived market responses. The depth registry stores the compact latest depth state for each tracked mint on Solana.

## Production shape

Run the web app as a stateless Next.js service, the API as a stateless Axum service, and the worker as a single scheduled process. Postgres and Redis should be managed services in production. Add a second worker only with an explicit leader or job lock so calibration and keeper work are not duplicated.
