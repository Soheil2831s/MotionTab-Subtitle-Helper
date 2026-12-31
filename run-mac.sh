#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ARCH="$(uname -m)"
if [[ "$ARCH" == "arm64" && -x "$SCRIPT_DIR/motiontab-subtitle-helper-macos-arm64" ]]; then
  exec "$SCRIPT_DIR/motiontab-subtitle-helper-macos-arm64"
elif [[ -x "$SCRIPT_DIR/motiontab-subtitle-helper-macos-x64" ]]; then
  exec "$SCRIPT_DIR/motiontab-subtitle-helper-macos-x64"
else
  exec cargo run --release --manifest-path "$SCRIPT_DIR/Cargo.toml"
fi
