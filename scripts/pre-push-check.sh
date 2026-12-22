#!/usr/bin/env bash
# Every check that must pass before a push. Any failure exits non-zero, which stops `git push`
# when this runs as the pre-push hook (.githooks/pre-push, enabled with
# `git config core.hooksPath .githooks`).
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n== %s\n' "$1"; }

step "rust format"
cargo fmt --all -- --check
step "rust clippy"
cargo clippy -q --workspace --all-targets --all-features -- -D warnings
step "rust tests"
cargo test -q --workspace
step "mainnet strict mint"
bash scripts/check-mainnet-strict.sh
step "web typecheck, lint and tests"
pnpm -s typecheck
pnpm -s lint
pnpm -s test
step "sdk and script tests"
pnpm -s sdk:test
pnpm -s scripts:test
step "secrets"
gitleaks git --no-banner --redact -c .gitleaks.toml . >/dev/null
echo "all checks passed"
