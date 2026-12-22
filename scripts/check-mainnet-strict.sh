#!/usr/bin/env bash
# Proves that a mainnet build of depth_registry compiles only with strict-mint on.
set -euo pipefail
cd "$(dirname "$0")/.."
if cargo check -q -p depth_registry --no-default-features --features mainnet 2>/dev/null; then
  echo "FAIL: depth_registry compiled for mainnet without strict-mint" >&2
  exit 1
fi
cargo check -q -p depth_registry --features mainnet
echo "ok: mainnet requires strict-mint"
