#!/usr/bin/env bash
# Moves this source tree to the newest release and installs it (Linux):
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

# The version of cef-dll-sys in a Cargo.lock: <crate version>+<CEF version>.
cef_version() {
  sed -n '/^name = "cef-dll-sys"$/{n;s/^version = "\(.*\)"$/\1/p;}'
}

main() {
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
  git fetch --quiet --tags origin || stop "Could not get the releases from origin. Nothing was changed."

  local newest target head
  newest="$(git tag -l | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -n 1 || true)"
  [ -n "$newest" ] || stop "There are no release tags (vX.Y.Z) here. Nothing was changed."
  target="$(git rev-parse "refs/tags/$newest^{commit}")"
  head="$(git rev-parse HEAD)"

  # There while an update is unfinished, so that running this again carries on
  # although the release is checked out by then. It holds the CEF version that
  # CEF_PATH has, and the way back to where the person was.
  local mark
  mark="$(git rev-parse --git-path tangle-update)"
  if [ "$head" = "$target" ]; then
    if [ ! -f "$mark" ]; then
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
  elif [ -f "$mark" ]; then
    back="$(sed -n 2p "$mark")"
  else
    back="git switch --detach $old"
  fi

  export CEF_PATH="${CEF_PATH:-$HOME/.local/share/cef}"
  local have want fetch=""
  want="$(git show "$target:Cargo.lock" | cef_version)"
  if [ -f "$mark" ]; then
    have="$(sed -n 1p "$mark")"
  else
    have="$(cef_version <Cargo.lock)"
  fi
  if [ ! -f "$CEF_PATH/libcef.so" ] || [ "$have" != "$want" ]; then
    fetch=yes
    # Looked for before anything moves.
    command -v export-cef-dir >/dev/null ||
      stop "$newest needs Chromium fetched first, and export-cef-dir is not installed. Nothing was changed." \
        "Install it with: cargo install export-cef-dir" \
        "Then run ./update.sh again."
    # --force deletes the folder it is given, whatever is in it.
    if [ -d "$CEF_PATH" ] && [ ! -f "$CEF_PATH/libcef.so" ] && [ ! -f "$CEF_PATH/archive.json" ] &&
      [ -n "$(ls -A "$CEF_PATH")" ]; then
      stop "$CEF_PATH has other things in it and no Chromium, so it won't be replaced. Nothing was changed." \
        "Set CEF_PATH to a folder for Chromium alone."
    fi
  fi

  printf '%s\n%s\n' "$have" "$back" >"$mark"
  if [ "$head" != "$target" ]; then
    git -c advice.detachedHead=false checkout --quiet "refs/tags/$newest" ||
      stop "Could not check out $newest."
    echo "Moved from $old to $newest."
  fi

  way_back() {
    [ -z "$back" ] || echo "You were on ${back##* }. To go back there: $back"
  }
  unfinished() {
    printf '%s\n' "$1" \
      "The source is on $newest. The installed Tangle is still the one before." \
      "Run $2 again to carry on." >&2
    way_back >&2
    exit 1
  }

  if [ -n "$fetch" ]; then
    # The CEF version the release is built for, whichever export-cef-dir this is.
    export-cef-dir --force --version "${want#*+}" "$CEF_PATH" ||
      unfinished "Fetching Chromium failed." "./update.sh"
    printf '%s\n%s\n' "$want" "$back" >"$mark"
  fi
  ./install.sh "$@" || unfinished "Building or installing failed." "./update.sh (or ./install.sh)"
  rm -f "$mark"
  echo "Updated to $newest."
  way_back
}

main "$@"; exit
