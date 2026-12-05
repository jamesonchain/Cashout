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
