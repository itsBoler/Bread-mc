#!/usr/bin/env bash
# BREAD — idempotent development environment bootstrap (Debian/Ubuntu, x86_64 or ARM64).
# Safe to re-run. Installs only into $HOME. Never modifies repository files.
set -euo pipefail

echo "== BREAD bootstrap =="

# 1. Rust toolchain (rustup, stable, minimal profile) + components + Android targets.
if command -v rustup >/dev/null 2>&1; then
  echo "[rustup] already installed: $(rustup --version)"
else
  echo "[rustup] installing stable toolchain..."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain stable
fi

# shellcheck source=/dev/null
. "$HOME/.cargo/env"

rustup component add rustfmt clippy
rustup target add aarch64-linux-android x86_64-linux-android

# 2. Report versions so the run is reproducible/auditable.
echo "== installed =="
rustc --version
cargo --version
rustup target list --installed

# 3. Sanity check the workspace when run inside the repository.
if [ -f "$(dirname "${BASH_SOURCE[0]}")/../Cargo.toml" ]; then
  echo "== workspace check =="
  cargo check --workspace
fi

echo "== BREAD bootstrap complete =="
