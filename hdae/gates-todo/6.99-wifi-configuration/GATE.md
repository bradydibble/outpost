# Native Wi-Fi configuration

## Goal and approved scope
Owner approved the proposed implementation gate and confirmed shared-password
Wi-Fi. Extend the existing rail/Overview Wi-Fi panel and global Network settings
with nearby networks, connection/password flow, saved networks, disconnect,
forget and hidden-network setup. Use existing NetworkManager authority and storage.

## Non-goals
Enterprise credential/certificate editing, VPN, static IP editing, new system
services, policy bypasses, publication and gate closure. Owner subsequently
authorized deployment to the RTX test laptop.

## Acceptance and verification plan
- A: Native shared UI lists signal/security/connected status, supports radio,
  rescan, saved reconnect/disconnect/forget and hidden SSIDs. GTK fixture journey
  must exercise these actions and keyboard-accessible password cancellation.
- B: NetworkManager adapter supports open/WPA personal, preserves SSID bytes,
  credentials stay off argv/files/logs, existing profiles are reused. Typed
  fixture tests verify D-Bus requests and settings; native Linux compile/Clippy.
- C: Bad password, denied authority, missing device/service, hardware block,
  cancellation and timeout produce recoverable UI, never false success. Tests
  exercise errors and stale completions; existing Settings regressions pass.
- D: Documentation covers manual setup and new UI. Real Wi-Fi join, reconnect
  after restart and visual acceptance require owner hardware review because
  QEMU has no physical wireless adapter. Do not report fixtures as hardware proof.

## Tasks
- [x] NetworkManager adapter and deterministic tests
- [x] Shared native UI and regression tests
- [x] Linux verification, docs and review evidence
- [ ] Owner physical Wi-Fi and UI acceptance

## Delivery strategy
Branch hdae/wifi-configuration, base main (240169d at start), separate worktree.
Future PR intended; no push authorized. Signed commits: gate/adapter, UI,
validation/documentation. Preserve existing branches and live network state.

## Review policy and outcome
One human checkpoint after implementation and automated verification. Open;
implementation and automated verification complete; physical and visual acceptance pending. User said "Now, let's build the wifi configuration."

## Architecture and operational constraints
Use GTK/GIO already in the shell, the NetworkManager system-bus API and existing
Workspace bus filtering. No root command bridge or permissive polkit rule.
Asynchronous bounded operations keep the GTK event loop responsive. NetworkManager
owns saved profiles and secrets. Only explicit UI actions mutate connectivity.

## Evidence and limitations
See [verification evidence](evidence/verification.md) and [native GTK capture](evidence/wifi.png).
- A: GTK fixture passes rescan, radio, connection, reconnect, disconnect, forget
  confirmation, hidden form and cancellation. Password Enter activation is tested
  through the GTK signal; physical pointer/keyboard acceptance remains pending.
- B: Seven adapter tests and native Linux build/strict Clippy pass. Real system-bus
  read-only inventory succeeds; the VM reports no wireless devices.
- C: Fixture denial, failed activation, timeout and cancellation cleanup pass;
  portable tests cover absent devices/service and hardware blocking. Existing
  Settings interaction regressions pass. Actual hardware failures remain unverified.
- D: User and architecture documentation complete. Physical association, restart
  persistence and owner visual review are not run; gate remains partial.

Shared password confirmed; enterprise credential editing excluded. A D-Bus timeout
before AddAndActivateConnection returns can leave its outcome unknown; Outpost
reports failure, but cannot identify a new profile for cleanup without that reply.
No performance qualification or live Workspace policy-denial test is claimed.

Actual commits: `0dfa7e6` contains the tightly coupled adapter/UI and initial tests;
the follow-up verification/documentation commit adds failure recovery and evidence.
Owner-authorized deployment of `f1e63db` to the RTX laptop completed; see
[deployment evidence](evidence/rtx-deployment.md). No push, PR or gate closure performed.
