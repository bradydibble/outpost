#!/bin/sh
# Build the same production products, with explicit virtual-output test support.
set -eu
[ "$(uname -s)" = Linux ] || exit 2
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
cd "$root"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$root/target/headless"}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}
while IFS= read -r manifest; do
    case "$manifest" in
        crates/outpost-compositor/Cargo.toml|crates/outpost-login-manager/Cargo.toml)
            cargo build --release --locked --manifest-path "$manifest" --features test-headless ;;
        *) cargo build --release --locked --manifest-path "$manifest" ;;
    esac
done < tools/rpm/manifests
