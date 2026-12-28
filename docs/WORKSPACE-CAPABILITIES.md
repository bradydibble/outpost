# Workspace creation capability audit

The native creation wizard exposes only the OS/container controls below. Enabling
one permits access within the selected profile; it does not grant root, bypass
OS authorization, or make a read-only Sandboxed filesystem writable. Policy is
sealed when the Workspace starts. Administrator restrictions remain authoritative.

| Control | Enforcement | Verification |
| --- | --- | --- |
| Allow root access | Dropped capability bounding set and `PR_SET_NO_NEW_PRIVS` when blocked; authenticated elevation when allowed | Live isolated no-new-privileges probe; existing launcher tests |
| Change user accounts | Read-only account file mounts; AccountsService system-bus filtering | Live read-only opens of passwd/group; proxy allowlist tests |
| Install system software | Read-only system software/package database mounts; PackageKit filtering | Live read-only open in /usr; sealed-policy install/update coupling tests |
| Change system configuration | Read-only /etc; hostname/locale/time service filtering | Live read-only open of /etc/hostname; proxy allowlist tests |
| Allow FUSE mounts | Default-on, administrator-restrictable trusted document-mount setup in isolated Workspaces; device removed before application launch | Production-launcher Open/Save, denial and service-failure checks in Sandboxed and Ephemeral profiles |
| Camera devices | Private /dev with video nodes excluded | Live private-device tree probe; plan tests |
| Audio devices and services | Sound devices excluded; PipeWire/PulseAudio sockets masked | Live private-device tree probe and plan tests; capture hardware absent from VM |
| USB device access | USB nodes excluded from private /dev | Live private-device tree probe and plan tests; USB hardware absent from VM |

The live file probes open existing paths for writing **without truncating,
creating, or writing data**. They run in child mount namespaces. A permitted
baseline opens those paths successfully; restrictions return EROFS. These are
functional enforcement checks, not a claim of a comprehensive security audit.

Installation and updates share one boundary and one checkbox. This restricts
installing system software, not executing scripts or software in writable home/share
folders. Disabling audio also blocks playback; it is not a microphone-only filter.

The FUSE switch controls Outpost-managed document mounts. It does not grant root
access or arbitrary application-requested mounts. Host Access retains normal host
session services; disabling FUSE masks its device but does not revoke an existing
host document portal. Isolated Workspaces receive their own session bus, document
and permission stores, GTK portal, and accessibility bus. A required service failure
closes that Workspace's application domain. File dialog services see the same
private filesystem and explicit shares as its applications.

## Controls withheld pending separate backend work

- Keybindings, run dialog, shell extensions: no complete enforcement backend.
- Theming: desktop behavior, not an OS/container isolation control.
- Screen sharing and remote desktop: permission-model checks exist, but this pass
  does not establish complete OS/service enforcement. Do not expose as verified.
- Network configuration, service control and power actions: filtered system-bus
  rules exist, but independent enforcement over all direct control paths has not
  been verified. Keep out of the creation capability picker pending dedicated probes.
  Network availability itself remains in Isolation, backed by network namespaces.
- Standalone persistent-storage toggle: an isolated Host Access probe with this
  capability denied creates the overlay but cannot read `/proc/self/mountinfo`.
  The launcher only remounts proc when entering its PID-namespace child, while this
  profile uses no PID namespace. This backend needs correction and regression
  verification before restoring the toggle. Reproduce in the VM with the Workspace
  library test executable as root, `OUTPOST_OS_CONTROL_CASE=persistence`, exact test
  `isolation::linux::tests::native_creation_os_control_child --ignored --nocapture`.
  Ephemeral/Sandboxed profiles use their existing PID-namespace launcher path.

Hidden capabilities preserve administrator defaults and their existing serialized
policy keys. This UI pass does not remove enforcement or relax existing policy.
Future backend work requires its own implementation and live verification; no
replacement broker or isolation architecture is introduced here.
