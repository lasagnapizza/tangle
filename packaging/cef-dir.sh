#!/usr/bin/env bash
# Prints the folder with the CEF files (Chromium as a library) that the build
# used, for the packaging scripts to copy from.
#
#   packaging/cef-dir.sh <a file or folder that has to be in it>
#
# The build takes CEF from CEF_PATH. That is either the folder itself, as
# export-cef-dir leaves it, or one the build fills by downloading into
# <CEF_PATH>/<version>/cef_<system>_<chip>. With no CEF_PATH, the download is
# somewhere inside the build's own folder.
set -euo pipefail
cd "$(dirname "$0")/.."

wanted="$1"
built="${CARGO_TARGET_DIR:-target}/release"
# The cef crates are versioned <crate version>+<CEF version>.
full="$(sed -n '/^name = "cef-dll-sys"$/{n;s/^version = "\(.*\)"$/\1/p;}' Cargo.lock)"
short="${full#*+}"
root="${CEF_PATH:-/nonexistent}"

for dir in \
  "$root" \
  "$root/$full"/cef_* \
  "$root/$short"/cef_* \
  "$built"/build/cef-dll-sys-*/out/cef_* \
  "$built"/build/cef-dll-sys/*/out/cef_* \
  "$root"/*/cef_*; do
  if [ -e "$dir/$wanted" ]; then
    echo "$dir"
    exit 0
  fi
done

echo "No CEF folder with $wanted in it (CEF version $short, CEF_PATH is ${CEF_PATH:-not set})." >&2
echo "Build first: the build downloads CEF when it is missing." >&2
exit 1
