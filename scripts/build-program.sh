#!/usr/bin/env bash
# Builds depth_registry with a fixed toolchain so artifacts stay reproducible.
#
# Usage: scripts/build-program.sh <localnet|devnet|mainnet>
#
#   localnet  strict-mint on (default features). Used by the strict Anchor test run.
#   devnet    strict-mint off. The devnet registry mirrors mainnet mint addresses, which
#             do not exist on devnet, so the mint owner check cannot apply there.
#   mainnet   strict-mint on plus the mainnet feature. The program refuses to compile a
#             mainnet build without strict-mint, and this script offers no way to drop it.
#
# Anchor CLI 1.2.2 needs platform tools v1.57 and SBPF v3.
# Devnet has SIMD-0500 active (B8JJXCy5amZyWG9r7EnUYLwzXSXTxG7GZ1qZ1qggo83g), which blocks
# deployment of SBPF v0, v1 and v2 programs. Use the Solana 4.x CLI to read feature status;
# the 3.1.x CLI reports stale gates.
set -euo pipefail

PLATFORM_TOOLS_VERSION="v1.57"
SBPF_ARCH="v3"
EXPECTED_E_FLAGS="3"
PROGRAM_ID="4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ"
ARTIFACT="target/deploy/depth_registry.so"
MODE_FILE="target/deploy/depth_registry.mode"

cluster="${1:-}"
case "$cluster" in
  localnet) cargo_args=(); strict_mint="true" ;;
  devnet) cargo_args=(--no-default-features); strict_mint="false" ;;
  mainnet) cargo_args=(--features mainnet); strict_mint="true" ;;
  *)
    echo "Usage: $0 <localnet|devnet|mainnet>" >&2
    exit 2
    ;;
esac

cd "$(dirname "$0")/.."

anchor_version="$(anchor --version | awk '{print $2}')"
if [ "$anchor_version" != "1.2.2" ]; then
  echo "Expected anchor-cli 1.2.2, found $anchor_version" >&2
  exit 1
fi

# Remove the previous artifacts so a cached build for another mode can never be reused.
rm -f "$ARTIFACT" "$MODE_FILE" target/deploy/guarded_vault.so
NO_DNA=1 anchor build --tools-version "$PLATFORM_TOOLS_VERSION" --arch "$SBPF_ARCH" -- ${cargo_args[@]+"${cargo_args[@]}"}

# The program keypair must never be regenerated. Fail if it drifts.
keypair_id="$(solana-keygen pubkey target/deploy/depth_registry-keypair.json)"
if [ "$keypair_id" != "$PROGRAM_ID" ]; then
  echo "Program keypair id $keypair_id does not match $PROGRAM_ID" >&2
  exit 1
fi

# ELF e_flags at byte 48 holds the SBPF version.
sbpf_flags="$(od -An -t u4 -j 48 -N 4 "$ARTIFACT" | tr -d ' ')"
if [ "$sbpf_flags" != "$EXPECTED_E_FLAGS" ]; then
  echo "Expected SBPF $SBPF_ARCH artifact, found e_flags $sbpf_flags" >&2
  exit 1
fi

printf 'cluster=%s\nstrict_mint=%s\n' "$cluster" "$strict_mint" > "$MODE_FILE"
echo "Built depth_registry for $cluster: platform tools $PLATFORM_TOOLS_VERSION, SBPF $SBPF_ARCH, strict_mint=$strict_mint, program id $PROGRAM_ID"
