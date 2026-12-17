#!/usr/bin/env bash
set -euo pipefail
export WGPU_BACKEND=vulkan
export XDG_CONFIG_HOME="$(mktemp -d)"
export XDG_DATA_HOME="$(mktemp -d)"
export XDG_CACHE_HOME="$(mktemp -d)"
export XDG_RUNTIME_DIR="$(mktemp -d)"
chmod 700 "$XDG_RUNTIME_DIR"
bin="$1"
"$bin" >/tmp/mochy-desktop.log 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; tail -100 /tmp/mochy-desktop.log' EXIT
window=""
for i in $(seq 1 40); do
    kill -0 "$pid"
    window="$(xdotool search --onlyvisible --pid "$pid" 2>/dev/null | head -1 || true)"
    if [ -n "$window" ]; then
        echo "DESKTOP_WINDOW_VISIBLE seconds=$i id=$window"
        break
    fi
    sleep 1
done
test -n "$window"
xdotool getwindowname "$window"
for size in '1024 768' '1280 800' '800 600' '1280 800'; do
    read -r w h <<< "$size"
    xdotool windowsize "$window" "$w" "$h"
    sleep 2
    kill -0 "$pid"
    xdotool getwindowgeometry "$window"
    echo "DESKTOP_RESIZE_ALIVE $w $h"
done
for i in 1 2 3 4 5; do
    ps -p "$pid" -o pid=,rss=,%cpu=,etime= | sed "s/^/DESKTOP_RESOURCE_SAMPLE $i /"
    sleep 2
done
kill -0 "$pid"
echo "DESKTOP_GENERAL_SMOKE_PASS software Vulkan, visible window, process survival; no playback claim"
