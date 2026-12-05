# Progress

## Stage 0
Done: monorepo scaffold, Next.js app shell, Rust workspace, environment template, Docker Compose, CI, MIT license, and initial product identity.

## Stage 1

Done: official CoinGecko endpoint contracts verified, one real Solana token info fixture captured, typed Rust token, token info, pool, and liquidity event models, a 400 calls per minute token bucket, Redis caching with in-memory fallback, endpoint TTLs, retry handling, request coalescing, and the first Postgres migration for tokens, pool snapshots, liquidity events, accuracy samples, and registry updates.

Next: build the exit engine from these typed snapshots and document the estimate formulas.

## Stage 2

Done: constant product and effective depth models, 200 slice routing, stuck value limit, clean exit limit, reconciled three line deductions, 40 point exit curve, slow exit estimate, confidence score, risk flags, property tests, and methodology with known limits.

Next: add the daily Jupiter calibration job and accuracy metrics.

## Stage 3 in progress

Done: official Jupiter quote contract verified, typed quote client at the current V1 endpoint, raw amount and API key handling, basis point error calculation, median and p90 summaries, and guarded depth multiplier smoothing with tests.

Next: connect the worker to CoinGecko megafilter sampling, fresh uncached snapshots, 15 second snapshot to quote rejection, persistence, and API exposure.

Decision: keep the web app dependency light in the first commit. Heavy visualization and motion packages will be added with the product pages that need them.
