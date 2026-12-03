# Progress

## Stage 0
Done: monorepo scaffold, Next.js app shell, Rust workspace, environment template, Docker Compose, CI, MIT license, and initial product identity.

## Stage 1 in progress

Done: official CoinGecko endpoint contracts verified, one real Solana token info fixture captured, typed Rust token and token info models, 400 calls per minute token bucket, and the first Postgres migration for tokens, pool snapshots, liquidity events, accuracy samples, and registry updates.

Next: add the Redis cache with endpoint TTLs, request coalescing, pool and liquidity event typed resources, and retry behavior before closing Stage 1.

Decision: keep the web app dependency light in the first commit. Heavy visualization and motion packages will be added with the product pages that need them.
