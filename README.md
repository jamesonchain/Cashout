# Cashout

A payslip for a Solana bag. Paper value minus price impact, pool fees and stuck value equals what you can actually take home.

Live app: **LIVE_LINK_HERE**
Demo video: **VIDEO_LINK_HERE**

Built for the Long Tail Solana hackathon (CoinGecko API x Superteam), Analytics, Data and Media track.

## The problem

A wallet shows every token at its last trade price. For long tail tokens that number is fiction. Sell a real position and the pool moves against you, every pool takes a fee, and past a point there is no buyer at a fair price at all. People find out after they click sell.

## How it works

1. **Read the bag.** The API reads a wallet's holdings through Helius DAS (or standard Solana RPC) and prices them with CoinGecko.
2. **Read the market.** For each token it pulls every indexed pool from CoinGecko: reserves, 24 hour volume, dex and age.
3. **Simulate the exit.** A Rust engine routes the sale across those pools in 200 slices, splits the result into price impact, pool fees and stuck value, and finds the largest sale that keeps at least 98 percent of spot.
4. **Check it against reality.** A calibration job asks the engine for a prediction and Jupiter for a real quote at the same moment, and publishes the gap.
5. **Put it onchain.** A keeper writes each tracked token's haircuts and max clean exit to a Solana program, so any lender, DAO or vault can read exit depth directly.

Stablecoins and SOL carry no haircut by rule. Unpriced tokens are listed, never guessed. Every number on screen comes from the API.

## Accuracy, real numbers

257 accepted samples across 51 tokens, taken on 5 Dec 2026 between 14:12 and 14:29 UTC, each a prediction and a Jupiter quote no more than 15 seconds apart. 51 more samples were rejected and are counted, not hidden.

* Median absolute error: **63 bps** (half of estimates within 0.63 percent of the real quote)
* P90 absolute error: **785 bps**
* By sale size: 100 USD median 43, p90 151 bps; 1,000 USD median 67, p90 402 bps; 10,000 USD median 150, p90 2,003 bps
* By dex: Raydium median 37 bps (85 samples); Pump.fun AMM median 128 bps (144 samples); Meteora DLMM median 101 bps (19 samples)

This is thin data: two runs on one day. Large sales of thin pump.fun tokens miss most. The full scoreboard, with the ten worst samples, is at `/accuracy`.

## Onchain registry

Program `depth_registry`, Solana devnet: **4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ**
https://solscan.io/account/4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ?cluster=devnet

Each token has one account at a fixed address derived from its mint, holding spot price, haircuts for 1K, 5K, 25K and 100K dollar sales, max clean exit, confidence, slot and time. 51 accounts are live. The devnet registry mirrors mainnet tokens with real mainnet depth data; the mint owner check is a build flag that is on for mainnet builds and off on devnet, where mainnet mints do not exist.

A second program, `guarded_vault` (devnet `8fsdWKy1xWfNoyhQdTeqevhWPiHM4dHq9BrF1JZXpdo7`), refuses any deposit worth more than the registry's max clean exit for that token.

Read it from TypeScript with the SDK in `packages/sdk`:

```ts
import { Connection, PublicKey } from "@solana/web3.js";
import { readDepth, isFresh } from "@cashout/sdk";

const depth = await readDepth(new Connection("https://api.devnet.solana.com"), new PublicKey(mint));
if (depth && isFresh(depth, { maxAgeSeconds: 900 })) console.log(depth.maxCleanExitUsd);
```

## CoinGecko API usage

Every market number starts here. All calls go through the server; the key never reaches a browser.

* `GET /onchain/networks/solana/tokens/{address}`: spot price, name and symbol for the token exit page and the live price stream.
* `GET /onchain/networks/solana/tokens/multi/{addresses}`: prices for every holding in a wallet, 30 at a time, and token metadata for the ingest job.
* `GET /onchain/networks/solana/tokens/{address}/pools`: every pool for a token with reserve, 24 hour volume, dex and creation time. This is the depth the engine sells into, and it drives the risk flags and the registry.
* `GET /onchain/networks/solana/tokens/{address}/info`: holder count and distribution (top 10, 11 to 20, 21 to 40, rest), mint and freeze authority, and categories.
* `GET /onchain/networks/solana/pools/{pool}/trades`: the latest trades in the deepest pool for the live trades panel, over a WebSocket with a five second polling fallback.
* `GET /coins/megafilter` and `GET /coins/list?include_platform=true`: pick pump.fun and Solana ecosystem tokens across liquidity buckets for the accuracy calibration.

Responses are cached in Redis with per endpoint lifetimes, identical requests are coalesced, and a token bucket keeps usage under the plan's rate limit.

## Architecture

```mermaid
flowchart LR
  subgraph Browser
    Web[Next.js app on Vercel]
  end
  subgraph Server
    API[Rust API, Axum]
    Worker[Rust worker: ingest and keeper]
    Engine[Exit engine crate]
    PG[(Postgres)]
    Redis[(Redis cache)]
  end
  CG[CoinGecko API]
  Helius[Helius DAS and Solana mainnet RPC]
  Jup[Jupiter quotes]
  Devnet[Solana devnet: depth_registry]

  Web -->|NEXT_PUBLIC_API_URL| API
  API --> Engine
  Worker --> Engine
  API --> CG
  API --> Helius
  API --> PG
  API --> Redis
  API -->|read accounts| Devnet
  Worker --> CG
  Worker --> PG
  Worker --> Redis
  Worker -->|signed updates| Devnet
  Worker -.->|calibration| Jup
```

## Run it locally

Requirements: Node 22 or later with pnpm 11.5.2 (`corepack enable`), Rust 1.89 or later, Docker.

```sh
cp .env.example .env        # fill in your own keys; never commit .env
docker compose up --build   # postgres, redis, api :8080, worker, web :3000
```

Or run the pieces yourself:

```sh
pnpm install
cargo run --release -p cashout-api                                # runs migrations on start
NEXT_PUBLIC_API_URL=http://localhost:8080 pnpm --filter @cashout/web dev
```

Checks: `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm --filter @cashout/web e2e`, `cargo test --workspace`, `pnpm anchor:test` (Anchor CLI 1.2.2, platform tools v1.57).

## Deploy

* API and worker on Railway, from the repository root, with config files `services/api/railway.toml` and `services/worker/railway.toml`. The API listens on `PORT`, serves `/health`, and runs database migrations on start.
* Web on Vercel with root directory `apps/web` (`apps/web/vercel.json` pins pnpm 11.5.2). The only API setting the browser needs is `NEXT_PUBLIC_API_URL`.

Environment variable names (values never go in the repository):

* API: `COINGECKO_API_KEY`, `HELIUS_API_KEY`, `SOLANA_RPC_URL`, `REGISTRY_RPC_URL`, `DATABASE_URL`, `REDIS_URL`, `WEB_ORIGIN`, `PORT` (set by Railway)
* Worker: `COINGECKO_API_KEY`, `REGISTRY_RPC_URL`, `DATABASE_URL`, `REDIS_URL`, `KEEPER_ENABLED`, `KEEPER_KEYPAIR_JSON`, `KEEPER_INTERVAL_SECONDS`, `KEEPER_MIN_BALANCE_LAMPORTS`, `INGEST_MAX_TOKENS`
* Web: `NEXT_PUBLIC_API_URL`, `NEXT_PUBLIC_SITE_URL`, `DEMO_WALLET` (server only, optional)

## Limits

* Estimates, not quotes. The engine sees only pools CoinGecko indexes, treats every pool as a 30 bps constant product pool, and does not model concentrated liquidity ranges.
* Accuracy rests on 257 samples from one day. There is no scheduled daily calibration yet.
* LP removal is unknown: CoinGecko does not track liquidity events for these pools, so the flag says so instead of showing zero.
* Large wallets are valued for their top 50 positions by value; the rest are listed and kept out of the totals.
* The registry and vault run on devnet. The vault records positions without moving tokens, because the mirrored mainnet mints do not exist on devnet, and it checks each deposit, not the position total.

## Roadmap to mainnet

1. Run calibration daily and publish the error trend, then feed the guarded depth multiplier back into the engine.
2. Model concentrated liquidity pools from their tick ranges instead of a single reserve.
3. Deploy `depth_registry` to mainnet with the strict mint check (the build refuses to compile a mainnet program without it), behind a multisig upgrade authority.
4. Move the keeper authority to a hardware backed signer and add a second independent keeper.
5. Give `guarded_vault` real token custody and a cap on the position total, then audit both programs.

## License

MIT. Data by CoinGecko API. Estimates only, not financial advice.
