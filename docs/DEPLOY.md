# Deploying Cashout

Three services: the API and the worker on Railway, the web app on Vercel. Postgres is Neon and Redis is Upstash. The registry program lives on Solana devnet; nothing here touches mainnet programs.

This page lists variable names only. Set values in each dashboard. Never paste them into files, issues, logs or chat.

## 0. Check locally with Docker

```sh
docker compose up --build
```

This starts Postgres, Redis, the API on port 8080, the worker and the web app on port 3000. Compose reads values from your local `.env` (copy `.env.example` for the names). The web server reaches the API at `http://api:8080` through `API_INTERNAL_URL`; the browser uses `NEXT_PUBLIC_API_URL`. The keeper stays off unless `KEEPER_ENABLED=true` and a keypair is provided.

Check: `curl localhost:8080/health` returns `{"status":"ok",...}` and `http://localhost:3000` loads.

## 1. Data stores

**Neon (Postgres).** Create a project and copy its pooled connection string into `DATABASE_URL` on both Railway services. The API runs the migrations in `migrations/` on start, so a fresh database needs nothing else.

**Upstash (Redis).** Create a database and copy its TLS URL into `REDIS_URL` on both Railway services. Use the bare URL, starting with `rediss://`. Do not paste the `redis-cli` command Upstash shows next to it.

## 2. API on Railway

Create a service from the GitHub repository, then in its settings:

| Setting | Value |
|---|---|
| Root Directory | empty (the repository root; the Dockerfile copies the whole workspace) |
| Config File Path | `/services/api/railway.toml` |
| Builder | Dockerfile, set by the config file (`deploy/Dockerfile.api`) |
| Build Command | empty |
| Start Command | empty; the config file and Dockerfile set it |
| Networking | generate a public domain |

`services/api/railway.toml` sets the health check to `GET /health` and restarts on failure. Railway sets `PORT`; the API listens on it, and on 8080 when it is unset.

Variables:

| Name | Notes |
|---|---|
| `COINGECKO_API_KEY` | secret |
| `HELIUS_API_KEY` | secret; optional, enables DAS wallet reads |
| `SOLANA_RPC_URL` | mainnet RPC, reads only; secret if the URL holds a key |
| `REGISTRY_RPC_URL` | devnet RPC for reading the depth registry |
| `DATABASE_URL` | Neon, secret |
| `REDIS_URL` | Upstash, secret |
| `WEB_ORIGIN` | browser origins allowed by CORS, comma separated, no trailing slash |

`WEB_ORIGIN` must hold the Vercel production domain and any custom domain. Localhost is always allowed. Without it the browser cannot call the API, while server rendered pages still work.

Check: `curl https://<api domain>/health` is 200 and `/v1/registry` lists accounts.

## 3. Worker on Railway

The worker ingests pool snapshots from CoinGecko and, when enabled, signs devnet registry updates. Create a second service from the same repository:

| Setting | Value |
|---|---|
| Root Directory | empty |
| Config File Path | `/services/worker/railway.toml` |
| Builder | Dockerfile, set by the config file (`deploy/Dockerfile.worker`). If Railway still picks Railpack, add the variable `RAILWAY_DOCKERFILE_PATH=deploy/Dockerfile.worker` |
| Build Command | empty |
| Start Command | empty |
| Networking | no public domain; the worker serves no public traffic |

The config restarts the worker whenever it exits.

Variables:

| Name | Notes |
|---|---|
| `REGISTRY_RPC_URL` | devnet RPC; required |
| `DATABASE_URL` | Neon; required, secret |
| `REDIS_URL` | Upstash; required, secret |
| `COINGECKO_API_KEY` | secret; without it pool ingest is skipped |
| `KEEPER_ENABLED` | `true` to sign registry updates |
| `KEEPER_KEYPAIR_JSON` | secret; the devnet keeper keypair as its JSON byte array |
| `KEEPER_INTERVAL_SECONDS` | optional, default 300 |
| `KEEPER_MIN_BALANCE_LAMPORTS` | optional; below this balance the keeper stops sending |
| `INGEST_MAX_TOKENS` | optional, default 100 |
| `WORKER_HEALTH_PORT` | optional; serves a private `/healthz` for the worker |
| `CALIBRATION_ENABLED` | `true` to compare engine estimates with Jupiter quotes on a schedule |
| `JUPITER_API_KEY` | secret; needed when calibration is enabled |
| `CALIBRATION_INTERVAL_SECONDS` | optional, default 1800, minimum 300 |
| `SOLANA_RPC_URL` | mainnet RPC, reads only; secret if the URL holds a key. Lets calibration read Orca, Raydium CLMM and Meteora DLMM pools from their accounts; without it those pools use the constant product curve |
| `CALIBRATION_MAX_TOKENS` | optional, default 40; each token costs 2 CoinGecko calls and up to 5 Jupiter quotes |

The worker refuses to start without the three required variables and names the missing ones in its log, never their values. Use the devnet keeper wallet only, never a wallet that holds mainnet funds. If `KEEPER_KEYPAIR_JSON` is empty, the worker falls back to `KEEPER_KEYPAIR_PATH`.

Each calibration run logs one `calibration: ...` line with the tokens sampled and the CoinGecko and Jupiter calls it used, so the budget can be watched in the Railway logs.

Check: the deploy logs show `keeper: cycle=...` lines, and the API `/health` reports a recent `keeper.last_cycle_at`.

## 4. Web on Vercel

1. Import the GitHub repository.
2. Set Root Directory to `apps/web` and keep "Include files outside the root directory" on, because the app uses the workspace lockfile at the repository root. `apps/web/vercel.json` sets the framework, the frozen lockfile install and the build command.
3. Add the variables below for Production and Preview.

| Name | Type | Notes |
|---|---|---|
| `NEXT_PUBLIC_API_URL` | Config | the API's public Railway URL |
| `NEXT_PUBLIC_SITE_URL` | Config | the Vercel or custom domain, for share links and metadata |
| `DEMO_WALLET` | Config, optional | a public wallet shown on the landing page; read on the server |
| `API_INTERNAL_URL` | leave unset | Docker only |

`NEXT_PUBLIC` variables are built into the browser bundle, so they must be the Config type and hold public addresses only. The web app needs no API key. CoinGecko, Helius, database and Redis credentials stay on Railway.

4. Deploy. Then put the Vercel domain in `NEXT_PUBLIC_SITE_URL` on Vercel and in `WEB_ORIGIN` on the API, and redeploy both.

## 5. Verify

- API: `/health` is 200, `/v1/registry` lists accounts, and `keeper.stale` is false once the worker has run. `/health` stays 200 when the keeper is stale, so a stopped worker never restarts the API; read `keeper.state` (`ok`, `degraded`, `low_balance`, `stale` or `never_ran`) and `warnings`.
- Worker: a keeper cycle appears in the Railway logs within ten minutes.
- Web: the landing page, `/accuracy`, `/registry` and a `/token/<mint>` page load, and the footer status line says the API is online.
- Secrets: run gitleaks before each push. Before a release, build the web app with the production `NEXT_PUBLIC` values and search `apps/web/.next/static` for every server only variable name.

## Rollback

Railway: open the service's Deployments tab and redeploy the previous deployment. Vercel: promote the previous deployment.
