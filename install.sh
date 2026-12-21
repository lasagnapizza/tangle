#!/usr/bin/env bash
# Builds tangle from this source tree and installs it for the current user (Linux):
#   ~/.local/lib/tangle/   the app and its copy of the CEF runtime
#   ~/.local/bin/tangle    the command
#   an app-menu entry and an icon
#
#   ./install.sh              build and install
#   ./install.sh --uninstall  remove it again (your boards stay)
#   PREFIX=/opt/x ./install.sh  install somewhere else
#
# It builds the same folder a Linux download unpacks to (packaging/linux.sh)
# and runs the installer inside it (packaging/linux/install.sh).
set -euo pipefail
cd "$(dirname "$0")"

if [ "${1:-}" = "--uninstall" ]; then
  exec packaging/linux/install.sh --uninstall
fi

export CEF_PATH="${CEF_PATH:-$HOME/.local/share/cef}"
if [ ! -f "$CEF_PATH/libcef.so" ]; then
  echo "No CEF at $CEF_PATH. Fetch it with:" >&2
  echo "  cargo install export-cef-dir && export-cef-dir --force \"$CEF_PATH\"" >&2
  exit 1
fi

packaging/linux.sh --folder
exec "dist/tangle-browser-linux-$(uname -m)/install.sh" "$@"
