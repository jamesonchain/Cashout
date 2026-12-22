# Progress

## Honest audit, 2026-12-08

Plan stages are mapped to the sections below: plan Stage 1 engine core is the data layer in section Stage 1, plan Stage 2 engine is section Stage 2, and so on. Commands were run on main at 09ff98d with the API and web app running locally against the Neon database.

| Plan stage | Status | Evidence | Missing |
|---|---|---|---|
| 1 Engine core (data layer) | done | `crates/coingecko/src/lib.rs` (typed models, token bucket, Redis cache, coalescing, retries), test `fixture_decodes`, `migrations/0001_initial.sql` to `0003_registry_attempts.sql` applied on Neon | Only one fixture test; the client's 429 retry is 3 attempts of 200 to 600 ms with no Retry-After |
| 2 Engine | done | `crates/engine/src/lib.rs`, tests `invariants_hold` (property test), `curve_has_forty_points_and_is_non_increasing_in_rate`, `empty_pools_produce_all_stuck_value`, `docs/METHODOLOGY.md` | Fee is fixed at 30 bps and effective depth factor at 1.0 for every pool |
| 3 Calibration | partial | `services/worker/src/bin/calibrate.rs`, tests `computes_error_in_basis_points`, `summarizes_median_and_p90`, `multiplier_is_guarded`; 308 samples in Neon, one day only (2026-12-05) | No scheduled daily run; `/v1/accuracy` mixes two passes (see Stage 3 correction); depth multiplier smoothing is tested but not fed back into the engine |
| 4 API | done | `services/api/src/main.rs`, tests `metric_calculates_percentiles`, `rejects_non_solana_mints`; all `/v1` routes answer locally (route list below) | CORS was missing until 09ff98d, so browser reads failed before that; no HTTP level tests |
| 5 Wallet payslip endpoint | done | `/v1/wallet/{address}` 200 in 2.6 s locally; tests `validates_wallet_public_keys`, `parses_fungible_das_assets_and_ignores_nfts` | Not checked against a wallet with many priced positions in this audit |
| 6 Design system and landing page | partial | `apps/web/src/app/page.tsx`, `home-client.tsx`, `globals.css`; graphite and paper palette, `#4FC3A1` green, reduced motion rules | CLAUDE.md rule 9: no Geist or Geist Mono font (Arial and system monospace), `tabular-nums` appears in only 2 places |
| 7A Shell | done | `components/`, `shell.css`, `docs/screenshots/substep-a-home-*.png`, Playwright `smoke.spec.ts` 2 passing | Fonts as above |
| 7B Wallet | done | `wallet/[address]/page.tsx` server fetch, 200 locally | Screenshots were taken while the API was unavailable, so the populated state has no visual check |
| 7C Token | done | `token/[mint]/page.tsx`, 200 locally with live data, client polling fallback loads without console errors | Populated screenshots missing for the same reason; the stream is a WebSocket and was not exercised in a browser here |
| 7D Accuracy | done | `accuracy/page.tsx`, browser load with 0 console errors | Shows the mixed 257 sample data (Stage 3) |
| 7E Developers and about | done | `developers/page.tsx` renders a live `/v1/accuracy` example, `about/page.tsx` 200 | None found |
| 7F Share images | done | `wallet/[address]/opengraph-image.tsx` and `token/[mint]/opengraph-image.tsx` return 200 PNGs locally | None found |
| 8A Program | done | `programs/depth_registry/src/lib.rs`, `strict-mint` feature, Anchor suite 6 passing in strict and devnet builds, Rust tests in both feature sets | anchor-lang 0.32.1 against CLI 1.2.2 version warning |
| 8B Devnet deploy | done | Program `4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ` on devnet, config `2sggZaYiehHnCE4tmvQiF258ULWaV4tiVTqq1JEEz7xg`, upgrade signature in Step A | Not verified build; mainnet intentionally not deployed |
| 8C Keeper | partial | `services/worker/src/keeper.rs`, `ingest.rs`, 4 keeper and 6 ingest tests, 51 `TokenDepth` accounts, 254 confirmed updates | Runs only when started by hand; Compose does not mount the keypair; no retry for transient RPC errors such as `Blockhash not found`; hosted Redis URL in `.env` is malformed |
| 8D SDK and registry page | done | `packages/sdk/src/index.ts` decoded a live devnet account (version 5); `/registry` lists 51 mints with devnet Solscan links, screenshots `registry-devnet-*.png` | SDK has no unit test and is not covered by `pnpm typecheck` |

Command results:

| Command | Result |
|---|---|
| `pnpm install --frozen-lockfile` | pass, lockfile up to date, pnpm 11.5.2 |
| `pnpm typecheck` | pass (web app only) |
| `pnpm lint` | pass |
| `pnpm test` | pass, 1 test in `apps/web/src/brand.test.ts` |
| `cargo test --workspace` | pass, 25 tests |
| `anchor test` | pass, 6 tests on the strict build |
| `pnpm anchor:test` | pass, 6 tests on the strict build and 6 on the devnet build |
| `pnpm --filter @cashout/web build` and `e2e` | pass, 2 Playwright tests |

Routes, local API on 8080 and web on 3000:

| Route | Result |
|---|---|
| `/healthz`, `/docs`, `/v1/wallet/{address}`, `/v1/accuracy`, `/v1/discovery`, `/v1/registry` | 200 |
| `/v1/token/{mint}/exit` and `/curve` | 200 with `size_usd`, 400 `missing_size` without it, 400 for an invalid mint |
| `/v1/token/{mint}/stream` | WebSocket; plain HTTP gets 400 as expected |
| Web `/`, `/accuracy`, `/developers`, `/about`, `/registry`, `/wallet/{address}`, `/token/{mint}`, `/sitemap.xml`, `/robots.txt`, `/icon`, both share images | 200; browser loads of the seven pages show no console errors |
| Web `/wallet/bad` | 200 with the invalid address message |
| Web unknown path | 404 page |

## Stage 0
Done: monorepo scaffold, Next.js app shell, Rust workspace, environment template, Docker Compose, CI, MIT license, and initial product identity.

## Stage 1

Done: official CoinGecko endpoint contracts verified, one real Solana token info fixture captured, typed Rust token, token info, pool, and liquidity event models, a 400 calls per minute token bucket, Redis caching with in-memory fallback, endpoint TTLs, retry handling, request coalescing, and the first Postgres migration for tokens, pool snapshots, liquidity events, accuracy samples, and registry updates.

Next: build the exit engine from these typed snapshots and document the estimate formulas.

## Stage 2

Done: constant product and effective depth models, 200 slice routing, stuck value limit, clean exit limit, reconciled three line deductions, 40 point exit curve, slow exit estimate, confidence score, risk flags, property tests, and methodology with known limits.

Next: add the daily Jupiter calibration job and accuracy metrics.

## Stage 3

Done: official Jupiter quote contract verified, typed quote client at the current V1 endpoint, raw amount and API key handling, basis point error calculation, median and p90 summaries, guarded depth multiplier smoothing, live megafilter sampling across pump-fun and Solana ecosystem liquidity buckets, Postgres persistence for accepted and rejected samples, rejection when snapshot to quote age exceeds 15 seconds, and `/v1/accuracy` grouped by size bucket and DEX.

Live pass on 2026-12-05: 50 tokens, 149 accepted size samples. Median absolute error 73.8 bps. P90 absolute error 797.7 bps. The live Jupiter USDC mint returned TOKEN_NOT_TRADABLE, so the pass used Jupiter's live USDT route and records that limitation in the worker source. No numbers were tuned.

Audit correction (2026-12-08): the database holds 257 accepted samples, not 149. An earlier pass at 14:10 UTC left 108 accepted samples that were never marked rejected, and `/v1/accuracy` reads every accepted row, so the live scoreboard mixes both passes (median 63.0 bps, p90 778.4 bps on 257 samples). The 149 sample pass at 14:20 UTC alone reproduces the figures above: median 74.0 and p90 798.8 bps on the stored integer errors, against 73.8 and 797.7 computed before rounding.

Worst tokens by maximum size error: the-callooor 7347 bps, delia 3704 bps, dacitycoin 3596 bps, jimmy-rustles 2920 bps, fitgirl-repacks 2076 bps. The pattern is consistent with thin or rapidly moving long-tail liquidity and the engine's indexed depth approximation diverging from Jupiter's route at larger sizes.

Next: build the public API's remaining token, wallet, discovery, and registry endpoints.

## Stage 4

Done: Axum API service with structured errors, strict base58 Solana key validation, bounded `size_usd` validation, live `/v1/token/{mint}/exit`, `/v1/token/{mint}/curve`, `/v1/token/{mint}/stream`, `/v1/wallet/{address}`, `/v1/accuracy`, `/v1/discovery`, `/v1/registry`, `/healthz`, and `/docs` routes. Token exit was smoke tested against live CoinGecko pool data. The token stream polls CoinGecko every five seconds and emits only upstream data. Requests have a per IP 120 per minute limit and structured tracing logs.

Next: build the wallet and token product pages.

Decision: keep the web app dependency light in the first commit. Heavy visualization and motion packages will be added with the product pages that need them.

## Stage 5

Done: `/v1/wallet/{address}` now validates a Solana public key, reads fungible holdings through Helius DAS with pagination, falls back to standard Solana RPC, and adds native SOL from `getBalance`. Prices are fetched from CoinGecko's documented multi-token endpoint in batches of 30. Dust below 1 USD is excluded and counted. CoinGecko misses are returned as explicit `unpriced` positions with zero paper value. SOL, USDC, and USDT follow the product rule of zero haircut. Other priced positions use the exit engine, and the response includes paper total, take-home total, three deduction categories, per-token breakdown, and the three largest haircut positions.

Tests cover DAS fungible asset parsing, NFT exclusion, wallet key validation, the full Rust workspace, clippy, and the web checks. Helius is optional at runtime: set `HELIUS_API_KEY` for DAS coverage; the fallback is standard RPC and currently covers the SPL Token program.

Next: build the wallet and token product pages.

## Stage 6

Done: replaced the placeholder landing page with the Cashout design system and a responsive paper payslip experience. The page keeps the brand name and pitch in `apps/web/src/brand.ts`, reads the optional server side `DEMO_WALLET`, fetches wallet, accuracy, and discovery data from `NEXT_PUBLIC_API_URL`, and never exposes backend credentials. Added loading, empty, and error states, live accuracy proof, discovery links, keyboard friendly wallet lookup, mobile layout, reduced motion behavior, paper card hierarchy, and CoinGecko attribution in the data card and footer.

Verification: `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm --filter @cashout/web build`. The production build is 5.91 kB for the page with 108 kB first load JavaScript. Next reported a workspace root warning because a parent `package-lock.json` exists; the build itself passed.

Next: build the wallet and token product pages.

## Stage 7

Done: added live API driven `/wallet/[address]`, `/token/[mint]`, and `/accuracy` pages plus `/developers` and `/about`. Wallet and token views include loading, error, empty, and responsive states. The token view has a live size slider, deduction breakdown, clean exit, slow exit, and a curve rendered from API points. Added endpoint documentation, methodology copy, dynamic wallet and token Open Graph cards, brand sourced metadata, CoinGecko attribution, and the estimates disclaimer.

Verification: `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm --filter @cashout/web build`, and `git diff --check`. The production build renders the home, wallet, token, accuracy, developers, about, and two dynamic Open Graph routes. Next still reports the existing parent lockfile workspace root warning.

Next: polish the full product, add browser smoke tests, and run the accessibility and performance pass.

## Stage 8

Done: added the Anchor `depth_registry` program with a `Config` PDA, `TokenDepth` PDAs seeded by `depth` and mint, authority only `upsert_depth`, bounded confidence and haircut validation, version increments, and `DepthUpdated` events. Added the generated Anchor IDL through the verified build, a TypeScript SDK with PDA derivation and safe account decoding, a real Anchor integration test that asserts unauthorized updates are rejected, a fail closed Rust keeper loop, and the `/registry` page with Solscan links and token exit links. The keeper reads the top 100 current pool snapshots (audit correction: no code wrote `pool_snapshots` until the 2026-12-08 ingest, and the keeper read one arbitrary pool per mint until the same date), computes the four registry haircuts through the engine, signs idempotent updates, and runs every five minutes only when `KEEPER_ENABLED=true`.

Verification: Anchor build passed, SDK TypeScript check passed, web checks passed, Rust workspace tests, formatting, and clippy passed. The integration test is written and typechecked, but the local validator did not load the program account in this environment, so the runtime test currently fails before instruction execution with “program may not be used for executing instructions.” No devnet deployment or transaction was attempted. The Anchor generated warnings are from the installed CLI and crate version mismatch and do not fail the build.

Next: run the local integration test with a working validator, then deploy to devnet only after explicit approval.

## Stage 9

Done: added brand sourced metadata, dynamic sitemap and robots routes, generated favicon, branded 404 and error boundaries, visible keyboard focus states, reduced motion fallbacks, Playwright browser smoke coverage for the landing, accuracy, and developers flows, and the registry route. The browser suite runs Chromium against a local Next server and does not require live API data for its smoke assertions.

Verification: `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm --filter @cashout/web build`, `pnpm --filter @cashout/web e2e`, `cargo test --workspace`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, and `cargo fmt --all -- --check`. Playwright result: 2 passed. The Next workspace root lockfile warning remains because a parent `package-lock.json` exists.

Next: prepare the final README, architecture diagram, deployment files, and a deployment checklist.

## Stage 10

Done: replaced the minimal README with the product tour, local runbook, API table, architecture diagram, data source roles, methodology links, and deployment checklist. Added `docs/ARCHITECTURE.md`, production Dockerfiles for the API, worker, and web app, `.dockerignore`, Compose services for the full stack, Postgres and Redis health checks, and embedded API migrations so a fresh database becomes usable on startup.

Verification: `cargo fmt --all`, `cargo test --workspace`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `pnpm lint`, `pnpm typecheck`, `pnpm test`, production web build, Playwright smoke tests with 2 passing, and `docker compose config`. The Docker daemon was not running, so image startup itself was not executed. Deployment remains manual and the README calls out the required secrets, registry initialization, devnet verification, and final secret scan.

Next: complete the stricter product page acceptance pass. Before a public launch, run `docker compose up --build`, deploy the registry to devnet after approval, mount the keeper keypair securely, and configure managed Postgres, Redis, web, API, and worker environments.

## Current acceptance pass

Substep E done: rebuilt `/developers` with plain language endpoint notes, copyable real request and SDK examples, a build time trimmed token response, OpenAPI link, registry program link and the 120 requests per IP per minute limit. `/about` now explains the three deductions with a captured public wallet example, flag meanings, upstream source mapping and honest limits. `/docs` redirects to the API OpenAPI route and is included in the sitemap.

Verification: `pnpm lint`, `pnpm typecheck`, `pnpm test` with 30 passing tests, and `pnpm --filter @cashout/web build` passed.

Substep F done: wallet and token pages now publish dynamic Open Graph and X metadata pointing to their 1200 by 630 image routes. Both image routes render a paper payslip card with paper value, take home, haircut and three stamped deductions. Wallet and token pages both have Share on X buttons with page specific text and links.

Verification: fetched both production image routes. Each returned a 1200 by 630 PNG and the rendered cards were inspected. With the API unavailable in the local image check, both cards showed the honest unavailable state with zero placeholder deductions rather than invented values. `pnpm lint`, `pnpm typecheck`, `pnpm test` with 30 passing tests, and `pnpm --filter @cashout/web build` passed.

Substep A done: added the shared application shell with navigation, wallet or token address search, attribution, estimates disclaimer, API status line, and reusable animated number, skeleton, error, empty, copy, address, flag, and tooltip components. The address search validates Solana base58 shape before routing. Screenshots reviewed at 1440 and 390 pixels are saved in `docs/screenshots/substep-a-home-1440.png` and `docs/screenshots/substep-a-home-390.png`.

Verification: web lint, strict typecheck, unit tests, and Playwright smoke tests passed. The shared shell visual review found no overflow or contrast issue at the requested widths.

Next: finish the wallet payslip page with server fetched data and the full payslip interaction.

Substep B done: the wallet route validates the address, fetches the live wallet response on the server, and passes it into the payslip view without exposing backend credentials. The API now reports total positions and truncates the visible list to the top 50 by paper value. The page includes the perforated paper card, animated take home number, three explained deductions, trapped positions, sorted token table, dust and unpriced notes, stablecoin and SOL rule, share link, copy link, loading state, and invalid address state.

Verification: Rust formatting and workspace tests passed, web lint, strict typecheck, and unit tests passed. Responsive screenshots at 1440 and 390 pixels are saved in `docs/screenshots/substep-b-wallet-1440.png` and `docs/screenshots/substep-b-wallet-390.png`; the live API was unavailable during the visual check, so the reviewed state was the honest loading state rather than fabricated holdings.

Next: finish the token exit simulator page with client interpolation, flags, pools, holder distribution, and live trades.

Substep C done: the token route now server fetches one live exit response and the client interpolates the returned curve while dragging a bounded size control. The page adds a typed size input, deduction view, clean exit, slow exit assumption, time window controls, SVG curve, indexed flags, CoinGecko pool summaries, holder count and top ten share when returned, address links, and an honest live trade waiting state for the API stream fallback.

Verification: Rust formatting and workspace tests passed, web lint, strict typecheck, and unit tests passed. Responsive screenshots at 1440 and 390 pixels are saved in `docs/screenshots/substep-c-token-1440.png` and `docs/screenshots/substep-c-token-390.png`; the live API was unavailable during the visual check, so the reviewed state was the honest loading state.

Next: finish the accuracy scoreboard with scatter, error charts, worst samples, and run metadata.

Substep D done: the accuracy API now exposes accepted sample details, period bounds, last quote time, predicted and quoted values, error, and dex alongside the existing median and p90 aggregates. The scoreboard renders honest headline metrics, a predicted versus Jupiter scatter, error bars over time, size and dex tables, the ten worst accepted samples, and the fifteen second freshness rejection rule.

Verification: API tests, web lint, strict typecheck, and unit tests passed. Responsive screenshots at 1440 and 390 pixels are saved in `docs/screenshots/substep-d-accuracy-1440.png` and `docs/screenshots/substep-d-accuracy-390.png`; the API was unavailable during review, so the visible state correctly reports the load failure.

Next: finish the developers and about pages with real examples and endpoint mapping.

Substep E done: the developers page now lists live endpoints, offers copyable requests, attempts a trimmed response from the API at render time, documents the TypeScript SDK and registry program, and states the rate limit. The about page explains the three deductions, flags, source to number mapping, stablecoin and SOL rule, and known limits without inventing a worked example when upstream data is unavailable.

Verification: web lint, strict typecheck, and unit tests passed. Both pages were reviewed at 1440 and 390 pixels. Screenshots are saved in `docs/screenshots/substep-e-developers-1440.png`, `substep-e-developers-390.png`, `substep-e-about-1440.png`, and `substep-e-about-390.png`.

Next: finish real data in wallet and token share images, page metadata, and image route checks.

Substep F done: wallet and token Open Graph routes now fetch current API values at render time and show paper value, take home, haircut, token or wallet identity, and the estimates disclaimer. If the API is unavailable, the image says so rather than using placeholder numbers. Existing page metadata remains brand sourced and token sharing keeps the API response as the source of truth.

Verification: web lint, strict typecheck, unit tests, and production build passed. Both image routes returned valid 1200 by 630 PNG files and were viewed. The inspected files are `docs/screenshots/substep-f-wallet.png` and `docs/screenshots/substep-f-token.png`.

Next: final full suite, clippy, browser smoke, and handoff report.

Final verification after Substep F: `cargo fmt --all -- --check`, `cargo test --workspace`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, web lint, strict typecheck, Vitest, production build, `git diff --check`, and Playwright smoke tests all passed. Playwright reported 2 passing tests. Anchor emits the known installed CLI and crate version configuration warnings, but clippy exits successfully. Docker startup and devnet deployment remain manual because the local Docker daemon is unavailable and deployment needs explicit approval.

Gap fix: the token page now opens the API token stream and records real token updates. When no stream update arrives, it requests the live exit endpoint every five seconds as a polling fallback. The client keeps only the latest six upstream updates and closes the stream and timer on unmount. No synthetic trade rows are created.

Verification: web lint, strict typecheck, unit tests, and `git diff --check` passed.

## Anchor hardening pass

Done: verified Anchor CLI 1.2.2 and Solana CLI 3.1.10, read the current Anchor testing and configuration guidance, pinned the current CLI in `Anchor.toml`, removed the obsolete registry section, hardened `depth_registry`, added `set_authority`, checked SPL Token and Token 2022 mint ownership, enforced positive spot price, bounded confidence and haircuts, nondecreasing haircut curves, monotonic slots, checked version increments, stored the PDA bump, and added `docs/SECURITY.md`. Expanded the Anchor test matrix covers initialization, creation, update authorization, invalid curves, invalid spot price, older slots, authority rotation, and wrong PDA handling. Updated the keeper and SDK for the corrected account layout.

Verification: `anchor build`, `cargo test --workspace`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo fmt --all -- --check`, and the SDK TypeScript check passed. `NO_DNA=1 anchor test` reached all four tests but all failed before instruction execution with `This program may not be used for executing instructions`, so runtime coverage is not claimed. No deployment or transaction was attempted.

Next: make the current Anchor test environment load the program, then run the complete runtime matrix before any devnet deployment.

## Anchor test harness fix

Done: added `programs/depth_registry` to the root Cargo workspace so Anchor 1.2.2 writes `target/deploy/depth_registry.so`, the location used by the current Surfpool test harness. The previous failure was caused by the binary being emitted under the program's nested target directory, so the harness loaded no executable program. The full runtime matrix now passes: initialization, creation, update authorization, invalid curves, invalid spot price, older slots, authority rotation, and wrong PDA handling.

Verification: `NO_DNA=1 anchor test` passed with 4 tests. Rust workspace tests, clippy, formatting, and SDK typecheck remain required before the devnet deployment commit.

Next: deploy the program to devnet only, initialize its config with the funded keeper wallet, and verify real registry updates.

## Devnet deployment and live data continuation

Done: the Anchor test harness is fixed and the full runtime matrix passes. The funded keeper wallet was verified outside the repo. A deployment attempt exposed two environment issues: the installed Solana CLI and platform tools were older than the current Anchor 1.2.2 recommendation, and the devnet RPC rejected the resulting SBPF executable. Solana 4.1.2 was installed, but the active CLI on PATH is still 3.1.10 (audit 2026-12-08), and the active `cargo-build-sbf` remains on platform tools v1.54 and the devnet program account is not present. No claim of a devnet deployment or registry account creation is made. A stale failed deploy buffer created with the default wallet was moved to `/private/tmp/cashout-depth-registry-old-buffer.json`; its original authority must reclaim it manually.

Also done: the worker now ensures the config PDA exists, runs migrations, persists confirmed and failed registry attempts with status and error fields, and records confirmed signatures and slots. The API now cross checks CoinGecko authority fields with the Solana mint account through RPC. The token page renders the real stream and five second polling updates instead of discarding them.

Verification: `NO_DNA=1 anchor test` passed with 4 tests before deployment work. Rust workspace tests, clippy with `-D warnings`, formatting, web lint, strict typecheck, Vitest, and `git diff --check` pass after these changes.

Resolved on 2026-12-08, see the devnet finish pass below. Was blocked: deploy the SBPF v3 artifact through a cluster compatible with the current platform tools, initialize config, and run the keeper against at least 50 real devnet token mints. The current database and tracked token set must also be available for that live run.

Secret and bundle verification: the `gitleaks` binary is not installed in this environment, so the repository used a supplemental tracked file scan for private key blocks, CoinGecko headers, and server only variable assignments. It found zero tracked hits. The production Next build passed, and scanning `.next` found zero server only variable names or CoinGecko headers. The generated web bundle contains no backend credentials.

## Devnet finish pass

Step 2 done: the program build is pinned in `scripts/build-program.sh`, used by `pnpm anchor:build` and `pnpm anchor:test`. It requires anchor-cli 1.2.2, builds with platform tools v1.57 and SBPF v3, checks that `target/deploy/depth_registry-keypair.json` still resolves to `4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ`, and checks that the artifact ELF e_flags equal 3. Removed the `pnpm` field from `package.json` because pnpm 11 ignores it; `allowBuilds` in `pnpm-workspace.yaml` is the active setting.

Devnet facts found on 2026-12-08: SIMD-0500 (`B8JJXCy5amZyWG9r7EnUYLwzXSXTxG7GZ1qZ1qggo83g`) is active, so devnet refuses SBPF v0, v1 and v2 deployments. An SBPF v0 build was tried and rejected with "sbpf_version required by the executable which are not enabled". The Solana 3.1.10 CLI still lists an SBPF v3 gate as inactive; the 4.1.2 CLI does not list it, and the v3 build from platform tools v1.57 deployed. Use the 4.x CLI for feature checks.

Verification: `pnpm anchor:test` built the SBPF v3 artifact and passed 4 Anchor tests. Anchor still warns that the program crate uses anchor-lang 0.32.1 while the CLI is 1.2.2.

Step 3 done: `solana program show --buffers` on devnet listed two buffers owned by the deploy wallet, 0.519606675 SOL and 0.556954475 SOL. Both were closed with `solana program close --buffers`. Wallet balance moved from 3.921993623 to 4.998544773 SOL, so 1.07655115 SOL was recovered. The older buffer created by a different default wallet is not owned by this wallet and was not closed. Two more buffers left by failed deploy attempts during Step 4 were also closed.

Step 4 done: `depth_registry` is deployed on devnet at `4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ` with the program keypair checked before deploy and not regenerated. Deploy signature `5LW65r88tYbSmdi6SvkY5gzLEDC6jGWpcJvAYZb78nTHAiq8xsVJbbjpVsr3gmSsgU379JEUWwDokt7xTVLS92Q3`, slot 530926394, upgrade authority `3mKhPedngVXxE6t9Gox6xgkigu2w2WutqVVKSd7kRpeH`. The public devnet RPC failed buffer writes with max retries, so the deploy used the Helius devnet RPC. Config PDA `2sggZaYiehHnCE4tmvQiF258ULWaV4tiVTqq1JEEz7xg` was initialized by `scripts/initialize_depth_registry.ts` with the keeper wallet as authority, signature `4k4iwa4Zp2DyWnwb2tYoSHvb6J1bzbMGfC26LTf8k9b9Li1JqYzndQGNDDyJjXw7hStNSSBUjP5oqLmHsznwqMcD`, finalized, and the account is owned by the program.

Program: https://solscan.io/account/4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ?cluster=devnet
Config: https://solscan.io/account/2sggZaYiehHnCE4tmvQiF258ULWaV4tiVTqq1JEEz7xg?cluster=devnet

Step 5 partial: the keeper now sends registry writes only through `REGISTRY_RPC_URL` and refuses to start without it. Before this change it signed writes through `SOLANA_RPC_URL`, the mainnet read endpoint. `.env.example`, Compose and the README now separate the two. Step 5 is blocked: no code writes `pool_snapshots`, which the keeper reads, and the program's mint owner check rejects mainnet mints because they do not exist on devnet. No registry accounts have been created yet.

Step 6 done: `docker compose up --build` brings up postgres, redis, api, worker and web. The original failure, reproduced from commit bbee701 with a no cache build, was `ERR_PNPM_IGNORED_BUILDS: Ignored build scripts: bufferutil@4.2.0, esbuild@0.28.2, sharp@0.34.5, utf-8-validate@6.1.0` at `RUN pnpm install --frozen-lockfile`. pnpm 11 fails installs when build scripts are not approved, and `pnpm-workspace.yaml` still held the placeholder "set this to true or false" for each. Commit e265fd9 approved them. Two more fixes: the web runtime image ran `pnpm --filter @cashout/web start`, and pnpm 11 reinstalled dependencies from the network at container start, so the image now runs `next start` directly; the worker exited with code 0 when the keeper was disabled, so it now stays up and exits cleanly on SIGTERM or SIGINT.

Verification: api healthy, `/healthz` returned 200, and web returned 200 for `/`, `/accuracy`, `/developers`, `/registry` and `/about`. Worker clippy with `-D warnings`, tests and `cargo fmt --check` passed.

Step 7 done: gitleaks 8.30.1 (official release binary, checksum verified) found no leaks in the 35 commit git history. `.env` is in `.gitignore`, is not tracked, and appears in zero commits. No keypair shaped JSON file is tracked, and no running image contains a `.env` file. The values of `COINGECKO_API_KEY`, `HELIUS_API_KEY`, `JUPITER_API_KEY`, `REDIS_URL` and `SOLANA_RPC_URL` from the local `.env` were searched in the local `.next` build and in the web image `.next` build with zero matching files; `DATABASE_URL` is empty locally and was skipped. Server only variable names and CoinGecko key headers appear in zero client static files. gitleaks on the image `.next` reports 12 generic key matches, all Next.js per build preview mode and server action encryption keys in server manifests and the build cache, not in `.next/static` and not project secrets. The working tree hits are those same Next.js keys plus the ignored `.env`.

## Devnet registry fill

Step A done: the mint owner check sits behind the `strict-mint` Cargo feature, on by default. `scripts/build-program.sh <localnet|devnet|mainnet>` picks the feature set: localnet and mainnet keep `strict-mint`, devnet builds with `--no-default-features` so the registry can store mainnet mint addresses. The depth PDA is still derived from the mint address. A `mainnet` feature with `strict-mint` off fails to compile, and the script has no way to drop it for mainnet. The script deletes the old artifact before building and writes `target/deploy/depth_registry.mode`. `TokenDepth.version` changed from `u8` to `u64` before any depth account existed, because the `u8` would have stopped each account at 255 updates. The SDK decoder reads the wider field.

Verification: `pnpm anchor:test` ran the 6 test suite against the strict build and the devnet build, 6 passing each. The strict build rejects a mint no token program owns with `InvalidMintOwner`; the devnet build stores it. Rust unit tests pass with and without default features. Workspace clippy with `-D warnings`, `cargo fmt --check`, workspace tests and the SDK strict typecheck pass. The devnet program was upgraded in place with the devnet build, signature `3twkqJACoHKxz5uGpax4WkhNV5RYnVmXFjRjbmcuw2Ythoa6o5nVSUcKLquQaL4uqFPipG1wTM2p5Tz4tMmBNmbv`, slot 530941878, same program id and upgrade authority. Only the config account existed before the upgrade.

Step B done: added pool snapshot ingest in `services/worker/src/ingest.rs`, with a one pass `ingest` binary that runs migrations first. The CoinGecko transport from `calibrate.rs` moved to `services/worker/src/cg.rs` and both the calibration job and the ingest use it. Field names were read from live `/onchain/networks/solana/tokens/multi/{mints}` and `/tokens/{mint}/pools` responses before writing the parsers. The tracked token set is the `tokens` table plus every mint with calibration samples, capped by `INGEST_MAX_TOKENS` (default 100). A mint is refreshed at most once every 15 minutes. Responses are cached in Redis for 15 minutes under keys that hold only the request path, with an in memory fallback if Redis is unavailable. HTTP 429 backs off using Retry-After or exponential delay capped at 60 seconds; if it persists through 4 retries the run stops making calls. Each run logs `coingecko_calls`, `cache_hits` and `rate_limited`. The key is sent only as a header and never appears in URLs, cache keys, errors or logs. One refresh of N due mints costs ceil(N/30) token calls plus one pool call per priced mint.

The keeper now runs the ingest each cycle, builds each update from every pool in the mint's latest snapshot batch instead of one arbitrary pool, logs confirmed and failed counts per cycle, honours an optional `KEEPER_MAX_CYCLES`, and skips a token whose price rounds to zero micro USD instead of writing a made up minimum.

Verification: 10 worker library tests including 6 ingest tests against a fake HTTP client (parsing, cache hits spend no calls, 429 backoff then success, persistent 429 stops the run, other errors skip one token, Retry-After and backoff cap), 4 keeper tests, workspace clippy with `-D warnings`, and `cargo fmt`.

Step C done: migrations 1 to 3 are applied on the Neon database (migration 3 was pending and applied by the ingest binary). The ingest wrote 51 tracked tokens and 743 pools per refresh. The keeper created 51 `TokenDepth` accounts on devnet and ran 5 cycles in total: the first run finished cycle 1 with 51 confirmed and then stalled on a network read with no timeout, so the keeper now bounds every phase (ingest 300 s, database 30 s, Redis 3 s) and recycles idle Postgres connections. The rerun completed 4 cycles: 50 confirmed and 1 failed in cycle 1 (RPC simulation `Blockhash not found`, nothing landed on chain), then 51 confirmed and 0 failed in cycles 2, 3 and 4. Totals in `registry_updates`: 254 confirmed across 51 mints, 1 failed. The SDK decoded the VINE account at version 5 with mint, price and haircut curve intact.

Program accounts on devnet: 52, one config and 51 `TokenDepth`. Examples:
https://solscan.io/account/eYBh9aCszUyvHyLqBxhRAUn8N1nFLJxPcrZNgK7y1Vn?cluster=devnet
https://solscan.io/account/2vRWJv1zYPdtMJzVatRDq4xrPyhLD6P7LxFb43Caq5cS?cluster=devnet
https://solscan.io/account/38rr59r4FsWSq5nhYVZ2CuCDgcUPnhCRYPt5ess8ttrV?cluster=devnet
https://solscan.io/account/3FKnPfau6WW4yZhfiuyPs9t2V8ePNrTw27UFP219Ymso?cluster=devnet
https://solscan.io/account/3HhfBsyHTZhS6tCda1c4YgycApriVdMxGUuC4pJj2qEM?cluster=devnet

Budget: 106 CoinGecko calls across two ingest refreshes (53 each: 2 token batch calls and 51 pool calls), 0 calls in cycles that found every mint fresh, 0 rate limited responses. Devnet SOL spent in Step C: 0.0301615 (4.476745823 to 4.446584323), mostly rent for the 51 accounts. At one refresh per 15 minutes for 51 mints the ingest would use about 5,100 calls per day if left running continuously.

The `/registry` page now says "The devnet registry mirrors mainnet tokens with real mainnet depth data." Two existing bugs were fixed on the way: Solscan links pointed at mainnet and now carry `?cluster=devnet`, and `/v1/registry` returned every update row including failed ones with empty signatures; it now returns the latest confirmed update per mint. The API also sent no CORS headers, so every browser fetch from the web origin was blocked and client rendered pages showed the load error; it now allows GET from any origin. Screenshots at 1440 and 390 pixels: `docs/screenshots/registry-devnet-1440.png`, `docs/screenshots/registry-devnet-390.png`, no horizontal overflow.

Open item: the local `.env` has `REDIS_URL=REDIS_URL="rediss://..."`, which is not a valid URL. The Step C runs used a local Redis through an inline override; the hosted Redis has not been exercised.

## Product pages pass, 2026-12-08

Stage 4 fix before the page work: the exit response had every risk flag except the two authority flags hard coded to false, its curve stopped at the requested size, `max_clean_exit_usd` was capped by that size, pool `dex` held the token name, holder data stopped at the top ten share, the accuracy response returned only the ten worst samples and reported the worst sample's time as the last run, and the stream sent no trades. Now: flags are computed from pools, holders, categories and authorities with documented thresholds (`docs/METHODOLOGY.md`); LP removal is reported as unknown because CoinGecko does not track liquidity events for these pools; the curve has 64 points from 10 USD to three times total liquidity with deductions at each point; `largest_clean_exit_usd`, `total_liquidity_usd`, `hourly_slice_usd`, pool address, dex id and creation time, and the four holder buckets are returned; `/v1/token/{mint}/trades` and stream `trades` events carry the deepest pool's latest 20 non anomalous trades; `/v1/resolve/{address}` tells a mint from a wallet through mainnet `getAccountInfo`; accuracy returns every accepted sample, the ten worst, the twenty latest, the rejected count and the correct last run time.

Verification: 35 Rust workspace tests including new engine curve and clean exit tests, CoinGecko decode tests for pool relationships, holder buckets and trades, and API market tests for flags, pool shares, trades and address classification. Clippy with `-D warnings` is clean. Live checks against VINE: single pool dependence true (97.9 percent in one Raydium pool), largest clean exit 10,119 USD, curve to 3.52 million USD, 20 trades, holder buckets 41.7, 11.5, 9.9 and 36.9 percent.

Stage 6 fix: text now uses Geist and code and numbers use Geist Mono through `next/font` variables from the `geist` package, with tabular figures set on the body. The green accent is removed from focus rings, links, button hover, discovery symbols and status dots, so it now appears only for take home and good changes. Headline letter spacing was loosened for Geist. Reviewed `docs/screenshots/stage6-home-1440.png` and `stage6-home-390.png`, no horizontal overflow. Motion and visx packages were added for the page work.

Sub step A done: new app shell. The nav has Home, Accuracy, Registry, Developers and About with the current page marked. One address box and a Cmd K or Ctrl K command palette share `use-address-router.ts`: the address is checked as base58 decoding to 32 bytes, then `/v1/resolve/{address}` decides between `/wallet/[address]` and `/token/[mint]`; if the API cannot answer, both routes are offered instead of a guess. The palette is a modal dialog with arrow key selection, Enter, Escape, a focus trap and focus return. The footer carries Data by CoinGecko API, the estimates only note, the GitHub link and an API status line that pings `/healthz` every 60 seconds. Shared components rebuilt: AnimatedNumber with rolling digits, tabular figures, a 400 ms gain or loss flash and instant changes under reduced motion; Skeleton, ErrorState with retry, EmptyState, CopyButton, AddressChip with copy and Solscan, FlagBadge in neutral, caution and warning, and a Tooltip that opens on hover, focus or tap and closes on Escape.

Verification: web typecheck, lint and 8 Vitest tests (`src/lib/address.test.ts`, `src/lib/format.test.ts`, brand). A browser run confirmed the palette routes a mint to `/token`, the nav box routes a wallet to `/wallet`, an invalid address shows a plain message, and Escape and backdrop clicks close the palette with and without reduced motion. Screenshots: `docs/screenshots/substep-a2-shell-1440.png`, `substep-a2-shell-390.png`, `substep-a2-palette-1440.png`, no horizontal overflow.

Stage 5 fix found while building the wallet page: `/v1/wallet` read Helius DAS `items` from the top level of the JSON-RPC response instead of under `result`, so every wallet showed only native SOL. A wallet that holds 70 fungible tokens now returns 57 positions above dust (143,869 USD paper, 115,159 USD take home). Symbols now come from `content.metadata.symbol` when `token_info` has none, pagination counts raw items, and most trapped lists only priced positions with a haircut. Security fix: eight error messages formatted reqwest errors whose URL held the Helius API key, and server errors returned their message to clients. Those errors now drop the URL, and every 5xx response returns a generic message while the detail goes to the server log. New tests cover the live DAS shape, trapped selection and the 5xx body.

Sub step B done: `/wallet/[address]` validates the address server side (base58 decoding to 32 bytes) and shows a plain invalid state, fetches `/v1/wallet` on the server, streams a `loading.tsx` skeleton shaped like the final payslip, card strip and table, and shows an honest error with retry when the API fails. The old page showed the loading skeleton forever on failure. The payslip is a paper card with perforated top and bottom edges: paper value shows first, then price impact, pool fees and stuck value stamp in one at a time with a spring overshoot, each with a one line explanation on hover, focus or tap, while the take home number rolls down and lands in green with a short glow. Under reduced motion the final state shows at once. Below: positions sorted by biggest dollar haircut with paper value, take home, haircut percent and a flag derived only from the returned numbers (`src/lib/wallet.ts`); a most trapped strip; dust count; the no haircut rule for stablecoins and SOL; the top 50 note when positions are truncated; unpriced tokens with Solscan links and no guessed value; an empty wallet state; Share on X with the real paper and take home figures; copy link.

Verification: typecheck, lint, 11 Vitest tests including `src/lib/wallet.test.ts`. Browser checks on a real wallet holding VINE (143,870 USD paper, 115,141 USD take home): the stamp sequence advances 0, 1, 2, 3 lines then lands; tooltips open by mouse, touch and keyboard and close on Escape or outside tap; a near empty wallet shows the empty state; an invalid address shows the invalid state; no hydration errors. Screenshots: `docs/screenshots/substep-b2-wallet-1440.png`, `substep-b2-wallet-390.png`, `substep-b2-wallet-stamping.png`, no horizontal overflow.

Sub step C done: `/accuracy` is server fetched with a 60 second revalidate and says the result in plain words ("Half our estimates land within 0.63 percent of a real Jupiter quote. Nine in ten land within 7.8 percent."), then median and p90 error, accepted samples and token count, last run as a live timer and the period covered. A thin data note states the sample count, runs and days, that both runs share tokens, and the 51 rejected samples with their recorded reason. visx charts: prediction against Jupiter quote on log scales with a dashed 45 degree line and a hover readout, median and p90 by sale size, by dex and over five minute windows, each with a text summary for screen readers. The ten worst samples are listed in full with a summary generated from their own sizes, dexes and repeats. How we measure explains the fresh prediction, the simultaneous Jupiter quote, the 15 second rejection rule and the USDT route. The landing page has a strip with the latest 20 real predictions against Jupiter quotes and their error, refreshed every minute, paused on hover or focus and static under reduced motion.

API changes for this step: samples carry the token symbol and the response carries rejection reasons. Percentile fix: the API and worker used `sorted[len/2]` for the median and `sorted[(len-1)*90/100]` for p90, so groups of two showed a p90 below the median (Raydium CP 561 and 529). Both now use the nearest rank rule, value at rank ceil(p times n). The published p90 moved from 774 to 785 bps; the median stays 63 bps.

Verification: typecheck, lint, 17 Vitest tests including `src/lib/accuracy.test.ts`, Rust workspace tests with new percentile cases. Screenshots `docs/screenshots/substep-c2-accuracy-1440.png`, `substep-c2-accuracy-390.png`, `substep-c2-home-1440.png`, `substep-c2-home-390.png`, no horizontal overflow and no console errors.

Sub step D done: `/token/[mint]` validates the mint, fetches one exit response on the server and keeps the API error code, so invalid, unknown, unpriced and no pool tokens each get their own plain message; a `loading.tsx` skeleton matches the layout. The header shows name, symbol, spot price, AddressChip, confidence and flags from `src/lib/token.ts`: raised flags first with warning or caution tone and a tooltip giving the threshold, then neutral notes (LP removal not tracked, holder data unavailable, issuer authority for tokenized stock tokens). The exit simulator has a log slider from 10 dollars to three times total liquidity and a typed input; every value is interpolated on the client from the 64 point curve in log size, including the three deductions, so dragging never waits on the network. A browser run driving one slider update per frame held 61 fps (p95 frame 16.7 ms, dev build). The visx chart shows the dashed paper value line, the exit curve drawing in on first view (instant under reduced motion), a gain fill that follows the slider, the shaded clean exit zone, and a diamond at the largest clean exit, which the slider snaps to and a button jumps to. Time window chips (Now, 1, 6, 24 hours) split the sale into hourly slices on the same curve, state the refill assumption in one sentence and say when each slice exceeds the ten percent of hourly volume guide. Below: pools table with readable dex names and depth share (top six, the rest summarised), the holder distribution bar for top 10, 11 to 20, 21 to 40 and everyone else, and live trades from the API WebSocket with a five second polling fallback.

API fixes in this step: a CoinGecko 404 now returns 404 `unknown_token` instead of 500, because the CoinGecko client's request coalescing turned typed errors into strings; it now keeps the error type.

Verification: typecheck, lint, 26 Vitest tests including `src/lib/token.test.ts` (interpolation reconciles with curve points, log slider round trip, snapping, slow exit slices and volume cap, flag ordering and the tokenized stock note) and new format tests; 38 Rust workspace tests; clippy clean. Browser checks on VINE: slider keyboard and mouse drag, typed 10,200 dollars, clean exit button at a 2.00 percent haircut, six hour window, trades over the stream, invalid and unknown token states. Screenshots `docs/screenshots/substep-d2-token-1440.png` and `substep-d2-token-390.png`, no overflow or console errors.

## Registry keeper at scale, 2026-12-11

Sub step C done: the keeper core moved to `services/worker/src/registry.rs` behind a `RegistryRpc` trait. Each five minute cycle refreshes pool snapshots, computes depth for the top 100 tracked tokens by indexed liquidity, reads the current registry accounts with `getMultipleAccounts`, and skips a token when the account is younger than an hour and price moved under 0.5 percent, every haircut under 10 bps, the clean exit under 1 percent, and confidence and flags are unchanged. The rest are packed greedily into transactions under the 1,232 byte limit (about 8 upserts each; measured 9,800 CU to create and 7,400 to update, budgeted at 20,000 each) with a compute unit limit and a priority fee from the median of recent fees, clamped to 1,000 to 200,000 micro lamports. Sends go through `REGISTRY_RPC_URL`, wait for confirmation, retry transient errors up to four times with a fresh blockhash and 0.8, 1.6 and 3.2 second backoff, and split a rejected batch into single updates so one bad token cannot block the rest. Every attempt is written to `registry_updates` with signature, slot, status, error and batch size. Before sending, the keeper checks the authority balance against `KEEPER_MIN_BALANCE_LAMPORTS` (default 0.05 SOL) plus rent for new accounts and fees; when short it sends nothing and records `low_balance`. Migration `0004_keeper_status.sql` stores the latest cycle. `/healthz` now returns JSON with the keeper balance, low balance flag, last cycle counts and last error, plus a warning when updates are paused. `/v1/registry` returns the program id, cluster, every tracked token with its latest confirmed signature, slot and time, its latest attempt and status, the confirmed update count, and the keeper status. Errors from the Solana client are reduced to their kind so no RPC URL is logged.

Verification: 7 registry tests with a fake RPC (packing stays under the byte and compute limits, keeps order and fills each transaction; transient errors retry with backoff then succeed; a rejected batch splits and isolates the bad token; attempts stop at the limit; idempotency thresholds; account decoding including the discriminator; priority fee bounds), 5 keeper tests, 13 API tests, clippy clean. Live devnet run: cycle 1 confirmed 51 updates in 8 transactions, cycle 2 skipped all 51 as unchanged, devnet cost 0.000041 SOL. A cycle with the floor set to 10 SOL reported `low_balance` in `/healthz` and sent nothing; the next normal cycle cleared it. Registry accounts on devnet: 51 `TokenDepth` plus config, for example https://solscan.io/account/eYBh9aCszUyvHyLqBxhRAUn8N1nFLJxPcrZNgK7y1Vn?cluster=devnet

Note: the devnet balance was 3.4466 SOL at the start of this session, 1 SOL lower than at the end of the previous one. That spend was not made by this keeper.

Sub step D done: `packages/sdk` is driven by the program IDL. `node scripts/sync-sdk-idl.mjs` copies `target/idl/depth_registry.json` into `src/idl.ts` and generates `RawTokenDepth` and `RawConfig` from it with the snake_case names the Anchor coder returns (the Anchor 1.2.2 CLI types file uses camelCase and does not match the 0.32 TypeScript coder, so it is not used). `readDepth(connection, mint)` derives the PDA, checks the owner and decodes through `BorshAccountsCoder`, `isFresh` accepts a slot limit, a seconds limit or both, and `haircutPercent` reads one size. `pnpm sdk:example [mint]` reads a live devnet account; for VINE it printed version 6, spot 0.006823 USD, haircuts 0.47, 1.15, 4.39 and 14.86 percent, fresh. The API reads the onchain accounts with `getMultipleAccounts` through `REGISTRY_RPC_URL`, decodes them with the program crate, caches for 15 seconds and adds them to `/v1/registry` with the current slot, so browsers never hold an RPC key. `/registry` shows every account with haircuts at 1K, 5K, 25K and 100K dollars, max clean exit, confidence, a live updated timer and a devnet Solscan link, refreshes every 30 seconds, explains how a lender or DAO reads it, and shows a copyable TypeScript snippet.

Fix found on the page: the keeper wrote a fixed confidence of 50 for every token. It now writes the engine's confidence at the 100K dollar size (live values 60 to 100); one cycle rewrote all 51 accounts in 8 transactions. Also fixed: the registry and token trade timers rendered `Date.now()` on the server, causing a hydration error; clocks now start after mount.

Verification: 4 SDK tests (IDL program id, live VINE PDA, decode of an IDL encoded account, foreign data rejected, freshness by slots and seconds), SDK typecheck, 26 web tests, Rust workspace tests and clippy clean, web build. Screenshots `docs/screenshots/substep-d3-registry-1440.png` and `substep-d3-registry-390.png`, no overflow or console errors.

Sub step E done: `programs/guarded_vault` refuses any deposit whose paper value is larger than `max_clean_exit_usd` from depth_registry. Accounts are tied by constraints: the depth account must be the registry PDA for the vault's mint and owned by the registry, and is decoded with the registry's account type. Deposits are also refused when depth is older than the vault's limit, when decimals differ from the mint account, or when the amount is zero. Positions are recorded in a ledger; no tokens move (see `docs/SECURITY.md` for why and for the per deposit limit). The program depends on depth_registry with default features off, and the devnet Anchor run confirms the registry build still mirrors mainnet mints.

Verification: Rust unit test for paper value and overflow; Anchor tests on a real SPL mint created with InitializeMint2, run against the strict and the devnet registry builds, 11 passing in each: accept within the clean exit and record the position, refuse above it, refuse wrong decimals, refuse another mint's depth account (`ConstraintSeeds`), refuse stale depth. The registry test now hands authority back after its rotation test so later suites can write. Clippy and fmt clean.

Devnet: deployed at `8fsdWKy1xWfNoyhQdTeqevhWPiHM4dHq9BrF1JZXpdo7`, signature `2qEtBEQhRMHKfQtrJ1pGAFra8DHwGMGrxtGg7BCqyNdzbHrRhQFckxN8jSW6ZEo3fcAjzd73xPe9KdH7eecJ8bBm`, 0.548 devnet SOL. `scripts/guarded_vault_demo.ts` (env `REGISTRY_RPC_URL`, `SOLANA_RPC_URL` for mainnet decimals, `ANCHOR_WALLET`) opened the VINE vault `CSRriMxwJgbZSHTCLtwiVioWaj5aJ41F1aqoTysJivfz`, accepted a deposit worth about 8,111 USD against a 10,139 USD clean exit, and refused one worth about 15,209 USD with `DepositTooLarge` in simulation, so no fee was paid for it. Example accepted deposit: https://solscan.io/tx/5u6sYsec1iVCUsEmDTRHwTb2KMjigY2faFwv5yJUVBwrPAoZhnjg61Qs7ERcsC11HG8iVAXnRT59KQEGRMk5VLyq?cluster=devnet

## Production deploy config, 2026-12-11

Docker: `docker compose up --build` builds and runs postgres, redis, api, worker and web; every web route returned 200 and the API health check passed. Fixes: `.dockerignore` only excluded the root `node_modules` and `.next`, so host workspace symlinks and the `.pnpm-store` entered the build context; it now excludes them at any depth, plus `.env.*`, `CLAUDE.md` and screenshots. Inside the web container, server side fetches used `NEXT_PUBLIC_API_URL` (localhost), which pointed at the web container itself; a server only `API_INTERNAL_URL` (Compose sets `http://api:8080`) now carries server fetches for pages and share images, and `Dockerfile.web` takes the public URLs as build arguments. `/accuracy` renders per request so a build without the API cannot bake in an error page. The pnpm install step passes with the committed lockfile and pnpm 11.5.2.

Fly.io: `fly.api.toml` (HTTP service on 8080, `/healthz` check every 15 seconds, one machine always running for the WebSocket) and `fly.worker.toml` (keeper settings in `[env]`, an HTTP check on 8081). The worker gained `GET /healthz` (`services/worker/src/health.rs`), which returns 503 when three keeper cycles in a row have not finished, and it can read the keeper keypair from a `KEEPER_KEYPAIR_JSON` secret so no key file is needed in the image. Vercel: `apps/web/vercel.json`, root directory `apps/web`. `docs/DEPLOY.md` lists the steps, the secret names per app and the Vercel variables.

Secret check: a production build with Fly and Vercel public URLs contained none of the server only variable names or key headers in `.next/static`, none of the real `.env` values anywhere in `.next`, and gitleaks found no leaks in the browser bundle. The only `NEXT_PUBLIC` variables are `NEXT_PUBLIC_API_URL` and `NEXT_PUBLIC_SITE_URL`.

Verification: 27 worker tests including health status and keypair parsing, web typecheck, lint and 26 tests, clippy clean. Not yet done: an actual Fly or Vercel deploy, which needs your accounts and secrets.

## Landing signature scene, 2026-12-11

Sub step 1 done: the Melt hero on `/`. A full screen scene shows the demo wallet's paper value in Geist Mono, counting up from zero in 1.2 seconds. A GSAP ScrollTrigger timeline, pinned and scroll scrubbed, then peels off price impact, pool fees and stuck value: each appears as a stamped label with a scale overshoot and a small shake, flies to its ledger row on the right, and the number rolls down by that amount until it lands on take home in #4FC3A1 with a short glow. The ledger ends with a wallet form; any address replays the same sequence with that wallet's real numbers from `/v1/wallet`. Every number comes from `meltSteps` (`src/lib/melt.ts`), and the last step lands exactly on the API's take home. Reduced motion shows the final ledger with no pin.

Data: `loadDemo` (`src/app/home/data.ts`) reads `DEMO_WALLET` through the API and its biggest holding's exit curve, with the page regenerated in the background every five minutes. When `DEMO_WALLET` is unset, holds nothing priced, or the API does not answer, the page uses `src/fixtures/demo-wallet.json`, a real response captured on 2026-12-11 from public wallet 8CxUEpkDR1orYnk71te4yZDaTXAHi9cxoBC2D8Lwsi8L, and labels it as a saved snapshot with its date. The local `DEMO_WALLET` holds no priced positions on mainnet, so it shows the snapshot; setting `DEMO_WALLET` to the wallet above makes the hero live.

Fix: GSAP pinning moves the pinned node into a spacer, which broke React's DOM reconciliation (`insertBefore` error, error boundary shown). The pinned section now sits inside a stable wrapper.

Verification: 3 new Vitest tests for `meltSteps`, the ribbon profile and price against exit (29 total), typecheck, lint, production build; a Playwright run against a live build confirmed the counter ends at the API paper value and lands on take home after scrolling, with no console errors.

Sub step 2 done: the depth ribbon behind the Melt number. Its shape is the real exit curve of the demo wallet's biggest holding (VINE): `ribbonRates` samples exit over size at log spaced sizes, and the ribbon's width at each size goes from full at the start of the melt to that exit rate at the end, so it thins exactly where a bigger sale loses more. The melt timeline writes its progress to a ref that both versions read every frame without React renders. WebGL (React Three Fiber, two additive passes for core and glow, `dpr` capped at 2) loads lazily after idle and only when WebGL works, the screen is not a small touch screen, the device has at least four cores and, where reported, four GB of memory; an error boundary falls back to the SVG ribbon, which also serves reduced motion (final shape, static) and every phone. Checked in a browser: desktop rendered the WebGL canvas with no errors; a Pixel 7 profile kept the SVG, never downloaded three.js, and its path changed as the melt ran. Mobile Lighthouse therefore never loads WebGL.

Sub step 3 done: four pinned, scroll scrubbed scenes after the Melt, each with its own motion and real data. The problem: a 25,000 dollar sale of the demo wallet's biggest holding, where the exit bar shrinks from the price bar to the real exit from the curve and the lost amount counts up in red (VINE: 24,213.63 dollars back, 786.37 lost). Try it: the mini simulator panel opens as a widening circle while its exit rate curve draws itself, and the slider works at any time over the same curve. Checked: up to 160 recent accuracy samples start on the perfect prediction line and move to the real Jupiter quotes, beside live median, p90 and sample counts. Onchain: one tile per live registry account flips in, shaded by its 100K dollar haircut and linked to Solscan, with the live account count and the program link. Reduced motion renders every scene in its final state without pinning.

Fixes found in review: the scenes that pin after their data arrives could overlap, because a later pin changed the positions of triggers computed earlier; every new pin now re-sorts and refreshes all triggers, and a sweep of the whole page at 1440 and 390 pixels found no overlap. The mini curve now scales to the token's own exit rate range. Registry tile text uses two shading bands so it always clears 4.5 to 1 contrast.

Sub step 4 done: `apps/web/tests/melt.spec.ts`. With motion on, it loads `/`, waits for the Melt, checks that the paper value the page rendered matches a fresh `/v1/wallet` call within two percent when the source is live, checks the counter ends on that paper value after the count up, scrolls through the pinned scene and checks it lands on take home with the take home row visible, and fails on any console or page error. With reduced motion it checks the final ledger shows without scrolling. Both pass against a production build with live data, alongside the two existing smoke tests.

Lighthouse mobile on `/` (production build on this machine, Lighthouse 12, default simulated throttling, five runs): performance 88, 90, 91, 89, 90; accessibility 100 in every run; LCP 2.9 to 3.1 s, TBT 220 to 310 ms, CLS 0.011, FCP 0.8 s. The first measurement was 77 to 92 with LCP up to 5.0 s and CLS 0.067. Changes that fixed it: the counter renders as a zeroed odometer in the exact shape of the final value, so counting never makes it a larger paint; the live strip reserves its height so the hero never shifts; GSAP loads after first paint and is shared by every scene; the scroll story is a lazily loaded chunk; the command palette and its motion code load on first use; the home page reads reduced motion with a small hook instead of the motion library. First load JavaScript for `/` fell from 162 kB to 115 kB. A real, CPU throttled browser recorded one LCP entry at 204 ms. A sweep of the full page at 1440 and 390 pixels found no overlapping pinned scenes and no errors.

Not tried and noted: using our own wrapper as the GSAP pin spacer to avoid re-parenting raised CLS above 0.8 and did not change LCP, so it was reverted.

Substep A done: deferred the shared API status probe until browser idle time so health checks do not compete with first paint. Lighthouse baseline and after results on the production build were recorded for home, wallet and token in mobile and desktop modes. Before: home 90 mobile and 98 desktop, wallet 92 and 100, token 100 and 100. After: home 100 and 100, wallet 100 and 100, token 95 and 100. Lighthouse accessibility was 100 for all twelve runs. Results vary with the local API unavailable state, so the numbers are a local comparison, not a production guarantee.

Verification: `pnpm lint`, `pnpm typecheck`, and `pnpm --filter @cashout/web build` passed.

Substep B done: added Playwright axe coverage for the landing, accuracy, developers, about, invalid wallet and invalid token states. Fixed the command palette button accessible name, verified keyboard focus through the skip link and navigation, and checked the landing plus invalid wallet and token layouts at 360 and 390 pixels with no horizontal overflow. Existing chart SVGs already expose text summaries through accessible labels and live readouts. Reduced motion behavior remains covered by the Melt test and existing CSS fallbacks.

Verification: focused axe, keyboard and mobile checks passed, 13 tests. Web lint, typecheck and production build passed. The combined Playwright command also exposed an unrelated existing Melt console assertion when the local API is offline; that is tracked for Substep C reliability work.

Substep C done: API browser requests now have an eight second timeout and a typed rate limit error. Wallet lookup shows a plain retry message for 429 responses. Playwright now starts a local fixture API in CI, and smoke coverage pastes a wallet and sees the payslip, opens a token and drags the slider, opens accuracy, and keeps the existing landing and developers checks. Error boundaries and empty states remain explicit and do not invent values.

Verification: CI smoke suite passed with 5 tests. Web lint, typecheck, 30 Vitest tests and production build passed. `gitleaks git` scanned 60 commits with no leaks. The browser bundle scan found zero server only variable names or CoinGecko headers in `.next/static`.

Substep D done: checked visible copy for forbidden dash characters and confirmed none remain in the app source. Added explicit home, accuracy, registry and API docs metadata, while wallet and token metadata already point at their dynamic share images. Production route checks confirmed titles and descriptions, favicon PNG delivery, robots, sitemap entries and share image metadata. The shared shell supplies CoinGecko attribution and the estimates note on every page, with data pages retaining their page level source note.

Verification: production HTML and asset routes returned the expected metadata, favicon, robots and sitemap responses. Web lint, typecheck, build and `git diff --check` passed.

Substep E done: added `scripts/capture-clips.ts`. It records the Melt, wallet payslip, token slider drag and accuracy page in Playwright videos at 1920 by 1080 and 1080 by 1350, writing eight WebM files to ignored `docs/clips`. The script accepts `CASHOUT_APP_URL` for a running app and uses the known public wallet and token used by the acceptance checks.

Verification: `pnpm dlx tsx --check scripts/capture-clips.ts`, web lint, typecheck, production build and `git diff --check` passed. Capture execution was not run here because the local API was unavailable, so wallet and token recordings would have shown unavailable states.

Keeper secret loading follow-up: `services/worker` accepts the JSON byte array in `KEEPER_KEYPAIR_JSON` and prefers it over `KEEPER_KEYPAIR_PATH`; an absent or empty secret falls back to the file path. Invalid key material and file-read failures return source-only errors without including key bytes. Deployment docs use shell file substitution so the local keypair contents are not echoed.

Verification: worker tests, clippy, formatting and gitleaks passed; no keypair file or secret value was read or printed.

## Phase 1 cleanup after the hackathon, 2026-12-17

Done:

- Dependency advisories. `pnpm audit` reported 1 low and 8 moderate, all in development or SDK transitive packages. Four overrides in `pnpm-workspace.yaml`, each with a comment naming its advisories:
  - `jayson: ^5.1.0` fixes uuid (GHSA-w5hq-g745-h8pq) and stream-json (GHSA-528h-pc64-c93x, GHSA-hqr4-qq8f-hg3x, GHSA-mjw6-4jj6-33hc). Both came in through `@solana/web3.js > jayson 4`. stream-json 3 renamed the files jayson 4 requires, so overriding stream-json alone would break it. jayson 5 needs neither package, and its browser client, the one web3.js loads, behaves the same in a direct check.
  - `mocha>glob: ^14.0.6`, `mocha>minimatch: ^11.0.8` and `mocha>diff: ^8.0.3` are scoped to mocha, so eslint keeps minimatch 3 and ts-node keeps diff 4. The advisories do not cover either.
  - Result: `pnpm audit` reports no known vulnerabilities.
- Deployment. Removed `fly.api.toml` and `fly.worker.toml`. Rewrote `docs/DEPLOY.md` for the real setup:
  - API and worker on Railway: config file paths, Dockerfile builder, empty build and start commands, no domain on the worker.
  - Web on Vercel: root `apps/web`, Config type for `NEXT_PUBLIC` variables.
  - `WEB_ORIGIN` for CORS, Neon and Upstash.
  - The page lists variable names only.
- CI. A `security` job in `.github/workflows/ci.yml` runs on every push and pull request. It runs gitleaks 8.30.1 over the full history, after verifying the download against the release checksum file, and `pnpm audit --audit-level high`. It passed on its first run.
- `/health` keeper status. The keeper object now has:
  - `state`: `ok`, `degraded`, `low_balance`, `stale` or `never_ran`;
  - `stale`: true when no cycle has finished in 15 minutes, measured on the database clock;
  - `last_cycle_at`, `seconds_since_last_cycle`, `last_failed`, `balance_sol`;
  - the existing counters.

  Warnings name each problem. The response stays 200, so a stopped worker never fails the API's Railway health check. The test `health_reports_keeper_cycle_failures_balance_and_staleness` covers every state, including the 15 minute boundary. Against the Neon database locally, `/health` reported a cycle seconds old, 0 failed, 2.89 SOL and `stale: false`.

Verification after each dependency change:

| Check | Result |
|---|---|
| `pnpm install` | pass |
| `pnpm typecheck` | pass |
| `pnpm lint` | pass |
| `pnpm test` | 30 passed |
| `pnpm sdk:test` | 4 passed |
| Anchor suite, strict and devnet builds | 11 passing in each, 6 registry and 5 vault tests |
| `cargo test --workspace` | 60 passed |
| `cargo fmt --check` | pass |
| `cargo clippy -D warnings` | pass, on the API |
| gitleaks on each commit before push | no leaks |

Current state and open items:

- **Program keypair missing.** `target/deploy/depth_registry-keypair.json`, the program keypair for `4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ`, is no longer on this machine. `target/` was cleared, and a search of the usual folders found no copy.
  - `scripts/build-program.sh` refuses the keypair `anchor build` generated in its place, so `pnpm anchor:test` stops before the tests.
  - The Anchor suite above ran with a local Solana 4.1.2 validator loading both built programs at their real ids, with no deploy.
  - Upgrading the devnet program needs only the upgrade authority, which is present. A fresh deploy to the same id needs the original keypair back in `target/deploy`. The generated stand in must not be used for any deploy.
- **Browser e2e step in CI.** The step has failed since before this phase because the workflow never runs `playwright install`. Lint, typecheck, unit tests, Rust and the security job pass.
- **CLAUDE.md missing.** The file is not in the working tree. The standing rules were followed from the previous session.

## Navigation and cache pass, 2026-12-17

Measured with Playwright from Lagos against cashout-three.vercel.app, before and after.

| What | Before | After |
|---|---|---|
| Nav click to new URL, /accuracy | 5,582 ms | 128 to 162 ms |
| Nav click to new URL, /registry | 3,708 ms | 51 ms |
| Token page header (first visit) | with the curve, blocked | 0.8 to 1.3 s, curve streams after |
| Token page repeat visit within 60 s | about 820 ms | 37 to 43 ms |
| Lower registry row click to new URL | 250 to 850 ms | 87 to 117 ms once prefetch is done (about 4 s after load) |
| Landing hero showing $000,000 | 2.7 s to 10.8 s | never |

Changes:
- `/accuracy` and `/registry` have a `loading.tsx`, and a route progress bar starts on every internal click.
- Token links on accuracy and registry are Next links.
- New `GET /v1/token/{mint}` lets the token header stream before the exit curve, pools and holders, which load in their own Suspense blocks.
- The hero renders the real paper value from the server, and its count up no longer waits for GSAP.
- `experimental.staleTimes.dynamic = 60` keeps visited dynamic pages in the client router cache for a minute. The 60 second data cache was already shared on Vercel: repeat server renders were about 820 ms, against 2.1 to 2.6 s the first time. The remaining cost was the round trip to the function, which the client cache removes.
- The registry and accuracy pages prefetch every token route while idle, as AUTO prefetches down to `loading.tsx`, so no exit data is fetched. `router.prefetch` defaults to FULL, so the kind is set explicitly.
- CI installs the Playwright browser, and the e2e suite runs and passes in CI.

Limits:
- A row clicked within about 4 seconds of opening the registry may still wait 300 to 400 ms for its prefetch.
- A first visit to a token by anyone still pays the API time, about 1.6 to 2.6 s for the curve.

## Phase 2, Sub step A: more samples, 2026-12-18

Done:
- Calibration runs inside the worker every `CALIBRATION_INTERVAL_SECONDS` when `CALIBRATION_ENABLED=true`. The default interval is 1800 seconds and the minimum is 300.
- It samples up to `CALIBRATION_MAX_TOKENS` tracked mints per run (default 40). It rotates through the set, never-sampled first and then oldest first, and skips stablecoins.
- Each token gets a fresh CoinGecko snapshot that bypasses the 15 minute cache, then Jupiter quotes at 100, 1,000, 5,000, 25,000 and 100,000 dollars.
- Every sample stores the main pool, the deepest by USD reserve, with its address and CoinGecko DEX id (migration 0005).
- Backoff:
  - Jupiter: 429 and 5xx back off with Retry-After or doubling from one second, capped at 30 s.
  - CoinGecko: keeps the existing budgeted client's backoff.
- Each run logs one `calibration:` line with the tokens, the samples and the CoinGecko and Jupiter calls used.

First scheduled-code pass, run by hand with 60 tokens allowed:
- 51 tracked tokens tried, 50 sampled.
- 237 accepted samples and 0 rejected.
- 102 CoinGecko calls and 256 Jupiter calls, with 1 Jupiter 429 recovered by backoff. The pass took 324 s.

Scoreboard after the pass (all accepted samples, both passes):

| Bucket | Samples | Median bps | p90 bps |
|---|---|---|---|
| All | 509 | 89 | 1,522 |
| $100 | 139 | 38 | 158 |
| $1,000 | 138 | 67 | 410 |
| $5,000 | 53 | 280 | 1,769 |
| $10,000 (old passes only) | 86 | 150 | 2,003 |
| $25,000 | 50 | 271 | 5,500 |
| $100,000 | 43 | 659 | 10,516 |

The median rose from 63 to 89 bps because the new large sizes are much harder for the constant product model. The tracked set is 51 mints, so reaching 2,000 samples takes about seven more passes. On Railway at the default settings that is under four hours.

## Phase 2, Sub step B: where the error is, 2026-12-18

`GET /v1/accuracy/breakdown` and `pnpm accuracy:breakdown` report median and p90 absolute error by venue, pool type and size. They also report the median signed error, which shows whether the engine is above or below the quote.

The venue is the main pool's CoinGecko DEX id when the sample recorded one, otherwise Jupiter's route label. Pool types were checked against the owner program of live pools:
- **Concentrated:** `orca` (Whirlpool), `raydium-clmm`, `meteora` (DLMM), `meteora-dlmm-pro`, `pancakeswap-v3-solana`.
- **Constant product:** `raydium` (AMM v4 and CPMM), `pumpswap`, `meteora-damm-v2`.
- **Bonding curve:** `pump-fun`, `meteora-dbc`, `raydium-launchlab`.
- **Other:** `defituna`, `hadron` and unknown labels; not classified without reading their code.

Results on 880 accepted samples, 623 with a recorded main pool (median 101 bps, p90 1,821 bps):

| Pool type | Samples | Median bps | p90 bps |
|---|---|---|---|
| Constant product | 854 | 103 | 1,829 |
| Concentrated | 21 | 89 | 1,309 |
| Other | 5 | 17 | 32 |

| Size | Samples | Median bps | p90 bps |
|---|---|---|---|
| $100 | 217 | 38 | 158 |
| $1,000 | 215 | 76 | 436 |
| $5,000 | 130 | 126 | 1,780 |
| $10,000 | 86 | 150 | 2,003 |
| $25,000 | 124 | 271 | 6,040 |
| $100,000 | 108 | 659 | 10,802 |

| Main pool or route | Samples | Median bps | p90 bps |
|---|---|---|---|
| pumpswap | 383 | 379 | 4,950 |
| raydium | 240 | 25 | 261 |
| Pump.fun Amm (route) | 144 | 128 | 1,323 |
| Raydium (route) | 85 | 37 | 68 |
| Meteora DLMM (route) | 19 | 101 | 3,596 |

Median signed error on constant product pools, from a local run on 780 of these samples:

| Size | Median signed bps |
|---|---|
| $100 | +17 |
| $1,000 | +48 |
| $5,000 | +100 |
| $10,000 | +101 |
| $25,000 | +261 |
| $100,000 | +659 |

The engine is above the quote almost every time, and by more as size grows. That points to overstated depth, not wrong curve math.

The largest error source is constant product, specifically PumpSwap main pools at large sizes. Concentrated pools hold 21 samples, too few to rank yet.

The cause found so far: CoinGecko lists every pool that holds a token, including launch curves of other tokens quoted in it. For JIMMY, 12 `pump-fun` pools such as "APED / JIMMY" hold about 78K of the 115K dollars of listed liquidity. Selling JIMMY into them buys APED, not dollars, but the engine counted them as exit depth.

Next: count only SOL, USDC and USDT pairs as depth, and score the change against the old model on the same quotes before keeping it. The concentrated pool simulations follow.

## Phase 2, Sub steps C and D: modelling the real pools, 2026-12-19

Each change was scored against the previous model on the same Jupiter quotes. Every sample stores both estimates. The figures below are accepted samples, with median and p90 absolute error in bps.

| Model | What it does | Samples | Median, new against old | p90, new against old |
|---|---|---|---|---|
| v2 exit pairs | counts only pools that pay out SOL, USDC or USDT; v1 also counted launch curves of other tokens quoted in the token | 1,181 | 80 against 144 | 738 against 2,246 |
| v3 onchain CLMM | Orca Whirlpool, Raydium CLMM and Meteora DLMM simulated on live ticks and bins | 703 | 55 against 69 | 532 against 639 |
| v4 onchain pools | adds PumpSwap on live effective reserves and market cap fee tier (20 + 5 + 80 bps on the recorded pool, not a flat 30) | 129 | 30 against 95 | 580 against 792 |

v4 by size:

| Size | Median bps | p90 bps |
|---|---|---|
| $100 | 15 | 70 |
| $1,000 | 23 | 119 |
| $5,000 | 41 | 568 |
| $25,000 | 45 | 1,607 |
| $100,000 | 76 | 926 |

The p90 at $25,000 is a small-sample figure.

The full scoreboard mixes all models: 2,893 accepted samples, median 73 bps, p90 1,056 bps.

`crates/clmm` holds the decoders, written from each protocol's open source program, SDK and IDL. Each sell simulation reproduces recorded direct Jupiter quotes to 0.00 bps on real mainnet fixtures:

| Pool | Fixture slot | Quotes reproduced |
|---|---|---|
| Whirlpool | 482,950,075 | 1, 100 and 1,000 SOL |
| Raydium CLMM | 482,955,110 | 100, 300 and 1,000 SOL |
| Meteora DLMM | 482,955,930 | 30, 100 and 300 SOL |
| PumpSwap | 483,443,967 | three sizes |

How it runs:
- Account reads are cached in Redis for 10 s.
- Pools load concurrently, capped at 3 s each, so quotes stay within the 15 s rule.
- Any pool that cannot be decoded falls back to the constant product curve, and the reason is logged.
- The API token exit uses the same models.

Open items:
- v4 has only 129 samples; the worker needs `CALIBRATION_ENABLED=true`, `JUPITER_API_KEY` and `SOLANA_RPC_URL` on Railway to keep adding them.
- Limit orders in Raydium CLMM and DLMM are not modelled, so those estimates err low.
- The Raydium dynamic fee is taken at swap start.
- Wallet valuation still uses exit pairs on the constant product curve.
- `/accuracy` screenshots for this change were not taken.

## Phase 2 done, 2026-12-19

Live numbers from the production API, taken 19 Dec 2026 at 21:50 UTC:

| Model | Samples | Median bps | p90 bps |
|---|---|---|---|
| v2 exit pairs | 1,181 | 80 | 738 |
| v3 onchain CLMM | 703 | 55 | 532 |
| v4 onchain pools | 1,261 | 32 | 453 |
| All models | 4,020 | 52 | 782 |

On the same 1,261 quotes, v2 scored 69 and 669 bps against 32 and 453 bps for v4.

Goals:
- Over 2,000 samples: met.
- Median under 50 bps: met by v4 (32 bps). The all models figure, at 52 bps, still includes the older models.
- p90 published: yes.

Calibration runs in production: the latest sample was written at 21:50 UTC on 19 Dec.

Left:
- Wallet valuation still uses v2 (exit pairs on the constant product curve), not the onchain models.
- A cold token page waits up to 3 s longer while pool accounts load; repeats within 10 s are cached.
- Limit orders in Raydium CLMM and Meteora DLMM are not modelled, so those estimates err low.
- The Raydium dynamic fee is taken at swap start.
- `/v1/accuracy` returns every sample in `samples_detail` (up to 10,000 rows, about 826 KB at 3,561 samples). The web fetch now has 25 s, but the response keeps growing.

## Phase 2 close, 2026-12-22

- v4-onchain-pools is the live model for token payslips, the exit simulator and now wallet payslips. v2 and v3 remain in the data for comparison only.
- `/v1/accuracy` reports `live_model` beside the all models figures, and scores every accepted sample. It used to read only the latest 10,000.
- `/v1/accuracy/breakdown` adds a scoreboard by venue (Orca, Raydium CLMM, Meteora DLMM, PumpSwap, Other) and size range. Groups under 20 samples carry no median or p90.

Live numbers at 01:44 UTC on 22 Dec 2026:

| Scope | Samples | Median bps | p90 bps |
|---|---|---|---|
| v4 | 21,065 | 34 | 463 |
| v2 on the same quotes | 21,065 | 74 | 740 |
| All models | 23,829 | 36 | 539 |

Health check, 22 Dec 2026:
- **Keeper:** state ok, not stale, last cycle 01:39 UTC with 0 failed, 2.88 SOL. All 51 tokens' latest attempts are confirmed. The full attempt history for the last 7 days is not exposed by the API, so earlier failed attempts were not counted.
- **Calibration:** runs on Railway every 30 minutes. There were 53 runs in the last 2 days, 28 to 30 minutes apart.
- **Dependencies and secrets:** `pnpm audit` reports no known vulnerabilities, and gitleaks finds no leaks across the full history. CI is green.

Big items left:
- **Two hop exits.** Tokens whose only SOL or dollar pools are near empty DLMM pools are estimated near zero (773 samples, median 9,585 bps), because Jupiter exits them through another liquid token.
- **CoinGecko `meteora` covers more than DLMM.** The id also includes Meteora DAMM v1 pools (program `Eo7Wj...`). Those fall back to the constant product curve.
- **Wallet payslip speed.** Wallet valuation now loads pool accounts too, which can lengthen wallet payslips, within each holding's 5 s budget.
- **Unchanged from the last pass:** limit orders are not modelled, and `samples_detail` returns every sample, so the response keeps growing.

## Phase 2 leftovers and Phase 3 code, 2026-12-22

Phase 2 leftovers:
- **Empty pools are dropped.**
  - A simulated pool that pays back less than half of a 10 dollar sale counts as no depth, whatever CoinGecko lists.
  - The API lists each dropped pool and its reason in `dropped_pools`, and calibration logs them.
- **Two hop exits.**
  - When a token's deepest supported pool into another token is deeper than all its direct SOL, USDC and USDT pools together, the engine adds that route: token to that token, then that token's deepest supported exit pool, both simulated on their accounts.
  - Payslips mark it with `exit_route` and `two_hop_route`, and the site shows "Two hop exit".
  - On XMAS the estimate went from about zero to within 11 bps of Jupiter at 100 dollars and 4 bps at 1,000 dollars.
- **Accuracy endpoint.**
  - Size ranges include their upper edge.
  - `samples_detail` comes in pages (200 by default, cursor `before`), which takes the response from about 826 KB to 57 KB.
  - The breakdown takes `since`.
- **Keeper attempts.** Every attempt was already stored per mint and cycle. `/health` and `/v1/registry` now report the last 7 days, shown on the registry page.

Numbers from the production API at 02:20 UTC:

| Scope | Samples | Median bps | p90 bps |
|---|---|---|---|
| v4, all samples | 22,330 | 34 | 458 |
| v4 since two hop exits (02:05:50 UTC) | 813 | 31 | 385 |
| Meteora DLMM since two hop exits | 39 | 17 | 125 |
| Meteora DLMM, all v4 samples | 831 | 9,576 | 10,000 |

The Meteora DLMM drop comes from the change; the all samples row still carries the old misses.

Wallet payslip time on 5 public wallets, cold, production:
- Before: 3.29, 3.11, 3.36, 2.18 and 2.56 s.
- After: 2.87, 2.77, 3.50, 2.17 and 2.65 s.
- None of the five held a token that needed a two hop route.

Keeper, last 7 days: 16,627 confirmed, 0 failed.

Phase 3 code:
- **Strict mint.** A mainnet build only compiles with `strict-mint`. `scripts/check-mainnet-strict.sh` proves it, and CI runs the script. A fake mint is rejected by the unit test and the Anchor test.
- **Update checks.**
  - Every update check now lives in one pure `check_update`.
  - It also refuses a zero or negative `updated_unix`, and a timestamp older than the stored one (new error codes 6010 and 6011, appended).
  - 3 property tests run 20,000 cases each.
  - The fuzz target `check_update` ran 15,128,888 inputs in 61 s with no failure.
  - The Anchor suite passes 11 of 11 in both builds. One vault test was rewritten, because it relied on backdating a stored timestamp.
- **Mainnet plan.** `docs/MAINNET.md` has the measured cost: 0.517 SOL with exact sizing, or 1.034 SOL with upgrade headroom, plus about 199 write transactions. It also covers the Squads steps for both authorities and a reviewer checklist. Nothing was run.

Needs James:
- The devnet program still runs the old checks; upgrading it needs the upgrade authority, devnet only.
- A mainnet deploy at the current program id needs the lost program keypair, or a decision on a new id.
- The Squads multisig members.

## Devnet upgrade, 2026-12-22

- **CI:** the run on `d7181e4` passed: rust, security and web.
- **Upgrade:**
  - `depth_registry` on devnet (`4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ`) was upgraded to the build of `d7181e4` with the devnet upgrade authority `3mKhPedngVXxE6t9Gox6xgkigu2w2WutqVVKSd7kRpeH`.
  - Signature: `nsU1HYSdexdN1t6jAYr2vHbfQZHwjPYMxwFeJKwMxCXNwzvaMjB6Np8o5bNnQ9kKj4LEXU3PiHNfR2oju2SoUXM`, slot 535,712,616, block time 02:26:01 UTC.
  - Build: devnet mode (strict-mint off), platform tools v1.57, SBPF v3, 199,664 bytes, sha256 starting `1c6dbce3900d87ae`. A dump of the deployed program has the same hash.
  - The authority is unchanged. The authority wallet's devnet balance went from 2.880780 to 2.882906 SOL: the smaller program data refunded rent beyond the fees.
- **Keeper after the upgrade:**
  - The 02:29:51 UTC cycle tracked 51 tokens, wrote 2 that changed, skipped 49 unchanged ones, and had 0 failures.
  - All 51 tokens' latest attempts are confirmed, and all 51 TokenDepth accounts decode.
  - Every stored `updated_unix` is positive and not in the future, so the next write for each passes `OlderTimestamp` (6010) and `InvalidTimestamp` (6011).
  - Last 7 days: 16,651 confirmed, 0 failed.
- **Error names:** the keeper now records rejected updates with the program error name, for example `OlderTimestamp, 6010`. The SDK IDL already lists both new codes, and the SDK has no separate error map.
- **Push gate:** `scripts/pre-push-check.sh` runs format, clippy, every test, the strict mint check and gitleaks. `.githooks/pre-push` runs it before every push; enable it with `git config core.hooksPath .githooks`. Any failure stops the push: a deliberately failing test made the hook exit 101, and an unformatted commit was refused.
