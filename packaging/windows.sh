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

# Fetches a file unless a good copy is already there. A copy that does not
# match its checksum is never used.
fetch() {
  local url="$1" file="$2" sha256="$3"
  if [ -f "$file" ] && echo "$sha256  $file" | sha256sum -c --quiet 2>/dev/null; then
    return
  fi
  echo "Fetching $(basename "$file")..."
  curl -fsSL -o "$file.part" "$url"
  echo "$sha256  $file.part" | sha256sum -c --quiet
  mv "$file.part" "$file"
}

cargo build --release -p tangle-windows

cef="$(packaging/cef-dir.sh bootstrap.exe)"
echo "CEF from $cef"

# Chromium's sandbox has to be set up by CEF's own small program, which then
# loads the DLL with its own name: tangle.exe is that program, and tangle.dll is
# Tangle (packaging/windows/dll/lib.rs).
rm -rf "$out"
mkdir -p "$out" dist/.cache
cp "$cef/bootstrap.exe" "$out/tangle.exe"
cp "$built/tangle_windows.dll" "$out/tangle.dll"
# Not every PC has this one, and without it Tangle would not start
# (.cargo/config.toml).
if grep -qaiF vcruntime140 "$out/tangle.dll"; then
  echo "tangle.dll needs VCRUNTIME140.dll, which is not in the download." >&2
  exit 1
fi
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

# What Windows shows for the program: Tangle's icon, name and version in place of
# CEF's. rcedit is fetched once, at a fixed version. The app writes the icon, so
# this comes after all it needs to start. It is told the whole path, because CEF's
# program goes to its own folder first.
rcedit_version=2.0.0
rcedit_sha256=3e7801db1a5edbec91b49a24a094aad776cb4515488ea5a4ca2289c400eade2a
rcedit="dist/.cache/rcedit-$rcedit_version-x64.exe"
fetch "https://github.com/electron/rcedit/releases/download/v$rcedit_version/rcedit-x64.exe" "$rcedit" "$rcedit_sha256"
"$out/tangle.exe" --write-icon "$(cygpath -wa dist/tangle.ico)"
"$rcedit" "$out/tangle.exe" \
  --set-icon dist/tangle.ico \
  --application-manifest packaging/windows/tangle.exe.manifest \
  --set-file-version "$version" \
  --set-product-version "$version" \
  --set-version-string ProductName "Tangle Browser" \
  --set-version-string FileDescription "Tangle Browser" \
  --set-version-string InternalName tangle \
  --set-version-string OriginalFilename tangle.exe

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

rm -f "dist/$name-setup.exe"
TANGLE_VERSION="$version" TANGLE_FOLDER="$name" TANGLE_ARCH="$arch" \
  "$iscc" "$(cygpath -w packaging/windows/installer.iss)"
echo "Packed dist/$name-setup.exe ($(du -h "dist/$name-setup.exe" | cut -f1))."
