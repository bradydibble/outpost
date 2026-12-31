# GUI regression harness

The default PR/main lane runs directly on a disposable Linux Actions runner.
Outpost renders to an in-memory Wayland output through its normal scene and
Pixman renderer. No QEMU, SSH, Xvfb, physical display or GPU is required by the
local driver. macOS developers use a Linux VM as their execution environment
and run the same local command inside it.

OLM still authenticates through PAM, opens real logind sessions, records the
compositor's identity and launches the normal Workspace supervisor. Headless
mode removes the hardware VT requirement, not authentication or isolation.
Both OLM and the compositor require the default-off `test-headless` Cargo feature
and explicit `--test-headless` invocation. Ordinary builds reject that option.
The private input socket accepts pointer/key events and read-only observations;
it cannot launch applications or activate widgets. Applications remain unprivileged.

## Direct Linux setup

Use a **disposable machine only**: installation creates a synthetic account
(`outpost` / `outpost`), grants that test account passwordless sudo, and installs
the test runtime. Never use these provisioning commands on a personal desktop.
The Ubuntu setup removes globally exported per-user paths from `/etc/environment`
([runner image issue](https://github.com/actions/runner-images/issues/14649)),
preserving unrelated settings and saving the original privately under `/run`.
PAM/logind then supply each test user's own runtime and configuration directories.
The disposable Ubuntu greeter fixture disables GTK's automatic desktop-portal
lookup through its own PAM environment. Authenticated applications retain their
normal portals; this does not qualify Ubuntu's production greeter integration.
If the disposable runner uses a loopback-only DNS stub, provisioning uses its
existing systemd-resolved upstream file for private-network tests and privately
backs up the original resolver contents. No public DNS address is invented;
missing upstream DNS fails setup immediately.
Ubuntu 26.04 dependencies and runtime setup:

```sh
sudo OUTPOST_TEST_DISPOSABLE=yes sh tools/gui/install-ubuntu-deps.sh
sh tools/gui/build-local-session.sh
sudo OUTPOST_TEST_DISPOSABLE=yes sh tools/gui/install-local-session.sh
make test-e2e-headless
# Focused iteration:
make test-e2e-headless CASE=features/session::test_login_desktop_logout
```

Building requires Rust 1.92 or later. On an already-provisioned Rocky test VM,
use its native build/runtime dependencies and the same build/install/run scripts;
its existing PAM and SELinux configuration is preserved. The Linux driver checks
the host's unchanged SELinux mode; Ubuntu results are not Rocky SELinux evidence.

The runner locks the machine's OLM authority, refuses an existing authenticated
session, starts the real greeter on memory output and drives actual input. It
uses AT-SPI read-only metadata for GTK targets and outcomes. A persistent helper
per user/session avoids starting Python/GI on every poll. It clears accessibility
caches before each tree walk, restarts at session/bus changes, and bounds every
reply by time and size. It never activates widgets through accessibility. Root is needed to
reach both users' private test sockets and administer the disposable fixture.
It records installed-file checksums and rejects runtime drift. Every run writes
JSON, JUnit, screenshots, input logs, source identity and journals under
`test-results/gui`. Password keycodes are redacted. Failures return nonzero.
Cleanup stops the owned OLM service and removes its temporary service override;
it does not terminate unrelated SSH sessions. The suite has a 30-minute deadline.

Git checkout identity is collected automatically. For a source copy whose `.git`
points to another machine's worktree, explicitly pass
`OUTPOST_TEST_SOURCE_IDENTITY=/path/to/export.json` through sudo. The exported JSON
must include `head`, `status` and `tracked_diff_sha256` from the original checkout;
the runner independently hashes the actual local harness/module files.

## Adding and selecting cases

Create a Python module in `tests/gui/features/` or `tests/gui/regressions/`:

```python
"""Behavior and regression/issue reference."""
BACKEND = "system-session"

def test_editor_round_trip(desktop, report):
    desktop.login()
    desktop.editor()
    desktop.logout()
    report['checks'].append('Editor round trip')
```

The local and optional QEMU drivers discover the **same** system-session modules.
Each case starts and ends at the greeter. `login()` performs valid authentication;
`login(reject_invalid=True)` additionally exercises rejection and is required in
the dedicated login regression. Lock rejection remains a separate scenario.
Use pointer/keyboard helpers for user
actions; fixture preparation, read-only observation and labeled fault injection
may use the system adapter. Never call AT-SPI activation methods or substitute
backend calls for user actions. A failed case stops subsequent cases. Missing or
ambiguous targets, empty selections and unknown names fail visibly.

```sh
python3 tools/gui/local_session.py --list
python3 tools/gui/local_session.py --list --case features/session
make test-e2e-harness
```

The full-system fixture is 1280x800 at 100% zoom. The separate GTK component
suite covers additional sizes/scales; that is not a full-desktop scale matrix.
`controls.py` contains the experimental stricter geometry locator; its unit
checks do not imply live coverage beyond the shared system journeys.
The older standalone `probe.py` deliberately cannot replace OLM authority and
is not the supported E2E entry point.

## Sequential profiling

The runner prints START and PASSED/FAILED with elapsed time for every case,
without waiting for the suite to finish. The local driver also writes
`timings.json`: inclusive call counts and seconds for input, observations,
captures, login and logout. Nested operation times overlap; do not sum them.
Arguments and credentials are never recorded by the profiler.

Memory-output key events acknowledge key release synchronously; this backend
uses a short client-dispatch interval instead of QEMU's timed-key delay.
Readiness/focus/outcome assertions remain authoritative. QEMU retains its timed
input transport. Scenarios still execute sequentially with fresh real sessions.

## CI and coverage

`.github/workflows/gui-harness.yml` runs on every PR and push to main, without
path filters. It separates fast harness checks, native Rust/offline Flatpak/GTK
component tests, and the real headless OLM/Workspace GUI suite. Jobs have read-only
repository permissions and retain evidence for 14 days. Hosted results are the
qualification record; a local pass does not imply a hosted pass.

See [coverage](../../docs/GUI-TEST-COVERAGE.md). Native Ubuntu security is exercised
without disabling it. Rocky SELinux, physical DRM/KMS, GPU, input and other
hardware behavior require separate qualification.

## Optional Rocky VM qualification

`OUTPOST_QEMU_NATIVE_TESTS=1 make qemu-session-test` still builds/installs the exact
source RPM in a disposable Rocky VM and executes the same cases through QMP input.
It is useful for Rocky packaging/security and VM display regression coverage,
and is not used by the default Actions lane. Results are under
`.cache/outpost-qemu/session-*`. Missing acceleration fails visibly.

For an existing owned VM, `tools/qemu/gui-session.py` accepts `--monitor`, `--key`,
`--port`, `--owner`, `--artifacts`, and optional `--case`. Its development-only
`--olm-sha256` and `--launcher-sha256` accept only exact candidate checksums and
reject unrelated RPM drift. Omit both for normal packaged-install verification.
