# Native Wi-Fi configuration

## Goal and approved scope
Owner approved the proposed implementation gate and confirmed shared-password
Wi-Fi. Extend the existing rail/Overview Wi-Fi panel and global Network settings
with nearby networks, connection/password flow, saved networks, disconnect,
forget and hidden-network setup. Use existing NetworkManager authority and storage.

## Non-goals
Enterprise credential/certificate editing, VPN, static IP editing, new system
services, policy bypasses, deployment, publication and gate closure.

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
- [ ] NetworkManager adapter and deterministic tests
- [ ] Shared native UI and regression tests
- [ ] Linux verification, docs and review evidence
- [ ] Owner physical Wi-Fi and UI acceptance

## Delivery strategy
Branch hdae/wifi-configuration, base main (240169d at start), separate worktree.
Future PR intended; no push authorized. Signed commits: gate/adapter, UI,
validation/documentation. Preserve existing branches and live network state.

## Review policy and outcome
One human checkpoint after implementation and automated verification. Open;
implementation in progress. User said "Now, let's build the wifi configuration."

## Architecture and operational constraints
Use GTK/GIO already in the shell, the NetworkManager system-bus API and existing
Workspace bus filtering. No root command bridge or permissive polkit rule.
Asynchronous bounded operations keep the GTK event loop responsive. NetworkManager
owns saved profiles and secrets. Only explicit UI actions mutate connectivity.

## Evidence and limitations
Pending. Shared password confirmed; enterprise configuration excluded.
