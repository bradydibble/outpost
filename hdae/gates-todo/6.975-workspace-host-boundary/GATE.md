# Workspace boundary against unrelated local processes

## Withdrawn investigation — owner clarification
The owner explicitly clarified that host filesystem access includes access to
Workspaces, while processes restricted to a Workspace may have limited host
access. The proposed reverse boundary was an incorrect interpretation. Stop this
investigation; it is not a Flatpak dependency. No policy or identity correction
is selected, implemented or accepted. The sections below retain the superseded
proposal, not current execution instructions. Reconsider only after an explicit
new request for host-to-Workspace confidentiality. No gate passage is claimed.

## Source
Flatpak gate 6.98 B integration checks exposed a pre-existing local-process
isolation failure. A control using the unchanged Workspace launcher and no Flatpak
or portal reproduced it. The owner approved preparation of this corrective gate
and its architecture for review before implementation, then explicitly directed
that it remain on the current branch. Detailed reproduction is retained privately,
outside Git; this manifest is a sanitized planning record.

## Goal
Unrelated unprivileged local processes cannot inspect, modify or impersonate an
isolated Workspace or its trusted services. Ordinary application execution,
approved shares and the explicitly accepted root/identity contract continue to
work. The selected boundary is enforced by the OS across descendants and exec.

## Approved scope
- On resumption, owner authorized continuing the recommended bounded OS-policy
  feasibility investigation on this branch. Preserve real UID/root semantics;
  use disposable VMs and stop at evidence/architecture review before product changes.
- Prepare architecture alternatives, compatibility costs, deterministic acceptance
  criteria and a reviewable implementation plan. No corrective runtime code yet.
- Evaluate the existing process/identity boundary for ordinary applications and
  Workspace-scoped services, not only Flatpak.
- Preserve one supervisor/attribution path and pristine upstream dependencies.
- Record any necessary change to identity, root semantics, OS policy, packaging,
  resource ownership or IPC authorization for explicit owner acceptance.

## Non-goals
- Replacing Flatpak, bubblewrap, portals or application package formats.
- A second launcher, general privileged command service, global procfs change,
  same-user debugging workaround, injected library or upstream patch.
- Silently adopting container-only root, weakening the threat model, inventing
  organizational SELinux labels or enabling permissive fallback.
- Closing the original isolation gate, modifying its locked history, deploying,
  publishing or releasing a corrective build without authorization.

## Dependencies and relationship
The unchanged isolation foundation and current approved identity/root semantics
are the baseline. Gate 6.5 owns administrator SELinux transitions and inherited
organizational context; gate 7.1 owns any new privileged operation that exceeds
the existing launcher contract. This checkpoint must reconcile those boundaries
before choosing a design. Flatpak gate 6.98 AC3/B remains partial until this
corrective boundary is verified. Its package/document functional evidence is
retained and is not discarded or relabeled as a security pass.

## Ordered plan
1. **Architecture review (current):** compare OS policy confinement and mapped
   kernel identities against the current contract. Select one explicit mechanism,
   trust model, root behavior and supported operating modes with the owner.
2. **Implementation (not authorized yet):** add the private regression to an
   appropriate controlled suite, implement only the selected boundary, integrate
   caller attribution and lifecycle, and iterate in disposable Rocky VMs.
3. **Acceptance review:** run the matrix below, document upgrade/operational
   behavior and limitations, present the results, then seek acceptance before
   resuming product Flatpak integration. No automatic closure.

## Completed work
- [x] Separate the functional FUSE result from the unrelated-caller boundary.
- [x] Reproduce the latter with unchanged isolation/launcher code, no Flatpak.
- [x] Preserve sensitive diagnostics outside Git and record a sanitized finding.
- [x] Prepare the architecture, alternatives, test matrix and review boundary.
- [x] Record the owner's same-branch direction.

## Remaining work
- [ ] Owner selects the enforcement mechanism and explicitly accepts any contract changes.
- [ ] Add controlled regression coverage and implement the accepted design.
- [ ] Verify ordinary apps, scoped services, authentication, shares and cleanup.
- [ ] Repeat Flatpak document and lifecycle matrix after the correction.
- [ ] Review documentation, installed behavior and owner acceptance.

## Acceptance criteria and verification plan
All corrective runtime checks below are planned, not passed.

| Criterion | Reproducible evidence and expected result |
| --- | --- |
| AC1 Local caller | Controlled private fixture starts two Workspaces plus an unrelated unprivileged process. Every ungranted inspection/control attempt fails; neither secrets nor endpoints are disclosed. Exercise native and Flatpak clients. |
| AC2 Durable identity | Repeat after fork, exec, reparenting, helper activation and attempted credential changes. Attribution remains correct, no caller chooses a Workspace by supplying an ID, and denial survives restart. |
| AC3 Root contract | For each supported profile, test root blocked and root allowed. Blocked escalation fails; allowed escalation has exactly the owner-approved meaning. No fallback to a broader identity or host context. |
| AC4 Integration | Existing Wayland clients, shell, native terminal/browser, file access, audio, session bus and document grants work through the real supervisor. Unsupported paths fail explicitly. Wrong-Workspace IPC/grants fail. |
| AC5 Sharing/storage | Approved read-only/read-write shares work; unshared files fail. Verify ownership/ACL behavior and no recursive chown of user data. Close/recreate clears disposable state and grants. |
| AC6 Lifecycle/failure | Kill supervisor/service during startup and use; check bounded cleanup, no live stale endpoints or reusable identity leases, and fail-closed startup on missing policy/ranges/resources. Repeat after reboot. |
| AC7 Compatibility/operation | Fresh and upgraded Rocky installs; existing configuration preserved or explicitly migrated; normal host applications remain usable; targeted/MLS modes tested where supported. Record package dependencies, resource limits, recovery and audit behavior. |
| AC8 Regression/review | Relevant crate/contract tests, strict Clippy, RPM checks and retained real-client VM journeys pass. Re-run Flatpak lifecycle/document matrix. Owner reviews verified scope and explicit limitations before closure. |

Private evidence remains access-controlled until a disclosure decision; public
regression publication must not precede an agreed handling decision. Human review
selects the architecture but cannot replace objective positive/negative tests.

## Evidence
- [Architecture for review](evidence/architecture.md).
- [Flatpak functional evidence](../6.98-flatpak-application-management/evidence/functional-proof.md)
  demonstrates document access in eight isolated Workspace runs without root-enabled
  app execution; it does not pass this gate's unrelated-caller criterion.
- Private baseline/control logs are retained at
  `/tmp/outpost-flatpak-private-review`; this temporary path is not a permanent
  evidence archive and must be preserved privately before host cleanup.
- Preparation validation: required sections, unique gate position and local
  document links checked. No corrective implementation or runtime pass claimed.

## Decisions and limitations
Owner approved preparation only and explicitly selected the current branch.
The current contract uses the signed-in real UID/GID and normal authenticated
real-root escalation when allowed. A mapped identity/root proposal changes that
contract and must not be implemented implicitly. Administrator-installed policy
is an alternative, not a demonstrated fix; inherited unconfined policy alone
is not an enforcement proof. Architecture choice remains open.

## Delivery strategy
- Working branch: hdae/flatpak-application-management (explicit owner instruction).
- Intended base: main.
- Pull request: retain the branch's existing PR intent; no push/PR authorization now.
- Planned signed commits: gate/architecture; accepted regression and boundary;
  scoped service/IPC integration; operational documentation and Rocky evidence.
- Actual commits: preparation commit recorded in branch history; runtime pending.

## Review policy and outcome
Checkpoint: architecture review before corrective implementation, and verified
behavior review before closure or resuming product Flatpak integration. No delegated
closure. Preparation is complete; architecture and runtime implementation are not
accepted. Exact next action: owner reviews the two enforcement paths and root/policy
tradeoffs in evidence/architecture.md. Active skill:
.agents/skills/hdae-development/SKILL.md; reload it, required reference and project
checkpoint after a context shift.
