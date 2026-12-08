#!/usr/bin/env bash
# Builds depth_registry with a fixed toolchain so devnet artifacts stay reproducible.
# Anchor CLI 1.2.2 needs platform tools v1.57.
# SBPF v0 is used because the SBPF v3 deployment feature gate
# (BUwGLeF3Lxyfv1J1wY8biFHBB2hrk2QhbNftQf3VV3cC) is inactive on devnet as of 2026-12-08.
# Check `solana feature status --url devnet` before moving to v3.
set -euo pipefail

PLATFORM_TOOLS_VERSION="v1.57"
SBPF_ARCH="v0"
EXPECTED_E_FLAGS="0"
PROGRAM_ID="4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ"

cd "$(dirname "$0")/.."

anchor_version="$(anchor --version | awk '{print $2}')"
if [ "$anchor_version" != "1.2.2" ]; then
  echo "Expected anchor-cli 1.2.2, found $anchor_version" >&2
  exit 1
fi

NO_DNA=1 anchor build --tools-version "$PLATFORM_TOOLS_VERSION" --arch "$SBPF_ARCH"

# The program keypair must never be regenerated. Fail if it drifts.
keypair_id="$(solana-keygen pubkey target/deploy/depth_registry-keypair.json)"
if [ "$keypair_id" != "$PROGRAM_ID" ]; then
  echo "Program keypair id $keypair_id does not match $PROGRAM_ID" >&2
  exit 1
fi

# ELF e_flags at byte 48 holds the SBPF version.
sbpf_flags="$(od -An -t u4 -j 48 -N 4 target/deploy/depth_registry.so | tr -d ' ')"
if [ "$sbpf_flags" != "$EXPECTED_E_FLAGS" ]; then
  echo "Expected SBPF $SBPF_ARCH artifact, found e_flags $sbpf_flags" >&2
  exit 1
fi

echo "Built depth_registry with platform tools $PLATFORM_TOOLS_VERSION, SBPF $SBPF_ARCH, program id $PROGRAM_ID"
