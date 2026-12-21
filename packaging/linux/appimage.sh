#!/usr/bin/env bash
# Packs the Linux folder as an AppImage: one file that runs where it is, with
# nothing to unpack or install.
#
#   packaging/linux/appimage.sh <folder> <out.AppImage>
#
# <folder> is what packaging/linux.sh builds: the app and Chromium's runtime.
# Two things are fetched to pack it, once, at fixed versions, and checked
# against the checksums below: the tool that packs, and the small program put
# in front of the file, which mounts it and starts the app.
set -euo pipefail

folder="$1"
out="$2"

arch="$(uname -m)"
if [ "$arch" != x86_64 ]; then
  echo "The AppImage is only set up for x86_64 so far, and this is $arch." >&2
  exit 1
fi

tool_version=1.9.1
tool_sha256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
runtime_version=20251108
runtime_sha256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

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

cache="$(dirname "$out")/.cache"
mkdir -p "$cache"
tool="$cache/appimagetool-$tool_version-$arch.AppImage"
runtime="$cache/appimage-runtime-$runtime_version-$arch"
fetch "https://github.com/AppImage/appimagetool/releases/download/$tool_version/appimagetool-$arch.AppImage" "$tool" "$tool_sha256"
fetch "https://github.com/AppImage/type2-runtime/releases/download/$runtime_version/runtime-$arch" "$runtime" "$runtime_sha256"
chmod +x "$tool"

# What goes in the file: the folder, and the few things a desktop reads to
# show an app (a name, an icon).
appdir="${out%.AppImage}.AppDir"
rm -rf "$appdir"
mkdir -p "$appdir/usr/lib" "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor/256x256/apps"
cp -r "$folder" "$appdir/usr/lib/tangle"
# An AppImage is not installed, so it has no use for the folder's install script.
rm -f "$appdir/usr/lib/tangle/install.sh"

"$folder/tangle" --write-icon "$appdir/tangle.png"
cp "$appdir/tangle.png" "$appdir/usr/share/icons/hicolor/256x256/apps/tangle.png"
ln -s tangle.png "$appdir/.DirIcon"

cat > "$appdir/tangle.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Tangle Browser
GenericName=Canvas browser
Comment=Every page is a card on a canvas, tied to the page it came from
Exec=tangle %U
Icon=tangle
Terminal=false
Categories=Network;WebBrowser;
MimeType=text/html;application/xhtml+xml;x-scheme-handler/http;x-scheme-handler/https;
StartupWMClass=tangle
DESKTOP
cp "$appdir/tangle.desktop" "$appdir/usr/share/applications/tangle.desktop"

# What runs when the file is started: the app, from inside it.
cat > "$appdir/AppRun" <<'RUN'
#!/bin/sh
here="${APPDIR:-$(dirname "$(readlink -f "$0")")}"
exec "$here/usr/lib/tangle/tangle" "$@"
RUN
chmod +x "$appdir/AppRun"

rm -f "$out"
# The packing tool is an AppImage itself. Told to unpack itself to run, it
# needs nothing from the machine it runs on.
ARCH="$arch" APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream --runtime-file "$runtime" "$appdir" "$out"
rm -rf "$appdir"
chmod +x "$out"
echo "Packed $out ($(du -h "$out" | cut -f1))."
