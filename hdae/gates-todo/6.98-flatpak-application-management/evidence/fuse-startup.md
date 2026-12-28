# FUSE startup confirmation

## Result
Device access alone is insufficient under the existing Workspace restrictions.
The earlier trusted-startup approach is functional: prepare the upstream document
portal inside the private Workspace mount namespace before application privilege
finalization, then run restricted applications against that mount.

Two complete 12-case runs passed on the disposable Rocky ARM64 VM, using unchanged
production isolation code. Retained second-run output: [fuse-startup.log](fuse-startup.log).
No installed Outpost runtime, review VM, host policy or upstream package was changed.
The unrelated SELinux experiment was stopped; its temporary module was absent.

| Profile | Root choice | Device absent | Device exposed after app restrictions | Trusted startup |
| --- | --- | --- | --- | --- |
| Sandboxed | Blocked | Expected failure | Expected EPERM | Mounted/readable |
| Sandboxed | Allowed | Expected failure | Expected EPERM | Mounted/readable |
| Ephemeral | Blocked | Expected failure | Expected EPERM | Mounted/readable |
| Ephemeral | Allowed | Expected failure | Expected EPERM | Mounted/readable |

Root-blocked applications retained NoNewPrivs=1 and CapEff=0. Root-allowed
applications also ran as UID 1000 with CapEff=0; their production bounding set
still excludes CAP_SYS_ADMIN. No mount appeared at the checked host path after
teardown. The check reads the mounted portal directory, not just process exit.
Earlier document grants/revocation tests are separate evidence; they were not
rerun by this mount-only comparison.

## Why
NoNewPrivs prevents a setuid helper from acquiring extra privilege on exec
([kernel documentation](https://docs.kernel.org/userspace-api/no_new_privs.html)).
Root-allowed isolated Workspaces separately remove CAP_SYS_ADMIN from the bounding
set, so merely allowing elevation does not restore the required mount authority.
The device switch must therefore govern usable mount support, not just a node.

## Apptainer comparison and proposed integration
Apptainer's documented FUSE path prepares a mount and passes a pre-mounted file
descriptor to a compatible FUSE3 driver
([Apptainer documentation](https://apptainer.org/docs/user/main/bind_paths_and_mounts.html#fuse-mounts)).
The useful shared principle is to separate mount setup from restricted execution.
The tested Outpost path uses upstream document-portal startup inside the Workspace;
it does not use Apptainer or its descriptor handoff. The installed portal's help
advertises no descriptor argument, so direct compatibility is not claimed.

For the approved default-on capability, gate the entire trusted setup on effective
policy. When off, do not create the device or prepare the portal mount. Report
unavailable functionality clearly. When on, keep setup inside the Workspace and
finalize application privileges normally. Retain explicit service readiness,
bounded cleanup and no host-launch fallback. Do not grant CAP_SYS_ADMIN to apps.

This proves the portal-specific approach, not arbitrary user-requested FUSE mounts.
Those would need a separately validated scoped mount-request interface or suitable
unprivileged namespace route. Do not label raw device exposure as working general
FUSE mounting. No such interface or replacement runtime was implemented here.

## Reproduction and versions
Use [the probe instructions](../tools/README.md#fuse-startup-comparison).
- Rocky 10.3 ARM64; kernel 6.12.0-264.16.1.el10_3.aarch64.
- fuse3 / fuse3-libs 3.16.2-5.el10; setuid fusermount3 supplied by distro.
- xdg-desktop-portal 1.20.0-2.el10_3.3.
- dbus-daemon 1.14.10-6.el10_3.1.
- cargo build --locked and cargo clippy --locked -- -D warnings passed.
- Production capability policy/UI wiring and full Flatpak B acceptance remain pending.
