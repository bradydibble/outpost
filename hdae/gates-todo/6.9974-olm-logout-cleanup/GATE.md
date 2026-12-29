# OLM logout cleanup

## Authorization and goal
Owner approved the proposed correction and continued harness fixes. GUI logout
must return to a usable greeter with no stale authenticated-session record.

## Scope and invariants
The surviving OLM parent receives exact compositor and broker identities over a private
inherited socket before the worker publishes it. After worker exit it cleans only
that session, with start-time and record equality checks. Preserve PAM, logind,
Workspace attribution and SELinux policy. No authentication bypass or new public
endpoint. Headless backend work remains in the separate testing gate.

## Work and verification
- Implement parent-owned cleanup and accurate worker exit diagnostics.
- Unit regressions: missing/changed records, reused PID identity, owned cleanup.
- Rocky OLM tests and strict Clippy must pass.
- Run full real-input login/Editor/logout twice with SELinux enforcing.
- Kill an authenticated worker; verify cleanup and subsequent login recovery.
- Preserve source/binary identities and actual failure artifacts.

## Delivery and review
Dedicated branch `hdae/olm-logout-cleanup`, baseline main snapshot `5055983`.
Focused signed-off implementation and evidence commits; future PR intended.
Use harness from `hdae/headless-pr-testing`; record tested combinations.
Owner authorized continued in-scope repair loops; final review remains required.
No push, merge, publication or gate closure authorized. Status: verified development candidate; owner review pending.
Active skill `.agents/skills/hdae-development/SKILL.md`; reload after context shift.

## Current evidence
Rocky native OLM tests: 33 library + 5 binary pass; strict all-target Clippy passes.
Two consecutive GUI sessions passed before the crash regression exposed an
orphaned broker. A parent-death signal alone did not remove that broker; replaced
it with parent-owned pidfd cleanup and an exact-process identity regression.
The full final GUI suite is running. No final passage claimed yet.

## Verified result
The final three-case real GUI session suite passed, including broker crash
cleanup and subsequent login. See [verification](evidence/verification.md) and
machine-readable result. Technical verification uses the explicit development
binary, not a new full RPM. Owner acceptance and publication remain pending.
