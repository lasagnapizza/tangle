#!/usr/bin/env bash
# Starts a built Tangle Browser and waits for two signs of life:
#
#   1. the app drew its first frame, so the window and the GPU side work
#   2. a test page ran its script, so Chromium's other processes started and
#      can talk to the app
#
#   packaging/smoke.sh <the program> [screenshot.png]
#
# It uses a folder of its own for boards and settings and stops the app when
# done. With a second argument it also saves a picture of the screen, when the
# system has a way to take one. On Linux without a screen, run it under
# xvfb-run.
set -euo pipefail

exe="$1"
shot="${2:-}"

# Lists a process and all it started. An AppImage runs the app as a child of
# the small program in front of it, so stopping that program alone is not enough.
family() {
  local child
  echo "$1"
  if command -v pgrep >/dev/null; then
    for child in $(pgrep -P "$1" 2>/dev/null); do family "$child"; done
  fi
}

# Stops a process and all it started: asked first, then made to. Chromium
# takes its time over being asked, and the test's data is thrown away anyway.
stop_all() {
  local all
  all="$(family "$1")"
  kill $all 2>/dev/null || true
  for _ in 1 2 3 4 5 6; do
    kill -0 "$1" 2>/dev/null || break
    sleep 0.5
  done
  kill -9 $all 2>/dev/null || true
}
work="$(mktemp -d)"
mkdir -p "$work/data"

cat > "$work/smoke.html" <<'HTML'
<!doctype html><meta charset="utf-8"><title>Smoke test</title>
<body style="font: 28px sans-serif; background: #F6F1E7; color: #15172B; padding: 40px">
<h1>It runs.</h1><p id="out"></p>
<script>
  document.getElementById("out").textContent = navigator.userAgent;
  console.log("tangle-smoke-ok " + navigator.userAgent);
</script>
HTML

# Windows programs want Windows paths.
page="$work/smoke.html"
data="$work/data"
if command -v cygpath >/dev/null; then
  page="$(cygpath -w "$page")"
  data="$(cygpath -w "$data")"
fi

# TANGLE_DEBUG makes the app report its first frame and what pages log.
TANGLE_HOME="$data" TANGLE_DEBUG=1 "$exe" "$page" > "$work/log.txt" 2>&1 &
pid=$!

result=1
for second in $(seq 1 120); do
  sleep 1
  frame=no
  script=no
  grep -q "first frame" "$work/log.txt" && frame=yes
  grep -q "console tangle-smoke-ok" "$work/log.txt" && script=yes
  if [ "$frame" = yes ] && [ "$script" = yes ]; then
    echo "Up after $second s: first frame drawn, test page ran its script."
    grep -m1 "console tangle-smoke-ok" "$work/log.txt"
    result=0
    break
  fi
  if ! kill -0 "$pid" 2>/dev/null; then
    echo "The app stopped after $second s (first frame: $frame, page script: $script)." >&2
    break
  fi
done
if [ "$result" != 0 ] && kill -0 "$pid" 2>/dev/null; then
  echo "No sign of life after 120 s (first frame: $frame, page script: $script)." >&2
fi

# A picture of the screen, for a person to look at. Never the reason to fail.
if [ -n "$shot" ]; then
  sleep 3
  mkdir -p "$(dirname "$shot")"
  case "$(uname -s)" in
    Darwin) screencapture -x "$shot" || true ;;
    Linux) import -window root "$shot" 2>/dev/null || xwd -root -silent 2>/dev/null | convert xwd:- "$shot" 2>/dev/null || true ;;
    *)
      powershell -NoProfile -Command "
        Add-Type -AssemblyName System.Windows.Forms, System.Drawing
        \$b = [System.Windows.Forms.SystemInformation]::VirtualScreen
        \$bmp = New-Object System.Drawing.Bitmap \$b.Width, \$b.Height
        [System.Drawing.Graphics]::FromImage(\$bmp).CopyFromScreen(\$b.Left, \$b.Top, 0, 0, \$bmp.Size)
        \$bmp.Save('$(cygpath -w "$shot")')" || true
      ;;
  esac
  [ -f "$shot" ] && echo "Screen saved to $shot."
fi

# On Windows, Chromium's other processes outlive a plain kill, so the whole
# tree under this one goes. Nothing else that is running is touched.
if [ -r "/proc/$pid/winpid" ] && command -v taskkill >/dev/null; then
  taskkill //F //T //PID "$(cat "/proc/$pid/winpid")" >/dev/null 2>&1 || true
fi
stop_all "$pid"
wait "$pid" 2>/dev/null || true

if [ "$result" != 0 ]; then
  echo "--- what the app printed" >&2
  tail -n 60 "$work/log.txt" >&2
  if [ -f "$work/data/cef.log" ]; then
    echo "--- Chromium's log" >&2
    tail -n 40 "$work/data/cef.log" >&2
  fi
fi
exit "$result"
