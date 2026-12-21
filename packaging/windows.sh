#!/usr/bin/env bash
# Builds the Windows downloads (run in Git Bash, on Windows):
#
#   packaging/windows.sh
#     dist/tangle-browser-windows-<arch>.zip         the app in a folder, runs from anywhere
#     dist/tangle-browser-windows-<arch>-setup.exe   an installer, with a Start menu entry
#
# The installer needs Inno Setup 6 (https://jrsoftware.org/isinfo.php). Without
# it, only the .zip is built.
#
# Neither is signed, so Windows warns about an unknown publisher on first run.
set -euo pipefail
cd "$(dirname "$0")/.."

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
case "${PROCESSOR_ARCHITECTURE:-AMD64}" in ARM64) arch=arm64 ;; *) arch=x64 ;; esac
name="tangle-browser-windows-$arch"
out="dist/$name"
built="${CARGO_TARGET_DIR:-target}/release"

cargo build --release --bin tangle

cef="$(packaging/cef-dir.sh libcef.dll)"
echo "CEF from $cef"

rm -rf "$out"
mkdir -p "$out"
cp "$built/tangle.exe" "$out/"
for f in "$cef"/*.dll "$cef"/*.pak "$cef"/*.dat "$cef"/*.bin "$cef"/*.json; do
  [ -e "$f" ] || continue
  case "$(basename "$f")" in archive.json) continue ;; esac
  cp "$f" "$out/"
done
cp -r "$cef/locales" "$out/"

# The terms it all comes under: the app's own licence, Chromium's credits and
# the fonts' licences.
mkdir -p "$out/licences"
cp LICENSE "$out/licences/GPL-3.0.txt"
[ -f "$cef/CREDITS.html" ] && cp "$cef/CREDITS.html" "$out/licences/chromium-credits.html"
cp assets/fonts/*-OFL.txt "$out/licences/"

echo "Built $out ($(du -sh "$out" | cut -f1))."

rm -f "dist/$name.zip"
if command -v 7z >/dev/null; then
  (cd dist && 7z a -tzip -mx=7 -bso0 -bsp0 "$name.zip" "$name")
else
  powershell -NoProfile -Command "Compress-Archive -Path 'dist/$name' -DestinationPath 'dist/$name.zip'"
fi
echo "Packed dist/$name.zip ($(du -h "dist/$name.zip" | cut -f1))."

iscc="$(command -v iscc || true)"
for dir in "/c/Program Files (x86)/Inno Setup 6" "/c/Program Files/Inno Setup 6"; do
  [ -z "$iscc" ] && [ -x "$dir/ISCC.exe" ] && iscc="$dir/ISCC.exe"
done
if [ -z "$iscc" ]; then
  echo "Inno Setup is not installed, so there is no installer. The .zip is complete." >&2
  exit 0
fi

# The installer shows the app's icon, which the app writes itself.
"$out/tangle.exe" --write-icon dist/tangle.ico
rm -f "dist/$name-setup.exe"
TANGLE_VERSION="$version" TANGLE_FOLDER="$name" TANGLE_ARCH="$arch" \
  "$iscc" "$(cygpath -w packaging/windows/installer.iss)"
echo "Packed dist/$name-setup.exe ($(du -h "dist/$name-setup.exe" | cut -f1))."
