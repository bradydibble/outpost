# Working system GUI harness

## Candidate and environment

Harness source: `1034c56` on `hdae/headless-pr-testing`; product correction
`c42f36f` on its dedicated branch, integrated as `40763f2`. Product baseline
main snapshot `5055983`. Disposable Rocky 10.3 AArch64 VM, kernel
6.12.0-264.16.1.el10_3.aarch64, SELinux Enforcing, 1280x800 at 100% zoom.
Recovered the established Makefile-created VM2226 using its retained disk with
QEMU `-display none`; user VM2222 was not touched.

Installed baseline RPM:
`outpost-0.1.0-0.1.gitcc7aefba21e1.worktree.9174de3a6c16.el10.aarch64`.
Only OLM was replaced by the development candidate. The explicit checksum mode
rejects other RPM drift. This is not a fresh full-RPM deployment qualification.

SHA-256:
- OLM binary: `35cbd58d99b2992fbef12bf6bb96f9ccaefad5b407652d349ba6949954ed8055`
- OLM main.rs: `d6741784343f53b6b0311a410926e7012c8ee62fd7f127dfe565561e868e54a8`
- OLM supervisor.rs: `31485c7a72ee6f67f4032a9df442bc043295960a543caa5f0fa2bc2175bc2c14`
Local and guest source hashes match. Strict all-target OLM Clippy and native
33 library + 5 binary tests pass. Formatting and diff checks pass.

## Live results

`.cache/session-cleanup-final/result.json`: PASS, 102.64 seconds.
- Wrong password rejected visibly; valid password entered through the GUI.
- Editor launched, received typed text (read back through AT-SPI), closed by GUI.
- GUI logout removed session identity and descendants and returned to greeter.
- Second consecutive login/logout passed without restarting OLM.
- Explicit SIGKILL of the identified authenticated worker removed compositor,
  broker and session record; another GUI login/logout succeeded.

`.cache/workspace-candidate/result.json`: PASS, 86.70 seconds.
- Cancellation preserved the original Workspace.
- Host Access, Sandboxed and Ephemeral creation each launched Editor through the
  GUI, verified its real process/domain ownership, and cleaned up on close.
- Invalid folder share showed an error; correction and root-blocked retry passed.
- GUI logout returned to the greeter.

Final combined run on committed harness `1034c56`: **PASS**, all four cases,
189.70 seconds. See `combined-result.json` and `combined-junit.xml`; complete raw
screenshots/logs are in `.cache/combined-final/`. Source identity and candidate
integrity observations are retained alongside the result. Normal sessions,
Workspace profiles, fault injection and recovery all passed consecutively.

## Failures retained and corrected

The baseline stale-record failure is retained in `.cache/session-sixth`.
The first correction exposed greeter observer startup racing bus teardown.
Read-only readiness failures now retain diagnostics and obey the caller deadline.
A first crash run (`.cache/session-cleanup-suite`) caught an orphaned privileged
broker despite successful normal logout. Parent-owned pidfd cleanup fixed it;
wrong-start-time unit checks prove unrelated processes are not signaled.
The Workspace runner correctly rejected the locally changed OLM RPM file;
explicit checksum mode now supports bounded development testing without turning
off integrity checking for the rest of the installation.

## Harness and CI scope

`make test-e2e-harness` passes on macOS and in Rocky: 23 unit/failure/locator
checks, QEMU shell contract, and four-case discovery. YAML parses locally.
The read-only PR Actions workflow is prepared but has not run remotely.
No publication was authorized. CI unit checks are labeled as non-GUI coverage.

Python feature/regression modules can be listed and selected by module or case.
Unknown/empty selection fails; a failing case stops the dependent suite. JSON,
JUnit, screenshots, input logs with password redaction, source identities,
binary hashes, journal and process state are retained. Cancellation is reported
as failure with best-effort evidence; the owning Makefile wrapper tears down its VM.

Still unproven: QEMU-free OLM/desktop startup, live scale matrix, hosted Actions
success/failure runs and a fresh full-RPM invocation of the expanded suite.
The system harness is usable; the full headless gate remains partial.
