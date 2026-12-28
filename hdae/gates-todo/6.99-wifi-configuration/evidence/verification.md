# Wi-Fi implementation verification

Scope: shared native Wi-Fi UI, NetworkManager adapter and failure recovery on
hdae/wifi-configuration. Production uses existing GIO and system NetworkManager.

## Reproduce

From the repository root:

```sh
cargo test --offline --locked --manifest-path crates/outpost-shell/Cargo.toml
cargo clippy --offline --locked --manifest-path crates/outpost-shell/Cargo.toml --all-targets -- -D warnings
cargo build --offline --locked --manifest-path crates/outpost-shell/Cargo.toml
# Supply the absolute outpost_shell test executable emitted by cargo:
sh tools/test-wifi-ui.sh /absolute/path/to/test-executable /tmp/wifi-capture
sh tools/test-settings-ui.sh /absolute/path/to/test-executable
/absolute/path/to/test-executable --ignored --exact wifi::tests::real_networkmanager_inventory_read_only --nocapture
```

Rocky Linux AArch64 QEMU source was isolated at /tmp/outpost-wifi-review. Build
environment: CARGO_BUILD_JOBS=1, CARGO_PROFILE_DEV_DEBUG=0,
CARGO_PROFILE_TEST_DEBUG=0, CARGO_INCREMENTAL=0. UI tests use private headless
Weston and a private fixture D-Bus daemon; no actual network changes occur.

## Results

- 68 tests passed, 25 display/service-dependent tests ignored in the portable run.
- Native build and strict all-target Clippy passed; local strict Clippy also passed.
- Full Settings interaction runner passed without optional screenshot capture.
- Focused Wi-Fi journey passed in 4.80 seconds, including rescan, password Enter
  signal, connection/reconnect, disconnect, forget/cancel, radio off/on, permission
  denial, hidden form cancellation, activation failure, timeout and cleanup.
- Real NetworkManager read-only inventory succeeded: zero wireless adapters and
  zero saved Wi-Fi profiles in this VM.
- wifi.png is the actual themed GTK panel with fixture network names, not a mockup.

Logs alongside this file retain the command outcomes. Early partial source export
omitted existing background assets; supplying them resolved that regression test
setup failure. The existing Settings optional screenshot path failed at a missing
render node; its functional suite passes without capture. The new Wi-Fi capture
waits for its render node and succeeds. No unrelated screenshot code was changed.

## Remaining evidence

No physical Wi-Fi adapter is exposed to QEMU, so office association, real bad
password behavior, restart persistence and human visual acceptance remain untested.
Widget activation tests are not physical input qualification. No deployment,
package install, desktop restart, new authorization rule or live network mutation
was performed. Existing Workspace filtering is preserved, not newly security-tested.
A lost activation reply leaves its remote outcome unknown; cleanup cannot be
promised when NetworkManager does not return the new connection/profile paths.
