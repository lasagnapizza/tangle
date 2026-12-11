#!/usr/bin/env bash
# Builds tangle and runs it with the CEF runtime next to the binary.
#   ./run.sh            debug build
#   ./run.sh --release  optimized build
set -euo pipefail
cd "$(dirname "$0")"
export CEF_PATH="${CEF_PATH:-$HOME/.local/share/cef}"
if [ ! -f "$CEF_PATH/libcef.so" ]; then
  echo "No CEF at $CEF_PATH. Fetch it with:" >&2
  echo "  cargo install export-cef-dir && export-cef-dir --force \"$CEF_PATH\"" >&2
  exit 1
fi
profile=debug
if [ "${1:-}" = "--release" ]; then profile=release; shift; cargo build --release; else cargo build; fi
dir="target/$profile"
for f in "$CEF_PATH"/*.so* "$CEF_PATH"/*.pak "$CEF_PATH"/*.dat "$CEF_PATH"/*.bin "$CEF_PATH"/*.json "$CEF_PATH"/locales; do
  [ -e "$f" ] && ln -sfn "$f" "$dir/$(basename "$f")"
done
export LD_LIBRARY_PATH="$PWD/$dir${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$dir/tangle" "$@"
