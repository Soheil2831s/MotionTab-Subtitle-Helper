#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -x "$SCRIPT_DIR/motiontab-subtitle-helper-linux-x64" ]]; then
  exec "$SCRIPT_DIR/motiontab-subtitle-helper-linux-x64"
else
  exec cargo run --release --manifest-path "$SCRIPT_DIR/Cargo.toml"
fi
