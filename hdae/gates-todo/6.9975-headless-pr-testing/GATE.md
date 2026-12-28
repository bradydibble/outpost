# Headless PR regression and end-to-end testing

## Source, goal and authorization

Owner requested regression/E2E testing for PRs, runnable in GitHub Actions
headlessly and preferably without QEMU, then requested this gate and a summary.
This authorizes the proposal only. Implementation and publication are pending.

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

## Proposed scope and architecture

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
- [ ] Obtain scope, delivery and checkpoint approval before implementation.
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
ongoing work. Proposed implementation delivery is this dedicated branch and a
new PR against `main`; confirm that choice before implementation. No push, PR,
deployment, merge or issue/gate closure is authorized by drafting this document.

Planned signed-off commits:
1. Gate proposal and active checkpoint (documentation only).
2. Shared backend boundary and headless feasibility smoke test.
3. Reusable GUI harness, initial journeys and runner failure tests.
4. Actions integration, contributor documentation and verification evidence.

Actual implementation commits: none. Proposal commit is identified by Git history.

## Evidence, open decisions and exact next action

Documentation baseline inspection only; A1–A8 are **not run**. This gate is a
proposal, not an approved backend architecture or a passed test framework.

Before implementation, confirm proposed scope, dedicated-branch/PR delivery,
Stop A and final review boundaries. Backend selection and hosted-runner Workspace
support are decisions for Stop A, backed by the feasibility result. If the proof
requires architectural/security changes beyond this proposal, return for direction.
Exact next action: owner reviews this gate; then execute only the approved phase.
