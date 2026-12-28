# Product intent

## Outcome

Build Outpost, an original native Wayland desktop for Rocky Linux 10 that feels
beautiful and immediate while remaining lightweight, understandable, and easy
to maintain. Ordinary pointer, keyboard, window, Workspace, and Overview actions
must be reliable before advanced platform or agent features are added.

## Users

- Enterprise employees on managed Rocky Linux devices.
- Individuals using personally controlled Rocky Linux systems.
- Contributors who must be able to understand, test, and evolve Outpost
  without reconstructing hidden architecture.

Users are not expected to understand Linux administration.

## Product principles

- **Beautiful:** composition, typography, motion, and detail are reviewed as
  product behavior.
- **Lightweight:** idle work is truly idle; dependencies and resident services
  are justified by measurable value.
- **Fast:** input, focus, window motion, Workspace switching, and Overview remain
  responsive under realistic load.
- **Clean:** one owner and one path exist for each behavior.
- **Simple:** architecture is explicit, modular, and understandable without
  implementation archaeology.
- **Truthful:** Overview shows the actual live Workspace framebuffer, never a
  screenshot, snapshot, reconstruction, suspended substitute, or stale image.
  While Overview is visible, every Workspace view remains live as its
  applications change.
- **Native:** the compositor, shell, and integration use native Wayland and GTK
  technologies rather than a browser UI.
- **Isolated:** every Workspace is one containerized isolation domain, and every
  application and descendant process launched in it inherits that boundary.
  Cross-Workspace access exists only through explicit, attributable sharing.
- **Recoverable:** failure is visible, bounded, diagnosable, and reversible
  where practical.

## Product terminology

- **Workspace** is the user-visible name for an environment containing
  applications and windows. An individual Workspace is never called a desktop.
- **Overview** is the always-live view of every Workspace.
- **Outpost** is the complete product and Wayland session.

## Initial scope

- Rocky Linux 10 AArch64/ARM64 in QEMU on macOS, built from the Rocky Linux 10
  cloud QCOW image; keyboard and pointer; single display first.
- Rust, Smithay, GTK 4 through gtk-rs, a native Wayland compositor, native shell,
  session supervision, Workspaces,
  window management, Overview, rail, launch/search/files/settings workflows,
  notifications, permissions, accessibility, and recovery.
- Tiled and floating window modes with predictable, tested behavior.
- A reusable design system shared by every first-party surface.
- A reproducible Rocky QEMU laboratory and later actual-hardware qualification.
- One containerized isolation domain per Workspace, containing all applications
  and descendant processes launched there.
- Remote API-based AI providers first, with local user settings and visibly
  attributable root and central-management overrides.
- Explicit application, Workspace, agent, and managed-policy authority.

## Non-goals for the restart

- Reusing or incrementally repairing the legacy implementation.
- Patching or forking Smithay, GTK, QEMU, or another upstream dependency for
  product behavior, or depending on modified vendored copies.
- Reconstructing Workspaces from independent windows or shell layers.
- Starting with multi-monitor, touch, release packaging, or full agent behavior
  before the core Outpost runtime is correct and fast.
- Claiming a gate passed from screenshots or compile success alone.

## Success

The project succeeds when a clean build on Rocky Linux produces a responsive
Outpost session whose rendered output, input routing, Overview, and window
behavior are truthful and consistent; whose visual system is human-approved;
whose idle and active performance meet recorded budgets; and whose code and process
boundaries are small enough to test independently. Overview must remain an
always-live view of every Workspace, and Workspace isolation must prevent
undeclared process or resource access across Workspace boundaries.

## Turnkey application management

The owner-approved direction is a native Rust/GTK 4 application-management
interface within Applications, backed by Flatpak. A clean installation must
support the complete install/use/update/remove journey without terminal setup,
while preserving Workspace boundaries and explicit administrator restrictions.
The preparation, open policy decisions and acceptance contract live in
[the Flatpak gate](gates-todo/6.98-flatpak-application-management/GATE.md).
