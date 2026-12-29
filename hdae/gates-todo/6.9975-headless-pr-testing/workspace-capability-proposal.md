# Proposed correction: private Workspace system-bus startup

Proposed position: 6.99745-workspace-capability-startup, after the OLM cleanup
correction and before full test-harness acceptance. Owner subsequently approved product implementation and completion of tests.
Authoritative execution record: ../6.99745-workspace-capability-startup/GATE.md. Recommend a focused signed-off commit on the current harness
branch, with the correction and regression tests reviewed together.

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
and recovery tests while this product correction awaits explicit authorization.
Stop for owner review after the corrective proof; no publication/merge authorized.
