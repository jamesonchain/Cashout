# Deploying Cashout

Three pieces: the API and the worker on Fly.io, the web app on Vercel. Postgres (Neon) and Redis are managed services you already have. The registry program lives on Solana devnet; nothing here touches mainnet programs.

Never paste secret values into files, issues, logs or chat. Every command below uses placeholders; replace `<value>` in your own terminal only.

## 0. Check locally with Docker

```sh
docker compose up --build
```

This starts Postgres, Redis, the API on port 8080, the worker and the web app on port 3000. Compose reads secret values from your local `.env`. The web server talks to the API at `http://api:8080` through `API_INTERNAL_URL`; the browser uses `NEXT_PUBLIC_API_URL` (`http://localhost:8080` by default). The keeper stays off unless `KEEPER_ENABLED=true` and a keypair are provided.

Check: `curl localhost:8080/healthz` returns `{"status":"ok",...}` and `http://localhost:3000` loads.

## 1. API on Fly.io

From the repository root:

```sh
fly apps create cashout-api
fly secrets set -a cashout-api \
  COINGECKO_API_KEY=<value> \
  HELIUS_API_KEY=<value> \
  SOLANA_RPC_URL=<value> \
  REGISTRY_RPC_URL=<value> \
  DATABASE_URL=<value> \
  REDIS_URL=<value>
fly deploy --config fly.api.toml
```

- `SOLANA_RPC_URL` is a mainnet RPC, used for reads only.
- `REGISTRY_RPC_URL` is a devnet RPC, used to read the depth registry.
- `REDIS_URL` must be the bare URL, starting with `redis://` or `rediss://`.

The API runs migrations on start. The Fly health check calls `GET /healthz` every 15 seconds; the response also reports the keeper's balance and last cycle. One machine always stays up because the token stream is a WebSocket.

Check: `curl https://cashout-api.fly.dev/healthz`.

## 2. Worker on Fly.io

The worker refreshes pool snapshots from CoinGecko and writes the devnet registry.

```sh
fly apps create cashout-worker
fly secrets set -a cashout-worker \
  COINGECKO_API_KEY=<value> \
  REGISTRY_RPC_URL=<value> \
  DATABASE_URL=<value> \
  REDIS_URL=<value>
fly secrets set -a cashout-worker KEEPER_KEYPAIR_JSON="$(<path/to/keeper-keypair.json)"
fly deploy --config fly.worker.toml
```

`KEEPER_KEYPAIR_JSON` holds the keypair's JSON byte array, so no key file is baked into the image. The `$(<path/to/keeper-keypair.json)` form reads it from your disk without echoing it. Use the devnet keeper wallet only, never a wallet that holds mainnet funds. If the secret is absent or empty, the worker falls back to `KEEPER_KEYPAIR_PATH`.

Non secret settings live in `fly.worker.toml`: a five minute interval, a 0.05 SOL balance floor and the top 100 tokens. The worker serves `GET /healthz` on port 8081 for Fly's check. It returns 503 when three keeper cycles in a row have not finished, and Fly then restarts the machine. When the keeper balance falls below the floor, the worker stops sending and the API `/healthz` reports `low_balance`.

Check: `fly logs -a cashout-worker` shows `keeper: cycle=...` lines, and the API `/healthz` shows a recent `last_cycle_at`.

## 3. Web on Vercel

1. Import the GitHub repository in Vercel.
2. Set **Root Directory** to `apps/web`. Keep "Include files outside the root directory" on, because the app uses the pnpm workspace lockfile at the repository root. `apps/web/vercel.json` sets the framework, the frozen lockfile install and the build command.
3. Add these environment variables in the Vercel dashboard (Production and Preview):

| Name | Value | Exposed to the browser |
|---|---|---|
| `NEXT_PUBLIC_API_URL` | `https://cashout-api.fly.dev` | yes, it is a public address |
| `NEXT_PUBLIC_SITE_URL` | the Vercel or custom domain, for share links and metadata | yes |
| `DEMO_WALLET` | optional public wallet address shown on the landing page | no, read on the server |
| `API_INTERNAL_URL` | optional; leave unset on Vercel, where the public API URL is used | no |

The web app needs no API key. CoinGecko, Helius, database and Redis credentials stay on Fly. Only two variables carry the `NEXT_PUBLIC` prefix, and both are public URLs.

4. Deploy, then add the Vercel domain to `NEXT_PUBLIC_SITE_URL` and redeploy so share images use it.

## 4. Verify before announcing

- API: `/healthz` is 200 and `/v1/registry` lists accounts.
- Worker: a keeper cycle appears in `fly logs` within ten minutes.
- Web: the landing page, `/accuracy`, `/registry` and a `/token/<mint>` page load, and the footer status line says the API is online.
- Secrets: build the web app with the production `NEXT_PUBLIC_*` values and search `apps/web/.next/static` for every server only variable name and key header; run `gitleaks` on the repository before each push.

## Rollback

`fly releases -a <app>` then `fly deploy --image <previous image> -a <app>`. On Vercel, promote the previous deployment.
