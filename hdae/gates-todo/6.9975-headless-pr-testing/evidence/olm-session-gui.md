# Full OLM GUI regression — implemented, failing on logout cleanup

## Tested environment

Disposable Rocky 10.3 ARM64 VM, SSH 2226, 1280x800, 100% zoom, one Host Access
Workspace with root blocked; SELinux Enforcing. The existing `make qemu-test`
VM completed its source build and RPM installation. No real user VM was changed.

Installed production RPM:
`outpost-0.1.0-0.1.gitcc7aefba21e1.worktree.9174de3a6c16.el10.aarch64`.
This is the captured baseline production build from the previous run, **not** the
later memory-output compositor prototype. Binary checksums and `rpm -V` are in
`.cache/session-sixth/identity.txt` and `login-binaries.txt`. This establishes the
new test against that baseline; it does not satisfy exact-candidate A6 coverage.

## New runnable test

`make qemu-session-test` prepares a disposable VM, configures the fixed laboratory
fixture and starts the real greeter without socket-based authentication. It runs
`tools/qemu/gui-session.py`, whose feature steps live in
`tests/gui/features/session.py`. The new Makefile orchestration uses QEMU's hidden
display mode. In this verification the same Python runner used the already-owned
VM, which retained its visible QEMU window; a fresh full Make invocation has not
been run.

The runner sends ordinary QEMU keyboard/tablet events. AT-SPI only observes the
UI. Password key events are excluded from input artifacts. A matching VM ownership
marker is required; a five-minute deadline and nonzero failures are enforced.
The Makefile's existing cleanup discards its own overlay. On the retained review
VM, failed-run state is left intact for diagnosis.

## Live result

Final behavioral run: `.cache/session-sixth/result.json`, exit **1**, 91.93 seconds.

- Passed: enter username and wrong password through the greeter, observe visible
  rejection and absence of an authenticated session.
- Passed: enter correct password, observe OLM's active-session record and desktop.
- Passed: open Applications, launch Editor, type `gui smoke`, read the text through
  AT-SPI, clear it, and click the actual Close button; window disappears.
- Failed: activate the focused Log Out button in the real Power dialog and wait
  for OLM's active-session record to disappear.
- Independent read-only check: the greeter returned, but the record still referred
  to PID 31063; that process no longer existed. Journal reports
  `cycle-failed class=runtime error=authenticated session worker failed`.

The asserted logout failure is not converted into a pass merely because the
login screen is visible. Session cleanup is part of the required outcome.

Earlier attempts exposed harness errors, all corrected before this reproduction:
private-home observer permissions, GI Text method-name collision, startup focus,
unsupported Alt+F4 assumption and GTK label coordinates excluding button padding.
Logout now traverses keyboard focus and verifies the owning Log Out button before
pressing Return. Password entry likewise requires the password field's focus.

## Source diagnosis and next boundary

The compositor logs out through `loginctl terminate-session`. OLM's PAM worker
owns the normal record-removal code; its parent waits for the worker but does not
perform equivalent record cleanup on worker death. The observed logind scope
termination and worker failure are consistent with that cleanup being interrupted.
The stale record was verified directly; no session records were forged/deleted by
the test to bypass this failure.

A10 remains **failed**. The overall gate remains partial; QEMU-free OLM startup,
full module framework, scale matrix and Actions are not complete.
The proposed bounded product correction is in
[the cleanup proposal](../logout-cleanup-proposal.md), pending owner authorization.

## Harness verification

- `python3 tests/test-gui-session.py`: 2 passed (password-event redaction on error,
  refusal of an unowned VM without GUI input/evidence collection).
- `python3 tests/test-gui-workspaces.py`: 6 existing runner checks passed.
- `sh tests/check-qemu-harness.sh`: passed.
- Python compilation, shell syntax and `git diff --check`: passed.

These are harness/unit checks; they do not replace the failing live result above.
