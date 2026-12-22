# Cashout

A payslip for a Solana bag. Paper value minus price impact, pool fees and stuck value equals what you can actually take home.

Built for Long Tail, a CoinGecko API x Superteam hackathon, in the Analytics, Data and Media track. Cashout is an independent entry; CoinGecko and Superteam do not endorse it.

## Live demo

* App: https://cashout-three.vercel.app
* Demo video: https://youtu.be/7m9DKrkH9jQ
* Try a wallet: https://cashout-three.vercel.app/wallet/8CxUEpkDR1orYnk71te4yZDaTXAHi9cxoBC2D8Lwsi8L
* Try a token: https://cashout-three.vercel.app/token/6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump

## Screenshots

Landing page: the paper value melts into take home as you scroll.
![Landing page](docs/screenshots/live-landing-1440.png)

Wallet payslip.
![Wallet payslip](docs/screenshots/live-wallet-1440.png)

Token exit simulator for VINE.
![Token page](docs/screenshots/live-token-vine-1440.png)

Accuracy scoreboard against Jupiter quotes.
![Accuracy page](docs/screenshots/live-accuracy-1440.png)

## The problem

A wallet shows every token at its last trade price. For long tail tokens that number is fiction. Sell a real position and the pool moves against you, every pool takes a fee, and past a point there is no buyer at a fair price at all. People find out after they click sell.

## How it works

1. **Read the bag.** The API reads a wallet's holdings through Helius DAS (or standard Solana RPC) and prices them with CoinGecko.
2. **Read the market.** For each token it pulls every indexed pool from CoinGecko: reserves, 24 hour volume, dex and age.
3. **Simulate the exit.** A Rust engine routes the sale across those pools in 200 slices, splits the result into price impact, pool fees and stuck value, and finds the largest sale that keeps at least 98 percent of spot.
4. **Check it against reality.** A calibration job asks the engine for a prediction and Jupiter for a real quote at the same moment, and publishes the gap.
5. **Put it onchain.** A keeper writes each tracked token's haircuts and max clean exit to a Solana program, so any lender, DAO or vault can read exit depth directly.

Stablecoins and SOL carry no haircut by rule. Unpriced tokens are listed, never guessed.

## Accuracy, real numbers

Every estimate is checked against a real Jupiter quote taken within 15 seconds of the snapshot it used. Calibration runs every 30 minutes at sale sizes from 100 to 100,000 USD. Each sample also stores the constant product model's estimate, so changes are scored on the same quotes.

Numbers from the production API (`/v1/accuracy` and `/v1/accuracy/breakdown`), taken 22 Dec 2026 at 01:44 UTC.

**Live model (v4): median 34 bps, p90 463 bps, on 21,065 samples.** On the same quotes the constant product model (v2) scored 74 and 740 bps.

| Model | What it adds | Samples | Median | p90 |
|---|---|---|---|---|
| v2 | counts only pools that pay out SOL, USDC or USDT | 1,181 | 80 bps | 738 bps |
| v3 | Orca Whirlpool, Raydium CLMM and Meteora DLMM simulated on live ticks and bins | 703 | 55 bps | 532 bps |
| v4, live | PumpSwap simulated on live reserves and its market cap fee tier | 21,065 | 34 bps | 463 bps |
| All models | every accepted sample since 5 Dec 2026 | 23,829 | 36 bps | 539 bps |

Live model by venue of the main pool and by sale size (groups under 20 samples show their count only):

| Venue | Samples | Median | p90 |
|---|---|---|---|
| PumpSwap | 13,352 | 37 bps | 490 bps |
| Meteora DLMM | 773 | 9,585 bps | 10,000 bps |
| Orca | 0 | not enough data | |
| Raydium CLMM | 0 | not enough data | |
| Other (mostly Raydium AMM) | 6,940 | 28 bps | 58 bps |

| Sale size | Samples | Median | p90 |
|---|---|---|---|
| Under $100 | 0 | not enough data | |
| $100 to $1k | 4,433 | 20 bps | 83 bps |
| $1k to $10k | 8,866 | 33 bps | 288 bps |
| Over $10k | 7,766 | 53 bps | 979 bps |

The Meteora DLMM row is a known miss. Those tokens' SOL and dollar DLMM pools hold almost no liquidity, and Jupiter exits through another liquid token (for example a tokenized stock) in two hops, which the model does not follow yet. The live scoreboard is at `/accuracy`.

## What changed in Phase 2

* **Launch curves in listed depth.** CoinGecko lists every pool that holds a token, including launch curves of other tokens quoted in it. For one token, 12 such curves held about 78K of its 115K dollars of listed liquidity. Selling into them buys the other token, not dollars, so only SOL, USDC and USDT pairs now count as exit depth.
* **Onchain pool models.** Orca Whirlpool, Raydium CLMM, Meteora DLMM and PumpSwap pools are read from their live accounts and the sale is simulated across their real ticks, bins or reserves. Each decoder follows the protocol's open source program, SDK or IDL, and reproduces recorded direct Jupiter quotes to 0.00 bps in tests.
* **PumpSwap fee tiers.** PumpSwap charges by market cap tier, not a flat fee. The recorded pool paid 105 bps (20 LP, 5 protocol, 80 creator) against the 30 bps the engine assumed, and the smallest tier pays 125 bps. Its price also uses effective quote reserves, which include a signed virtual reserve.

## How the CoinGecko API is used

Every market number on screen starts with the CoinGecko API. All calls go through our server, so the key never reaches a browser. Each call below is in the code under `crates/coingecko`, `services/api`, and `services/worker`.

* `GET /onchain/networks/solana/tokens/{address}`: spot price, name and symbol. Feeds the paper value on the token page and the live price over the token WebSocket stream.
* `GET /onchain/networks/solana/tokens/multi/{addresses}`: prices for every holding in a wallet, 30 addresses per call. Feeds each position's paper value on the wallet payslip. The worker also uses it for token metadata during pool ingest.
* `GET /onchain/networks/solana/tokens/{address}/pools`: every pool for a token with reserve in USD, 24 hour volume, dex and creation time. This is the depth the engine sells into. It feeds price impact, pool fees, stuck value, the exit curve, the largest clean exit, the pools table, the risk flags, and the values the keeper writes onchain.
* `GET /onchain/networks/solana/tokens/{address}/info`: holder count, holder distribution (top 10, 11 to 20, 21 to 40, rest), mint and freeze authority, and categories. Feeds the holder bar and the holder, authority and tokenized stock flags.
* `GET /onchain/networks/solana/pools/{pool}/trades`: the latest trades in the deepest pool. Feeds the live trades panel, over the WebSocket with a five second polling fallback.
* `GET /coins/megafilter` and `GET /coins/list?include_platform=true`: used only by the calibration job, to pick pump.fun and Solana ecosystem tokens across liquidity buckets and map them to Solana mints.

Caching and rate limits:

* Responses are cached in Redis, with an in memory fallback: token data for 10 minutes, pools for 20 seconds, trades for 10 seconds.
* Identical requests in flight are coalesced into one upstream call.
* A token bucket keeps the API at no more than 400 calls per minute. A 429 or server error is retried twice with a short backoff.
* The worker's pool ingest refreshes a token at most every 15 minutes, caches its responses for 15 minutes, honours Retry-After on 429 (capped at 60 seconds), and stops its run if the limit persists. Each run logs the calls it used.
* Finished wallet payslips are cached for 60 seconds, so a repeat view costs no CoinGecko calls.

Attribution follows the CoinGecko attribution guide: "Powered by CoinGecko API" in the footer, and "Price data provided by" with the CoinGecko logo beside each dataset that uses CoinGecko data. Quotes on the accuracy page come from Jupiter and are labelled as Jupiter quotes; wallet holdings come from Helius.

## How Solana is used

* **Mainnet reads.** Wallet holdings come from Helius DAS (`getAssetsByOwner`), with standard Solana RPC as a fallback and `getBalance` for native SOL. Mint and freeze authorities are read from the mint account on mainnet. Nothing is ever written to mainnet.
* **The depth_registry program on devnet.** Program ID **4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ**, https://solscan.io/account/4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ?cluster=devnet. An Anchor program with one account per token at an address derived from its mint, holding spot price, haircuts for 1K, 5K, 25K and 100K dollar sales, max clean exit, confidence, slot and time. 51 accounts are live. The devnet registry mirrors mainnet tokens with real mainnet depth data. The mint owner check is a build flag: off on devnet, where mainnet mints do not exist, and required for mainnet builds.
* **The keeper.** A Rust worker runs every five minutes. It refreshes pool data, computes depth with the engine, skips tokens that have not moved, packs about eight updates into each transaction under the size and compute limits, sets a priority fee, retries with backoff, and records every attempt. It pauses and reports through `/health` when its balance runs low.
* **The SDK.** `packages/sdk` exposes `readDepth(connection, mint)`, which derives the account address and decodes it from the program IDL, and `isFresh`, which checks the age in slots or seconds. `pnpm sdk:example` reads a live devnet account.
* **guarded_vault.** A second devnet program, `8fsdWKy1xWfNoyhQdTeqevhWPiHM4dHq9BrF1JZXpdo7`, refuses any deposit worth more than the registry's max clean exit for that token.
* **Moving to mainnet soon.** The registry builds for mainnet with the strict mint check already enforced in code.

```ts
import { Connection, PublicKey } from "@solana/web3.js";
import { readDepth, isFresh } from "@cashout/sdk";

const depth = await readDepth(new Connection("https://api.devnet.solana.com"), new PublicKey(mint));
if (depth && isFresh(depth, { maxAgeSeconds: 900 })) console.log(depth.maxCleanExitUsd);
```

## Architecture

```mermaid
flowchart LR
  subgraph Browser
    Web[Next.js app on Vercel]
  end
  subgraph Server
    API[Rust API, Axum, on Railway]
    Worker[Rust worker: ingest and keeper, on Railway]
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

## Setup

Requirements: Node 22 or later with pnpm 11.5.2 (`corepack enable`), Rust 1.89 or later, Docker.

With Docker:

```sh
git clone https://github.com/jamesonchain/Cashout.git
cd Cashout
cp .env.example .env        # fill in your own keys; never commit .env
docker compose up --build   # postgres, redis, api on 8080, worker, web on 3000
```

Without Docker (needs your own Postgres and Redis in `.env`):

```sh
pnpm install
cargo run --release -p cashout-api                                # runs database migrations on start
NEXT_PUBLIC_API_URL=http://localhost:8080 pnpm --filter @cashout/web dev
KEEPER_ENABLED=true cargo run --release -p cashout-worker         # optional: ingest and devnet keeper
```

Checks: `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm --filter @cashout/web e2e`, `cargo test --workspace`, `pnpm anchor:test` (Anchor CLI 1.2.2, platform tools v1.57).

Deploy: API and worker on Railway with `services/api/railway.toml` and `services/worker/railway.toml`, web on Vercel with root directory `apps/web`. Variable names are listed in `.env.example`; values never go in the repository.

## Built during the hackathon

The first commit in this repository is dated 4 Dec 2026, and every commit is from 4 Dec to 15 Dec 2026. No work predates 1 Dec 2026. Grouped by area:

* **Data layer:** typed CoinGecko client with Redis caching, request coalescing, retries and a rate limiter; Postgres schema and migrations; pool snapshot ingest.
* **Exit engine:** constant product depth model with 200 slice routing, the three deductions, stuck value and clean exit limits, a 64 point exit curve, slow exit estimate, confidence and risk flags, with property tests.
* **Calibration:** Jupiter quote client, live calibration runs against Jupiter, accuracy metrics by size and dex.
* **API:** Axum service with wallet payslip, token exit and curve, token stream with live trades, accuracy, discovery, registry, address resolve and health endpoints; parallel wallet valuation with timeouts and a 60 second Redis cache.
* **Web:** design system; app shell with command palette; wallet payslip, token exit simulator, accuracy scoreboard, registry, developers and about pages; share images; the scroll driven landing page with the depth ribbon; accessibility and performance passes.
* **Solana programs:** depth_registry with the strict mint feature flag and tests, deployed to devnet; guarded_vault with tests and a devnet demo.
* **Keeper and SDK:** batched, idempotent devnet keeper with balance checks; TypeScript SDK with readDepth and isFresh.
* **Operations:** Docker, Railway and Vercel configuration, secret scanning, dependency security upgrades.

## Limits

* Estimates, not quotes. The engine sees only pools CoinGecko indexes, treats every pool as a 30 bps constant product pool, and does not model concentrated liquidity ranges.
* Accuracy rests on 257 samples from one day. There is no scheduled daily calibration yet.
* LP removal is unknown: CoinGecko does not track liquidity events for these pools, so the flag says so instead of showing zero.
* Large wallets are valued for their top 50 positions by value; the rest are listed and kept out of the totals.
* The registry and vault run on devnet. The vault records positions without moving tokens, and checks each deposit, not the position total.

## Roadmap to mainnet

1. Run calibration daily and publish the error trend, then feed the guarded depth multiplier back into the engine.
2. Model concentrated liquidity pools from their tick ranges instead of a single reserve.
3. Deploy depth_registry to mainnet with the strict mint check, behind a multisig upgrade authority.
4. Move the keeper authority to a hardware backed signer and add a second independent keeper.
5. Give guarded_vault real token custody and a cap on the position total, then audit both programs.

## License

MIT. Powered by CoinGecko API. Estimates only, not financial advice.
