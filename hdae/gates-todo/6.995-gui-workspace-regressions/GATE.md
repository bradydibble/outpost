# Workspace creation and GUI regression suite

## Goal and authorization
Owner approved reproducing and fixing Sandboxed/Ephemeral creation, then implementing
the proposed real GUI lifecycle suite on a dedicated branch. Stop with the fix and
runnable suite for owner review; no deployment to the owner's laptop, push, merge,
or gate closure is implied.

## Scope
- Diagnose the reported creation failure using the installed production path.
- Correct the proven cause without weakening Workspace policy or adding a bypass.
- Exercise actual pointer/keyboard input in a disposable visible QEMU desktop.
- Create Host Access, Sandboxed and Ephemeral Workspaces; verify running policy,
  application launch, Overview navigation, close and process cleanup.
- Cover cancellation, failed creation and successful retry.
- Retain screenshots, bounded logs, source/package identity and pass/fail results.
- Document one repeatable entry point using existing QEMU infrastructure.

## Non-goals
Broad Applications/Files/Settings coverage is a later expansion. No new production
test-control API, alternate rendering path, relaxed isolation, live host network
mutation or hardware qualification.

## Acceptance and verification
1. Reproduce the failure and identify its cause; retain failing evidence before fix.
2. All three profiles start through GUI input and the real launcher/supervisor.
3. Launch a real application in each and verify both its window and owning domain.
4. Cancel leaves no new Workspace; a failed creation remains visibly recoverable.
5. Close removes only test-owned Workspaces and their descendant processes.
6. Runner exits nonzero for a failed checkpoint and captures diagnostic artifacts.
7. Relevant Rust regressions, strict Clippy and harness checks pass.

## Completed work
- Confirmed current wizard test uses GTK input but a fake success backend.
- Existing QEMU harness supplies virtual input and runtime state observations.
- Review VM remains on 0c182e3; owner's last known laptop address is unreachable.
- Clean RPM 549139c built and installed in disposable VM 2224, SELinux enforcing.
  Existing VM 2222 is preserved. QMP hardware input reproduced GUI creation failure.
- First confirmed cause: broker SELinux policy cannot read launcher process state,
  receive the namespace FD or read resolver configuration. Packaged policy correction now permits the existing authenticated setup path;
  SELinux stays enforcing. Network-only ip children avoid unnecessary /sys remounts.
- OLM omitted CAP_MKNOD needed by trusted private FUSE startup. Restored only
  to the service ceiling; private applications still drop MKNOD/SYS_ADMIN/NET_ADMIN.
- Sandboxed and Ephemeral creation, real Editor launch and descendant cleanup
  succeeded through QMP hardware input. Portal readiness ordering is unchanged.
- Native Workspace tests: 59 passed, two root-only tests ignored; strict Clippy
  and QEMU harness contract passed. Log: /tmp/outpost-gui-native-tests.log.
- Portable workspace library baseline: 32 tests passed.
- GUI driver foundation captures the real QEMU scanout, emits hardware input,
  records bounded diagnostics and refuses an unmarked VM. Six runner checks pass.
  Full lifecycle journeys pass in both the development VM and a fresh exact-source RPM VM.

## Verification evidence
Final command (2026-12-28):

```sh
OUTPOST_QEMU_CACHE_DIR=/Users/gmk/git/desktop/outpost/.cache/outpost-qemu \
OUTPOST_QEMU_SSH_PORT=2225 OUTPOST_QEMU_MEMORY=6144 \
OUTPOST_QEMU_DISK_SIZE=60G make qemu-gui-test
```

Exit 0. Fresh Rocky Linux 10.3 AArch64 VM installed and verified
`outpost-0.1.0-0.1.git351e44818eb3.el10.aarch64`. All five GUI journeys passed
in 60 seconds. The harness powered off and discarded its VM.
Artifacts retained at
`/Users/gmk/git/desktop/outpost/.cache/outpost-qemu/gui-20261228-134829-71044/`;
build/run log `/tmp/outpost-gui-package-run.log`.

| Criterion | Result and evidence |
| --- | --- |
| 1: reproduce and diagnose | Passed: baseline RPM 549139c failed through real GUI input with SELinux enforcing. `.cache/gui-regression-baseline/sandboxed-failure.png` retains the visible failure. Broker AVCs and launcher diagnostics identified process/namespace/resolver permissions, unnecessary sysfs remount and missing trusted-startup MKNOD capability. |
| 2: three profiles | Passed: final `result.json`, `host-access-created.png`, `sandboxed-created.png`, `ephemeral-created.png`; each journey asserts effective profile and enforcing SELinux. |
| 3: application domain | Passed: each `*-editor.png`, real window observation, supervisor ancestry, private mount/PID namespaces and application capability checks. Root-blocked retry also asserts NO_NEW_PRIVS. |
| 4: cancellation and recovery | Passed: `cancelled.png`, `invalid-share.png`, `root-blocked-retry.png`; invalid folder produces visible validation failure, correction permits a real launch. |
| 5: close and cleanup | Passed: each `*-closed.png`, all recorded descendants gone, original Workspace supervisor PID unchanged. |
| 6: runner failure | Passed: six tests in `tests/test-gui-workspaces.py` cover missing outcomes, QMP disconnect/errors/events, unowned VM refusal and failed journey exit/evidence. Runtime keeps screenshots, bounded journal/audit, identity and state. |
| 7: regressions | Passed: 59 native Workspace tests (two root-only tests ignored), strict all-target Clippy, six runner checks, `tests/check-qemu-harness.sh`, shell syntax and diff checks. Fresh RPM build and installed integrity also passed. |

Native commands:

```sh
cargo test --locked --manifest-path crates/outpost-workspace/Cargo.toml
cargo clippy --locked --manifest-path crates/outpost-workspace/Cargo.toml --all-targets -- -D warnings
PYTHONDONTWRITEBYTECODE=1 python3 tests/test-gui-workspaces.py
sh tests/check-qemu-harness.sh
sh -n tools/qemu/qemu-test.sh
git diff --check
```

## Decisions and limitations
- Input uses actual QMP keyboard/tablet events. AT-SPI and runtime state are
  read-only observers, never substitutes for production creation or launch.
- The reference fixture is 1280x800 at 100% scale. This is not hardware or broad
  application qualification; owner's visual review remains pending.
- Failure/retry covers invalid-folder GUI validation, not an injected backend
  crash. The original backend failure was separately reproduced before the fix.
- Ephemeral with networking enabled retains its existing host-network behavior;
  private network namespace checks apply to Sandboxed or network-disabled domains.
- SELinux stays enforcing; no allow-unlabeled rule or permissive fallback.
  Existing inherited-terminal audit noise is not represented as zero AVCs.
- No data migration or new production control API. Tests are disposable and
  preserve the existing user VM on port 2222. Development VM 2224 is powered off.

## Remaining work
Implementation and verification complete. Owner review and publication direction
remain; no further implementation is authorized by this checkpoint.

## Delivery
Branch: hdae/gui-workspace-regressions. Base: main 15398ab.
Signed commits: 549139c (scope), bbca14d (Workspace correction), 351e448 (GUI suite),
plus final evidence/checkpoint commit. PR intended, publication requires owner
direction. Gate remains open for human review.

## Checkpoint
Status: passed; awaiting owner review, not accepted or closed.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shift.
Next: owner reviews fix and runnable suite. No laptop deployment, push, merge,
PR creation or gate closure performed.
Runnable procedure: tools/qemu/README.md, Workspace GUI regressions.

## PR publication
Owner explicitly authorized push and PR creation after verification. Published
[PR #39](https://github.com/gmkurtzer/outpost/pull/39) against main.
Implementation and test evidence are unchanged; next action is owner PR review.
No merge or gate closure authorized.
