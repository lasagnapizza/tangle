#!/usr/bin/env bash
# Moves this source tree to the newest published release and installs it (Linux):
#
#   ./update.sh                    arguments and PREFIX go on to ./install.sh
#
# For a copy built from source. The AppImage, the Mac app and the Windows
# installer's copy update themselves. It stops if anything here was changed.
#
# Everything is in functions, called on the last line: checking out a release
# replaces this file, and bash reads a script while it runs it.
set -euo pipefail

stop() {
  printf '%s\n' "$@" >&2
  exit 1
}

# The CEF version the source at a commit is built with. Cargo.lock has
# cef-dll-sys as <crate version>+<CEF version>.
cef_wanted() {
  git show "$1:Cargo.lock" |
    sed -n '/^name = "cef-dll-sys"$/{n;s/^version = ".*+\(.*\)"$/\1/p;}'
}

# The CEF version in a folder, from the name of the archive it came in:
# cef_binary_<CEF version>+... Nothing when that can't be read. Asked of the
# folder itself, which other source trees and run.sh fill too.
cef_found() {
  sed -n 's/.*"name" *: *"cef_binary_\([^+"]*\)+.*/\1/p' "$1/archive.json" 2>/dev/null || true
}

# The newest published release, which is what installed copies go by too. A tag
# is there before its release is tested and published, and stays when the
# release is taken back.
newest_release() {
  local releases=https://github.com/lasagnapizza/tangle/releases answer
  command -v curl >/dev/null ||
    stop "curl is needed to ask GitHub for the newest release. Nothing was changed."
  # -q: no settings from ~/.curlrc. The answer is only where the address leads.
  answer="$(curl -q -sS --max-time 30 -A tangle-update -o /dev/null -w '%{redirect_url}' "$releases/latest")" ||
    stop "Could not ask GitHub for the newest release. Nothing was changed."
  [ "$answer" != "$releases" ] || stop "There is no published release of Tangle. Nothing was changed."
  [[ $answer =~ ^"$releases/tag/"(v[0-9]+\.[0-9]+\.[0-9]+)$ ]] ||
    stop "GitHub's answer does not name a release. Nothing was changed."
  echo "${BASH_REMATCH[1]}"
}

main() {
  # The command that was run, to print again if it has to be: with what was set
  # for it, quoted so that it can be pasted.
  local again="" self="$0" name
  [[ $self == */* ]] || self="./$self"
  for name in PREFIX CEF_PATH; do
    [ -z "${!name+set}" ] || again+="$name=$(printf '%q' "${!name}") "
  done
  again+="$(printf '%q ' "$self" "$@")"

  cd "$(dirname "$0")"
  [ "$(uname -s)" = Linux ] ||
    stop "update.sh is for Linux, like install.sh. Elsewhere, download the new release."
  # Removing needs no newer version.
  [ "${1:-}" != "--uninstall" ] || exec ./install.sh "$@"

  # Not just "inside a git repository": unpacked sources can sit in one that is
  # something else altogether.
  [ -e .git ] || stop "This is not a git clone, so there is nothing to update from. Nothing was changed." \
    "Get one with: git clone https://github.com/lasagnapizza/tangle"
  local changes
  changes="$(git status --porcelain --untracked-files=normal)"
  [ -z "$changes" ] || stop "There are changes here, so nothing was touched:" "$changes" \
    "Commit them or move them away, then run ./update.sh again."
  [ "$(git rev-parse --is-shallow-repository)" != true ] ||
    stop "This clone is shallow: without the history it can't tell which version is newer. Nothing was changed." \
      "Get the rest with: git fetch --unshallow"
  git remote get-url origin >/dev/null 2>&1 ||
    stop "This clone has no remote called origin to get releases from. Nothing was changed."

  local newest theirs target head status=0
  newest="$(newest_release)"
  git ls-remote --exit-code origin "refs/tags/$newest" >/dev/null || status=$?
  [ "$status" != 2 ] ||
    stop "The newest release is $newest, and origin has no such tag. Nothing was changed." \
      "If origin is a fork, bring the tag to it first."
  [ "$status" = 0 ] || stop "Could not reach origin. Nothing was changed."
  # This one tag and no other, so that no other can be in the way.
  git fetch --quiet --no-tags origin "refs/tags/$newest" ||
    stop "Could not get $newest from origin. Nothing was changed."
  theirs="$(git rev-parse FETCH_HEAD)"
  target="$(git rev-parse "$theirs^{commit}")"
  if ! git rev-parse --quiet --verify "refs/tags/$newest" >/dev/null; then
    git update-ref "refs/tags/$newest" "$theirs"
  elif [ "$(git rev-parse "refs/tags/$newest^{commit}")" != "$target" ]; then
    stop "The tag $newest here is not the one origin has. Nothing was changed." \
      "To take origin's: git fetch --force origin refs/tags/$newest:refs/tags/$newest" \
      "Then run ./update.sh again."
  fi
  head="$(git rev-parse HEAD)"

  # There while an update is unfinished, so that running this again carries on
  # although the release is checked out by then. It holds the commit the update
  # was going to and the way back to where the person was. One about another
  # commit than the one checked out is of no use any more.
  local mark marked=""
  mark="$(git rev-parse --git-path tangle-update)"
  [ ! -f "$mark" ] || [ "$(sed -n 1p "$mark")" != "$head" ] || marked=yes
  if [ "$head" = "$target" ]; then
    if [ -z "$marked" ]; then
      echo "Already on the newest version, $newest."
      echo "To build and install it again: ./install.sh"
      return
    fi
    echo "Finishing the update to $newest."
  elif git merge-base --is-ancestor "$target" HEAD; then
    echo "This copy already has $newest and more ($(git describe --tags --always)). Nothing was changed."
    return
  fi

  local branch old back=""
  old="$(git describe --tags --always)"
  if branch="$(git symbolic-ref --quiet --short HEAD)"; then
    [ "$head" = "$target" ] || back="git switch $branch"
  elif [ -n "$marked" ]; then
    back="$(sed -n 2p "$mark")"
  else
    back="git switch --detach $old"
  fi

  export CEF_PATH="${CEF_PATH:-$HOME/.local/share/cef}"
  local want fetch=""
  want="$(cef_wanted "$target")"
  if [ ! -f "$CEF_PATH/libcef.so" ] || [ "$(cef_found "$CEF_PATH")" != "$want" ]; then
    fetch=yes
    # --force deletes the folder it is given, whatever is in it. So only one that
    # says which archive it came from, as every folder filled by it does. Chromium
    # that somebody built takes hours to build again.
    if [ -d "$CEF_PATH" ] && [ -n "$(ls -A "$CEF_PATH")" ] && [ -z "$(cef_found "$CEF_PATH")" ]; then
      stop "$newest needs Chromium (CEF $want), which goes in $CEF_PATH." \
        "What is in that folder did not come from export-cef-dir, so it won't be replaced. Nothing was changed." \
        "Set CEF_PATH to a folder that is empty or not there yet, and run ./update.sh again."
    fi
    # Looked for before anything moves.
    command -v export-cef-dir >/dev/null ||
      stop "$newest needs Chromium fetched first, and export-cef-dir is not installed. Nothing was changed." \
        "Install it with: cargo install export-cef-dir" \
        "Then run ./update.sh again."
  fi

  printf '%s\n%s\n' "$target" "$back" >"$mark"
  if [ "$head" != "$target" ]; then
    git -c advice.detachedHead=false checkout --quiet "refs/tags/$newest" ||
      stop "Could not check out $newest."
    echo "Moved from $old to $newest."
  fi

  way_back() {
    [ -z "$back" ] || echo "You were on ${back##* }. To go back there: $back"
  }
  unfinished() {
    printf '%s\n' "$@" "The source is on $newest. To try again, run:" "  $again" >&2
    way_back >&2
    exit 1
  }

  if [ -n "$fetch" ]; then
    # The CEF version the release is built for, whichever export-cef-dir this is.
    export-cef-dir --force --version "$want" "$CEF_PATH" ||
      unfinished "Fetching Chromium failed. Nothing installed was touched."
  fi
  ./install.sh "$@" || unfinished "./install.sh failed. What it says above is why."
  rm -f "$mark"
  echo "Updated to $newest."
  way_back
}

main "$@"; exit
