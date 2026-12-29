# Critical-path and continuous regression expansion

Owner request: basic functionality and critical user paths, automatically tested
on every PR and every push/merge to main. Implementation remains on
`hdae/headless-pr-testing`; publication and gate closure are not authorized.

## Coverage and execution

See [coverage map](../../../../docs/GUI-TEST-COVERAGE.md) for the distinction
between real desktop input, native GTK component checks, model tests and hardware
qualification. Every production crate and bundled application runs its default
Rust tests. Required GTK test names must exist; zero matching tests fail.
The offline Flatpak fixture rejects consent, installs, checks inventory, updates
to a different commit and removes the app without contacting Flathub.

Nine discovered GUI cases cover application search/launch, Editor clipboard and
save/reopen, Files and Workspace search, lock/unlock, consecutive login/logout,
appearance persistence, all Workspace profiles/recovery, and worker-crash recovery.
Actions are QMP keyboard/pointer input; AT-SPI is read-only observation. Synthetic
password keycodes are redacted. The owned disposable VM marker, exact installed
candidate verification, per-step waits and ten-minute suite deadline remain.

## CI

`.github/workflows/gui-harness.yml` has no path filters: `pull_request`, push to
`main`, and manual dispatch. A fast harness job is followed independently by the
Rocky full-system job. The latter builds and installs the exact checkout RPM,
runs native/GTK/Flatpak checks, then GUI journeys; failures fail the job.
Linux uses native x86_64 QEMU/KVM with private writable UEFI variables. ARM
laboratory support and cache names remain intact. Missing KVM fails explicitly.
Read-only checkout credentials, pinned Actions and 14-day artifacts are configured.
No publication, branch-protection change or remote Actions run occurred.

## Test repairs found by the expanded run

- A theme assertion treated the dark stylesheet as a prefix of the light one,
  despite shared rules appended after palette overrides. It now compares actual
  geometry declarations and includes a mutation check. Product styles unchanged.
- GTK review snapshots could run before a render node existed. A bounded wait for
  a rendered node replaces the immediate unwrap; assertions and captures remain.
- The GUI settings helper now explicitly closes and observes the popup instead
  of assuming Escape closed it, which previously toggled it shut on the next step.
- The retained VM initially lacked Weston. Installed the same dependency already
  included in CI; no SELinux or session-boundary relaxation.

## Qualification boundary

The retained ARM Rocky 10.3 VM uses SELinux Enforcing, 1280x800 and 100% zoom.
Its installed RPM is the recorded earlier baseline with only the explicitly
checksummed OLM development candidate. This is development GUI evidence, not a
fresh RPM qualification of this checkout. Native tests use current source;
150 source/test inputs were compared byte-for-byte with the guest copy.

The x86 QEMU argument/firmware tests and Actionlint pass locally. Actual hosted
Linux/KVM execution, a fresh full RPM run, QEMU-free OLM startup and the complete
full-system scale matrix remain unverified. Physical devices and suspend/resume
still require hardware qualification. Gate 6.9975 remains partial and open.

## Final results

- **9/9 combined real GUI cases passed in 446.92 seconds**. See
  [JSON](critical-result.json), [JUnit](critical-junit.xml),
  [source identity](critical-source-identity.json) and
  [candidate verification](critical-candidate-verification.txt).
- **801 default Rust tests passed**, plus **25 GTK test executions** (22 shell
  including the layout variants, 3 greeter), and the offline Flatpak lifecycle.
  See [native counts and log hashes](native-results.json). Default ignored tests
  remain explicit; selected private-display tests are run separately. This is
  not a claim that hardware probes, visual exports or timing audits all ran.
- The complete `tools/test-native-suite.sh` passed on the distro Rust toolchain;
  after adding five shell and two greeter cases, the complete GTK selection was
  rerun successfully. No Rust production behavior changed during this expansion.
- `make test-e2e-harness`: 26 unit checks, shell contract and all 9 discovered
  cases passed. Actionlint 1.7.7, shell syntax, Python compilation and Git
  whitespace checks passed.
- Native source/test inputs: 150 files matched the guest copy at `edceaf9`.
  Raw native logs and GUI screenshots are retained under local `.cache/`.

Changes were committed with sign-off in `89959f7`, `3cabea0`, `b77759d`,
`a147e0c` and `edceaf9`, followed by this evidence checkpoint. No push or merge.
Next: owner review and authorized publication, then observe the first hosted
x86_64 Actions run. Do not claim hosted CI or fresh RPM qualification before it
passes.
