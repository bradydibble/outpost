#!/bin/sh
# Isolated Wi-Fi UI journey: private NetworkManager fixture, no host mutations.
set -eu
exe=${1:?usage: test-wifi-ui.sh /absolute/shell-test-executable [capture-directory]}
case "$exe" in /*) ;; *) exe="$PWD/$exe" ;; esac
scratch=$(mktemp -d /tmp/outpost-wifi-ui.XXXXXX)
pid=
cleanup() { if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || :; wait "$pid" 2>/dev/null || :; fi; rm -rf "$scratch"; }
trap cleanup EXIT HUP INT TERM
export XDG_RUNTIME_DIR="$scratch/runtime" XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data"
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME"
chmod 700 "$XDG_RUNTIME_DIR"
weston --backend=headless --width=1280 --height=900 --socket=wifi-review --idle-time=0 --log="$scratch/weston.log" >/dev/null 2>&1 &
pid=$!
for attempt in 1 2 3 4 5; do [ ! -S "$XDG_RUNTIME_DIR/wifi-review" ] || break; sleep 1; done
export WAYLAND_DISPLAY=wifi-review GDK_BACKEND=wayland GSK_RENDERER=cairo
if [ "$#" -ge 2 ]; then export OUTPOST_UI_REVIEW_DIR="$2"; fi
"$exe" wifi::tests::native_wifi_journey --ignored --nocapture
