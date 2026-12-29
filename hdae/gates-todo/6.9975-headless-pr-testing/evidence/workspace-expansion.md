# Workspace expansion verification

Owner authorized successful volume, capability and failure coverage, then explicitly
approved the discovered startup correction on the current branch. Both gates remain
open for human review; no publication is authorized.

## Behavior and diagnostic history

- The account-restriction GUI case originally failed with “the host system bus is
  unavailable” before any application started. The corrected launcher retains one
  staged socket for the filtered proxy and masks both direct routes before apps.
- Ephemeral RO/RW and Sandboxed RO/RW probes verify actual reads, EROFS denial and
  retained host writes, from a GUI-launched Terminal in the Editor's namespaces.
- Positive and negative capability fixtures cover root, network, camera, audio,
  USB, document FUSE mount, accounts, package paths and system configuration.
- Failed mount setup preserves the error/retry UI and cleans up process descendants.
  A raw host-mount equality check initially caught asynchronous removal of the
  logged-out greeter's `/run/user/988` mount. Only that separately identified
  greeter runtime path is excluded; every other mount is still compared exactly.
- GIO ListNames validates the filtered bus. The sd-bus CLI returned transport
  errors in this private-PID fixture although GIO, used by Outpost, succeeds.
- A failed retained-VM run left saved test Workspaces and stale runtime records.
  The harness now rejects any initial inventory other than Workspace 1 before
  creating its fixture. Only failed-run fixture preferences were reset, then the
  owned VM was rebooted before the clean proof. CI uses a disposable VM per run.

## Native verification

`OUTPOST_TEST_DISPOSABLE=yes sh tools/test-native-suite.sh ARTIFACTS` passed in
Rocky 10.3 ARM64: 801 default Rust tests, 25 isolated GTK executions and offline
Flatpak consent-reject/install/update/remove. Workspace strict Clippy and formatting
pass. The harness has 28 passing unit checks plus the shell contract and 18
registered GUI cases. See `workspace-native-results.json` for native counts.

## Final GUI verification

The clean focused run passed both account restriction and mount-failure/retry
in 155.38 seconds; see `workspace-focused-result.json` and its JUnit report.
The complete 18-case GUI suite passed in 1250.05 seconds (20 minutes 50 seconds).
See `workspace-full-result.json`, `workspace-full-junit.xml`, the twelve actual
application outputs in `workspace-probes.json`, and `workspace-source-identity.json`.
All 143 native Rust source, manifest and lockfile inputs match the checkout.

Both product and harness changes were committed with sign-off: startup correction
`607a5a0`; test expansion `32ee8fc`. The final run used exactly the committed code.
The VM returned to the greeter, with no authenticated session remaining.

Reproduce on a fresh disposable VM with:

```sh
make test-e2e-harness
OUTPOST_QEMU_NATIVE_TESTS=1 make qemu-session-test
```

For the retained development fixture, the full run used `tools/qemu/gui-session.py`
with no `--case` filters, port 2226, owner `critical-path-test`, and both explicit
hashes in `workspace-candidate-verification.txt`. The framework discovers all
feature/regression modules automatically in the PR/main CI job. No workflow
publication or hosted run occurred in this turn.

## Limits

The retained VM uses explicit OLM and Workspace-launcher checksums over the earlier
RPM baseline. Other RPM drift is rejected. This is not fresh-RPM qualification.
Hosted x86_64 Actions, QEMU-free OLM, full-system scale and hardware qualification
remain unverified. Device fixtures test exposure, not real peripheral behavior.
