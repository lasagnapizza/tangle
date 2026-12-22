#!/usr/bin/env bash
# Writes update.json, the list of what a release holds, into the folder with its
# downloads, and signs it as update.json.minisig. Installed copies take nothing
# from a release that lacks them.
#
#   packaging/update-manifest.sh <folder> <version>
#
# <version> is the release's tag without its "v".
#
#   UPDATE_KEY_FILE      the file with the secret key. Needed. It signs with
#                        minisign or rsign, whichever is there. A password for
#                        the key goes to minisign on standard input. rsign only
#                        asks for one at a terminal.
#   TANGLE_UPDATE_KEYS   public keys to check against, instead of the ones in
#                        update-keys.txt. As in a build, set and empty is none.
set -euo pipefail

die() {
  echo "$*" >&2
  exit 1
}

[ $# = 2 ] || die "Usage: packaging/update-manifest.sh <folder> <version>"
folder="$1"
version="$2"
# Tangle reads nothing else, and would say so only once the release is out.
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "A version is three numbers, such as 1.2.3, and not $version."
[ -f "${UPDATE_KEY_FILE:-}" ] || die "UPDATE_KEY_FILE has to name the secret key's file."
if command -v minisign > /dev/null; then
  signer=minisign
elif command -v rsign > /dev/null; then
  signer=rsign
else
  die "Neither minisign nor rsign is installed."
fi

# The first line that is a key is the one in use. Without it no installed copy
# could read this release, so there is no point in signing anything.
keys="${TANGLE_UPDATE_KEYS-$(cat "$(dirname "$0")/update-keys.txt")}"
first="$(printf '%s\n' "$keys" | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' |
  grep -Ev '^($|#|untrusted comment:)' | head -n 1 || true)"
[ -n "$first" ] || die "There is no public key in packaging/update-keys.txt (or TANGLE_UPDATE_KEYS), so no installed copy could read this release."

sha256() {
  # A Mac has the second and not the first.
  if command -v sha256sum > /dev/null; then sha256sum; else shasum -a 256; fi < "$1" | cut -d ' ' -f 1
}

list="$folder/update.json"
rm -f "$list" "$list.minisig"

# One download for each system that updates itself, by the name the packaging
# scripts give it. All three or no list: a system left out would stop updating.
files=""
for entry in \
  linux-x86_64:tangle-browser-linux-x86_64.AppImage \
  macos-arm64:tangle-browser-macos-arm64.dmg \
  windows-x64:tangle-browser-windows-x64-setup.exe; do
  system="${entry%%:*}"
  name="${entry#*:}"
  [ -s "$folder/$name" ] || die "There is no $name in $folder, or it is empty."
  size="$(wc -c < "$folder/$name" | tr -d '[:space:]')"
  digest="$(sha256 "$folder/$name")"
  files="$files${files:+,}\"$system\":{\"name\":\"$name\",\"size\":$size,\"sha256\":\"$digest\"}"
done

# A list that is unsigned or signed wrong must not be left to be uploaded.
signed=""
trap '[ -n "$signed" ] || rm -f "$list" "$list.minisig"' EXIT
printf '{"version":"%s","files":{%s}}\n' "$version" "$files" > "$list"

if [ "$signer" = minisign ]; then
  # -H: Tangle refuses the older kind of signature.
  minisign -S -H -s "$UPDATE_KEY_FILE" -x "$list.minisig" -m "$list" || die "minisign could not sign. Is the password right?"
else
  # -W is for a key without a password. For one with, it fails, and rsign asks.
  rsign sign -W -s "$UPDATE_KEY_FILE" -x "$list.minisig" "$list" > /dev/null 2>&1 ||
    rsign sign -s "$UPDATE_KEY_FILE" -x "$list.minisig" "$list" || die "rsign could not sign. Is the password right?"
fi

# Silenced: what they say about a mismatch names the secret key's id.
if [ "$signer" = minisign ]; then
  minisign -V -q -P "$first" -x "$list.minisig" -m "$list" > /dev/null 2>&1
else
  rsign verify -q -P "$first" -x "$list.minisig" "$list" > /dev/null 2>&1
fi || die "The signature does not check out against the public key $first. UPDATE_KEY_FILE has to hold that key's secret half."

signed=yes
echo "Signed $list for version $version."
