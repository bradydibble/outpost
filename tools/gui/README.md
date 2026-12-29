# Headless feasibility prototype

This is Phase A work for the headless PR-testing gate, **not a passing E2E
framework**. The memory-output compositor builds, but a standalone launch cannot
start Workspaces: the production launcher requires the active session record
owned by Outpost Login Manager. No session checks are bypassed. Resolve that
integration at Stop A before expanding the framework or enabling CI.

The output uses the existing compositor scene, Pixman renderer, keyboard and
pointer handlers. The default-off `test-headless` Cargo feature enables a private
input/observation socket; ordinary builds reject `--test-headless`. It accepts
physical pointer coordinates and XKB keycodes, not application-launch or widget
activation commands. Snapshots report existing scene geometry; PNG capture reads
the composed canvas.

`controls.py` resolves exact AT-SPI roles/names within a process and window,
validates visibility, sensitivity, bounds and scale, then rechecks the target
before input. `atspi.py` only reads metadata. The coordinate mapping still needs
live verification, including popovers and changed zoom. Unit tests are not that
proof.

## Checks

From the repository root:

```sh
python3 -m unittest discover -s tools/gui -p 'test_*.py' -v
cargo fmt --manifest-path crates/outpost-compositor/Cargo.toml --check
```

On the disposable Rocky VM provisioned by the existing `make qemu-test` workflow:

```sh
cargo build --manifest-path crates/outpost-compositor/Cargo.toml --features test-headless
# Additional probe packages: dbus-daemon, python3-gobject-base, at-spi2-core.
timeout 90 dbus-run-session -- python3 tools/gui/probe.py \
  --compositor "$PWD/crates/outpost-compositor/target/debug/outpost-compositor" \
  --artifacts /tmp/outpost-headless-evidence --zoom 100
```

The last command currently fails at the documented session boundary. A new
private HOME/XDG tree and bus are used; the probe terminates its compositor
process group and retains its private directory for diagnosis. Full interruption
cleanup, per-case execution, source identity, CI and failure-matrix support are
not implemented. Do not run this against a real user's session or alter the
production session record to make the probe pass.

`tests/gui/features/applications_smoke.py` shows the proposed readable module
format: real key presses, metadata-located button clicks, and an observed window
assertion. It is not yet a completed Editor/Overview/close journey. The full module
runner and template follow the feasibility checkpoint.
