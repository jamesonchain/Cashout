# Cashout

Your bag's payslip. What it says it is worth, minus what the market will actually pay.

Cashout is an analytics product for long tail Solana liquidity. It turns paper value into an estimate of take home value using indexed pool depth, pool fees, price impact, and stuck value. Risk flags sit beside the number and are never deducted.

Estimates only. Not financial advice.

Data by [CoinGecko API](https://www.coingecko.com/en/api). Solana supplies wallet balances and the on chain depth registry. Jupiter supplies the live quotes used by the accuracy job.

## One minute tour

- Paste a Solana wallet on the landing page to see a paper payslip.
- Open a token page and move the exit size slider.
- Open the accuracy page to see median and P90 error from real Jupiter comparisons.
- Read the public API at `/docs`.
- Read registry accounts at `/registry`.

The API never invents a balance or price. Dust below one dollar is counted and omitted. Unpriced tokens are returned explicitly with zero paper value. SOL, USDC, and USDT use the product's zero haircut display rule.

## Run locally

```bash
cp .env.example .env
pnpm install
docker compose up --build
```

The stack exposes the web app at `http://localhost:3000`, the API at `http://localhost:8080`, Postgres at `localhost:5432`, and Redis at `localhost:6379`. The API runs embedded migrations on startup. Add `COINGECKO_API_KEY` for market data and `HELIUS_API_KEY` for DAS wallet coverage. The standard Solana RPC fallback works without Helius.

For development without containers:

```bash
pnpm dev
cargo run --bin cashout-api
cargo run --bin cashout-worker
```

Never commit `.env`, keypairs, or private keys. The browser receives only `NEXT_PUBLIC_API_URL`. Keep CoinGecko and Helius credentials server side.

## Verification

```bash
pnpm lint
pnpm typecheck
pnpm test
pnpm --filter @cashout/web build
pnpm --filter @cashout/web e2e
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

The Playwright smoke suite starts a local web server and checks the landing, accuracy, and developer flows. The Anchor build and test commands are documented in `Anchor.toml`; deployment is intentionally manual.

## Architecture

```mermaid
flowchart LR
  Browser[Next.js web] --> API[Axum API]
  API --> Engine[Pure Rust exit engine]
  API --> CG[CoinGecko Onchain API]
  API --> DAS[Helius DAS or Solana RPC]
  API --> DB[(Postgres)]
  API --> Cache[(Redis)]
  Worker[Calibration and keeper worker] --> CG
  Worker --> Jupiter[Jupiter quotes]
  Worker --> DB
  Worker --> Registry[depth_registry on Solana]
  SDK[TypeScript SDK] --> Registry
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/METHODOLOGY.md](docs/METHODOLOGY.md) for the data flow, formulas, and known limits.

## API surface

| Route | Purpose |
| --- | --- |
| `GET /v1/token/{mint}/exit?size_usd=1000` | Exit estimate and deductions |
| `GET /v1/token/{mint}/curve?size_usd=1000` | Exit curve points |
| `GET /v1/token/{mint}/stream` | CoinGecko token updates over WebSocket |
| `GET /v1/wallet/{address}` | Wallet payslip |
| `GET /v1/accuracy` | Median and P90 error by bucket and DEX |
| `GET /v1/discovery` | Recently indexed tokens |
| `GET /v1/registry` | Depth registry update records |
| `GET /healthz` | Service health |
| `GET /docs` | OpenAPI route index |

## Deployment checklist

1. Create Postgres and Redis resources and set `DATABASE_URL` and `REDIS_URL`.
2. Set `COINGECKO_API_KEY`, `SOLANA_RPC_URL` (mainnet, reads), `REGISTRY_RPC_URL` (devnet, registry writes), and `HELIUS_API_KEY` as server secrets.
3. Build the API with `deploy/Dockerfile.api` and the worker with `deploy/Dockerfile.worker`.
4. Deploy the web app from `apps/web` with `NEXT_PUBLIC_API_URL` and `NEXT_PUBLIC_SITE_URL`.
5. Run migrations through the API startup and verify `/healthz`.
6. Keep `KEEPER_ENABLED=false` until the registry program is deployed and the keeper keypair is mounted securely.
7. Deploy `depth_registry` to devnet, initialize config, verify unauthorized update rejection, and only then consider mainnet after explicit approval.
8. Run the secret scan and confirm the built web bundle contains no server credentials.

## License

MIT.
