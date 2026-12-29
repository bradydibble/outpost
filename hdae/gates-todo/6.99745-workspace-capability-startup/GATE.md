# Workspace capability startup correction

Owner explicitly approved startup correction and completion of tests on the current
`hdae/headless-pr-testing` branch. Base: main. No push or merge authorized.

## Reproduction and impact

The new real-input `features/workspace_capabilities::test_account_write_denied`
logs in, chooses Ephemeral, configures a valid writable share, disables Change
user accounts, and clicks Create Workspace. The dialog reports:

`prepare Workspace system bus: the host system bus is unavailable`

The host `/run/dbus/system_bus_socket` exists and dbus.service/dbus.socket are
active. The Workspace does not reach running state. Evidence is retained in
`.cache/workspace-expansion-first/`; the test remains a failure, not a skip.

The launcher calls `apply()` before `prepare_system_bus_proxy()`. Ephemeral
OverlayFS does not reproduce the host's nested runtime mounts. The isolation
code explicitly retains staged `/run/outpost` mounts but the later proxy still
looks for the original `/run/dbus/system_bus_socket`. Account, software and
system-configuration restrictions all request this proxy; the first is reproduced,
and the others require separate runtime confirmation.

## Goal and boundary

Allow private Workspaces with enforced system-service restrictions to start using
the filtered proxy. Preserve the upstream socket for the proxy across isolation
setup without giving applications an unfiltered host system bus. Keep existing
capability policy, UID drops, NO_NEW_PRIVS, SELinux and Workspace isolation.
No new IPC authority, broad host filesystem exposure or privileged application
launch. Fix startup/resource ordering, not the policy model.

## Verification

- Existing GUI reproduction must create a Workspace successfully; its ordinary
  Terminal-launched probe must fail account writes with EROFS while unrelated
  permitted system paths retain their positive-control behavior.
- Separately verify software and system-configuration restrictions, plus the
  all-enabled, root-blocked, devices/FUSE-disabled and network-disabled controls.
- Verify direct upstream bus access is unavailable to restricted applications
  and the proxy retains only the intended service permissions.
- Failed mount setup must retain a useful GUI error and retry, with no leftover
  supervisor, helper or mount. Successful close must clean up proxy descendants.
- Run native Workspace tests, focused GUI cases, then the combined regression
  suite in the owned Rocky VM. Preserve failure evidence and exact source identity.

Current harness gate remains partial. Continue independent share/device/network
and recovery tests alongside the approved correction.
Stop for owner review after the corrective proof; no publication/merge authorized.

## Delivery and checkpoint

Planned commits: focused startup correction with regression, then harness expansion
and verified evidence. Human review required; gate stays open.

## Remaining work

- [x] Preserve and mask upstream bus across private-root setup.
- [x] Verify restricted startup, bus access, cleanup and native regressions.
- [x] Complete expanded GUI suite and record results.

## Implementation evidence

Native Workspace tests: 59 pass, two existing privileged probes remain ignored;
strict Clippy and formatting pass. Full native rerun: 801 default Rust tests,
25 isolated GTK executions and offline Flatpak lifecycle pass. Local/guest
`isolation.rs` SHA-256 is
`18d63a5857e3e88a82f8825f2f912fdef044dd07c58883b6776db091e57d4709`.
Installed development launcher SHA-256 is
`441690eac604147ee1d2bdd34cb8300b830c8a5f86244c2dda240d67f2794234`.

The clean focused account case now passes: GUI startup, EROFS on account writes,
allowed writes opened without modification elsewhere, GIO ListNames succeeds,
both upstream socket paths reject connections, and all launcher/proxy descendants
are removed after GUI close. Combined final verification passed: all 18 GUI cases in 1250.05 seconds.

## Final criterion reconciliation

- Startup and write enforcement: account, configuration and package restriction
  cases pass; all-enabled/root-blocked controls pass.
- Bus boundary: restricted probes use the filtered address, GIO ListNames returns
  successfully, both upstream paths deny connections; native service-allowlist
  tests pass. No capability policy was relaxed.
- Cleanup/recovery: all launcher/proxy descendants disappear after GUI closure;
  failed mount setup retains its error/dialog, leaves host mounts unchanged except
  unrelated greeter-runtime teardown, and succeeds after destination correction.
- Regressions: both private profiles pass RO/RW shares; all 18 combined GUI cases,
  801 default Rust tests, 25 GTK executions, offline Flatpak and 28 harness checks
  pass. Evidence: [Workspace expansion](../6.9975-headless-pr-testing/evidence/workspace-expansion.md).

Technical criteria above passed; human acceptance remains pending. Keep this gate
open. No push/merge or closure. Actual commits: 607a5a0 and 32ee8fc, followed by
this evidence update. Fresh RPM and hosted CI qualification remain separate limits.
