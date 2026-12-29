#!/bin/sh
# Exercise greeter GTK tests on an isolated display, never the active login.
set -eu
exe=${1:?usage: test-login-splash.sh GREETER_TEST_EXECUTABLE [TEST_FILTER]}
scratch=$(mktemp -d /tmp/outpost-login-splash.XXXXXX)
pid=
cleanup() {
    [ -z "$pid" ] || kill "$pid" 2>/dev/null || :
    rm -rf "$scratch"
}
trap cleanup EXIT INT TERM
export XDG_RUNTIME_DIR="$scratch/runtime" XDG_CONFIG_HOME="$scratch/config"
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME"
chmod 700 "$XDG_RUNTIME_DIR"
weston --backend=headless --width=1280 --height=800 --socket=splash-review --idle-time=0 --log="$scratch/weston.log" &
pid=$!
for attempt in 1 2 3 4 5; do
    [ ! -S "$XDG_RUNTIME_DIR/splash-review" ] || break
    sleep 1
done
export WAYLAND_DISPLAY=splash-review GDK_BACKEND=wayland GSK_RENDERER=cairo
"$exe" "${2:-startup::native_tests}" --ignored --list | grep -E ': test$' >/dev/null || {
    printf '%s\n' 'Required greeter tests were not found' >&2; exit 1;
}
"$exe" "${2:-startup::native_tests}" --ignored --nocapture
