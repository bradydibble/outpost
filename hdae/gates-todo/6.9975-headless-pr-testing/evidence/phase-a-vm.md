# Phase A Rocky VM checkpoint

The owner directed use of the existing VM workflow, not Docker. A disposable
Rocky 10.3 ARM64 VM was started with `make qemu-test`, using the existing cached
cloud image/key, SSH port 2226, 8 GiB memory and a 60 GiB overlay. The user's
existing VM on port 2222 was not changed. SELinux reports Enforcing.

Source: branch `hdae/headless-pr-testing`, base `5055983`, planning commit
`cc7aefb`, plus the feasibility changes in the commit containing this report.
The production RPM build uses its captured source in `/home/outpost/src`;
prototype builds use a separate `/home/outpost/headless` copy.

## Results

- Default-build compositor tests: `cargo test --manifest-path
  crates/outpost-compositor/Cargo.toml -- --skip cosmic` exits 0: 234 passed,
  8 ignored, 73 filtered out, 485.31 seconds. The expensive cosmic subset was
  excluded; this is not a claim that every compositor test ran.

- Linux `cargo build --features test-headless` succeeded for the real compositor.
- Strict Linux Clippy with `test-headless` and `-D warnings` passes; formatting
  and `git diff --check` pass.
- Eight Python locator unit tests pass. They cover scoped selection, bounds/zoom,
  missing/hidden/disabled/duplicate targets, changed geometry and stale controls.
- Standalone `dbus-run-session` probe failed before shell startup. It opened its
  private Wayland socket and then the production Workspace launcher exited:
  `No such file or directory (os error 2)`.
- The release launcher executable exists. `/run/outpost/active-session-v1` does
  not. The launcher checks the actual compositor parent and this OLM-written
  PID/start-time record before it prepares a Workspace. This is a real session
  dependency, not a rendering failure or permission to bypass the check.
- AT-SPI diagnostic collection also failed: bus activation reported Permission
  denied under the isolated session. This remains a separate unqualified boundary;
  no SELinux or session policy was relaxed.
- No Editor, Overview, live GTK coordinate mapping, scale matrix, cleanup matrix,
  or GitHub Actions success is claimed. A1/A3 are blocked for standalone execution;
  A9 has unit evidence only. Full gate acceptance remains pending.

The prototype's private input socket initially appeared before startup completed;
readiness now requires a successful observation reply from the event loop.
Keyboard cleanup preserves the original failure rather than masking it with a
subsequent disconnected-socket error.

## Decision for Stop A

A memory output alone is insufficient for complete desktop E2E. The next design
must integrate the real OLM/session authority with headless startup, or explicitly
retain full desktop E2E in the existing VM lane and limit standalone CI to component
coverage. Recommend investigating a supported OLM-owned headless test session,
with unchanged launcher checks, before selecting the CI backend. That additional
session integration needs owner architecture review; it is not implemented here.

Guest diagnostic directory: `/home/outpost/headless-evidence-100`.
Logs and explicit pass/fail status must remain attached to the checkpoint; do not
report a shell/client launch merely from compositor compilation.

Local raw diagnostics: `.cache/headless-phase-a/startup/` and
`.cache/headless-phase-a/headless-clippy.log`. The revised readiness probe exits
nonzero with `Compositor exited 1; see compositor.log` in 1.67 seconds.

The Makefile's full production RPM build is still running at this checkpoint
(compiling first-party applications). The SSH VM is available; this does not
claim that RPM installation, greeter login, or the existing QEMU GUI regression
suite completed. Leave the disposable VM available for the next session.
