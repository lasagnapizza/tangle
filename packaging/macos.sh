#!/usr/bin/env bash
# Builds the macOS download (run on a Mac):
#
#   packaging/macos.sh     dist/Tangle Browser.app and dist/tangle-browser-macos-<arch>.dmg
#
# A release does it in two halves, on two machines, so that nothing that is
# compiled or started here can get at the certificate:
#
#   packaging/macos.sh build   the app with an ad hoc signature, and
#                              dist/tangle-browser-macos-<arch>.app.tar of it
#   packaging/macos.sh sign    signs the app that is in dist/ and packs the .dmg.
#                              It compiles nothing and doesn't start the app
#
# The environment decides how it is signed:
#
#   SIGN_IDENTITY   A "Developer ID Application" identity, by name or by the
#                   hash `security find-identity -v -p codesigning` prints.
#                   Without it the app gets an ad hoc signature: it runs on
#                   the Mac that built it, and other Macs refuse it.
#   NOTARIZE=1      Also send the app to Apple and attach the ticket Apple
#                   answers with, so a Mac opens the download without
#                   warning. Needs SIGN_IDENTITY, and a way to sign in:
#                     APPLE_API_KEY_PATH and APPLE_API_KEY_ID, plus
#                     APPLE_API_ISSUER_ID when the key belongs to a team
#                   or
#                     APPLE_ID, APPLE_APP_PASSWORD and APPLE_TEAM_ID
set -euo pipefail
cd "$(dirname "$0")/.."

half="${1:-both}"
case "$half" in
  build | sign | both) ;;
  *) echo "Usage: packaging/macos.sh [build|sign]" >&2; exit 2 ;;
esac

APP_NAME="Tangle Browser"
BUNDLE_ID="com.lasagnapizza.tangle"
FRAMEWORK="Chromium Embedded Framework.framework"

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
arch="$(uname -m)"
name="tangle-browser-macos-$arch"
built="${CARGO_TARGET_DIR:-target}/release"
app="dist/$APP_NAME.app"
identity="${SIGN_IDENTITY:--}"
[ "$half" = build ] && identity="-"

if [ "$half" != build ] && [ "${NOTARIZE:-}" = 1 ] && [ "$identity" = "-" ]; then
  echo "NOTARIZE=1 needs SIGN_IDENTITY: Apple only notarizes apps signed with a Developer ID." >&2
  exit 1
fi

if [ "$half" != sign ]; then

cargo build --release --bin tangle --bin tangle-helper

cef="$(packaging/cef-dir.sh "$FRAMEWORK")"
framework="$cef/$FRAMEWORK"

# The oldest macOS this Chromium runs on, as its own library states it. The
# app must not claim to run on anything older.
min_macos="$(otool -l "$framework/Chromium Embedded Framework" | awk '$1 == "minos" {print $2; exit}')"
if [ -z "$min_macos" ]; then
  echo "Could not read the oldest macOS that $FRAMEWORK supports." >&2
  exit 1
fi
echo "Chromium from $framework, for macOS $min_macos and newer"

# --- the bundle -------------------------------------------------------------

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Frameworks"
cp "$built/tangle" "$app/Contents/MacOS/$APP_NAME"
strip -x "$app/Contents/MacOS/$APP_NAME"
cp -R "$framework" "$app/Contents/Frameworks/"

# Writes an Info.plist. $1 is the file, $2 the program's name, $3 its
# identifier, and $4 any extra keys.
info_plist() {
  cat > "$1" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>$2</string>
  <key>CFBundleExecutable</key><string>$2</string>
  <key>CFBundleIdentifier</key><string>$3</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>$2</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSEnvironment</key><dict><key>MallocNanoZone</key><string>0</string></dict>
  <key>LSMinimumSystemVersion</key><string>$min_macos</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
$4
</dict>
</plist>
PLIST
  plutil -lint "$1" >/dev/null
}

info_plist "$app/Contents/Info.plist" "$APP_NAME" "$BUNDLE_ID" \
  "  <key>CFBundleIconFile</key><string>icon</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSLocalNetworkUsageDescription</key><string>Pages you open can be on your own network, such as a router or a printer.</string>"

# Chromium runs its other processes from five small apps inside the bundle,
# found by name: the app's name, then "Helper" and the kind. All five are the
# same program (src/bin/tangle-helper.rs).
helper() {
  local helper_name="$APP_NAME Helper$1"
  local helper_app="$app/Contents/Frameworks/$helper_name.app"
  mkdir -p "$helper_app/Contents/MacOS"
  cp "$built/tangle-helper" "$helper_app/Contents/MacOS/$helper_name"
  strip -x "$helper_app/Contents/MacOS/$helper_name"
  # LSUIElement keeps the helpers out of the Dock.
  info_plist "$helper_app/Contents/Info.plist" "$helper_name" "$BUNDLE_ID.helper$2" \
    "  <key>LSUIElement</key><string>1</string>"
}
helper "" ""
helper " (GPU)" ".gpu"
helper " (Renderer)" ".renderer"
helper " (Plugin)" ".plugin"
helper " (Alerts)" ".alerts"

# The icon: the app draws its own, with the room around the card that macOS
# icons have. iconutil packs the sizes into one file.
iconset="$(mktemp -d)/icon.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  "$built/tangle" --write-icon "$iconset/icon_${size}x${size}.png" "$size" --padded
  "$built/tangle" --write-icon "$iconset/icon_${size}x${size}@2x.png" "$((size * 2))" --padded
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/icon.icns"

# The terms it all comes under: the app's own licence, Chromium's credits and
# the fonts' licences.
mkdir -p "$app/Contents/Resources/licences"
cp LICENSE "$app/Contents/Resources/licences/GPL-3.0.txt"
[ -f "$cef/CREDITS.html" ] && cp "$cef/CREDITS.html" "$app/Contents/Resources/licences/chromium-credits.html"
cp assets/fonts/*-OFL.txt "$app/Contents/Resources/licences/"

fi

# --- signing ----------------------------------------------------------------

# A Developer ID signature has to turn on the hardened runtime and carry a
# timestamp, or Apple will not notarize it. An ad hoc signature can do
# neither: under the hardened runtime the app could not load a framework that
# has no team behind it.
if [ "$identity" = "-" ]; then
  sign=(codesign --force --sign - --timestamp=none)
  echo "Signing ad hoc (no SIGN_IDENTITY)."
else
  sign=(codesign --force --sign "$identity" --timestamp --options runtime)
  echo "Signing with $identity."
fi

# From the inside out: each thing is signed after everything it contains.
frameworks="$app/Contents/Frameworks"
for lib in "$frameworks/$FRAMEWORK/Libraries"/*.dylib; do
  "${sign[@]}" "$lib"
done
"${sign[@]}" "$frameworks/$FRAMEWORK"
# The helpers that run page scripts need leave to make memory executable.
"${sign[@]}" "$frameworks/$APP_NAME Helper.app"
"${sign[@]}" "$frameworks/$APP_NAME Helper (Alerts).app"
"${sign[@]}" --entitlements packaging/macos/helper-jit.entitlements "$frameworks/$APP_NAME Helper (GPU).app"
"${sign[@]}" --entitlements packaging/macos/helper-jit.entitlements "$frameworks/$APP_NAME Helper (Renderer).app"
"${sign[@]}" --entitlements packaging/macos/helper-plugin.entitlements "$frameworks/$APP_NAME Helper (Plugin).app"
"${sign[@]}" "$app"
codesign --verify --deep --strict "$app"
echo "Built $app ($(du -sh "$app" | cut -f1)), signature checks out."

if [ "$half" = build ]; then
  # A .tar, because the links and the leave to run inside the app have to last.
  COPYFILE_DISABLE=1 tar -C dist -cf "dist/$name.app.tar" "$APP_NAME.app"
  echo "Packed dist/$name.app.tar, to be signed."
  exit 0
fi

# --- notarizing -------------------------------------------------------------

if [ -n "${APPLE_API_KEY_PATH:-}" ]; then
  apple=(--key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY_ID")
  [ -n "${APPLE_API_ISSUER_ID:-}" ] && apple+=(--issuer "$APPLE_API_ISSUER_ID")
else
  apple=(--apple-id "${APPLE_ID:-}" --password "${APPLE_APP_PASSWORD:-}" --team-id "${APPLE_TEAM_ID:-}")
fi

# Sends a file to Apple, waits for the answer, and stops with Apple's own
# list of problems if the answer is not "Accepted".
notarize() {
  local answer id status
  echo "Sending $(basename "$1") to Apple (this takes a few minutes)..."
  answer="$(xcrun notarytool submit "$1" "${apple[@]}" --wait --output-format json)"
  id="$(printf '%s' "$answer" | plutil -extract id raw -o - - 2>/dev/null || true)"
  status="$(printf '%s' "$answer" | plutil -extract status raw -o - - 2>/dev/null || true)"
  echo "Apple says: ${status:-nothing readable}"
  if [ "$status" != "Accepted" ]; then
    printf '%s\n' "$answer" >&2
    [ -n "$id" ] && xcrun notarytool log "$id" "${apple[@]}" >&2 || true
    exit 1
  fi
}

if [ "${NOTARIZE:-}" = 1 ]; then
  zip="$(mktemp -d)/$name.zip"
  ditto -c -k --keepParent "$app" "$zip"
  notarize "$zip"
  # The ticket goes into the app itself, so it also opens with no network.
  xcrun stapler staple "$app"
fi

# --- the disk image ---------------------------------------------------------

stage="$(mktemp -d)"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
dmg="dist/$name.dmg"
rm -f "$dmg"
# hdiutil now and then finds the new volume busy. A second try gets through.
for try in 1 2 3; do
  if hdiutil create -volname "$APP_NAME" -srcfolder "$stage" -fs HFS+ -format ULMO -ov "$dmg"; then
    break
  fi
  [ "$try" = 3 ] && exit 1
  sleep 5
done

if [ "$identity" != "-" ]; then
  codesign --force --sign "$identity" --timestamp "$dmg"
fi
if [ "${NOTARIZE:-}" = 1 ]; then
  notarize "$dmg"
  xcrun stapler staple "$dmg"
  # What a Mac will decide when someone opens the download.
  spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
  spctl --assess --type execute --verbose=2 "$app"
fi

echo "Packed $dmg ($(du -h "$dmg" | cut -f1))."
