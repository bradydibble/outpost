# Turnkey Flatpak application management

## Source
Owner requested native enterprise Flatpak support, clarified that turnkey means
no terminal or manual service setup, and approved preparing an HDAE gate with a
dedicated branch/PR and human checkpoints. The interface is Rust/GTK 4 inside
Outpost's existing Applications experience; this is not a request to rewrite
third-party applications. Gate preparation is authorized; implementation awaits
architecture/policy alignment below.

## Goal
From a clean Outpost installation, a user can discover, install, launch, update,
and remove a Flatpak application through native controls. Workspace boundaries
and explicit administrator restrictions remain enforced, including outside the
GUI. No developer setup or command-line repair is required for the normal path.

## Approved scope
- Owner now directs functional work first; visual approval is explicitly deferred.
  Proceed with B integration proof on this branch. The prototype layout is rejected,
  not an accepted reference. Existing isolation/policy criteria remain unchanged.
- Prepare this gate, its ordered plan, evidence requirements and review points.
- Planned implementation scope, subject to checkpoint A: Flatpak dependencies,
  portal/session integration, native application management, launcher/rail
  integration, local enterprise repository and update policy, documentation,
  and clean-install validation.
- Use Flatpak's existing backend; evaluate libflatpak and maintained Rust
  bindings against the Rocky toolchain before selecting dependencies.
- Preserve native GTK primitives, shared Outpost tokens and one application
  discovery/launch path. No package operations in the compositor render loop.

## Non-goals
- Reimplementing Flatpak, OSTree, its dependency solver, or its sandbox.
- Repackaging proprietary enterprise applications or promising universal app
  compatibility; Windows compatibility and a web-app platform are separate work.
- OS/RPM updates, driver installation, whole-system rollback, remote desktop
  control, central fleet enrollment, or a general privileged command service.
- Reactivating all deferred portal/device or central-management work implicitly.
- Weakening Workspace isolation, applying upstream patches, or adding a second
  application renderer. No automatic deployment, publication or release.

## Dependencies and boundaries
Build on merged native shell, Workspace supervisor, policy and RPM foundations.
This follows login/session integration and precedes integrated-alpha acceptance.
The RPM already requires xdg-desktop-portal and its GTK backend; the supervisor
sets GTK_USE_PORTAL and its own XDG_DATA_DIRS. Neither establishes working
Flatpak support or Workspace-safe portal routing.

Deferred [application portals](../../gates-deferred/6.1-application-portals-devices/GATE.md)
overlap file/media/capture mediation. Checkpoint A must identify the exact subset
needed here and agree ownership before implementation. Any new privileged
mechanism must be aligned with [the transaction broker](../7.1-privileged-transaction-broker/GATE.md),
not bypass that gate's review. Reuse established platform services where they
satisfy the contract. Deferred central policy distribution remains separate;
this gate covers local enforcement of organization-provided configuration.

## Ordered work and checkpoints
1. **A — Architecture and policy.** Inspect installed Flatpak/portal versions,
   public API/bindings, discovery and launch paths. Define installation scope,
   repository defaults, update ownership, trust, storage, app identity, and
   portal routing. Map Host Access, Sandboxed and Ephemeral behavior. Present
   native UI journeys/mockups and dependency purpose/owner/update/removal costs.
   Human acceptance required before integration code or product UI.
2. **B — Integration proof.** In a disposable Rocky VM, run a deterministic
   fixture app plus representative maintained apps through the real launcher.
   Exercise two Workspaces, child processes, profile data, bus activation,
   file grants, audio and screen sharing. Record precise versioned evidence,
   gaps and feasible UI scope. Stop for owner demonstration/review before full
   application-management implementation; do not present bypasses as support.
3. **C — Turnkey implementation.** Package services/configuration, implement
   asynchronous GTK management and policy handling, integrate exported icons
   and desktop entries, transaction recovery, and native consent flows. Include
   accessible loading/empty/offline/denied/error states and cancellation.
4. **D — Clean-install acceptance.** Build RPMs, install in a fresh Rocky VM,
   repeat complete GUI journeys and hostile/failure cases, test upgrading an
   existing configuration, document operation and limits, then present a runnable
   demonstration. Stop for owner visual/security acceptance; no automatic closure.

## Completed work
- [x] Record turnkey intent, native Rust/GTK interface and Flatpak backend split.
- [x] Inspect existing portal packaging, supervisor environment and deferred gates.
- [x] Prepare dedicated branch, acceptance matrix and human review boundaries.
- [x] Complete isolated Rust binding probe and five native GTK mockup captures.
- [x] Prepare Workspace, portal, worker and policy architecture for A review.

## Remaining work
- [x] Record functionality-first authorization and open installation scope.
- [x] Prove real signed-remote lifecycle and initial nested Workspace execution.
- [x] Prove scoped document-portal startup and functional grants in isolated profiles.
- [x] Remove the incorrect host-to-Workspace confidentiality blocker after owner clarification.
- [x] Confirm FUSE device-only failure and trusted-startup success in both isolated profiles.
- [x] Test explicit home grants without a document portal under root-blocked execution.
- [x] Wire the approved default-on FUSE capability through policy, setup and native controls.
- [ ] B: integration proof and owner review (AC1–AC5, AC8).
- [ ] C: package/bootstrap and app discovery (AC1, AC2, AC8).
- [ ] C: native transaction UI, policy and recovery (AC2, AC5–AC7).
- [ ] D: clean/upgrade installation, documentation, regression evidence and
  human acceptance (all criteria).

## Acceptance criteria
- **AC1 Bootstrap:** a freshly installed Outpost RPM provides the approved
  Flatpak/portal setup and catalog without terminal steps; first launch works
  after login/reboot. Missing network produces a truthful recoverable state.
- **AC2 Lifecycle:** search/details disclose origin and installation scope;
  install, launch, update and remove complete with correct progress/outcome.
  Launcher and individual rail windows reflect actual installed/running state.
- **AC3 Isolation:** launches, descendants and activation remain attributable
  to the selected Workspace. Independent isolated Workspaces cannot silently
  share profiles, credentials, files or grants. Explicit shares work only as
  allowed. Ephemeral writable state disappears at teardown; Host Access
  semantics remain explicit. Sharing immutable package payloads does not imply
  sharing writable application data.
- **AC4 Integration:** file open/save, URI opening, notifications, audio and
  screen sharing work in the agreed supported matrix through appropriate
  platform integration. User cancellation/denial is effective. A capture cannot
  silently include another Workspace or reveal protected login/lock content.
- **AC5 Open installation and OS authority:** users may install any application;
  no Outpost app allowlist, repository restriction or GUI-only denial. Per-user
  installs remain default; system-wide changes use normal OS authorization.
  Origin/trust changes require appropriate consent. Workspace isolation remains
  enforced independently of application selection.
- **AC6 Recovery:** cancellation, connection loss, unavailable remote, invalid
  signatures, low disk space, concurrent transactions and process restart do
  not produce false success, corrupt installed state, or leave unrecoverable UI.
  Removing software has explicit data-retention behavior and cannot silently
  delete another Workspace's data.
- **AC7 Native experience/performance:** GTK controls provide keyboard/focus and
  accessible names, responsive layouts and consistent Outpost styling. Downloads,
  catalog refresh and transactions do not block input/rendering. Closed/idle UI
  has no busy polling. Record budgets at A and measured results at D.
- **AC8 Compatibility/documentation:** existing non-Flatpak apps, Workspace
  restrictions and user configuration still work. User/admin/developer docs
  explain scope, repositories, policy, updates, recovery and tested limitations.
  Reproducible build/install instructions include exact package/app versions.

## Verification plan
All runtime verification is planned, not yet run. At A record exact commands,
fixture identities and approved app/version matrix; permanent regression tests
belong in tests/ and component crates, with reusable harnesses in tools/.

| Criteria | Reproducible verification and expected result |
| --- | --- |
| AC1 | Fresh Rocky ARM64 RPM-install VM with no Flatpak/user setup; login, open Applications, install and launch fixture using GUI. Inventory required RPMs/services and reboot; no manual fix and catalog/launch remain usable. Repeat offline; visible retry with no hang. |
| AC2 | Controlled test remote with fixture versions v1/v2. Drive native pointer/keyboard install/update/remove; compare Flatpak ref/commit inventory, launcher entries and WindowIds after each step. Restart UI; progress/outcome match backend state. |
| AC3 | Launch same app in two isolated Workspaces, write distinct sentinel profiles/files, attempt cross-access and cross-activation, inspect process ancestry/namespaces and portal grants. Denied accesses fail; approved shares work. Close/recreate Ephemeral and verify sentinels gone. Test helper/bus activation and teardown. |
| AC4 | Fixture invokes each required integration; assert successful scoped result, cancellation and denial. Capture distinctive content in two Workspaces and lock during capture; inspect stream for forbidden content and verify approved stop/cover behavior. Human audio/visual review supplements protocol assertions. |
| AC5 | Install from multiple user-selected signed remotes/local refs; verify no Outpost allowlist denies them. Verify user scope needs no privilege and system scope follows OS authorization. Origin/trust changes require consent; Workspace launch remains scoped. |
| AC6 | Controlled remote/failure harness interrupts downloads, rejects signature, exhausts a bounded test filesystem, cancels/restarts clients and overlaps transactions. Inspect installed commits/data and reconcile after restart; expected atomic/consistent state, visible error and successful retry. |
| AC7 | Native GTK keyboard/pointer/accessibility journeys at supported scales; measure first/cached catalog load, input responsiveness, RSS/CPU/wakeups idle and during transactions against A budgets. Owner reviews screenshots and live demo. |
| AC8 | Run affected crate tests/Clippy, make rpm-check and documented clean RPM install/upgrade workflow; rerun existing app launch/isolation regression journeys. Compare preserved configuration and audit docs against demonstrated commands. |

Public repositories can change; controlled fixtures establish deterministic
behavior, while pinned real-app smoke tests establish representative compatibility.
External availability, proprietary authentication and hardware-only checks must
be recorded as limitations rather than inferred passes. No real enterprise
credentials or user data are required for fixture tests.

## Evidence
[Checkpoint A proposal and evidence](evidence/architecture-proposal.md) now includes
five native GTK mockups and the proposed worker, launch/storage, portal, update and
enterprise boundaries. [Reproducible probes](tools/README.md) and lockfiles accompany
successful Rocky ARM64 builds: libflatpak 0.7.0 temporary installation/empty
transaction and gtk4 0.11.5 native page captures. No package transaction ran.
The design preview executable and launcher were deployed only to the review VM
user directory. [Functional proof](evidence/functional-proof.md) records real
lifecycle and namespace results in a separate disposable VM. Full B/D, portal,
capture-stream and clean-install acceptance are not passed.

## Decisions and limitations
Confirmed: turnkey support; Rust/GTK 4 interface in Applications; Flatpak backend;
shared native design system; dedicated branch/PR; human proof and final review.

Owner-approved defaults (recorded, not yet implemented):
- Flathub enabled by default on unmanaged systems.
- Per-user installation by default, with administrator-managed system-wide installs.
- Existing enterprise-policy scope permits organization-owned repository
  replacement/restriction. Isolated Workspace writable data remains separate
  from shared package availability under AC3.

- Updates: notify and offer Update all; automatic updates are optional and
  administrator-configurable. Do not interrupt running apps.
- Removal: retain data by default; offer explicit deletion limited to the
  relevant Workspace. Public and organization-managed repositories are in scope.

Proposals for checkpoint A review (details in the architecture proposal):
- Decide update scheduling, postponement and changed-permission handling.
- Decide authenticated enterprise remote support,
  approved real-app matrix and the minimum portal subset. Screen sharing is
  part of turnkey acceptance, not silently dropped if the existing backend is
  insufficient. Broader device/remote-control portals remain separately deferred.
- Prove Flatpak helper/bus activation and nested sandbox compatibility without
  weakening existing OS/container protections; incompatibility blocks B.

## Delivery strategy
- Working branch: hdae/flatpak-application-management, from origin/main 37f2f04.
- Intended base: main.
- Pull request: intended; no publication, merge or release in gate preparation.
- Planned signed commits: gate/architecture decisions; deterministic integration
  harness and evidence; package/session integration; Workspace-safe launching;
  native catalog/transactions; enterprise enforcement/recovery; documentation
  and clean-install acceptance evidence. Keep each coherent/testable.
- Actual commits: preparation commit in branch history; implementation pending.

## Review policy and outcome
Owner approved gate preparation and dedicated branch/PR intent. No automatic
closure or batch execution. A resolves product/security choices before code;
B requires owner review before C; D requires final live review and acceptance.
Current outcome: owner authorized functionality-first B work while deferring visual
approval. AC5 was explicitly revised by the owner to open installation. B lifecycle and
namespace execution have evidence; document-portal startup fails in private devices.

Active skill: .agents/skills/hdae-development/SKILL.md. Reload it, its required
reference and authoritative project checkpoint after every context shift.
Owner approved the scoped document-portal lifecycle adjustment after explanation.
Scoped startup and functional document checks pass. Owner clarified that owning
host processes are trusted with Workspace access, so 6.975 is withdrawn as a
blocker. B remains partial for the actual integration criteria. The owner approved
a default-on, administrator-restrictable FUSE capability and requested confirmation
of root-blocked operation. [FUSE evidence](evidence/fuse-startup.md) records the
12-case matrix and working trusted-startup approach. Next: capability-gated product
setup and remaining B integration. The visual layout remains rejected.
Catalog, installation, update and data-retention defaults are approved; do not
ask for those decisions again.

## Owner scope revision: functionality first
The owner explicitly rejects the current layout and defers visual work. Functional
B work is authorized. Subsequently the owner chose "Install anything": remove
application/repository allowlisting and OS-wide execution lockdown from this gate.
AC5 above records the replacement contract. Existing Workspace isolation and OS
permissions remain; no broader policy change outside application management.

## Owner clarification: confinement and FUSE
Host-to-Workspace access by the owning host user is expected, not an AC3 failure.
Workspace applications still retain all selected host/resource restrictions;
separate isolated Workspaces do not implicitly share writable data or grants.
"Allow FUSE mounts" is on by default, administrator-restrictable and does not
imply root permission. The device-only path is insufficient; trusted startup is
verified for the document portal. General application-requested FUSE mounts are
not yet implemented or proven by that portal-specific result.

## Direct-home experiment
Owner authorized testing direct home access without the document portal.
[Results](evidence/direct-home.md) pass for a real Flatpak fixture in both
isolated profiles, including no-grant denial, host-home exclusion and recreation.
Production behavior is unchanged. This is not blanket GUI compatibility or B
acceptance; next evidence is representative applications and file-dialog behavior.

## Real-app no-document-portal follow-up
Owner authorized continuing the direct-home experiment. [Real-app evidence](evidence/real-home.md)
confirms direct editor loading and Firefox headless file rendering, but the
editor Open/Save As workflows fail without Documents, including with the chooser
frontend/backend running. This is a compatibility limitation, not AC4 passage.
Next: validate real-app Open/Save with the previously proven trusted document
portal setup while retaining root-blocked application execution. No production
policy change, deployment or checkpoint closure follows from this experiment.

## Trusted startup real-app confirmation
Owner authorized the positive-control test following the no-Documents failures.
[Evidence](evidence/trusted-gui.md): actual GNOME Text Editor Open and Save As pass
in Sandboxed and Ephemeral profiles with the document mount prepared before app
privilege finalization. Actual editor UID1000, NoNewPrivs=1 and CapEff=0 verified;
/dev/fuse is removed before apps run. B remains partial; this is test-only work.
Next: integrate approved capability-gated trusted startup and service lifecycle,
then complete remaining B criteria and owner demonstration. No gate closure.

## Production integration authorization
After reviewing the successful real Open/Save proof, the owner directed “then
make it so.” Continue on this branch: integrate scoped trusted portal startup,
capability policy/native controls, service failure/cleanup, then functional native
application management and clean-install/recovery validation. Preserve root-blocked
application execution and all Workspace boundaries. Visual approval and final
release acceptance remain human checkpoints; no push/merge/deployment is implied.
Planned coherent signed commits: portal lifecycle/capability; package inventory
and launch/worker; native transaction interface; clean-install/recovery evidence.

## Production portal integration checkpoint
[Production evidence](evidence/production-portals.md) passes real Open/Save,
capability denial, service failure cleanup and missing executable handling in both
isolated profiles through the production launcher. Shared native controls expose
the default-on capability; sealed admin denial remains authoritative. Linux tests,
strict Clippy, portable tests and rpm-check pass. This completes the portal lifecycle
commit, not B/C/D: shared payload staging, native manager, other portal workflows
and clean-install acceptance remain. No review VM deployment or publication.

The account-installation follow-up maps shared package availability read-only
before private homes are mounted, and propagates that path to services/apps.
Actual normal-home GNOME Text Editor Open/Save and EROFS/private-marker checks
pass in both profiles. Normal shutdown removes all services, as does crash
cleanup. Compositor and GTK shell checks pass. Native catalog/transaction work
and the rest of B/D are still pending. First production commit: e3ba1fd.

## Owner-requested review deployment
`make qemu-redeploy` installed RPM `0.1.0-0.1.gite0f6fda21876.el10.aarch64`
on the existing review VM (SSH 2222). RPM integrity and required dependencies
verify; OLM restarted, and its active greeter matches the installed build. Left
at login for owner testing. This is deployment, not full B/C/D acceptance.
No configuration reset or publication. Native manager remains incomplete.

## Proceed to functional native UI
Owner explicitly assigned backend testing to the agent and directed advancement
to the next stage. C implementation is authorized on this branch; the owner will
review UI/UX of real search/install/launch/update/remove controls. Do not require
manual command-line verification from the owner. Existing B/D criteria remain
open until evidenced; this direction does not close or pass the whole gate.

## Functional native interface checkpoint
[Native management evidence](evidence/native-management.md) records the first real
GTK catalog/transaction controls, typed scoped launch, signed fixture lifecycle,
actual editor installation and automated button journeys. C has substantive
implementation; B/C/D are still partial for the listed remaining criteria.
Next: standard review RPM and owner UI/UX review. Do not ask the owner to repeat
terminal/backend verification. No gate closure or publication.

The functional checkpoint is deployed to review VM 2222 as RPM
`0.1.0-0.1.git02d63895e21e.el10.aarch64`; package integrity and active OLM verify.
Signed implementation commits: 3f58b3b and 02d6389. Configuration preserved;
disposable test VM removed. Owner UI/UX review is the next checkpoint, with the
remaining acceptance matrix still open.

## Installed app grid follow-up

Owner reported successful Maelstrom installation missing from the Applications
grid. Actual Flatpak export exists; the Outpost-only catalog filter excluded it.
The source now discovers standard user/default-system Flatpak exports, reads and
validates the current deployment ref, uses exported icons and Games categories,
and sends the existing typed Workspace launch. Scope-specific favorite identities
remain distinct. Existing map/back refresh handles install/removal; no Exec command
is evaluated. Host/Linux catalog tests (12), native shell strict Clippy and an
actual installed Maelstrom catalog probe pass. Runtime visual/activation review
and deployment of this follow-up remain pending; current owner session preserved.

## Flatpak theme follow-up

Owner authorized fixing Maelstrom's title bar. Typed Flatpak launch now exposes
only its selected generated Workspace theme directory read-only and supplies
GTK's standard theme prefix. Existing XDG app/runtime directories, supervisor
attribution and privilege restrictions remain unchanged. [Evidence](evidence/flatpak-theme.md)
confirms the actual installed runtime loads the Workspace palette. Native
Workspace tests/Clippy pass; one pre-existing token geometry assertion remains.
Source fix is committed for the next review deployment; visible acceptance is
pending. This does not claim universal third-party toolkit theming or close AC7.

## Theme and grid review deployment

Owner requested both follow-up fixes. Installed and verified review VM 2222 RPM
`0.1.0-0.1.git95e66b09bb75.el10.aarch64`; active greeter/compositor match installed
executables, OLM is active, and Maelstrom remains installed. Configuration retained.
Packaging initially exhausted disk; obsolete guest build RPMs were cleared and
the same source/spec rebuilt, package checks passed, then the standard installer
and OLM restart completed. Artifacts retained locally. Owner review at login is
next; this deployment does not close B/C/D or establish visual acceptance.

## Game close-button follow-up

Owner reported the Maelstrom title-bar close button did not work. Pointer routing
used the scene-selected root surface even for client decorations on subsurfaces.
The existing pointer path now uses Smithay's surface-tree input lookup while
retaining root keyboard focus and Workspace attribution. [Regression evidence](evidence/close-button.md)
passes real committed nested-surface hit tests and focused compositor checks;
strict Clippy passes. Not yet deployed or visually confirmed in Maelstrom.

## Close-button review deployment

At owner's request, RPM `0.1.0-0.1.git695909b4d146.el10.aarch64` is installed
and verified on VM 2222. Active compositor/greeter match installed binaries;
OLM is active at login and Maelstrom remains installed. Initial compiler OOM
was resolved with temporary build swap and two jobs; swap removed after install.
Artifacts retained locally. Owner's actual game close-button verification is
pending; no visual acceptance or gate closure is inferred from deployment.

## Applications experience design review

Owner confirmed the deployed Maelstrom close button works, then requested current
UI investigation and software-management mockups. [Experience proposal](mockups/experience-v2/README.md)
records source/screenshot findings, five native GTK captures and proposed Your
apps / Discover / Updates navigation. These are illustrative review artifacts,
not approved production changes. Native prototype build and capture inspection
pass; review VM remains unchanged. Next: owner design feedback. B/C/D remain
partial and the gate stays open. Planned signed commit: this coherent proposal
and its native prototype/captures only.

## Storefront refinement and owner visual checkpoint

Owner requests full-catalog category browsing and genuine ranking metrics only
where available. New interface implementation and VM deployment with uniform
full-width tiles and removal of the obsolete design launcher were authorized.
Owner subsequently selected revised mockups before visual implementation.
[Visual refinement](mockups/storefront-v3/README.md) provides two native GTK
captures and records the implementation findings (content-sized grid and a
100-record Discover cap). Prototype build and capture review pass; production
work and deployment await this explicit visual checkpoint. Prior v2 evidence
retained. No gate closure or publication.

## Approved storefront implementation
Owner accepted the refined direction and directed implementation. Favorites is
first and selected on every opening; installed search spans all installed apps;
Discover searches the enabled catalog; Updates searches update candidates.
Uninstall identifies account/system scope and disables OS-managed app removal
with an explanation. Discover gains real categories, collections, complete-catalog
browsing, screenshot galleries and real install/progress/Open actions; rankings
appear only with genuine metrics. Preserve native GTK/shared tokens and Workspace
launch boundaries. Implement, verify and deploy to existing review VM as already
requested, then stop for owner UI review. Planned signed commits: metadata and
catalog contracts; native storefront/launcher; verification and deployment.

## Storefront verification checkpoint
The approved production interface and launcher cleanup are implemented.
[Storefront evidence](evidence/storefront.md) records protocol/parser tests,
strict lint, RPM input checks and isolated native GTK journeys. Favorites reset,
full-width equal tiles, installed search across categories and complete-catalog
browsing pass. Actual catalog metrics are not invented. Next: standard review RPM
build/deployment and owner visual review. B/C/D remain partial; no gate closure.


## Storefront review deployment
Owner-authorized deployment completed as RPM
`0.1.0-0.1.git713fb49ea0d3.el10.aarch64` on VM 2222. Installed integrity,
running greeter identity and OLM health pass. Final isolated native GTK checks
and installed-worker catalog smoke pass; [evidence](evidence/storefront.md)
records results and temporary-build recovery. Signed implementation commits:
c56fa97, 78816c4, 6bb9c6b, 713fb49. Next: owner UI review after login. Remaining
B/D criteria remain partial; no release, publication or gate closure.

## Owner-approved quieter browsing and installation refinement
Owner approved a heading-level Your apps/Discover/Updates segmented control,
secondary category chips, spacious Discover category tiles with one expanded
category at a time, category-specific sorting and an explicit optional search
scope. Favorites still opens first. Only real available sort data may be shown;
current catalog supplies names but no ranking metrics. Replace app menus with
hover/focus star and remove icons; OS-managed removal stays disabled/explained.
Owner also requested a simpler installation/confirmation experience. Preserve
explicit transaction and new-source consent while showing a concise download
and application-access summary, expandable dependency details, named action
buttons and progress at the selected install action.

Implementation is on the existing branch with shared GTK widgets/tokens. Planned
signed delivery: coherent UI/transaction refinement and regression coverage;
verification/deployment record. Native tests cover category expansion/collapse,
A–Z/Z–A order, all-catalog versus category search, explicit consent, installed
grid geometry and disabled system removal. Portable tests/lint and RPM checks
supplement native Linux checks. Build/deploy to the existing review VM, retain
configuration, then stop for owner visual review. No gate closure or publication.


## Quieter storefront review deployment
Implementation aa1730c is deployed as RPM `0.1.0-0.1.gitaa1730ca95e0.el10.aarch64`
on review VM 2222. [Refinement evidence](evidence/storefront-refinement.md) records
passing native/portable checks, real confirmation rejection with unchanged app
inventory, RPM integrity and running greeter identity. Configuration retained;
VM left at login for owner UI/UX review. Gate remains partial/open; no publication.


## Category result visibility correction
Owner reported clicking Utilities appeared ineffective. The expanded apps could
remain outside the viewport below the last tile row. An explicit category click
now brings its results heading into view after GTK allocates the new scroll
range. Search/sort do not force this movement. A native last-row viewport
regression reproduces hidden results and passes with the correction, alongside
the existing two GTK journeys, 62 portable tests and strict Clippy. Deploy through
the existing review workflow, then return to owner review; no gate closure.


Category correction 1004f87 is deployed to VM 2222 as RPM
`0.1.0-0.1.git1004f876dd21.el10.aarch64`. RPM integrity, OLM health and running
greeter identity pass. Last-row result visibility has native regression and
capture evidence under `.cache/outpost-rpm/category-scroll/`. Existing user
configuration retained. Next: owner retries Utilities after login; gate stays open.


## LTris fullscreen compatibility correction
Owner explicitly requested a fix after the startup trace identified a 1x1
surface and an unhandled fullscreen request. Same-branch correction uses the
existing Workspace model, scene/input geometry and xdg-shell configuration path.
Fullscreen retains normal/tiled placement for restoration and remains below
modal/lock/Overview handling. No Flatpak override, upstream patch or isolation
change. Planned signed commits: correction with window-state regressions;
Linux validation and standard review-VM deployment evidence. Owner visual review
remains required. See [current evidence](evidence/ltris-fullscreen.md).


Fullscreen correction 0c182e3 is deployed and package/running-binary identity
verified on review VM 2222. Focused Linux tests and strict Clippy pass after the
owner-authorized VM recovery. See the linked fullscreen evidence. Next: owner
opens normal LTris2 after login. Visual acceptance and gate closure remain open.


## Full-branch PR authorization
Owner confirmed the deployed LTris fullscreen fix and explicitly requested a PR
for the entire Flatpak system so far. Publish hdae/flatpak-application-management
against main with the complete existing branch, including its sleep-mode and
first-party game fixes. This supersedes earlier no-publication checkpoints.
The reported fullscreen defect is owner-confirmed; remaining B/C/D acceptance
criteria are still open. No merge, release or gate closure is authorized.

Delivery: [PR #33](https://github.com/gmkurtzer/outpost/pull/33) is open against
main with the full branch and documented validation/limitations. No merge or closure.
