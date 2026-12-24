#!/bin/bash
# Builds the Notification Lab workbench and the notiflab CLI.
#   ./build.sh          debug build
#   ./build.sh --release
set -euo pipefail
cd "$(dirname "$0")"

PROFILE=()
if [[ "${1:-}" == "--release" ]]; then
  PROFILE=(--release)
fi

cargo build "${PROFILE[@]}"
BIN_DIR="target/debug"
if [[ "${1:-}" == "--release" ]]; then
  BIN_DIR="target/release"
fi

echo "Built $BIN_DIR/notification-lab"
echo "Built $BIN_DIR/notiflab"
echo "Run: $BIN_DIR/notification-lab"
