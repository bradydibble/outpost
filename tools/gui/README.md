# GUI regression harness

The usable system lane runs real OLM/GTK/Workspace behavior in a disposable
Rocky VM with a hidden display. The separate QEMU-free prototype remains blocked
on session integration; do not describe it as passing E2E coverage.

## QEMU-free feasibility prototype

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

## Full OLM system journey

`make qemu-session-test` creates a disposable Rocky VM with its virtual display
hidden (`-display none`). It installs the matching RPM, uses the real OLM greeter,
and runs `tests/gui/features/session.py` through `tools/qemu/gui-session.py`.
The modules cover rejected/accepted login, Editor input/close, consecutive GUI
logouts, and explicit PAM-worker crash injection followed by login recovery.
The existing OLM protocol tests remain separate.

This lane uses QEMU keyboard/tablet input. AT-SPI reads labels and results; SSH
prepares the synthetic account and reads session/process state. No test call
submits authentication or logout directly. The runner refuses VMs without its
matching ownership marker, bounds execution to ten minutes and redacts password
keycodes. The enclosing Makefile harness discards its VM on success or failure.

The initial system fixture is 1280x800 at 100% zoom. Existing calibrated Workspace
clicks and centered native-dialog bounds are used; this lane does not establish
the new headless geometry locator or its scale matrix. Failure captures and JSON
results are stored in the QEMU cache's `session-*` directory. Live result status
belongs in the active gate, not in this command description.

## Adding and selecting system cases

Put a Python file under `tests/gui/features/` or `tests/gui/regressions/`:

```python
"""Describe the behavior and its regression/issue reference."""
BACKEND = "qemu-session"

def test_editor_round_trip(desktop, report):
    desktop.login()
    desktop.editor()
    desktop.logout()
    report['checks'].append('Editor round trip')
```

Each case starts and ends at the greeter. Use actual pointer/keyboard helpers;
SSH is for fixture preparation, read-only observations and explicitly labeled
fault injection. Never activate AT-SPI actions or directly invoke application
backends. A failed case stops the suite so later cases cannot inherit bad state.

List cases without a VM:

```sh
python3 tools/qemu/gui-session.py --list
python3 tools/qemu/gui-session.py --list --case features/session
```

For an already-owned disposable fixture, supply `--monitor`, `--key`, `--port`,
`--owner`, and `--artifacts`. Add `--case features/session` or an exact
`--case features/session::test_login_desktop_logout`. Without selection, all
`qemu-session` cases run. Unknown/empty selections fail. Use `make qemu-session-test`
for provisioning/build/cleanup rather than preparing a personal session.

Every run writes `result.json` and `junit.xml`; failures retain screenshots and
observer errors. SIGINT/SIGTERM become failures with best-effort evidence; the
outer Makefile harness owns VM teardown. Password keycodes are redacted.
Unit checks (no VM):

```sh
python3 -m unittest discover -s tools/gui -p 'test_*.py' -v
python3 tests/test-gui-session.py
python3 tests/test-gui-workspaces.py
sh tests/check-qemu-harness.sh
```

The existing `make qemu-gui-test` separately covers Host Access, Ephemeral,
Sandboxed, cancellation and invalid-share recovery. Neither lane qualifies a
physical GPU or a different display scale. A read-only PR Actions workflow runs `make test-e2e-harness` on Ubuntu; it is
explicitly labeled as unit coverage. Actual Actions execution and the QEMU-free
full desktop remain pending; no green CI claim is made.

For rapid iteration, an existing owned VM may use
`--olm-sha256 <exact-built-binary-sha256>`. The harness requires that checksum and
rejects other RPM drift. The separate `--launcher-sha256` option permits only an
exact Workspace launcher candidate at `/usr/local/bin/outpost-workspace-launcher`.
Each supplied candidate is independently verified; neither option permits unrelated
RPM changes. The runner records
this explicitly as a development candidate, not a clean packaged-install proof.
Omit both options for normal RPM integrity enforcement. The complete GUI suite
has a 30-minute deadline.

## Required PR and main checks

The `Desktop regression tests` workflow runs on pull requests and pushes to
`main`. The fast harness job is separate from the Rocky full-system job. The
latter enables `OUTPOST_QEMU_NATIVE_TESTS=1`, which also runs every production
crate/application's default Rust tests, isolated GTK settings/storefront/greeter
checks and offline Flatpak lifecycle tests before real GUI input.

See [the coverage map](../../docs/GUI-TEST-COVERAGE.md) for the boundaries and how
to add a module. ARM64 macOS remains supported; Linux x86_64 uses native QEMU/KVM
with a fresh OVMF variables file. Missing acceleration fails CI visibly.
