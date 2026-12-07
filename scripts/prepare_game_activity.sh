#!/usr/bin/env bash
set -euo pipefail

PROFILE="${1:-debug}"
case "$PROFILE" in
  debug|release) ;;
  *)
    echo "usage: $0 [debug|release]" >&2
    exit 2
    ;;
esac

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GAME_ACTIVITY_VERSION="4.4.2"
AAR_URL="https://dl.google.com/dl/android/maven2/androidx/games/games-activity/${GAME_ACTIVITY_VERSION}/games-activity-${GAME_ACTIVITY_VERSION}.aar"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
case "$TARGET_DIR" in
  /*) ;;
  *) TARGET_DIR="$ROOT/$TARGET_DIR" ;;
esac
CACHE_DIR="$TARGET_DIR/android-deps"
AAR="$CACHE_DIR/games-activity-${GAME_ACTIVITY_VERSION}.aar"
CLASSES_DIR="$TARGET_DIR/${PROFILE}/apk/classes"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

mkdir -p "$CACHE_DIR" "$CLASSES_DIR"

if [[ ! -s "$AAR" ]]; then
  echo "Fetching pinned AndroidX GameActivity AAR ${GAME_ACTIVITY_VERSION}"
  curl --fail --location --retry 3 --retry-delay 2 "$AAR_URL" --output "$AAR"
fi

unzip -tq "$AAR" >/dev/null
mkdir -p "$TMP_DIR/aar"
unzip -oq "$AAR" -d "$TMP_DIR/aar"

# AAR files may include helper JARs under libs/ as well as the primary classes.jar.
mapfile -d '' JARS < <(find "$TMP_DIR/aar" -type f -name '*.jar' -print0)
if [[ "${#JARS[@]}" -eq 0 ]]; then
  echo "GameActivity AAR does not contain Java bytecode" >&2
  exit 1
fi
for jar_file in "${JARS[@]}"; do
  unzip -tq "$jar_file" >/dev/null
  unzip -oq "$jar_file" -d "$CLASSES_DIR"
done

# cargo-apk2 compiles the thin Java activity against this directory and later
# dexes the same directory into the APK. Seed it before invoking apk2.
test -s "$CLASSES_DIR/com/google/androidgamesdk/GameActivity.class"
echo "GameActivity classes staged in: $CLASSES_DIR"
