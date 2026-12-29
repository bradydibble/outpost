# Gate plan

The restart consolidated thirty-five legacy gates into twelve reviewable
foundation gates. The mapping is complete in
[`LEGACY-GATE-MAP.md`](LEGACY-GATE-MAP.md). New project-owner-directed work is
recorded as follow-on gates without rewriting the locked foundation history.

## Order

1. **Clean project foundation** — repository, HDAE ledger, references,
   validation, and restart boundaries.
2. **Experience and design system** — accepted core journeys, backgrounds,
   tokens, components, responsive states, and accessibility.
3. **Architecture and performance feasibility** — pristine upstream Rust,
   Smithay, and GTK 4 stack; owned scene/framebuffer model; input; damage
   scheduling; ARM64 Rocky QEMU baseline; and fixed initial budgets.
4. **Core Outpost runtime** — compositor, shell, Workspaces, Overview, rail,
   tiled/floating windows, input, modals, lifecycle, and recovery.
5. **Outpost workflows and application platform** — Applications, Files,
   Search, Settings, notifications, portals, accessibility, and extensions.
5.1. **Native editor** — Markdown-first live inline rendering, literal-source
     editing, multiple document tabs, configurable indentation, list
     continuation, Vim-style editing, native file workflows, and per-tab
     automatic or explicit Document, Code, Config, and DSL modes.
5.2. **Local editor image previews (deferred)** — bounded local bitmap previews
     that preserve authoritative Markdown source and never fetch remote images.
5.3. **Minesweeper** — an original native logic game with classic presets,
     first-click safety, default no-guess generation, optional classic-random
     boards, local restoration and best times, and complete Outpost integration.
5.4. **Fixed-size window snapping** — accepted in PR #15.
5.6. **Outpost Pinball 3D and mechanical playfield** — native Rocky rendering, gravity and audio.
     Review reachability and the denser concept before revising the playable build.
     Then evaluate ball control and actuators, a complete untextured table,
     gameplay and shot verification, the approved Outpost theme, and final
     integration in that order. The earlier 5.5 experiment stays archived.
5.7. **Outpost Solitaire** — native Draw 1 and Draw 3 Klondike with optional Vegas scoring.
6. **Workspace isolation and policy foundation** — Host Access, Ephemeral, and
   Sandboxed isolation; sealed root and network controls; disposable storage;
   explicit folder shares; process cleanup; clipboard isolation; effective
   policy visibility; restrict-only machine policy; policy-transparent SELinux;
   and hostile teardown/recovery evidence.
6.1. **Application portals and devices (deferred)** — brokered file, media,
     camera, microphone, screencast, remote-desktop, and device capabilities.
6.2. **Agent authority (deferred)** — agent execution, secrets, egress,
     interruption, audit, recovery, and an enforced off state.
6.3. **Managed policy lifecycle (deferred)** — central enrollment, precedence,
     offline behavior, revocation, attribution, and owner recovery.
6.4. **Privileged resource controls (deferred)** — tamper-resistant cgroup
     membership and administrator-enforced resource ceilings.
6.5. **SELinux session transitions (deferred)** — administrator-defined login
     and Workspace transitions without Outpost-owned MLS/MCS allocation.
6.55. **Administrator policy enforcement** — a root-owned machine authority
      ceiling intersected with sealed per-Workspace restrictions for privilege,
      devices, media, persistence, system/service changes, software, network,
      remote access, login, extensions, themes, and keybindings, enforced on
      complete Workspace environments rather than only first-party UI.
6.56. **Appearance themes and backgrounds** — named themes, accent colors,
      separate Workspace and Overview backgrounds, a durable imported-image
      library, original bundled artwork, and root-configurable login artwork.
6.57. **Secure playful screensavers** — original compositor-owned screensavers,
      configurable idle start and lock delay, PAM-backed unlock, administrator
      timing and selection limits, and reduced-motion behavior.
6.6. **Guarded filesystem profile (deferred)** — an optional fourth profile
     that mediates file access interactively.
6.7. **Shell controls, settings, and motion** — real lower-rail system controls,
     complete essential Settings, individual clipboard deletion, a larger live
     clock, and the accepted Workspace/Overview transition contract.
6.8. **Workspace Files and Search** — real Workspace-scoped file browsing,
     filename/metadata search, exact target activation, and bounded asynchronous
     failure handling through the Workspace supervisor.
6.97. **Outpost Login Manager** — the sole Outpost system service, native
      username/password greeter, PAM/logind user sessions, trusted Wayland
      session override, accepted Horizon transition, privileged child
      supervision, and durable guest/QEMU failure evidence.
7. **System-care experience** — accepted health, update, failure, rollback,
   safe-mode, diagnostic, and recovery journeys.
7.1. **Privileged transaction broker** — one narrow real operation with policy,
   authorization, audit, interruption, denial, and restart evidence.
7.2. **Update and rollback** — a real QEMU update with injected download,
   transaction, power-loss, reboot, and boot-failure recovery evidence.
7.3. **Safe mode, diagnostics, and recovery** — offline and agent-off diagnosis,
    support evidence, safe mode, repair, and unrecoverable-state behavior.
7.4. **Reproducible distribution** — Rocky packages, image inputs, installation,
    first boot, provenance, rebuild, and local/managed customization boundaries.
8. **Integrated alpha and hardware qualification** — reproducible image,
   actual hardware, multi-monitor return decision, end-to-end evidence, and
   release readiness without release authorization.

## Dependencies

- Gate 1 precedes all work.
- Gates 2 and 3 may be planned in parallel but both must be accepted before
  Gate 4 implementation.
- Gate 4 precedes Gate 5.
- Gate 5 precedes Gate 5.1. Gate 5.1 is an independent application workstream
  and does not block or authorize Gate 6.
- Gate 5 precedes Gate 5.3. Gate 5.3 is an independent first-party application
  workstream and does not block or authorize Gate 6 or Gate 7.
- Gate 6.9 is a corrective checkpoint stacked after Gate 6.8 for signed-in-user
  startup, normal real-root escalation, and the disposable full-root overlay.
- Gates 4, 5, and 6 precede Gate 6.97. Gate 6.97 replaces the temporary direct
  session service topology and precedes system-care and distribution work.
- Gates 5 and 6 precede Gate 6.7; Gate 6.7 precedes Gate 6.8; Gate 6.8 precedes
  Gate 7.
- Deferred Gates 6.1 through 6.6 do not block the current Gate 6 checkpoint.
  Their relationship to Gate 8 must be decided if and when they are reactivated.
- Gate 6.55 follows the merged OLM and Gate 6.5 security foundation. It may use
  the operating-system mechanisms named by deferred Gates 6.1 and 6.3, but it
  does not activate central policy distribution or per-application grants.
- Gate 6.56 follows merged Gate 6.55. Gate 6.57 follows accepted Gate 6.56 so
  its secure lock presentation uses the same approved appearance contracts.
  Gate 6.56's final coordinated revision covers Ember defaults, random first
  Workspace artwork, one background-derived Workspace palette, Overview-owned
  power, and the narrower clock-ended Workspace rail before owner acceptance.
- Gate 7 precedes Gate 7.1.
- Gate 7.1 precedes Gates 7.2 and 7.3.
- Gates 7.2 and 7.3 precede Gate 7.4.
- Gates 4 through 7.4 precede Gate 8.

## Checkpoint map

Every gate is a human checkpoint with a runnable demonstration that the project
owner can approve or reject. Gate 1 demonstrates the deterministic foundation
validator. Gate 2 uses an interactive experience prototype where behavior is
at issue. Gate 3 is the earliest real Rocky QEMU demonstration and must show
multiple changing Workspaces simultaneously live in Overview. Every later gate
demonstrates its behavior in Rocky QEMU, including relevant denial, failure,
restart, and recovery paths. Screenshots, prose, or automated tests alone do not
satisfy the demonstration checkpoint.

Nothing is delegated for automatic closure. Gates 2 and 3 were accepted and
merged. The project owner accepted Gate 4 on 2026-12-08 after its runnable
Rocky QEMU demonstration and authorized pull request #3. The project owner
accepted Gate 5 on 2026-12-10 after its runnable Rocky QEMU demonstration and
authorized pull request #4, then reopened Gate 5 before merge for a dynamic
Overview aspect-ratio regression. Gate 6 remains a separate human checkpoint
and is not authorized by Gate 5 work.

Gate 5.1 was approved on 2026-12-10 and accepted after iterative runnable Rocky
review on 2026-12-12. Local bitmap previews were deferred to Gate 5.2 so work
returns to Gate 6 without expanding the accepted editor scope.

## Universal evidence contract

Every implementation gate must include:

- clean local and Rocky Linux 10 AArch64/ARM64 QEMU builds on macOS from the
  documented cloud QCOW base image and recorded inputs;
- deterministic unit, contract, integration, and regression tests;
- fixed real-client pointer and keyboard journeys;
- visual evidence compared with accepted references;
- idle and active CPU, memory, frame-time, input-latency, and wakeup evidence;
- failure, restart, and recovery evidence;
- a repeatable runnable demonstration with an explicit launch procedure and
  expected visible behavior; and
- a criterion-by-criterion record in its `GATE.md`.

Human visual judgment is required for beauty and interaction quality but never
replaces deterministic checks that can be automated.

## Delivery

Gate 1 establishes the standalone Outpost repository on local `main`. Before
implementation of any later gate, its dedicated branch, intended base, commit
sequence, and pull request intent must be confirmed and recorded. No push,
merge, close, release, or publication is implied by this plan.

## Flatpak application-management workstream

[Turnkey Flatpak application management](gates-todo/6.98-flatpak-application-management/GATE.md)
follows the merged session/Workspace/shell foundations and precedes integrated
alpha acceptance. The owner approved preparation on a dedicated branch for a
future PR. Architecture/policy alignment precedes an integration proof; human
review of that proof precedes full native UI implementation, followed by clean
installation and final human acceptance. Deferred portal mediation and privileged
transaction work require explicit scope reconciliation, not implicit activation.
The gate manifest owns tasks, acceptance mapping and outstanding choices.

## Workspace local-process investigation withdrawn

Owner clarified that the owning host user is trusted with Workspace access.
The 6.975 host-to-Workspace investigation used the wrong threat-model assumption;
it is stopped and no longer blocks Flatpak. Preserve its record as superseded,
not as a passed security gate. Continue 6.98 B with Workspace-to-host confinement
and the approved default-on, administrator-restrictable FUSE capability.


## Proposed headless PR feedback lane

[Headless PR regression and end-to-end testing](gates-todo/6.9975-headless-pr-testing/GATE.md)
builds on the merged Workspace GUI regressions. The proposed default PR lane
runs the actual desktop headlessly on Linux without QEMU. GTK component tests
remain separately labeled. Backend feasibility and coverage require owner review
before suite expansion, followed by final acceptance of actual Actions evidence.

This proposal does not replace the universal Rocky system/hardware evidence
contract above. Backend changes still run the existing Rocky GUI suite; headless
checks do not establish login, SELinux, physical-device or unsupported isolation
coverage. Approval of this gate would authorize the additional CI lane, not removal
of those checks. The gate owns its scope, tasks and pending delivery decisions.
