# Workspace local-process boundary — architecture review

## Outcome and current evidence
Keep upstream Flatpak. The functional experiment established that trusted startup
can mount the upstream document portal before root-blocked apps run, then remove
application access to the fuse device. App read grants, cross-isolated-Workspace
denial, revocation and fresh private state passed. Replacing the Flatpak launcher
would not by itself resolve the separate pre-existing local-process boundary.

The correction must cover all applications and trusted Workspace services across
exec and activation. Protecting just the portal would leave the baseline failure.
Detailed failure mechanics and reproduction are deliberately excluded from this
review document; they are retained privately.

## Existing contract we must not silently change
- Signed-in real UID/GID in isolated Workspaces.
- Root blocked clears capabilities and sets NO_NEW_PRIVS; root allowed preserves
  the normal authenticated real-UID-0 path under existing namespace restrictions.
- OS/organization owns SELinux policy and labels. Outpost does not allocate its own
  organizational categories or change policy in response to a runtime denial.
- One Workspace process tree, private resources, explicit shares, no host fallback.
- Root-enabled Host Access intentionally permits host administration. Host root
  and kernel compromise cannot be excluded by a userspace Workspace boundary.

These constraints are authoritative in `docs/GATE-6-ISOLATION.md` and
`hdae/ARCHITECTURE.md`. The options below are proposals, not changes to those files.

## Enforcement options

| Option | Benefit | Cost / explicit decision | Evidence still required |
| --- | --- | --- | --- |
| A. OS security-policy confinement | Retains Unix account and real-root semantics; uses the Rocky security stack | Requires administrator/package-installed policy that actually constrains unrelated local callers and Workspace processes. Existing inherited labels are insufficient evidence. Per-Workspace separation and trusted-session access need an approved domain/label model; no runtime policy invention. | Policy authority, host-caller denial, exec/credential transitions, targeted/MLS compatibility, service access and clean install/upgrade |
| B. Distinct kernel identities for isolated Workspaces | Makes the OS distinguish app domains from the login user and from each other; avoids relying on same-user secrecy | Requires a root-owned identity-range lifecycle and explicit share/IPC mediation. A user-namespace implementation changes root to container root. This conflicts with the existing real-root contract and needs owner approval. | ID allocation/reuse, nested Flatpak, filesystem/overlay support, approved shares, Wayland/audio/bus authentication, root/authentication and teardown |

Recommendation: investigate **A first to preserve the current accepted identity and
root behavior**, but only after the owner authorizes that policy scope. Treat it as
a bounded feasibility proof, not an assumption that SELinux targeted defaults solve
the problem. Stop if it needs unsupported policy changes or cannot satisfy AC1–AC8.
Then return for a decision on B rather than silently switching root semantics.

If the owner prefers a self-contained container identity model, choose B explicitly
instead. Keep Host Access's ordinary identity semantics separate from the isolated
profiles. Do not describe a single mapping back to the login user's same host UID
as a distinct security identity.

## Shared topology after an enforcement path is accepted

1. Existing trusted launcher validates the sealed policy and caller. It obtains a
   scoped authority assignment (approved OS context for A, identity lease for B).
   Apps cannot request arbitrary labels, IDs, mounts or host commands.
2. Launcher prepares the existing filesystem/device/network boundaries and private
   runtime. Trusted services see only the Workspace filesystem/share view.
3. Start private bus, permission store and upstream document portal with explicit
   lifecycle ownership. Wait for bounded readiness; remove temporary setup access
   and finalize app restrictions before launching the supervisor's applications.
4. Compositor/supervisor validates the caller's process and authority assignment.
   For B, audit every same-UID assumption rather than changing a single check to
   accept all UIDs. Reuse the existing Wayland scene and launch path.
5. Closing/crashing the Workspace ends services and descendants, revokes endpoints
   and grants, releases mounts, and only then releases any reusable assignment.
   An old process or descriptor must never acquire a new Workspace's identity.

Services must not remain privileged merely because startup needed a mount. No
unrestricted host bus, global device exposure, second application runtime or general
root daemon is proposed. Failure leaves the Workspace unavailable with a truthful
error; it must not launch in Host Access as a fallback.

## B-specific compatibility work if selected
The kernel can expose different IDs inside and outside a user namespace; root
inside is not host root. This is documented in
[user_namespaces(7)](https://man7.org/linux/man-pages/man7/user_namespaces.7.html).
Host-facing credentials must remain distinct even when an application sees its
usual username internally.

Explicit writable shares need a deliberate ownership translation strategy. Evaluate
kernel [idmapped mounts](https://docs.kernel.org/filesystems/idmappings.html) on the
actual supported filesystems/OverlayFS/kernel; do not assume universal support or
rewrite users' file ownership to make the test pass. Unsupported mappings fail
clearly. Wayland, PipeWire, D-Bus and the current supervisor/network protocol need
attribution and authorization checks against the scoped assignment. Authentication,
setuid tools, devices and nested Flatpak are part of feasibility, not follow-up polish.

## Approaches not accepted as a boundary
- Merely hiding a path or choosing an unpredictable socket name.
- A one-time process flag without proving its behavior across exec and descendants.
- A service-only group trick: the tested variation did not provide a usable upstream
  document service; group-only separation also needs credential/control analysis.
- Disabling application debugging globally or changing the host's procfs defaults.
- Running the portal indefinitely as host root, broadening app privileges, injecting
  a helper library, modifying upstream sources, or silently weakening AC3.

Linux process-access rules depend on credentials, capabilities and policy, not just
namespace names; see [ptrace(2)](https://man7.org/linux/man-pages/man2/ptrace.2.html).
That is why the acceptance matrix includes unrelated callers, credential changes,
process descendants and lifecycle, rather than only successful app launches.

## Review requested
Approve a bounded OS-policy feasibility pass (A), or explicitly choose mapped
identities/container-root semantics (B). No enforcement mechanism is implemented or
selected by this document. Keep the work on `hdae/flatpak-application-management`.
Stop after architecture direction and again at verified acceptance. Flatpak B stays
paused at its existing security boundary until this correction passes.
