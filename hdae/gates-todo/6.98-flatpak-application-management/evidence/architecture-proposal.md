# Checkpoint A: architecture and interface proposal

Ready for owner review, not accepted or integrated. Baseline: 92f5276 on
hdae/flatpak-application-management. This checkpoint adds isolated probes and
native design fixtures only. No installed Outpost binary or configuration changed.

## Approved behavior

Flathub is enabled on unmanaged systems. Installs default to per-user;
administrators can manage system-wide installations. Notify and offer Update all;
automatic updates are optional and administrator-configurable. Do not interrupt
running apps. Uninstall retains data; explicit deletion affects only the relevant
Workspace. Defaults do not remove user choice; explicit administrator restrictions do.

## Native interface

These are actual GTK 4 captures, using Outpost's existing palette/stylesheet.
Names, metadata and transaction states are fixtures; package buttons are inert.
Navigation works. They are design evidence, not an implemented application manager.

- [Installed](../mockups/installed.png): keep quick launch as the first view.
- [Discover](../mockups/discover.png): compact catalog rows, source visible.
- [Details](../mockups/details.png): origin, scope and access before installation.
- [Updates](../mockups/updates.png): individual outcomes and Update all.
- [Sources](../mockups/sources.png): distinguish personal and managed sources.

Production integration retains the Applications panel rather than opening a second
store. Search filters the active view. Details returns to the prior list/search.
Fixed footer space holds progress/errors without moving actions. Native GTK focus,
keyboard activation and accessibility remain authoritative. Large catalogs use
virtualized rows; artwork loads asynchronously with bounded decode sizes.

Removal confirmation names installation scope and affected Workspaces. Data deletion
is unchecked and explicitly names the current Workspace. A running app offers retry
later; it is never killed. Offline/stale, loading, empty, denied and partial-failure
states keep installed apps usable and provide an actionable reason/retry. These
states and responsive/keyboard journeys still require implementation and testing.

## Compatibility evidence

The Rocky ARM64 VM has Flatpak/flatpak-libs 1.18.0-2.el10_3.7,
xdg-desktop-portal 1.20.0-2.el10_3.3, GTK portal 1.15.3-1.el10 and GTK 4.16.7.
Development RPMs were downloaded/extracted under /tmp, not installed.

Pinned libflatpak 0.7.0 compiled against those headers and constructed a temporary
user installation plus an empty transaction. No transaction ran. Its Rust bindings
use GLib/GIO 0.21; Outpost's gtk4 0.11.5 uses GLib 0.22. The separate native mockup
compiled with gtk4 0.11.5 and generated all five screenshots on private headless
Weston. Lockfiles and reproducible commands are in [tools](../tools/README.md).

This proves the small API surface compiles/runs, not nested sandbox compatibility,
repository authentication, portal isolation or lifecycle operations.

## Recommended process architecture

```mermaid
flowchart TD
    UI[Existing Applications GTK panel] <-->|Bounded typed messages| Worker[Unprivileged Flatpak worker]
    Worker --> Flatpak[libflatpak and platform system helper]
    UI -->|Typed launch identity| Supervisor[Existing compositor and Workspace supervisor]
    Supervisor --> Domain[Workspace domain and application]
    Domain --> Bus[Workspace session bus and portal frontend]
    Bus --> Consent[Workspace-scoped consent and backend]
    Consent --> Scene[Existing compositor scene to PipeWire]
```

Use an on-demand worker executable for Flatpak operations: libflatpak's GLib 0.21
never enters the GTK 0.22 process. No second GTK stack or patched bindings. Blocking
transactions run on the worker's GLib context; IPC includes operation IDs, bounded
progress, consent, cancellation and terminal outcomes. Validate lengths/enums and
peer identity. No shell command strings, GTK objects or secrets in messages/logs.
Worker disconnect triggers inventory reconciliation, not assumed rollback.

The worker owns inventory, remotes, AppStream refresh and transactions. Select the
smallest maintained AppStream parser during B using real metadata; it is not yet a
verified dependency. Do not scrape CLI presentation text or invent a package solver.
The supervisor retains all launch authority. Identity is installation + full Flatpak
ref/architecture/branch; window identity remains the compositor's individual WindowId.
Resolve exports against trusted inventory; never execute arbitrary catalog Exec text.

Dependency ownership: Outpost integration maintainers own the worker/IPC and RPM
requirements; Flatpak/OSTree, portal and PipeWire remain upstream platform packages.
Pin pristine libflatpak 0.7.0 in the worker lockfile and update through the same Rocky
probe plus lifecycle suite. Removing it removes the worker adapter and packaging,
not GTK or the compositor. GTK is an existing dependency, unchanged. Additional
AppStream/PipeWire bindings need purpose, version and removal review before adoption.

## Storage, launch and activation

| Profile | Installed payload availability | Writable app data and runtime |
| --- | --- | --- |
| Host Access | User/system inventory | Normal user profile; no private-data claim |
| Sandboxed | Approved deployment exposed read-only | Private Workspace home/runtime; lifetime follows Workspace storage contract |
| Ephemeral | Approved deployment exposed read-only | Disposable Workspace data, removed on teardown |

Installation availability is account/system scoped; it is not permission to share
profiles between isolated Workspaces. Proposed launch pins the resolved deployment
while creating the domain view, preventing update/removal races. Test whether
Flatpak's supported installation APIs and deployment mounts satisfy that contract;
do not expose writable host stores merely to make launch work. Shared folders retain
explicit existing policy. Removing data resolves within the owning Workspace and
must reject traversal/symlink escape.

Existing discovery and supervisor checks require X-Outpost-Application-ID, which
ordinary Flatpak exports lack. Launch environments omit Flatpak export paths. Both
need one shared typed catalog extension, not separate ad-hoc launchers. Preserve
normal non-Flatpak behavior and versioned shell launch requests.

Private Workspace session buses must own activation and portal lifetimes. Flatpak
helpers, descendants and activated processes must remain attributable to that
Workspace; app ID alone cannot authorize cross-Workspace activation. Existing
private runtime mounts and NO_NEW_PRIVS constraints make nested bubblewrap a B proof
requirement. No host-launch fallback and no relaxing namespace protections.

## Portal subset and ownership

This gate proposes file selection/document grants, URI opening, notifications,
settings/theme integration, existing audio access and ScreenCast. It does not
activate all deferred gate 6.1: remote input control, camera/device management and
other portals remain outside this subset. Permission grants bind user + Workspace
+ app + session/lifetime. Ephemeral grants expire on teardown. Reused app IDs must
not inherit another Workspace's grants.

Run portal frontend/bus services in the Workspace context where practical and
verify document-store and permission-store separation. Backend file selection sees
only that Workspace's allowed filesystem. URI handlers launch through its supervisor.
Never expose the unrestricted host session bus to solve activation. Fail closed
when scoped services are unavailable; checkpoint B must prove this topology.

The installed GTK backend advertises no ScreenCast. Implement an Outpost backend
using the standard portal interface, with native consent scoped to the caller's
Workspace. Feed PipeWire from the existing compositor-owned scene, not a second
renderer. Initial capture source is the authorized Workspace; window-only capture
must not be advertised until correctly supported. Lock, permission revocation and
Workspace teardown stop the stream before protected content can appear. Stream IDs
and requests are validated against trusted caller identity. B must test cross-
Workspace denial and lock transitions using distinct moving scene content.

## Transactions, updates and authentication

Flatpak operations are individually atomic; Update all is not one rollback unit.
Show completed/failed/remaining operations separately and reconcile after cancellation
or crash. Never promise completed installs were rolled back. Preserve running apps;
updated deployments apply on relaunch. Inventory changes invalidate the single catalog.

Proposed schedule: one bounded metadata refresh after login when online, then at
most daily, with explicit Check now. Optional auto-update runs only under effective
policy, pauses/retries offline and postpones running-app updates. Changed permissions,
new remotes and trust changes require explicit review; no silent consent or automatic
escalation of access. Show the policy source and deferred reason.

Public and organization-owned signed remotes are included. Recommend supporting
upstream Flatpak authentication flows only, with exact authenticator availability
and fixture proof in B; no custom SSO or credentials in remotes/arguments/logs.
Unsupported authentication must be named as unavailable, not reported as turnkey.
Authenticated enterprise acceptance remains conditional on that proof.

## Enterprise enforcement proposal — superseded by owner decision

The owner subsequently chose "Install anything." Application/repository allowlists
and OS-wide execution lockdown are out of scope. AC5 now covers open installation,
normal OS authorization, origin/trust consent and unchanged Workspace isolation.
The following preserves the earlier rationale; it is not the current requirement.

### Earlier proposal

AC5 currently promises restrictions outside the GUI, including alternate remotes
and local bundles. A filtered catalog cannot deliver that. A user-owned Flatpak
store is writable; Polkit/system-helper authorization alone does not govern every
per-user store or arbitrary downloaded executable.

Recommend two explicit contracts:

1. **Managed application service:** root-owned policy determines catalog, allowed
   service operations, system installation authorization and update defaults.
   Reuse platform Flatpak system helper/Polkit for privileged operations. Direct
   equivalent service/CLI operations must obey the same restrictions, tested in B.
2. **Device execution lockdown:** preventing arbitrary alternative user stores,
   local bundles or downloaded programs requires administrator-owned OS enforcement.
   Define that threat model and prove its mechanism separately before claiming it.
   Do not introduce a new general privileged broker or pretend the UI is enforcement.

The recommendation is to bound this gate to the first contract and track strict
execution lockdown separately. **This is a proposed scope clarification, not an
accepted weakening of AC5.** AC5 remains unchanged and unresolved until owner review.
If its full existing wording is required, B must first establish the OS mechanism
and any broker/SELinux gate dependencies. Root policy errors should deny affected
managed mutations with an explanation; defaults alone leave user controls available.

## Proposed performance budgets

On the recorded Rocky ARM64 VM: cached Applications first usable frame under 500 ms;
input response under 100 ms while refreshing/installing; no synchronous network,
metadata parsing or transactions on GTK/compositor threads. Use bounded result
pages, image bytes and IPC queues. Worker is on demand, exits when idle; no busy
polling. Measure RSS, CPU, wakeups and first-network-load distribution in B/C before
setting memory ceilings. These are proposed targets, not measured achievements.

## B proof and stop conditions

After A review, use a separate disposable VM for clean installation/failure injection;
keep the retained review VM untouched. Pin RPM inventory and a controlled signed
remote with fixture v1/v2, metadata, permissions and sentinel profile data. Resolve
available ARM64 browser/document-editor refs and commits before real-app smoke tests.

Prove in order: nested launch with correct ancestry; two-Workspace data/bus isolation;
file/URI/audio/notification flows; screen sharing and revocation; install/update/remove
and partial failures; root policy through GUI and direct operations under the approved
threat model. Exercise restart, cancellation, invalid metadata/signatures, low disk,
concurrent requests and permission changes. No speculative UI breadth before proof.
If launch requires escaping the Workspace or policy lacks an OS authority, stop and
return evidence. B requires owner demonstration/review before C production UI.

## References checked

- [libflatpak API](https://docs.flatpak.org/en/latest/libflatpak-api-reference.html)
- [Flatpak exports](https://docs.flatpak.org/en/latest/conventions.html)
- [Sandbox/data conventions](https://docs.flatpak.org/en/latest/sandbox-permissions.html)
- [Portal integration](https://flatpak.github.io/xdg-desktop-portal/docs/system-integration.html)
- [ScreenCast backend](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.impl.portal.ScreenCast.html)
- [GTK backend interfaces](https://github.com/flatpak/xdg-desktop-portal-gtk/blob/main/data/gtk.portal.in)
- [System helper policy](https://github.com/flatpak/flatpak/blob/main/system-helper/org.freedesktop.Flatpak.policy.in)

Binding versions above are verified from downloaded Cargo metadata and actual builds,
not inferred from a documentation landing page.
