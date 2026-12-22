#!/usr/bin/env bash
# Lets an older Tangle Browser update itself to a newer one, for real: from a
# server on this machine, over the file it runs from.
#
#   packaging/update-test.sh <old> <new> [case]
#
# <old> and <new> are what gets downloaded from a release. Neither file is
# changed. Both have to be built with a throwaway key's public half in
# TANGLE_UPDATE_KEYS, and <old> with a lower version in Cargo.toml.
#
#   UPDATE_TEST_KEY      the file with that key's secret half, without a
#                        password. Needed. It signs with rsign or minisign,
#                        whichever is there. Make one with
#                        `rsign generate -E -W` or `minisign -G -W`.
#   UPDATE_TEST_BROKEN   a third build, for the case `broken` only, made with
#                        TANGLE_TEST_BROKEN=1 and any version above <old>.
#
# Cases, one at a time:
#
#   restart   "Restart now": it closes, and the new version opens (the default)
#   quit      an ordinary quit, and the next launch is the new version
#   killed    killed with an update ready, so the next launch switches, and
#             still opens the address it was given
#   second    started again while open: nothing is switched
#   broken    a new version that never draws a frame: the third launch is the
#             old version again
#   by-hand   somebody puts the new version over the file while the old one is
#             open with an update ready: it is left as it is, and opens
#   cmd-q     only on a Mac: an ordinary quit, with a closer look at what it
#             leaves behind until the next launch
#
# On Linux it brings its own screen (Xvfb). With APPIMAGE_EXTRACT_AND_RUN=1 the
# AppImage unpacks itself to run, for machines without FUSE.
#
# On a Mac the builds are .dmg files, and the old one is installed into a
# temporary folder first, never into Applications. It needs somebody logged in
# at a screen, and no leave to control the Mac. A Mac app can end in two ways,
# and both are tried: `restart` closes the window, and wherever this script
# closes Tangle itself, macOS asks it to quit, as Cmd+Q does.
set -euo pipefail

die() {
  echo "$*" >&2
  exit 1
}

# ---- what is different on each system -------------------------------------
#
# The cases further down only use these. Those for Linux come first, and a Mac
# has its own instead of some of them. For Windows, add a branch to `system` and
# a version of each function:
#
#   screen         gets a screen to draw on, if one is needed
#   version_of     prints the version of a build that is not installed
#   install_old    puts a copy of <old> in $work and sets $app to its program
#   installed      succeeds if what is at $app came from the build $1
#   launch         starts $app with the given arguments, in the background
#   ours           prints the ids of all processes of Tangle that belong to us
#   close_window   closes the window as a person would
#   put_by_hand    puts the build $1 in the place of $app, as a person would
#   nothing_held   succeeds once nothing of the version before is in use
#   stop_openers   stops what waits to open $app again
#   let_go         undoes what deleting $work does not

system() {
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) echo linux-x86_64 ;;
    Darwin-arm64) echo macos-arm64 ;;
    *) die "This test does not know $(uname -s) on $(uname -m) yet." ;;
  esac
}

screen() {
  # The number is chosen by Xvfb, so that no other screen is in the way.
  Xvfb -displayfd 3 -screen 0 1440x900x24 -nolisten tcp 3> "$work/display" 2> "$work/xvfb.txt" &
  helpers+=($!)
  until_true 10 test -s "$work/display" || die "No screen: $(cat "$work/xvfb.txt")"
  display=":$(tr -d '[:space:]' < "$work/display")"
}

# Nothing of the person's own session reaches Tangle: not the real screen, not
# the real home folder. AppImageLauncher would open a dialog.
isolated() {
  local keep=()
  [ -n "${APPIMAGE_EXTRACT_AND_RUN:-}" ] && keep+=(APPIMAGE_EXTRACT_AND_RUN=1)
  env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$work/home" XDG_RUNTIME_DIR="$work/run" \
    APPIMAGELAUNCHER_DISABLE=1 ${keep[@]+"${keep[@]}"} "$@"
}

version_of() {
  # Without a screen or a data folder, which it must not need.
  isolated TANGLE_HOME="$work/not-made" "$1" --version 2> /dev/null
}

install_old() {
  # A name of its own, to find its mounts by.
  app="$work/apps/update-test-$$.AppImage"
  mkdir -p "$work/apps"
  cp "$old" "$app"
  chmod 755 "$app"
}

installed() { cmp -s "$1" "$app"; }

launch() {
  isolated DISPLAY="$display" TANGLE_HOME="$data" TANGLE_UPDATE_URL="$url" \
    TANGLE_UPDATE_RESTART="${restart:-}" "$app" "$@" >> "$work/out.txt" 2>&1 &
  launched=$!
}

ours() {
  local process name
  for process in /proc/[0-9]*; do
    # Only Tangle itself. What keeps an AppImage mounted ends by itself, and
    # leaves a dead mount behind when it is killed.
    { read -r name < "$process/comm"; } 2> /dev/null || continue
    [ "$name" = tangle ] || continue
    # It can end at any moment, which is no news.
    if { tr '\0' '\n' < "$process/environ"; } 2> /dev/null | grep -qxF "TANGLE_HOME=$data"; then
      echo "${process#/proc/}"
    fi
  done
}

close_window() {
  python3 -I - "$display" <<'PY'
import ctypes as C, sys

X = C.CDLL("libX11.so.6")
Window = C.c_ulong
X.XOpenDisplay.restype = C.c_void_p
X.XDefaultRootWindow.restype = X.XInternAtom.restype = Window


class ClientMessage(C.Structure):
    _fields_ = [("type", C.c_int), ("serial", C.c_ulong), ("send_event", C.c_int), ("display", C.c_void_p),
                ("window", Window), ("message_type", C.c_ulong), ("format", C.c_int), ("data", C.c_long * 5),
                ("room", C.c_long * 16)]


d = C.c_void_p(X.XOpenDisplay(sys.argv[1].encode()))
root, parent, children, count = Window(), Window(), C.POINTER(Window)(), C.c_uint()
X.XQueryTree(d, Window(X.XDefaultRootWindow(d)), C.byref(root), C.byref(parent), C.byref(children), C.byref(count))
found = 0
for i in range(count.value):
    window, name = children[i], C.c_char_p()
    X.XFetchName(d, Window(window), C.byref(name))
    if b"Tangle" not in (name.value or b""):
        continue
    # What a window manager sends for a click on the close button.
    protocols, delete = (X.XInternAtom(d, n, 0) for n in (b"WM_PROTOCOLS", b"WM_DELETE_WINDOW"))
    event = ClientMessage(33, 0, 1, d, window, protocols, 32, (C.c_long * 5)(delete, 0, 0, 0, 0))
    X.XSendEvent(d, Window(window), 0, C.c_long(0), C.byref(event))
    found += 1
X.XSync(d, 0)
sys.exit(0 if found else "no window of Tangle to close")
PY
}

# One mount at most: that of the version that is open.
one_mount() { [ "$(grep -c "^$(basename "$app") " /proc/mounts)" -le 1 ]; }
nothing_held() { until_true 15 one_mount; }

put_by_hand() {
  # As a file manager does it. A program that runs can't be written into.
  cp "$1" "$app.copy"
  chmod 755 "$app.copy"
  mv "$app.copy" "$app"
}

stop_openers() { :; }
let_go() { :; }

on_a_mac() { [ "$(uname -s)" = Darwin ]; }

if on_a_mac; then
  # Everything here has a space in its name, as it has for people.
  bundle="Tangle Browser.app"
  inside="Contents/MacOS/Tangle Browser"

  screen() { :; }

  # The real home folder stays: macOS keeps the passwords' keychain in it, and
  # Chromium asks for that. Tangle's own data goes where TANGLE_HOME says.
  isolated() { env "$@"; }

  # The app in the disk image $1, copied out of it the first time.
  unpacked() {
    local place
    place="$work/builds/$(printf %s "$1" | cksum | tr -dc 0-9)"
    if [ ! -d "$place/$bundle" ]; then
      mkdir -p "$place/image"
      hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$place/image" "$1" > /dev/null || die "$1 can't be opened."
      ditto "$place/image/$bundle" "$place/$bundle" || die "There is no $bundle in $1."
      hdiutil detach "$place/image" > /dev/null || true
    fi
    echo "$place/$bundle"
  }

  version_of() {
    local build
    build="$(unpacked "$1")" || return 1
    isolated TANGLE_HOME="$work/not-made" "$build/$inside" --version 2> /dev/null
  }

  install_old() {
    app="$work/apps/$bundle"
    mkdir -p "$work/apps"
    ditto "$(unpacked "$old")" "$app"
  }

  same_app() { diff -rq "$1" "$2" > /dev/null; }
  installed() { same_app "$(unpacked "$1")" "$app"; }

  # By its full path and not through macOS, so that it gets these variables. One
  # that opens again comes through macOS.
  launch() {
    isolated TANGLE_HOME="$data" TANGLE_UPDATE_URL="$url" \
      TANGLE_UPDATE_RESTART="${restart:-}" "$app/$inside" "$@" >> "$work/out.txt" 2>&1 &
    launched=$!
  }

  # The processes that were started from the folder $1 of the app. A Mac's `ps`
  # shows the whole path of a program.
  started_from() {
    local id path
    ps -axww -o pid=,comm= | while read -r id path; do
      case "$path" in "$1"/*) echo "$id" ;; esac
    done
  }
  ours() { started_from "$app/Contents"; }

  # What the Dock does for "Quit", and what Cmd+Q comes down to. A key press or a
  # click from outside would need leave to control the Mac, and this does not.
  close_window() {
    local id
    id="$(started_from "$app/Contents/MacOS")"
    [ -n "$id" ] || die "There is no Tangle to close."
    osascript -l JavaScript - "$id" <<'JS' > /dev/null || die "macOS did not ask it to quit."
ObjC.import("AppKit");
function run(argv) {
  const app = $.NSRunningApplication.runningApplicationWithProcessIdentifier(Number(argv[0]));
  if (!app || app.isNil()) throw new Error("macOS knows no app with this id");
  if (!app.terminate) throw new Error("macOS would not ask it");
}
JS
  }

  put_by_hand() {
    # As the Finder does it: the one that is there goes to the bin.
    ditto "$(unpacked "$1")" "$app.copy"
    mv "$app" "$work/bin.app"
    mv "$app.copy" "$app"
  }

  # The shell that waits for Tangle to end, and `open` itself. Both have the app
  # at the end of their arguments. What macOS was asked for just before gets the
  # time to start, so that it can be stopped too.
  stop_openers() {
    [ -n "$app" ] || return 0
    pkill -9 -f -- "/usr/bin/open -n .*$app\$" || true
    sleep 1
  }

  one_open() { [ "$(started_from "$app/Contents/MacOS" | wc -l)" -le 1 ]; }
  nothing_held() { until_true 15 one_open; }

  let_go() {
    local image
    for image in "$data/updates/mount" "$work"/builds/*/image; do
      [ ! -d "$image" ] || hdiutil detach -force "$image" > /dev/null 2>&1 || true
    done
  }
fi

# ---- the same everywhere ---------------------------------------------------

# Runs a command until it succeeds, for so many seconds.
until_true() {
  local end=$((SECONDS + $1))
  shift
  until "$@"; do
    [ "$SECONDS" -lt "$end" ] || return 1
    sleep 0.1
  done
}

log() { cat "$data/updates/log.txt" 2> /dev/null || true; }
logged() { log | grep -qF -- "$1"; }
times_logged() { log | grep -cF -- "$1" || true; }

# Waits for Tangle to write that it got somewhere.
expect() { until_true "${2:-40}" logged "$1" || die "Not in the log: $1"; }
none_open() { [ -z "$(ours)" ]; }
expect_closed() { until_true 30 none_open || die "Tangle did not close."; }

make_board() {
  mkdir -p "$data/boards" "$work/home" "$work/run" "$work/www"
  chmod 700 "$work/run"
  local page
  for page in one two given; do
    echo "<!doctype html><title>Page $page</title><h1>Page $page</h1>" > "$work/www/$page.html"
  done
}

fill_board() {
  cat > "$data/boards/1.json" <<JSON
{"name": "Trip", "pan": [0, 0], "zoom": 0, "next_id": 3, "edges": [[1, 2]], "nodes": [
  {"id": 1, "kind": "page", "url": "$url/one.html", "pos": [0, 0], "size": [1024, 720]},
  {"id": 2, "kind": "page", "url": "$url/two.html", "pos": [1100, 0], "size": [1024, 720]}]}
JSON
  echo '{"board": 1}' > "$data/state.json"
  board_before="$(cards)"
}

# The cards of the board as it was saved, one to a line, and its links.
cards() {
  python3 -I - "$data/boards/1.json" <<'PY'
import json, sys
board = json.load(open(sys.argv[1]))
for n in board["nodes"]:
    print(n["id"], n.get("kind", "page"), n["url"], [round(v) for v in n["pos"] + n["size"]])
print(board["edges"])
PY
}

serve() {
  cat > "$work/server.py" <<'PY'
import functools, http.server, os, sys

class Handler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, form, *words):
        print(form % words, flush=True)

server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Handler, directory=sys.argv[1]))
with open(sys.argv[2] + ".new", "w") as port:
    port.write(str(server.server_port))
os.rename(sys.argv[2] + ".new", sys.argv[2])
server.serve_forever()
PY
  python3 -I "$work/server.py" "$work/www" "$work/port" > "$work/asked.txt" 2>&1 &
  helpers+=($!)
  until_true 10 test -s "$work/port" || die "The server did not start: $(cat "$work/asked.txt")"
  url="http://127.0.0.1:$(cat "$work/port")"
}

# Lays a build out as GitHub does a release, with its signed list.
publish() {
  local build="$1" version name list
  version="$(version_of "$build")" || die "$build does not say its version."
  name="$(basename "$build")"
  list="$work/www/latest/download/update.json"
  mkdir -p "$work/www/download/v$version" "$(dirname "$list")"
  cp "$build" "$work/www/download/v$version/$name"
  python3 -I - "$build" "$version" "$name" "$(system)" > "$list" <<'PY'
import hashlib, json, os, sys
build, version, name, system = sys.argv[1:]
with open(build, "rb") as file:
    digest = hashlib.sha256(file.read()).hexdigest()
print(json.dumps({"version": version, "files": {system: {"name": name, "size": os.path.getsize(build), "sha256": digest}}}))
PY
  if command -v rsign > /dev/null; then
    rsign sign -W -s "$UPDATE_TEST_KEY" -x "$list.minisig" "$list" > /dev/null
  else
    minisign -S -H -s "$UPDATE_TEST_KEY" -x "$list.minisig" -m "$list" > /dev/null < /dev/null
  fi
  published="$version"
}

expect_installed() { installed "$1" || die "The installed file is not $1."; }

# Nothing is left of an update but its record and the log. That happens right
# after the first frame is logged.
updates_empty() { [ "$(ls -A "$data/updates" | tr '\n' ' ')" = "log.txt record.json " ]; }

expect_clean() {
  local beside
  until_true 10 updates_empty || die "Left in updates/: $(ls -A "$data/updates")"
  beside="$(ls -A "$(dirname "$app")")"
  [ "$beside" = "$(basename "$app")" ] || die "Left beside the program: $beside"
  nothing_held || die "The version before is still in use."
}

# Closes Tangle, so that it saves, and compares the board with the one it had.
expect_same_board() {
  close_window
  expect_closed
  [ "$(cards)" = "$board_before" ] || die "The board changed:
$board_before
is now
$(cards)"
}

kill_all() {
  local all
  all="$(ours)"
  [ -z "$all" ] || kill -9 $all 2> /dev/null || true
}

finish() {
  local result=$?
  trap - EXIT
  # First, or it would open Tangle again as soon as that is gone.
  stop_openers || true
  kill_all
  until_true 10 none_open || true
  [ "${#helpers[@]}" = 0 ] || kill "${helpers[@]}" 2> /dev/null || true
  if [ "$result" != 0 ]; then
    echo "--- updates/log.txt" >&2
    log >&2
    echo "--- what Tangle printed" >&2
    tail -n 40 "$work/out.txt" >&2 2> /dev/null || true
    echo "--- Chromium's log" >&2
    tail -n 20 "$data/cef.log" >&2 2> /dev/null || true
  fi
  wait 2> /dev/null || true
  # Again, right before its folder goes.
  kill_all
  let_go
  rm -rf "$work"
  exit "$result"
}

# ---- the cases -------------------------------------------------------------

case_restart() {
  publish "$new"
  restart=1 launch
  expect "first frame of $published" 60
  expect_installed "$new"
  expect_clean
  expect_same_board
}

case_quit() {
  publish "$new"
  launch
  expect "$published is ready"
  expect_installed "$old"
  close_window
  expect_closed
  expect "switched to $published"
  expect_installed "$new"
  sleep 2
  none_open || die "It opened again without being asked to."
  launch
  expect "first frame of $published"
  expect_clean
  expect_same_board
}

case_killed() {
  publish "$new"
  launch
  expect "$published is ready"
  kill_all
  expect_closed
  expect_installed "$old"
  # By a name that only means something in the folder it is given in.
  (cd "$work/www" && launch given.html)
  expect "first frame of $published"
  expect_installed "$new"
  expect_clean
  close_window
  expect_closed
  cards | grep -q "file://.*/given.html" || die "The address it was started with did not open."
}

case_second() {
  publish "$new"
  launch
  expect "$published is ready"
  launch "$url/given.html"
  until_true 20 grep -q "GET /given.html" "$work/asked.txt" || die "The address did not reach the open Tangle."
  wait "$launched" || die "The second one failed."
  logged "another Tangle is open" || die "The second one did not notice the first."
  expect_installed "$old"
  [ "$(times_logged "first frame of")" = 1 ] || die "The second one opened a window of its own."
  [ "$(times_logged "switch")" = 0 ] || die "Something was switched."
}

case_by-hand() {
  publish "$new"
  launch
  expect "$published is ready"
  put_by_hand "$new"
  close_window
  expect_closed
  expect "not switching, $published is installed by now"
  launch
  expect "first frame of $published"
  expect_installed "$new"
  [ ! -e "$data/updates/old" ] || die "The new version was kept as the old one."
  expect_same_board
}

case_broken() {
  local first
  first="$(version_of "$old")"
  [ -n "${UPDATE_TEST_BROKEN:-}" ] || die "This case needs UPDATE_TEST_BROKEN."
  publish "$UPDATE_TEST_BROKEN"
  restart=1 launch
  # The restart is the first launch of it.
  expect "at launch of $published: opening"
  expect_closed
  expect_installed "$UPDATE_TEST_BROKEN"
  launch
  if wait "$launched"; then die "The broken version did not fail."; fi
  [ "$(times_logged "first frame of $first")" = 1 ] || die "The old version is back too early."
  launch
  expect "at launch of $published: putting the version before back worked"
  until_true 40 back_twice "$first" || die "The old version did not open again."
  expect_installed "$old"
  expect "$published is out, and failed too often to try again"
  expect_clean
  expect_same_board
}

# Cmd+Q ends the program from inside, right after the switch.
case_cmd-q() {
  on_a_mac || die "This case is for a Mac only."
  local before
  publish "$new"
  launch
  expect "$published is ready"
  close_window
  expect_closed
  wait "$launched" || die "It did not end well."
  [ "$(times_logged "switched to $published")" = 1 ] || die "It did not switch, or not once."
  [ "$(times_logged "opened Tangle again")" = 0 ] || die "It opened again without being asked to."
  expect_installed "$new"
  # Chromium ran from the old one until the end, so that is still there, whole.
  before="$(find "$(dirname "$app")" -maxdepth 1 -name ".tangle-update-*")"
  same_app "$(unpacked "$old")" "$before" || die "The version before is not whole: $before"
  same_app "$(unpacked "$old")" "$data/updates/old" || die "The way back is not whole."
  [ "$(cards)" = "$board_before" ] || die "The board was not saved."
  sleep 2
  none_open || die "Something is open again."
  launch
  expect "first frame of $published"
  expect_clean
  expect_same_board
}

back_twice() { [ "$(times_logged "first frame of $1")" = 2 ]; }

main() {
  [ $# -ge 2 ] || die "Usage: packaging/update-test.sh <old> <new> [restart|quit|killed|second|broken|by-hand|cmd-q]"
  old="$(realpath "$1")"
  new="$(realpath "$2")"
  local name="${3:-restart}"
  declare -F "case_$name" > /dev/null || die "There is no case called $name."
  [ -f "${UPDATE_TEST_KEY:-}" ] || die "UPDATE_TEST_KEY has to name the secret key's file."
  command -v rsign > /dev/null || command -v minisign > /dev/null || die "Neither rsign nor minisign is installed."
  system > /dev/null

  # Without links in it: a Mac's has one, and `ps` shows where it leads.
  work="$(cd "$(mktemp -d)" && pwd -P)"
  data="$work/data"
  helpers=()
  app=""
  restart=""
  trap finish EXIT
  make_board
  screen
  serve
  fill_board
  install_old
  "case_$name"
  [ ! -e "$work/not-made" ] || die "--version made a data folder."
  # Read by a person now and then, to see that it passed for the right reasons.
  log
  echo "ok: $name, from $(version_of "$old") to $published in $SECONDS s"
}

main "$@"
