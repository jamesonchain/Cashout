# Cashout methodology

Cashout results are estimates, not executable quotes and not financial advice.

## Inputs

The engine takes a token spot price, a USD position size, and the latest CoinGecko Onchain pool snapshots. Each snapshot provides reserve value, pool fee, 24 hour volume, and a calibrated effective depth factor.

## Pool model

For a constant product pool, the token side depth is `V = reserve_usd / 2`. Selling `d` USD with fee `f` produces:

`out = V * d * (1 - f) / (V + d * (1 - f))`

The price impact rate is `d / (V + d)`. Concentrated liquidity pools use the same approximation with `V_eff = k_dex * V`, where `k_dex` is clamped to 0.5 through 6.0 and learned by calibration in a later stage.

Cashout routes the sale in 200 equal slices. Each slice goes to the pool with the best marginal output.

## Payslip deductions

The paper value is the requested USD size. The sellable limit is the size where the blended net rate falls to 10 percent of spot. Anything above that limit is `stuck_usd` and contributes zero to take home.

For the sellable portion, `fees_usd` is the difference between gross output without fees and net output. `price_impact_usd` is sellable paper value minus gross output before fees. The three deductions always sum to paper value minus take home value.

`max_clean_exit_usd` is the largest size whose haircut is at or below 2 percent.

The slow exit estimate uses no more than 10 percent of hourly indexed volume per hour and assumes liquidity recovers between slices. This is an assumption, not a guarantee.

## Known limits

- Concentrated liquidity is approximated with an effective depth multiplier.
- CoinGecko does not index every pool or venue.
- Liquidity can move between snapshots.
- A Jupiter quote can differ because it uses current routing state while Cashout uses indexed snapshots.
- SOL and stablecoin wallet holdings use the product rule of zero haircut; this is a display rule, not a claim about execution risk.

## Risk flags

Flags sit beside the estimate. They never change the deduction numbers. Thresholds live in `services/api/src/market.rs`.

| Flag | Rule |
|---|---|
| Thin pool | Total indexed liquidity across the token's pools is below 50,000 USD. |
| Single pool dependence | The deepest pool holds at least 80 percent of indexed liquidity. |
| Churn | 24 hour volume across pools is more than five times total liquidity. |
| Young pool | The deepest pool was created less than 72 hours ago, from CoinGecko `pool_created_at`. |
| Holder concentration | The top ten holders hold more than 50 percent, from CoinGecko holder distribution. Unknown when CoinGecko returns no distribution. |
| Mint or freeze authority | The mint account on Solana mainnet, or CoinGecko token info, shows an active authority. |
| Tokenized stock | A CoinGecko category on the token contains the word stock. Authorities are expected for these tokens and the UI says so. |
| LP removed in 24 hours | Reported as unknown. CoinGecko answers "Liquidity events are not tracked for this network or DEX" for the Solana pools checked on 2026-12-08, so no number is shown rather than a guessed zero. |

## Simulator curve

The token response carries 64 log spaced sizes from 10 USD to three times total indexed liquidity, each with its own stuck value, pool fees and price impact, so the client can interpolate any slider position without another request. `largest_clean_exit_usd` is the largest sale that keeps at least 98 percent of spot regardless of the requested size; `max_clean_exit_usd` remains capped by the requested size.
