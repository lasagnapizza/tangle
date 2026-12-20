#!/usr/bin/env bash
# Installs tangle for the current user (Linux):
#   ~/.local/lib/tangle/   the app and its copy of the CEF runtime
#   ~/.local/bin/tangle    the command
#   an app-menu entry and an icon
#
#   ./install.sh              build and install
#   ./install.sh --uninstall  remove it again (your boards stay)
#   PREFIX=/opt/x ./install.sh  install somewhere else
set -euo pipefail
cd "$(dirname "$0")"

PREFIX="${PREFIX:-$HOME/.local}"
lib="$PREFIX/lib/tangle"
bin="$PREFIX/bin"
apps="$PREFIX/share/applications"
icons="$PREFIX/share/icons/hicolor/256x256/apps"

if [ "${1:-}" = "--uninstall" ]; then
  rm -rf "$lib"
  rm -f "$bin/tangle" "$apps/tangle.desktop" "$icons/tangle.png"
  echo "Removed tangle from $PREFIX."
  echo "Your boards are still in ${TANGLE_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/tangle}."
  exit 0
fi

export CEF_PATH="${CEF_PATH:-$HOME/.local/share/cef}"
if [ ! -f "$CEF_PATH/libcef.so" ]; then
  echo "No CEF at $CEF_PATH. Fetch it with:" >&2
  echo "  cargo install export-cef-dir && export-cef-dir --force \"$CEF_PATH\"" >&2
  exit 1
fi

cargo build --release

# Build the new install next to the old one, then swap, so a failed run
# leaves the working install alone.
stage="$lib.new"
rm -rf "$stage"
mkdir -p "$stage" "$bin" "$apps" "$icons"
cp target/release/tangle "$stage/"
command -v strip >/dev/null && strip --strip-unneeded "$stage/tangle"

# The CEF build ships with debug info (about 1.5 GB). Stripped, it is a
# fraction of that. Stripping takes a while, so reuse the last result while
# the source library is unchanged.
stamp="$(stat -c '%s %Y' "$CEF_PATH/libcef.so")"
if [ -f "$lib/libcef.so" ] && [ "$(cat "$lib/.libcef-source" 2>/dev/null)" = "$stamp" ]; then
  cp "$lib/libcef.so" "$stage/libcef.so"
elif command -v strip >/dev/null; then
  echo "Stripping libcef.so (one time, takes a moment)..."
  strip --strip-unneeded -o "$stage/libcef.so" "$CEF_PATH/libcef.so"
else
  echo "No strip on this system; copying libcef.so whole." >&2
  cp "$CEF_PATH/libcef.so" "$stage/libcef.so"
fi
echo "$stamp" > "$stage/.libcef-source"

for f in "$CEF_PATH"/*.so* "$CEF_PATH"/*.pak "$CEF_PATH"/*.dat "$CEF_PATH"/*.bin "$CEF_PATH"/*.json; do
  name="$(basename "$f")"
  case "$name" in libcef.so | archive.json) continue ;; esac
  cp "$f" "$stage/"
done
cp -r "$CEF_PATH/locales" "$stage/"

rm -rf "$lib.old"
[ -d "$lib" ] && mv "$lib" "$lib.old"
mv "$stage" "$lib"
rm -rf "$lib.old"

ln -sfn "$lib/tangle" "$bin/tangle"
"$lib/tangle" --write-icon "$icons/tangle.png"
cat > "$apps/tangle.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Tangle Browser
GenericName=Canvas browser
Comment=Every page is a card on a canvas, tied to the page it came from
Exec=$lib/tangle %U
Icon=tangle
Terminal=false
Categories=Network;WebBrowser;
MimeType=text/html;application/xhtml+xml;x-scheme-handler/http;x-scheme-handler/https;
StartupWMClass=tangle
EOF
command -v update-desktop-database >/dev/null && update-desktop-database -q "$apps" 2>/dev/null || true

echo "Installed Tangle Browser in $lib ($(du -sh "$lib" | cut -f1))."
case ":$PATH:" in
  *":$bin:"*) echo "Run it with: tangle" ;;
  *) echo "Run it with: $bin/tangle  ($bin is not on your PATH)" ;;
esac
