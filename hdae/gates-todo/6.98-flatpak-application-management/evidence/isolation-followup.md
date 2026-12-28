> Superseded by owner clarification: owning host processes are trusted with
> Workspace access. This proposed reverse boundary is not a Flatpak blocker;
> do not resume this investigation from the historical text below.

# Corrective checkpoint proposal — preparation authorized

## Finding and relationship
B's local-caller checks found a pre-existing Workspace isolation failure. A control
using the unchanged production isolation/launcher code, without Flatpak or portal
services, reproduced the failure. Functional document-grant checks pass, but AC3
and production portal integration remain blocked. Detailed reproduction and failure
logs are retained locally outside Git for private review; do not publish them.

## Proposed gate
- Position/name: 6.975-workspace-host-boundary, before the current Flatpak gate.
- Goal: enforce the existing local-process/Workspace separation contract with a
  bounded, tested process/service boundary.
- Scope: diagnose the existing boundary, present the minimum compatible design,
  implement after architecture review, and cover ordinary applications as well as
  trusted Workspace services. Preserve approved shares, signed-in identity/root
  semantics, teardown, and all three profiles.
- Non-goals: replace Flatpak, invent a new application runtime, weaken isolation,
  patch upstream packages, or deploy a new global security policy without approval.
- Evidence: controlled two-Workspace sentinels; unrelated unprivileged local caller
  denied; explicit shares succeed; normal app/file access succeeds; root-blocking
  retained; close/recreate and crash cleanup leave no stale access; repeat on Rocky.
  Record the exact authority, limitations and deployment requirements of the design.
- Delivery: owner explicitly selected the current branch
  `hdae/flatpak-application-management`. No publication/deployment without authorization.
- Commits: regression/approved boundary, implementation and lifecycle checks,
  documentation and Rocky evidence, each signed off.
- Review policy: owner architecture checkpoint before implementation and owner
  review of verified behavior before resuming Flatpak B integration.
- Active Flatpak work: retain signed lifecycle/document feasibility evidence on
  its current branch; keep AC3/B partial until the corrective checkpoint passes.

## Attempts already bounded by B
Trusted startup establishes upstream FUSE before application privilege finalization;
application payloads run with no effective capabilities, NO_NEW_PRIVS and no fuse
device. This passes functional checks. A separate unprivileged service-group
experiment did not produce a working upstream document service and is not retained
as an implementation. Neither result establishes the missing local-caller boundary.

Owner authorized gate and architecture preparation, then explicitly retained the
current branch. Corrective implementation still requires architecture review.

Preparation is now recorded in [gate 6.975](../../6.975-workspace-host-boundary/GATE.md);
that gate owns architecture choices, acceptance criteria and next actions.
