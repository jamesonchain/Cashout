# Progress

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

Worst tokens by maximum size error: the-callooor 7347 bps, delia 3704 bps, dacitycoin 3596 bps, jimmy-rustles 2920 bps, fitgirl-repacks 2076 bps. The pattern is consistent with thin or rapidly moving long-tail liquidity and the engine's indexed depth approximation diverging from Jupiter's route at larger sizes.

Next: build the public API's remaining token, wallet, discovery, and registry endpoints.

## Stage 4

Done: Axum API service with structured errors, strict base58 Solana key validation, bounded `size_usd` validation, live `/v1/token/{mint}/exit`, `/v1/token/{mint}/curve`, `/v1/token/{mint}/stream`, `/v1/wallet/{address}`, `/v1/accuracy`, `/v1/discovery`, `/v1/registry`, `/healthz`, and `/docs` routes. Token exit was smoke tested against live CoinGecko pool data. The token stream polls CoinGecko every five seconds and emits only upstream data. Requests have a per IP 120 per minute limit and structured tracing logs. The wallet route validates the address and returns an explicit Stage 5 not implemented response so no holdings are fabricated.

Next: implement the Stage 5 Helius DAS wallet payslip and replace the wallet boundary response with real holdings.

Decision: keep the web app dependency light in the first commit. Heavy visualization and motion packages will be added with the product pages that need them.
