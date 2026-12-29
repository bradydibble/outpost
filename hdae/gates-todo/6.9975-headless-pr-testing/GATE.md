# Headless PR regression and end-to-end testing

## Source, goal and authorization

Owner requested regression/E2E testing for PRs, runnable in GitHub Actions
headlessly and preferably without QEMU, then requested this gate and a summary.
Owner subsequently approved adding readable Python modules, accessibility-based
control discovery and real pointer/keyboard input, and moving forward. Phase A
implementation is authorized on this dedicated branch; Stop A remains the next
human review boundary. Publication is not yet authorized.

The outcome is a repeatable Linux CI job that drives the actual Outpost GUI,
checks resulting behavior, fails reliably on regressions, and preserves useful
evidence. A contributor can run the same suite locally without a physical display.

## Baseline and dependencies

Proposal inspected main `505598341395afee1317a4b60b1fe0a1cd2b81cb`, which includes
PRs #38 and #39. Build on the existing
[Workspace GUI regression suite](../6.995-gui-workspace-regressions/GATE.md),
`tools/qemu/gui-workspaces.py`, and native GTK test scripts. Existing Settings
tests use headless Weston; that proves widget behavior, not Outpost composition.
The production compositor currently initializes DRM/libseat. No `.github/`
workflow directory exists at this baseline.

Preserve [product intent](../../PROJECT.md), [architecture](../../ARCHITECTURE.md),
and the engineering contract. Existing gate acceptance records are unchanged.

## Approved scope and architecture

- Add a selectable headless/nested output and input backend for the actual
  compositor. Reuse its scene, renderer, hit testing, shell, window management,
  policy, and application attribution. No second desktop or preview renderer.
- Feasibility compares a Smithay nested backend under headless Weston with a
  memory-output backend using existing rendering. Select the smallest viable
  implementation from measured evidence at the first review checkpoint.
  Xvfb alone does not exercise Outpost's Wayland compositor.
- Send pointer/keyboard events through normal compositor input routing. Use
  accessibility/state inspection for observation, not direct backend commands
  or synthetic widget callbacks in tests described as E2E.
- Reuse existing automation helpers where practical. Provide named controls,
  bounded condition waits, explicit assertions, screenshots, and structured results.
  Coordinate fallback must declare geometry/scale and fail when calibration fails.
- Keep test-only controls opt-in and unavailable in ordinary production sessions.
  Any test endpoint must be private to the isolated run. Record dependencies,
  privileges, update ownership, and removal cost; no patched upstream packages.
- Give every run isolated HOME/XDG directories, bus/runtime endpoints and test data;
  clean up only its own processes and files on success, failure or interruption.
- Add GitHub Actions jobs for fast checks, GTK component tests, and actual
  compositor E2E, with distinct coverage labels. Use disposable hosted Linux
  runners, pinned toolchains/images/actions and bounded execution.
- Record tested source/base/merge identities and binary checksums. Cache keys
  include relevant toolchain/lockfile inputs; a cache never substitutes stale
  binaries for the tested source. PR jobs have no deployment secrets or write
  credentials, and do not execute untrusted PR code in a privileged reporting job.
- Produce a job summary and downloadable evidence. Automatic PR comments and
  repository branch-protection changes are outside this gate.

## Test authoring and control discovery contract

Use ordinary Python test modules and a small shared GUI API, not a new DSL.
Keep one cohesive module per feature or regression, with a plain-language behavior
statement and issue/PR reference when applicable. Provide a copyable template,
a worked regression example, and commands to list/run one case, a module or all
cases. Declare requirements such as headless or Rocky system; unsupported required
coverage must never silently pass. Modules belong under `tests/gui/features/`
and `tests/gui/regressions/`; shared machinery belongs outside the gate directory.

Both explicit interaction steps and reusable workflows are supported:

```python
def test_editor_launch(desktop):
    desktop.button("Applications").click()
    desktop.tab("Your apps").click()
    desktop.tab("All").click()
    desktop.button("Editor").click()
    desktop.window("Editor").expect_visible()
```

This is the intended API, not a claim about current accessible labels. Verify
actual roles/names first. A helper such as `workspace.apps.launch("Editor")` must
execute and log the same GUI steps, never invoke the launch backend directly.

GTK controls are discovered through AT-SPI role/name metadata, scoped to the
correct application/window and Workspace. Stable automation IDs may disambiguate
controls where supported. Discover bounds read-only, transform window-relative
coordinates through the compositor's authoritative geometry and zoom, then send
real input. Do not assume Wayland clients know absolute screen positions.
Re-resolve controls before interaction; missing, hidden, disabled, stale or
ambiguous targets must fail with diagnostic context rather than guessing.

Compositor-owned controls require read-only semantic descriptions derived from
existing scene/hit-test geometry, enabled only for the test session. This does
not authorize a second layout or privileged action interface. AT-SPI is an
observer: no Action activation, editable-text mutation or value-setting shortcuts
in E2E. Verify the visible outcome after input, including cases where an overlay
blocks the intended target. Screenshots support diagnostics/render assertions;
pixel recognition is not the default locator and is not required by this gate.

Before Stop A, prove at least one real GTK control can be discovered and clicked
using this method, and verify coordinate conversion under changed zoom. Full
module library expansion follows Stop A. Add deterministic checks for duplicate
labels, hidden/disabled/stale controls, translated/localized labels through a fixed
test locale, moved windows, scale changes and bounded discovery failures.

## Complete login-to-desktop coverage

Owner directed that testing include the complete OLM → desktop experience and
approved continuing session-integration feasibility. Use two complementary lanes:

- Full-system GUI: the disposable Rocky VM runs real OLM, PAM/logind, the greeter,
  authenticated desktop and Workspace launchers. Drive credentials and Sign in
  through the greeter's actual GUI, then launch/use/close Editor, log out through
  the desktop GUI and assert a fresh greeter plus session/process cleanup. Include
  a wrong-password rejection followed by successful login. Synthetic credentials
  belong only to the disposable VM and must not appear in diagnostic input logs.
- Faster headless desktop: continue assessing a real OLM-owned session bootstrap
  with the memory output. Reuse session authority rather than fabricating the
  active-session record. Keep this lane's coverage explicit until demonstrated;
  a passing component or desktop-only test cannot stand in for the full journey.

The existing `tools/qemu/qemu-test.sh` already performs real OLM authentication
through its socket and checks desktop readiness. That is integration coverage,
not greeter GUI coverage. Extend the input-driven journey rather than replacing
those useful protocol checks. QEMU-free execution remains the goal for the fast
PR lane; it is not a prerequisite for full-system login coverage.

Acceptance A10: on a clean disposable VM, real GUI input demonstrates invalid
login rejection, valid login, OLM-created session identity, usable desktop/Editor,
GUI logout, removal of the authenticated session and return to a usable greeter.
Preserve screenshots, bounded results and process/session observations, with
password input redacted. The baseline failure and reproduction are preserved in [live evidence](evidence/olm-session-gui.md).
The corrected development candidate passes login/Editor/logout and recovery; see
[system harness evidence](evidence/system-harness.md). Fresh full-RPM qualification
is still pending. Headless OLM feasibility
and backend selection still return at Stop A before general suite expansion.

## Initial journeys

1. Applications: open, search for installed Editor, launch, type and verify text,
   close the application, and verify window/process cleanup.
2. Windows and Overview: focus two clients, move/resize, enter Overview, verify
   an updating client changes the real composed view, return to the correct
   window, and close it. Use a deterministic changing test client if necessary;
   it must remain a normal Wayland client in the real scene.
3. Settings: change user zoom, verify input targets and rendered output at the
   new scale, restart the test session, and verify persistence. Preserve the
   personal accessibility choice under administrator theme restrictions.
4. Workspace journeys: reuse the existing real creation/cancellation/error-retry/
   application/teardown scenarios. Assess each profile's hosted-runner requirements
   at checkpoint A. A fixture is never reported as real isolation coverage.

Run the core journeys at 1280x800 with 100% and 150% zoom and at 1920x1080 with
100% zoom. These are proposed initial coverage points, not hardware qualification.

## Non-goals and coverage limits

No UI redesign, replacement container implementation, relaxed isolation, new
production management endpoint, full application catalog coverage, or hardware
provisioning. Flatpak transaction expansion can follow after this foundation.

Headless CI does not qualify DRM/KMS, physical GPUs/input, Wi-Fi, printers,
PAM/logind login, or Rocky SELinux policy. Keep existing Rocky full-system tests
for those boundaries and all Workspace profiles that require them. If real
Workspace startup cannot run on a hosted runner without bypassing production
boundaries, stop and present the limitation; do not invent a successful launcher.

The existing PLAN requires Rocky QEMU evidence for implementation gates. This
proposal changes only the default PR feedback lane to QEMU-free execution.
Backend changes still require the existing Rocky GUI regression run before final
acceptance. Removing other system/hardware evidence is not proposed.

## Ordered work and human checkpoints

- [x] Inspect current main, existing harnesses and HDAE constraints; write proposal.
- [x] Owner approved scope, dedicated-branch delivery and proceeding to Stop A.
- [ ] A: prove the actual compositor and one Editor/Overview/close journey on a
  clean hosted Linux runner without QEMU, a physical display, or a physical GPU.
  Record backend choice, dependencies, startup privileges, software-rendering
  behavior, runtime/memory and the real Workspace coverage boundary.
- [ ] **Stop A:** owner reviews feasibility and backend/coverage decisions before
  framework expansion. If the proof cannot satisfy the invariants, report blocked.
- [ ] B: extract reusable automation, implement initial journeys and runner failure
  checks, isolation/cleanup, scale matrix and local reproduction instructions.
- [ ] C: integrate PR Actions checks and artifact retention; verify a successful
  run and deliberate failing run on actual Actions, not just workflow linting.
- [ ] **Stop final:** present every criterion and remaining coverage limits for
  human acceptance. No automatic gate closure or advancement to other gates.

## Acceptance criteria and verification plan

All commands below except `make qemu-gui-test` are proposed interfaces to create;
none is claimed to exist or pass today. Keep command names consistent in docs/CI.

| Criterion | Planned automated verification | Expected result |
| --- | --- | --- |
| A1 Real headless desktop | `make test-e2e-headless CASE=smoke` on clean hosted Linux | Actual Outpost shell, Editor text, live Overview and close assertions pass; no QEMU/physical display/GPU dependency; recorded source and binary identity |
| A2 GUI coverage | `make test-e2e-headless` with the declared size/zoom matrix | All initial mandatory headless journeys pass; missing required cases or unexpected skips fail |
| A3 Workspace truthfulness | Run supported real profiles headlessly and `make qemu-gui-test` for the full profile suite | Real supervisor attribution, policy and cleanup assertions; report exact per-lane coverage and no fixture-based isolation claim |
| A4 Runner detects regressions | `make test-e2e-harness`: wrong/missing control, wrong window, failed assertion, client/compositor crash, timeout and cancellation cases | Every failure returns nonzero, preserves bounded diagnostics and cleans up owned processes/files; a deliberately broken application behavior is caught by its GUI scenario |
| A5 Repeatability and recovery | Three fresh consecutive headless suite runs, then interrupted-run cleanup/restart test | All pass without automatic retries; runs do not alter each other's state; interruption leaves no owned processes; fresh restart passes |
| A6 Existing behavior | Existing relevant Rust tests, formatting/Clippy, `make test-ui`, and `make qemu-gui-test` on the exact candidate | Component tests remain labeled as such; production Rocky desktop/Workspace journeys pass with SELinux enforcing; no production test endpoint |
| A7 CI and evidence | Actual PR Actions success plus deliberate failure; inspect summary/artifacts and permissions | Check status matches assertion outcome, fork-safe read-only execution, useful evidence on failure, no false-green empty suite or masked retry |
| A9 Readable modules and reliable locators | Run the documented template/example and locator failure tests | One case/module/suite selection works; helpers log actual GUI steps; correct scoped target/bounds at changed zoom; duplicates, unavailable controls and occlusion produce diagnosable failures |
| A8 Reproduction and cost | Follow documented clean Linux setup and entry point; retain timings/resource measurements | Same scenarios/results locally and in CI; cold job bounded to 30 minutes and test execution to 10 minutes initially; exceeding a budget requires review, not silently raising it |

Artifact contract: JSON or JUnit case results, environment/toolchain and source
identity, actual output screenshots at named checkpoints, bounded input/event
and process logs, failed assertion and timeout context, cleanup status and timing.
Collect diagnostic artifacts on failure; cancellation collection is best effort
within runner shutdown limits. Use synthetic test data and exclude credentials.
Human visual review remains necessary for appearance quality; this gate adds
behavioral evidence, not automated aesthetic acceptance.

## Coverage review

- Functionality and workflow: initial journey matrix, real input and outcomes (A1–A3).
- Failure and recovery: deliberate failures, bounded waits, cleanup/restart (A4–A5).
- Regression and compatibility: existing GTK/Rust/Rocky suites; same production
  scene/input paths; no user-data migration (A6).
- Documentation and operations: reproducible local command, CI result interpretation,
  adding a new case, artifact retention and troubleshooting (A7–A8).
- Security/privacy: isolated test state, production controls disabled, least-privilege
  CI, synthetic data; real isolation evidence explicitly separated (A3–A7).
- Performance: run costs and startup/idle/resource measurements, plus existing
  backend regression evidence; no hardware performance claim (A6–A8).

## Delivery strategy

The proposal is on local branch `hdae/headless-pr-testing`, based on main
`505598341395afee1317a4b60b1fe0a1cd2b81cb`, in a separate worktree to preserve
ongoing work. Implementation delivery uses this dedicated branch, with an intended future
PR against `main`. No push, PR,
deployment, merge or issue/gate closure is authorized by drafting this document.

Planned signed-off commits:
1. Gate proposal and active checkpoint (documentation only).
2. Shared backend boundary and headless feasibility smoke test.
3. Reusable GUI harness, initial journeys and runner failure tests.
4. Actions integration, contributor documentation and verification evidence.

Actual commits: proposal `50efddc`, module/locator contract and Phase A
approval `cc7aefb`; the prototype/evidence commit is identified by Git history.
The prototype is incomplete and is not a candidate for merge.

## Evidence, open decisions and exact next action

Phase A used the owner-directed disposable Rocky VM workflow. The memory-output
prototype builds and eight locator unit checks pass. Actual standalone startup is
blocked by the production OLM active-session requirement; AT-SPI activation also
failed. A1/A3 are blocked for this standalone execution, A9 has unit evidence only,
and the other criteria remain unverified. See [evidence and proposed next
direction](evidence/phase-a-vm.md) and [prototype commands](../../../tools/gui/README.md).

Stop A is reached with a blocked feasibility result, not a passing framework.
Owner subsequently approved continuing session-integration feasibility and
requested complete OLM-to-desktop coverage (A10 above). Exact next action: extend
the VM journey to drive the actual greeter and logout GUI, while investigating
OLM-owned headless startup. Preserve launcher/session checks and report each
lane separately. Stop A remains a feasibility review, not gate acceptance.
No active-session forgery, launcher bypass, SELinux relaxation, general framework
expansion beyond the proof, or CI publication is authorized.

## Full-session implementation checkpoint

Owner explicitly authorized implementation and verification. Added the full GUI
session runner and Makefile target; [evidence](evidence/olm-session-gui.md) records
its live failure and passing harness checks. Product logout cleanup is outside
this test-framework change; the smallest [corrective proposal](logout-cleanup-proposal.md)
is ready for owner approval. Do not weaken A10 or claim the complete journey passes.

## Latest owner direction
Owner explicitly authorized fixing the logout defect and continuing related
repairs until a reasonable harness exists. Execute the focused correction on
`hdae/olm-logout-cleanup` and reusable system-test improvements here. Keep
QEMU-free feasibility and actual Actions execution visibly unproven until run;
no publication or gate closure is authorized.

Current system-harness evidence: [working GUI module suite](evidence/system-harness.md).
The latest authorization permits continuing bounded harness repairs; remaining
QEMU-free/backend decisions and final acceptance remain explicit limitations.

Final combined system suite: all four cases pass in 189.70 seconds on the explicit
OLM development candidate, with SELinux Enforcing. Fast harness checks pass on
macOS and Rocky. See durable JSON/JUnit and identity evidence. A4/A9 have working
system-lane implementations; the complete headless/scale/hosted-CI criteria remain
partial. Owner review pending; no automatic closure.

## Owner-approved critical-path and CI expansion
The owner requested coverage of basic functionality and every critical user path,
then automatic CI on every PR and merge to main. Continue on this branch.
Coverage is tracked in docs/GUI-TEST-COVERAGE.md. Implement live GUI cases for
session security, applications/search/favorites, Editor save/reopen/clipboard,
window controls, Files/Search, settings persistence, Workspace lifecycle and
software management. Reuse native component/model tests for the broader setting,
policy and failure matrices; clearly distinguish hardware-only qualification.
Use the working hidden-display Rocky VM lane for full-system CI while the
QEMU-free OLM prototype remains unresolved. Add native x86_64 host/guest support
for Linux Actions; keep ARM developer VM behavior. No architecture bypass.
Planned commits: coverage and critical journeys; Linux/CI execution and artifacts;
verification evidence. Existing no-publication/no-merge boundary still applies.

## Critical-path expansion verification

The expanded suite and CI configuration are implemented and locally verified:
9 real GUI cases (446.92 seconds), 801 default Rust tests, 25 isolated GTK
executions, offline Flatpak lifecycle and 26 harness unit checks pass.
See [critical-path evidence](evidence/critical-paths.md) and its machine-readable
reports. CI is configured for every PR and push to main, without path filters.
Publication and the first hosted x86_64 run remain pending. This is the retained
ARM development-candidate proof, not fresh RPM acceptance. Hardware, full-system
scale and QEMU-free criteria remain as documented; the gate is partial/open.
Next action: owner review/publication direction, then validate hosted CI.

## Approved Workspace coverage follow-up

Owner authorized end-to-end successful volumes, capability switches and failure
scenarios after the documented gaps. Continue on this branch with the existing
GUI/input/session boundaries and no publication. Planned commits: shared-volume
and application probes; capability/failure journeys and harness guards; evidence.

Acceptance: both disposable profiles mount explicit read-only/read-write folders;
an application launched through the GUI reads fixtures, writes only when allowed,
and leaves host data intact on denied writes. GUI-configured root/network/device/
system-path capabilities must change observed app behavior, with positive controls.
A valid source with an impossible destination must fail during setup, preserve the
creation UI for retry, and leave no extra supervisor or mount; correction succeeds.
Use owned temporary fixtures and harmless device nodes only in the disposable VM.
Do not bypass application launch with nsenter or control-socket commands. Keep
hardware behavior separate from deterministic device exposure tests. Run cases
through normal module discovery/CI, with bounded waits and retained reports.

## Workspace expansion verification

All 18 combined real GUI cases passed in 1250.05 seconds, including 12 application
probes of volumes/capabilities and the failed-mount cleanup/retry scenario. The
approved startup correction is 607a5a0; expansion is 32ee8fc. Full native rerun
passed 801 default Rust tests, 25 GTK executions and offline Flatpak lifecycle;
28 fast harness checks plus contract/discovery pass. All 143 native inputs match.
[Evidence and limits](evidence/workspace-expansion.md) include JSON/JUnit, actual
probe outputs, exact source identity and development-candidate checksums.

The requested coverage expansion is implemented and locally verified. This gate
remains partial/open for the previously recorded hosted-CI, fresh-RPM, QEMU-free,
full-system scale and hardware limits. Owner review/publication direction is next.

## PR publication and first hosted CI correction

Owner authorized publishing this branch as PR #44:
https://github.com/gmkurtzer/outpost/pull/44, then requested correction of failed
checks. This supersedes the earlier no-publication checkpoints; merge and closure
remain unauthorized.

Run 52552877802 passed harness checks, fresh RPM build/install and native/GTK
checks. GUI execution stopped before any case because the QMP screenshot was
640x480 from q35's implicit VGA device. The guest journal confirms Outpost was
rendering 1280x800 on virtio. Disable implicit VGA for x86 GUI/verification VMs
and explicitly set virtio xres/yres. Preserve the geometry assertion, adding the
captured dimensions to its error.

`make test-e2e-harness` passes, including all six ARM/x86 GUI/verify/preparation
argument combinations. A real local x86 QEMU qtree comparison reproduces the
extra VGA device and confirms its removal with `-vga none`. No production code
or test acceptance criteria change. Hosted rerun remains pending; this is not a
claim that the full hosted GUI suite passed.

## Owner correction: direct Linux CI

The owner clarified that QEMU was only the macOS development environment and
explicitly authorized restoring the original QEMU-free Actions arrangement.
This supersedes the temporary VM-first CI checkpoint above. Implement a real
OLM-owned seatless PAM/logind session with the existing test-only memory output,
then reuse all 18 GUI cases through local subprocesses and actual input injection.
No fabricated session records, launcher bypasses or isolation relaxation.

Planned commits: OLM integration and shared local adapter; disposable Linux
provisioning and Actions replacement; regression guards and verified evidence.
Verify focused login/logout, the complete suite inside the owned Linux VM using
only the local driver, then actual hosted Actions. Report host security mode
truthfully: Ubuntu does not qualify Rocky SELinux or physical DRM/input hardware.
Publication to PR #44 is authorized; merge and gate closure remain unauthorized.

## Direct-Linux validation checkpoint

The workflow now invokes the shared local Linux driver with all 18 scenarios.
Focused real login/Editor/logout passed; first combined run passed 14 cases before
a creation-dialog race. The driver now waits for both creation completion and
modal dismissal before sending the Workspace shortcut. Hosted build passed;
installer directory-metadata propagation and a native unit test's UID-1000
assumption were reproduced and corrected. Installer tests protect existing parent
permissions and installed file modes. Cleanup verifies OLM PID/start time and
logind user/service/type before terminating only the disposable GUI scope.
Default/feature startup guards, endpoint ownership tests and compositor Clippy
pass on Linux. Harness checks pass. Final combined and hosted results are pending;
none of these partial results closes or accepts the gate.

## Hosted portability and runtime optimization follow-up

Owner requested fixing run 52576755802, optimizing test duration and publishing.
Seven hosted GUI scenarios passed, then the exact switch locator rejected Ubuntu's
`switch` role. Accept both GTK switch roles without weakening scope/ambiguity
checks. Component tests must resolve bundled images from this checkout instead
of assuming installed assets. Preserve all tests and add build caching keyed by
compiler, lockfiles, architecture and lane; every invocation still runs Cargo.
Focused local account-write denial passes in 59.83s; thumbnail test passes in
0.06s; harness checks pass. Full hosted verification remains pending.

## Sequential process optimization

Owner rejected parallelization and authorized profiling/optimizing the sequential
path toward roughly five minutes. Preserve all scenarios, fresh OLM sessions,
real input and failure assertions. Do not introduce sharding or additional runners.

An instrumented account-restriction scenario took 60.28s: key input consumed
31.54s, including 24.31s typing; login consumed 17.74s (inclusive timings).
Removing the QEMU-style 180ms per-key delay from the synchronous memory transport,
reading the local session record directly, and moving invalid-login repetition
into its dedicated scenario reduced the same case to 27.19s. Four focused cases
passed, including login rejection, lock rejection and consecutive login/logout.

Next remove unnecessary navigation to already-correct switches, prune hidden
accessibility widget branches, and verify the complete sequential suite. Emit
live case progress and credential-free timings so slow work is visible. Five
minutes is a target, not an established result; cold compilation remains separate.

## Sequential optimization verification

All 18 cases pass in 368.45 seconds (6m08s), versus the original 1019.81 seconds.
No sharding, coverage reduction, session-authority bypass or weakened isolation
assertion. See [profile and limitations](evidence/sequential-optimization.md).
Harness unit/contract checks pass. Final hosted verification remains required;
five minutes is not yet established. Keep this gate partial/open.

Run 52620396801 passed native/component checks and 15 desktop cases. The old
profile-recovery locator still required only `check box`; retained AT-SPI shows
its exact root-permission control as `switch`. Accept both roles there too;
focused profile/create/cancel/invalid-share/root-blocked retry passes in 32.74s.
The full optimized suite had already passed locally; hosted completion remains
pending. Fix apt-cache archive permissions after installation so successful
compilation can be saved instead of silently losing the cache on tar errors.

## Hosted optimized suite passed

Commit 25819ed passed all three jobs in Actions run
[52623880622](https://github.com/gmkurtzer/outpost/actions/runs/52623880622).
All 18 sequential GUI scenarios passed in 401.12s (6m41s); native/model/GTK and
harness checks also passed. Both compiler/package caches saved successfully.
This proves the corrected Ubuntu locators, DNS fixture and optimized transport.
It does not establish five-minute total CI, hardware qualification or gate closure.
Publish this evidence-only checkpoint and measure the resulting cache-backed run.

## Runtime observation race

Warm run 52626497082 caught `outpost-windows-v2-2.tmp` disappearing during an
atomic publish. Read only numeric, committed Workspace records; tolerate removal
between enumeration and read, while preserving permission and parse failures.
Two regression tests cover temporary/removal races and permission-error propagation.
Harness checks and real account-denial/profile/recovery GUI checks pass (52.89s).
Full hosted verification of this observer correction remains required.

## Final code verification

Code commit d7f1da3 passed all three jobs in
[run 52628081219](https://github.com/gmkurtzer/outpost/actions/runs/52628081219).
All 18 sequential GUI cases passed in 378.00s (6m18s), including the corrected
runtime observation and failure recovery. Cached runtime build: 52s. Desktop job:
about 8m16s; native job: about 8m27s; total feedback: about 8.5 minutes.
Cache restore and save both succeeded. The five-minute total target remains open;
no sharding, skipped tests or weakened assertions were used. This documentation
checkpoint does not change the verified code. Gate remains open for owner review.

## Owner-requested mutation proof

The owner requested committing a real source regression and observing CI reject it.
Invert the compositor's native-shell visibility guard only for workspace-create,
so the visible wizard cannot create a Workspace. Keep tests/workflow unchanged.
Expected proof: compile/install succeed; existing account-capability GUI scenario
fails waiting for the new Workspace after clicking Create. Retain the failing
commit/run for review. This is an intentional experiment, not mergeable product
behavior; revert it before merging. No main push, merge or gate closure authorized.

### Mutation detection observed

Baseline 5b2979f passed run 52629724959. Intentional mutation 57b8719 passed build
and installation in [run 52632384812](https://github.com/gmkurtzer/outpost/actions/runs/52632384812),
then seven GUI cases passed before the account-capability case failed waiting
for Workspace creation, exit code 1. The retained failure screenshot shows
"Workspace creation is unavailable." in the real wizard. The unchanged test
therefore detected the injected product regression. The mutation remains on the
PR for inspection and must be reverted before merge. This proof update is local
only, avoiding another identical failing CI run while the owner reviews it.

### Mutation reverted at owner request

Restore the original Workspace creation visibility guard, identical to passing
baseline 5b2979f. Preserve the successful mutation-detection evidence as history.
Publish the signed-off revert to PR #44; do not merge or close the gate.
