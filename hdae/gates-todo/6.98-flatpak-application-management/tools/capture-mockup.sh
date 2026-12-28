#!/bin/sh
# Runs only the design prototype on a private native Wayland display.
set -eu
exe=${1:?usage: capture-mockup.sh EXECUTABLE OUTPUT_DIRECTORY}
output=${2:?output directory required}
scratch=$(mktemp -d /tmp/outpost-applications-design.XXXXXX)
pid=
cleanup() {
    [ -z "$pid" ] || kill "$pid" 2>/dev/null || :
    rm -rf "$scratch"
}
trap cleanup EXIT INT TERM
export XDG_RUNTIME_DIR="$scratch/runtime" XDG_CONFIG_HOME="$scratch/config"
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$output"
chmod 700 "$XDG_RUNTIME_DIR"
weston --backend=headless --width=1280 --height=900 --socket=applications-design --idle-time=0 --log="$scratch/weston.log" >/dev/null 2>&1 &
pid=$!
for attempt in 1 2 3 4 5; do
    [ ! -S "$XDG_RUNTIME_DIR/applications-design" ] || break
    sleep 1
done
export WAYLAND_DISPLAY=applications-design GDK_BACKEND=wayland GSK_RENDERER=cairo
OUTPOST_MOCKUP_CAPTURE="$output" timeout 30 "$exe"
for page in ${OUTPOST_MOCKUP_PAGES:-installed discover details updates sources}; do
    test -s "$output/$page.png"
done
printf '%s\n' 'Native GTK design captures generated; no package operations run'
