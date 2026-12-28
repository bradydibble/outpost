#!/bin/sh
# Run production GTK widgets on a private display without changing the session.
set -eu
root=${OUTPOST_SOURCE_ROOT:-$(git rev-parse --show-toplevel)}
cd "$root"
export XDG_RUNTIME_DIR=$(mktemp -d /tmp/outpost-storefront-ui.XXXXXX)
export XDG_CONFIG_HOME="$XDG_RUNTIME_DIR/config"
mkdir -p "$XDG_CONFIG_HOME"
export WAYLAND_DISPLAY=storefront-test GDK_BACKEND=wayland GSK_RENDERER=cairo GTK_A11Y=none
weston --backend=headless-backend.so --socket="$WAYLAND_DISPLAY" --width=1280 --height=900 --idle-time=0 >"$XDG_RUNTIME_DIR/weston.log" 2>&1 &
weston_pid=$!
trap 'kill "$weston_pid" 2>/dev/null || true; rm -rf "$XDG_RUNTIME_DIR"' EXIT HUP INT TERM
attempt=0
while [ ! -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]; do
    attempt=$((attempt + 1))
    [ "$attempt" -lt 30 ] || { cat "$XDG_RUNTIME_DIR/weston.log"; exit 1; }
    sleep .1
done
for test in native_storefront_navigation_and_full_catalog_search applications_use_equal_full_width_tiles_and_reset_favorites; do
    cargo test --locked --manifest-path crates/outpost-shell/Cargo.toml "$test" -- --ignored --test-threads=1
done
