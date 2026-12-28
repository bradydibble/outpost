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

## Remaining work
- Reproduce on a disposable current-main desktop; locate failure stage.
- Implement narrow correction and regression evidence.
- Implement and run complete GUI lifecycle suite, including deliberate failure.

## Delivery
Branch: hdae/gui-workspace-regressions. Base: main 15398ab.
Planned signed commits: diagnosis/checkpoint; workspace correction with regression;
GUI runner and documentation; final evidence/checkpoint. PR intended, publication
requires owner direction. Gate remains open for final human review.

## Checkpoint
Status: implementation authorized; diagnosis in progress. Cause unconfirmed.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shift.
Next: reproduce actual creation against the current package in an isolated VM.
