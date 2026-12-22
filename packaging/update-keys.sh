#!/usr/bin/env bash
# What the scripts ask about public keys for updates. A list of them, such as
# packaging/update-keys.txt, comes on standard input.
#
#   packaging/update-keys.sh first < keys
#       prints the first key, which is the one that signs. Fails if there is none.
#
#   packaging/update-keys.sh known <keys before> < keys
#       fails if copies that were built with <keys before> would refuse what the
#       first key signs. Not if they know no key at all, since those never look
#       for updates, nor if the list has the line that says it is on purpose.
set -euo pipefail

# As a line of its own in update-keys.txt. docs/releasing.md has it too.
on_purpose="# Everyone has to install this one by hand."

list() { sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//'; }
only_keys() { grep -Ev '^($|#|untrusted comment:)' || true; }

now="$(list)"
first="$(only_keys <<< "$now" | sed -n 1p)"
if [ -z "$first" ]; then
  echo "There is no public key." >&2
  exit 1
fi

case "${1:-}" in
  first) printf '%s\n' "$first" ;;
  known)
    before="$(list < "$2" | only_keys)"
    if [ -z "$before" ]; then
      echo "No copy that is out there knows a key yet."
    elif grep -qxF -- "$first" <<< "$before"; then
      echo "Installed copies know the first key."
    elif grep -qxF -- "$on_purpose" <<< "$now"; then
      echo "Installed copies don't know the first key, and are meant to be replaced by hand."
    else
      echo "No installed copy knows the first key, so all of them would refuse this release." >&2
      echo "A new key goes second. The first has to be one of the two in the newest release." >&2
      echo "If both of those are lost, add this line: $on_purpose" >&2
      exit 1
    fi
    ;;
  *)
    echo "Usage: packaging/update-keys.sh first | known <keys before>" >&2
    exit 2
    ;;
esac
