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
  Full lifecycle journeys now pass in the development VM; final RPM run pending.

## Remaining work
- Finish broker policy correction and identify any later startup failure.
- [x] Implement narrow correction and regression evidence (bbca14d).
- [x] Implement GUI lifecycle suite and runner failure checks.
- [ ] Run final fresh-VM exact-source package verification.

## Delivery
Branch: hdae/gui-workspace-regressions. Base: main 15398ab.
Planned signed commits: diagnosis/checkpoint; workspace correction with regression;
GUI runner and documentation; final evidence/checkpoint. PR intended, publication
requires owner direction. Gate remains open for final human review.

## Checkpoint
Status: partial; workspace correction verified interactively; suite integration in progress.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shift.
Next: complete root-blocked retry and run the whole GUI suite from a fresh login;
then package the exact committed source and repeat the suite.
Evidence: .cache/gui-regression-baseline/sandboxed-failure.png and accessibility.json;
AVCs show broker denial reading launcher /proc state, nsfs FD and net_conf_t.
VM: .cache/gui-baseline-vm/test.qcow2, QMP qmp.sock, SSH 2224, session 25071.
Build log: /tmp/outpost-gui-baseline-vm.log. Worktree: outpost-gui-tests.
Graphical portal readiness wait was not the cause and remains unchanged.
Development result: .cache/gui-suite-development/result.json, all five journeys passed
in 60 seconds. Source/package integrity is required in the final runner; this
development run used interim binaries and does not establish packaged acceptance.
