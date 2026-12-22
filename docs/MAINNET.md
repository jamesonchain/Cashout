# depth_registry on mainnet

This is a plan. Nothing on this page has been run against mainnet. Each step that sends a transaction needs James's go ahead, and the reviewer checklist at the bottom must be signed off first.

## What gets deployed

- **The program:** `programs/depth_registry`, built with the `mainnet` feature.
  - A mainnet build compiles only with `strict-mint` on. `scripts/check-mainnet-strict.sh` proves it, and CI runs that script on every push.
  - With `strict-mint`, `upsert_depth` accepts only mints owned by SPL Token or Token 2022.
- **The Config account:** created once by `initialize_config`. It holds the authority allowed to write depth.
- **One TokenDepth account per tracked mint:** the keeper creates each on its first write.

`guarded_vault` is a demo and is not part of the mainnet plan.

## Cost, measured 22 Dec 2026

Sizes come from a local `mainnet` build (`anchor build -p depth_registry -- --features mainnet`, platform tools v1.57, SBPF v3). Rent figures come from `solana rent -u mainnet-beta`, which only reads.

| Item | Size | SOL |
|---|---|---|
| Program data, exact size (program bytes plus 45) | 200,485 bytes | 0.516578 |
| Program data with room to double the program on upgrade (`--max-len 400880`) | 400,925 bytes | 1.032711 |
| Program account | 36 bytes | 0.000422 |
| Config account (8 + 32 + 1) | 41 bytes | 0.000435 |
| One TokenDepth account (8 + 84) | 92 bytes | 0.000567 |
| Buffer writes | about 199 transactions | about 0.001 at the 5,000 lamport base fee, plus any priority fee |

The deploy also needs the deployer to hold the program data rent while the buffer is written. It is moved into the program data account, not lost.

- Required with exact sizing: 0.516578 + 0.000422 + 0.000435 = **0.517436 SOL**, plus fees.
- Required with upgrade headroom: 1.032711 + 0.000422 + 0.000435 = **1.033569 SOL**, plus fees.
- Keeper rent: 100 tracked mints add 0.0567 SOL, paid by the keeper wallet on first writes.
- Keeper running cost: about 8 updates per transaction at the base fee. Recheck the priority fee on the day.

## Before deploying

1. **Program id.**
   - The devnet program id is `4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ`.
   - Its keypair is no longer on the development machine, so a mainnet deploy to the same id needs that keypair restored from a backup.
   - The alternative is a new mainnet id with a new `declare_id!`. That is a decision for James; never regenerate the devnet keypair.
2. **Verified build.** Build with `solana-verify build` in Docker so anyone can match the deployed bytes to this repository. Record the commit and the hash.
3. **Tests.** Run the full test set on that commit:
   - `cargo test -p depth_registry` (unit and property tests);
   - `pnpm anchor:test`, or the local validator run when the keypair is missing;
   - `bash scripts/check-mainnet-strict.sh`;
   - the fuzz target, for at least ten minutes: `cd programs/depth_registry && cargo +nightly fuzz run check_update -- -max_total_time=600`.
4. **Funding.** Fund a fresh deployer wallet with 1.05 SOL. That covers the upgrade headroom case and fees. No other funds belong in this wallet.

## Deploy steps (not run)

```sh
solana-verify build --library-name depth_registry -- --features mainnet
solana program deploy -u mainnet-beta \
  --program-id <program keypair> \
  --max-len 400880 \
  --with-compute-unit-price <micro lamports> \
  target/deploy/depth_registry.so
solana-verify verify-from-repo -u mainnet-beta --program-id <program id> https://github.com/jamesonchain/Cashout --commit-hash <commit> --library-name depth_registry
```

Then call `initialize_config` once, from the wallet that should first hold the depth authority.

## Squads multisig for both authorities (not run)

Two authorities matter:
- **The upgrade authority:** who can replace the program.
- **The Config authority:** who can write depth and rotate itself.

Both should move to a Squads v4 multisig vault.

1. Create a Squads v4 multisig with at least 2 of 3 members on separate hardware wallets. Note the vault address; that is the authority, not the multisig account.
2. Move the upgrade authority:
   ```sh
   solana program set-upgrade-authority -u mainnet-beta <program id> \
     --new-upgrade-authority <squads vault> --skip-new-upgrade-authority-signer-check
   ```
   Check with `solana program show <program id>`: the authority must read as the vault.
3. Move the Config authority:
   - The current authority calls `set_authority(new_authority = <squads vault>)`.
   - Read the Config account back and check that the authority field is the vault.
   - From then on, depth writes are proposed and approved in Squads, or delegated to a keeper key through a later program change.
4. Run every later upgrade as a Squads proposal:
   - write a buffer with `solana program write-buffer`;
   - set its authority to the vault;
   - propose the upgrade in Squads;
   - each signer checks the buffer hash against a verified build before approving.

## Reviewer checklist

A second engineer signs off each line before any mainnet transaction:

- [ ] The commit to deploy is tagged, and CI is green on it: tests, clippy, the strict mint check and the security job.
- [ ] `programs/depth_registry/src/lib.rs` has been read in full, with special attention to `check_update`, `validate_mint_owner`, `set_authority` and the account constraints in `UpsertDepth`.
- [ ] The build uses `--features mainnet`; the strict mint script passes.
- [ ] Property tests and at least ten minutes of fuzzing ran on the tagged commit, with no failures.
- [ ] The verified build hash matches the deployed program, and the program id is the one James approved.
- [ ] `--max-len` leaves room for upgrades, and the deployer wallet holds only the deploy budget.
- [ ] After the deploy, the upgrade authority and the Config authority both read as the Squads vault.
- [ ] Nobody holds a single key that can upgrade the program or write depth alone, unless that is recorded as a deliberate keeper exception.
- [ ] The keeper's mainnet RPC, key storage and balance alarm are configured, and `/health` reports the keeper's 7 day counts.
