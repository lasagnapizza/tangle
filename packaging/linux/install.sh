#!/usr/bin/env bash
# Installs Tangle Browser from this folder for the current user (Linux):
#   ~/.local/lib/tangle/   the app and its copy of the Chromium runtime
#   ~/.local/bin/tangle    the command
#   an app-menu entry and an icon
#
#   ./install.sh              install, or update an install
#   ./install.sh --uninstall  remove it again (your boards stay)
#   PREFIX=/opt/x ./install.sh  install somewhere else
#
# To try it without installing, run ./tangle here.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd -P)"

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

if [ ! -x "$here/tangle" ] || [ ! -f "$here/libcef.so" ]; then
  echo "tangle and libcef.so should be next to this script, and they are not." >&2
  echo "Run it from an unpacked Tangle Browser download, or from the source tree's own ./install.sh." >&2
  exit 1
fi
if [ -d "$lib" ] && [ "$here" = "$(cd "$lib" && pwd -P)" ]; then
  echo "This is the installed copy. To update, run install.sh from a newer download." >&2
  exit 1
fi

# Build the new install next to the old one, then swap, so a failed run
# leaves the working install alone.
stage="$lib.new"
rm -rf "$stage"
mkdir -p "$stage" "$bin" "$apps" "$icons"
cp -r "$here"/. "$stage"/

rm -rf "$lib.old"
[ -d "$lib" ] && mv "$lib" "$lib.old"
mv "$stage" "$lib"
rm -rf "$lib.old"

ln -sfn "$lib/tangle" "$bin/tangle"
"$lib/tangle" --write-icon "$icons/tangle.png"
cat > "$apps/tangle.desktop" <<DESKTOP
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
DESKTOP
command -v update-desktop-database >/dev/null && update-desktop-database -q "$apps" 2>/dev/null || true

echo "Installed Tangle Browser in $lib ($(du -sh "$lib" | cut -f1))."
case ":$PATH:" in
  *":$bin:"*) echo "Run it with: tangle" ;;
  *) echo "Run it with: $bin/tangle  ($bin is not on your PATH)" ;;
esac
echo "Remove it with: $lib/install.sh --uninstall"
