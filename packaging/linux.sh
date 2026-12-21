#!/usr/bin/env bash
# Builds the Linux download.
#
#   packaging/linux.sh            dist/tangle-browser-linux-<arch>.AppImage
#                                 and dist/tangle-browser-linux-<arch>.tar.xz
#   packaging/linux.sh --folder   stop at the folder both are made from
#
# The folder holds the app, Chromium's runtime (CEF) and an install.sh. The
# app runs from where the folder is (./tangle), and ./install.sh adds it to
# the app menu. The AppImage is the same folder as one file that runs where
# it is (packaging/linux/appimage.sh).
set -euo pipefail
cd "$(dirname "$0")/.."

arch="$(uname -m)"
name="tangle-browser-linux-$arch"
out="dist/$name"
built="${CARGO_TARGET_DIR:-target}/release"

cargo build --release --bin tangle

cef="$(packaging/cef-dir.sh libcef.so)"
echo "CEF from $cef"

rm -rf "$out"
mkdir -p "$out" dist/.cache
cp "$built/tangle" "$out/"
command -v strip >/dev/null && strip --strip-unneeded "$out/tangle"

# CEF's library ships with debug info (about 1.5 GB). Stripped, it is a
# fraction of that. Stripping takes a while, so the result is kept for as
# long as the library it came from does not change.
stamp="$(stat -L -c '%s %Y' "$cef/libcef.so")"
if [ ! -f dist/.cache/libcef.so ] || [ "$(cat dist/.cache/libcef.stamp 2>/dev/null)" != "$stamp" ]; then
  if command -v strip >/dev/null; then
    echo "Stripping libcef.so (takes a moment)..."
    strip --strip-unneeded -o dist/.cache/libcef.so "$cef/libcef.so"
  else
    echo "No strip on this system; copying libcef.so whole." >&2
    cp -L "$cef/libcef.so" dist/.cache/libcef.so
  fi
  echo "$stamp" > dist/.cache/libcef.stamp
fi
cp dist/.cache/libcef.so "$out/libcef.so"

for f in "$cef"/*.so* "$cef"/*.pak "$cef"/*.dat "$cef"/*.bin "$cef"/*.json; do
  [ -e "$f" ] || continue
  case "$(basename "$f")" in libcef.so | archive.json) continue ;; esac
  cp -L "$f" "$out/"
done
cp -rL "$cef/locales" "$out/"

# The terms it all comes under: the app's own licence, Chromium's credits and
# the fonts' licences.
mkdir -p "$out/licences"
cp LICENSE "$out/licences/GPL-3.0.txt"
[ -f "$cef/CREDITS.html" ] && cp -L "$cef/CREDITS.html" "$out/licences/chromium-credits.html"
cp assets/fonts/*-OFL.txt "$out/licences/"

cp packaging/linux/install.sh "$out/install.sh"
chmod +x "$out/install.sh" "$out/tangle"

echo "Built $out ($(du -sh "$out" | cut -f1))."
[ "${1:-}" = "--folder" ] && exit 0

echo "Packing $name.tar.xz..."
tar -C dist --owner=0 --group=0 -cf - "$name" | xz -T0 -6 > "dist/$name.tar.xz"
echo "Packed dist/$name.tar.xz ($(du -h "dist/$name.tar.xz" | cut -f1))."

packaging/linux/appimage.sh "$out" "dist/$name.AppImage"
