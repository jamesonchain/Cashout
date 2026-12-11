# depth_registry security review

Review scope: `programs/depth_registry/src/lib.rs` and the Anchor account layout.

## Checks

Signer checks use Anchor `Signer` accounts. `Config.has_one = authority` is applied to both depth writes and authority rotation, so a caller cannot substitute a different signer.

The config PDA is constrained by the `config` seed and its stored bump. Each depth PDA is constrained by `depth` plus the supplied mint public key. The handler also stores the mint and rejects any later mismatch.

The supplied mint is an unchecked account because the registry only needs its public key. The registry does not read arbitrary mint bytes. The depth PDA is always derived from the mint address.

## Mint owner check and clusters

The `strict-mint` Cargo feature is on by default. With it on, `upsert_depth` requires the mint account to be owned by the SPL Token program or Token 2022 and fails with `InvalidMintOwner` otherwise.

Mainnet enforces the check. `scripts/build-program.sh mainnet` builds with `strict-mint` and the `mainnet` feature, and the program has a `compile_error!` that refuses any build with `mainnet` set and `strict-mint` off. The script has no option to drop the check for mainnet.

Devnet mirrors mainnet mints without the owner check. Cashout tracks mainnet tokens and the devnet registry stores their real mainnet depth data under the mainnet mint addresses. Those mint accounts do not exist on devnet, so the owner check cannot pass there. `scripts/build-program.sh devnet` builds with `--no-default-features`, which turns `strict-mint` off. The authority check, PDA seeds, curve bounds, slot ordering and version checks still apply. On devnet the registry therefore trusts the authority to supply real mint addresses; a devnet account is not evidence that its address is a token mint.

The build script writes `target/deploy/depth_registry.mode` with the cluster and strict mint setting of the last build, and it deletes the previous artifact first, so a build for one cluster is never reused for another. `pnpm anchor:test` runs the Anchor suite against both builds: the strict build must reject a mint that no token program owns, and the devnet build must accept it and store the address.

`TokenDepth.version` is a `u64`. It was a `u8`, which would have stopped each account from accepting updates after 255 writes, about 21 hours at the five minute keeper interval. The change was made before any `TokenDepth` account existed.

Haircuts are bounded to 10,000 basis points, checked in nondecreasing order, and confidence is bounded to 100. Spot price must be positive. Updated slots cannot move backwards. Version increments use checked arithmetic.

Account sizes use Anchor `InitSpace`, include the discriminator space, and include the stored bump. `init_if_needed` is used only for the depth PDA. Existing accounts are not reinitialized: the handler preserves the stored mint, rejects older slots, and increments the existing version.

## Residual risks

The program records keeper supplied observations. It does not independently verify CoinGecko or Jupiter data. The authority key remains the trust boundary and must be held outside the repository. Deployment and upgrade authority handling are intentionally operational tasks, not program logic.

Runtime tests must run through the current Anchor test runner before deployment. Devnet deployment must use a funded devnet wallet and must never reuse a production keypair.

# guarded_vault security notes

Program `8fsdWKy1xWfNoyhQdTeqevhWPiHM4dHq9BrF1JZXpdo7` on devnet. `deposit` reads the depth account through constraints, not trust: the account must be the depth_registry PDA for the vault's mint (`seeds::program = depth_registry::ID`) and owned by depth_registry, and it is decoded with the registry's own `TokenDepth` type, which checks the discriminator. It rejects depth older than the vault's `max_depth_age_secs`, a depth account for another mint, and decimals that differ from the mint account when the mint exists on the cluster. Paper value is `amount * spot_price_micro_usd / 10^decimals` in u128 with checked arithmetic; a deposit whose paper value exceeds `max_clean_exit_usd` fails with `DepositTooLarge`.

Limits, stated plainly: the vault keeps a ledger of positions and does not take custody of tokens, because the devnet registry mirrors mainnet mints that do not exist on devnet. When the mint is absent the caller supplies decimals, so on devnet the paper value trusts that input; where the mint exists, decimals are checked against it. The guard is per deposit, not per position, so several deposits can together exceed the clean exit. A mainnet version should transfer tokens in the same instruction and cap the position total.
