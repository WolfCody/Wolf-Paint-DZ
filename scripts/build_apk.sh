#!/usr/bin/env bash
set -euo pipefail

PROFILE="${1:-debug}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

case "$PROFILE" in
  debug|release) ;;
  *)
    echo "usage: $0 [debug|release]" >&2
    exit 2
    ;;
esac

# Recreate the exact pinned Winit ToolType patch before Cargo resolves the graph.
python3 "$ROOT/scripts/prepare_winit_patch.py"

# Ensure the checked-in lockfile fully describes all manifests before apk2 runs.
cargo metadata --locked --format-version 1 >/dev/null
"$ROOT/scripts/prepare_game_activity.sh" "$PROFILE"

if [[ "$PROFILE" == "release" ]]; then
  cargo apk2 build --release --package dzp-app --lib
else
  cargo apk2 build --package dzp-app --lib
fi
