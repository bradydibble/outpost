> Current interpretation: the owner clarified that host-to-Workspace access
> by the owning user is expected. References below to that access as a security
> blocker are superseded. Workspace-to-host confinement remains required.
> See [FUSE confirmation](fuse-startup.md) for the current next step.

# B functional proof — partial

Owner authorized functionality first despite rejecting layout, then explicitly
chose open installation ("Install anything"). No application allowlist or execution
lockdown is implemented or required by revised AC5. No production UI integration
or full B acceptance is claimed.

## Environment and actual results

Separate disposable prepared Rocky ARM64 overlay, SSH 2224; review VM 2222 untouched
except the requested design-preview titlebar deployment. Flatpak 1.18.0, GTK portal
1.15.3, xdg-desktop-portal 1.20.0. Development headers, OSTree and dbus-daemon were
installed only in the disposable VM. Existing test SSH key and QEMU boot helpers
were reused. VM shut down after evidence collection.

[Lifecycle log](lifecycle.log) comes from check-lifecycle.py invoking the Rust worker
against a newly created user installation and signed local fixture remote:

- Case-insensitive ref discovery and no-match query.
- Cancelled installation returns failure and leaves app absent.
- Install actual runtime/app and execute v1, write profile marker.
- Publish/update v2; deployment commit changes, v1 data remains.
- Remove app; installed inventory loses ref, profile remains.
- Reinstall app; v2 reads retained v1 profile.
- Missing remote returns an error, no false completion or damaged existing inventory.
- Final removal succeeds. No transaction is simulated.

The first uninstall attempt aborted inside libflatpak-rs 0.7.0's operation-done
trampoline: uninstall emits a null commit, while its Rust conversion assumes &str.
The probe no longer subscribes to that callback; after run it queries operations
through nullable getters. No upstream patch, fork or copied trampoline. The full
lifecycle test reproduces and protects this path. Production partial-batch progress
must still reconcile inventory after errors/disconnect, not infer rollback.

The Rust worker compiled with its committed lockfile; Clippy -D warnings passed.
It is gate-specific proof code, not yet a production IPC protocol or AppStream
search implementation. Search currently matches actual app refs, not descriptions.

## Workspace execution

[Workspace log](workspace-launch.log) uses the unchanged production isolation code
in the debug Workspace launcher's existing test-supervisor hook. The fixture store
is staged at /opt/outpost-flatpak-proof/installation; the test launches a private
D-Bus session and flatpak run as UID 1000 with root blocked. No new setuid binary
is installed; the root test wrapper supplies real user/effective setup credentials
in a disposable subprocess. Tests are restricted to the disposable VM.

Host Access, Sandboxed and Ephemeral execute the payload. Sandboxed and Ephemeral
were each recreated twice; each begins with marker=absent, then marker=v1 after a
write. Shared read-only package deployments can therefore run inside the existing
namespace and NO_NEW_PRIVS boundary without an immediate host fallback. This does
not establish concurrent graphical clients, activation ownership, approved file
grants, or reliable teardown of every helper; those B checks remain outstanding.

A real limitation is visible despite exit 0: xdg-document-portal fails to mount
its document filesystem. The host already has /dev/fuse; modprobe changes nothing.
The isolated Workspace private device tree does not expose it. Host Access also
reported a document-mount collision when a second portal used the host runtime
path. Therefore starting an ordinary portal inside each application domain is not
a complete topology. Do not treat successful payload execution as successful portals.

## Proposed adjustment for review before more integration

Keep application domains and root-blocking unchanged. Make the document portal a
trusted, supervisor-owned service for each isolated Workspace, with its own runtime,
permission store and document mount. Prepare its mount/service lifecycle before
application privilege finalization, then expose only that Workspace's document mount
and scoped portal endpoint to applications. Reuse upstream portal services and the
existing launch supervisor. Never export the unrestricted host bus or another
Workspace's document store. Host Access should reuse its established user portal
rather than starting a conflicting one at the same path.

This changes trusted-service lifecycle/authority from the initial in-domain sketch,
so it needs explicit architecture review (and reconciliation with gate 7.1 if a new
privileged operation is necessary). Alternative: expose /dev/fuse inside application
domains and try in-domain mounts; not recommended without a threat-model review,
and it may still conflict with NO_NEW_PRIVS/setuid mount helpers.

Required proof for the preferred adjustment: two concurrent Workspaces with identical
app IDs cannot observe each other's exported files or permission grants; host paths
outside approved shares stay unavailable; lock/teardown revokes service endpoints;
restart does not resurrect Ephemeral grants; same-user hostile callers cannot select
a different Workspace identity. Then exercise actual GUI file open/save and the
separate ScreenCast backend. No new privileged service has been implemented yet.

## Reproduction

On a disposable Rocky VM, install Flatpak/OSTree development packages, gcc, GnuPG,
Rust and dbus-daemon. From the repository root:

```sh
cargo build --locked --manifest-path hdae/gates-todo/6.98-flatpak-application-management/tools/transaction-probe/Cargo.toml
python3 hdae/gates-todo/6.98-flatpak-application-management/tools/check-lifecycle.py \
  hdae/gates-todo/6.98-flatpak-application-management/tools/transaction-probe/target/debug/outpost-flatpak-transaction-probe
cargo clippy --locked --manifest-path hdae/gates-todo/6.98-flatpak-application-management/tools/transaction-probe/Cargo.toml -- -D warnings
```

The test creates a fresh /tmp/outpost-flatpak-lifecycle-* directory and prints its
path. It retains fixture key/repository/data for diagnosis; these are throwaway
local test inputs, never organization credentials. Destroy the disposable overlay
when finished. The check-workspace-launch.py probe requires a debug launcher,
staged installation and /opt/outpost-flatpak-proof/run.sh in that disposable VM;
its docstring explicitly distinguishes feasibility from real compositor launch.

## Remaining gate work

B: trusted portal topology, real browser/document editor, actual compositor launch,
concurrent isolation/activation, audio and capture. C: real searchable AppStream UI,
install/update/remove controls and recovery, package bootstrap. D: fresh install,
upgrade, accessibility/performance and owner visual review. None is silently passed.

## Approved scoped startup experiment

Owner approved the trusted Workspace-scoped service direction after explanation.
A separate disposable Rocky VM ran `tools/portal-probe`, linked to the unchanged
production isolation crate. No product launcher, supervisor or installed desktop
was modified. The test uses a private session bus, upstream permission store and
upstream document portal. Before any application starts, trusted setup temporarily
provides a private fuse node. After the document mount is ready it removes that
node, restores read-only device-mount flags where required, and applies the existing
root-blocked application privilege finalization. Portal helpers retain their
upstream mount lifecycle; this is not a production service security design.

[Document matrix](portal-documents.log): two simultaneous Workspaces with the same
Flatpak app ID, for both Sandboxed and Ephemeral, repeated after teardown:
- real granted file reads succeed through the mounted document path;
- the other isolated Workspace's document path is unavailable;
- document revocation makes subsequent app reads fail;
- application NO_NEW_PRIVS=1, effective capabilities=0 and /dev/fuse absent;
- unshared host-home sentinel absent; recreated private source files absent;
- exported paths do not appear in the host runtime after exit.

The probe's locked Rocky build and Clippy with warnings denied pass. These eight
Workspace runs establish FUSE feasibility, not full B security or graphical support.
A trusted-startup remount attempt initially failed with EBUSY; restoring per-mount
read-only flags with a bind remount, instead of changing the live superblock, fixes
that setup step without altering application-visible restrictions.

A separate local-caller check failed and a no-Flatpak control reproduced it with
unchanged production launcher code. Detailed reproduction remains outside Git for
private review. The attempted service-group variation was not a working solution.
[Proposed corrective checkpoint](isolation-followup.md) records the recommended
scope and review boundary. AC3/B remains partial and production integration is
paused for that decision; this does not mean Flatpak requires root-enabled apps.

[Lifecycle regression](portal-lifecycle-regression.log) also passes after adding the
fixture document-reader command: signed discovery, cancel, install/run, update,
retained data, remove/reinstall and unavailable-remote handling.
