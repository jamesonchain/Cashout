# depth_registry security review

Review scope: `programs/depth_registry/src/lib.rs` and the Anchor account layout.

## Checks

Signer checks use Anchor `Signer` accounts. `Config.has_one = authority` is applied to both depth writes and authority rotation, so a caller cannot substitute a different signer.

The config PDA is constrained by the `config` seed and its stored bump. Each depth PDA is constrained by `depth` plus the supplied mint public key. The handler also stores the mint and rejects any later mismatch.

The supplied mint is an unchecked account because the registry only needs its public key. The handler still requires its owner to be either the SPL Token program or Token 2022. The registry does not read arbitrary mint bytes.

Haircuts are bounded to 10,000 basis points, checked in nondecreasing order, and confidence is bounded to 100. Spot price must be positive. Updated slots cannot move backwards. Version increments use checked arithmetic.

Account sizes use Anchor `InitSpace`, include the discriminator space, and include the stored bump. `init_if_needed` is used only for the depth PDA. Existing accounts are not reinitialized: the handler preserves the stored mint, rejects older slots, and increments the existing version.

## Residual risks

The program records keeper supplied observations. It does not independently verify CoinGecko or Jupiter data. The authority key remains the trust boundary and must be held outside the repository. Deployment and upgrade authority handling are intentionally operational tasks, not program logic.

Runtime tests must run through the current Anchor test runner before deployment. Devnet deployment must use a funded devnet wallet and must never reuse a production keypair.
