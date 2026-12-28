# Checkpoint A probes

Design/dependency tools only; neither is part of the production build. Run on Rocky
Linux ARM64 with the current repository checkout. Lockfiles pin the tested inputs.

## Flatpak API

Requires Rust, pkg-config, Flatpak/OSTree development headers and runtime libraries.

```sh
cargo run --locked --manifest-path hdae/gates-todo/6.98-flatpak-application-management/tools/api-probe/Cargo.toml -- /tmp/outpost-flatpak-empty-installation
```

Use a new temporary path. The probe constructs a user installation and an empty
transaction, asserts zero operations and exits. It does not run a transaction.
Expected output: `libflatpak Rust API: temporary installation and empty transaction constructed; no transaction run`.

On the retained VM, development packages were downloaded with `dnf download --resolve
flatpak-devel ostree-devel` and extracted with rpm2cpio/cpio beneath
`/tmp/outpost-flatpak-a/headers`; no RPM was installed. Extracted pkg-config prefixes
were redirected to that directory. Development libflatpak.so/libostree-1.so symlinks
pointed to the already-installed versioned runtime libraries in /usr/lib64.
PKG_CONFIG_PATH selected the extracted lib64/pkgconfig directory. A fresh disposable
build VM can install the normal development packages instead.

## Native GTK mockup

Requires GTK4 development files, Rust, and Weston for headless capture.

```sh
cargo build --locked --manifest-path hdae/gates-todo/6.98-flatpak-application-management/tools/native-mockup/Cargo.toml
hdae/gates-todo/6.98-flatpak-application-management/tools/capture-mockup.sh \
  "$PWD/hdae/gates-todo/6.98-flatpak-application-management/tools/native-mockup/target/debug/outpost-applications-mockup" \
  /tmp/outpost-applications-captures
```

Run the executable without OUTPOST_MOCKUP_CAPTURE on a Wayland desktop to navigate
the prototype interactively. Package actions and search are fixtures, not backend
operations. Capture creates a private headless Weston display, renders the same GTK
widgets through WidgetPaintable, checks all five PNGs, then removes its own runtime
scratch directory. It does not control or replace the logged-in desktop.

Verified: both locked builds, API execution, five native page captures, Rust formatting.
Not verified: real package transactions, portal routes, isolation, accessibility,
responsive layouts, performance budgets or production installation. See the architecture
proposal for B's required proof. Production tokens are reused without modification.

## B document feasibility (not production integration)

The portal probe is disposable Rocky ARM64 VM/root-only. It uses fixed UID 1000,
fixed fixture paths and the production isolation crate, but is NOT an installed
privileged helper and does not validate production session authorization. Its
functional matrix passes; full production integration is still pending.
Do not install this probe or treat it as a safe portal deployment.

Build with:

```sh
cargo build --locked --manifest-path hdae/gates-todo/6.98-flatpak-application-management/tools/portal-probe/Cargo.toml
```
Stage the binary as `/opt/outpost-flatpak-proof/portal-probe` and
`check-documents.py` alongside it, root-owned. Build the signed fixture using
`build-fixture.sh /tmp/portal-fixture v1`; install its app/runtime into the
user-owned `FLATPAK_USER_DIR=/opt/outpost-flatpak-proof/installation` with
`flatpak remote-add --user --gpg-import=/tmp/portal-fixture/public.gpg proof
/tmp/portal-fixture/repo` and `flatpak install --user -y proof org.outpost.Proof`.
Create `/home/outpost/host-only.txt` as the unshared host sentinel. Then run
`sudo python3 .../tools/check-portal-workspaces.py` in the disposable VM.

Expected: eight Workspace PASS lines, plus four concurrent-domain/restart PASS
lines. Any failure exits nonzero. Per-command and coordination timeouts bound the
checks; child process trees die with their private PID namespace. The fixture's
`read PATH` command exercises real Flatpak document access. No GUI chooser,
ScreenCast, lock integration or comprehensive malicious-caller proof is claimed.
See `evidence/functional-proof.md` and `evidence/isolation-followup.md`.

## FUSE startup comparison

Build/stage the same portal probe as above. No Flatpak fixture installation is
needed for this mount-only comparison. In the disposable VM with dbus-daemon,
xdg-document-portal and fuse3 installed, run:

```sh
sudo python3 hdae/gates-todo/6.98-flatpak-application-management/tools/check-fuse-startup.py
```

Expected: 12 PASS lines covering two profiles, two root choices and three setup
modes. Disabled lacks the device; device-only cannot mount after application
privilege finalization; trusted-startup mounts before finalization and the later
application reads it with zero effective capabilities. Root-blocked clients also
retain NoNewPrivs=1. Failures and commands have bounded timeouts. This tests portal
startup, not arbitrary FUSE drivers or a completed capability implementation.

## Direct home access without a portal

Disposable VM only, with UID 1000 named outpost. Build/stage the portal probe and
signed fixture as above. Stage `check-direct-home.py` root-owned at
`/opt/outpost-flatpak-proof/check-direct-home.py`. The fixture installation must
be at `/opt/outpost-flatpak-proof/installation`, owned by outpost. In the fresh
VM create `/home/outpost/host-only.txt` containing exactly `host sentinel\n`.
Then run:

```sh
sudo python3 hdae/gates-todo/6.98-flatpak-application-management/tools/check-direct-workspaces.py
```

Expected: eight home-I/O PASS lines, eight Workspace PASS lines and four
profile/restart PASS lines. No bus, document portal or FUSE device is started.
The runner's `direct-home` mode finalizes root-blocked application privileges
before invoking Flatpak. See [results and limits](../evidence/direct-home.md).

## Real application compatibility without Documents

Disposable Rocky AArch64 VM only. Use the same fixed UID, installation path and
root-owned runner as above. Install `weston`, `python3-gobject`, `python3-pyatspi`
and `dbus-daemon` from the distribution. Install `org.gnome.TextEditor` and
`org.mozilla.firefox` from Flathub into the test installation; record exact refs
and commits with `flatpak info --user`. Stage `check-real-home.py` root-owned at
`/opt/outpost-flatpak-proof/check-real-home.py`, then run:

```sh
sudo python3 hdae/gates-todo/6.98-flatpak-application-management/tools/check-real-workspaces.py
```

The six cases use both isolated profiles with root blocked. Mode 41 omits all
portals; mode 42 starts the GTK chooser/backend and portal frontend but no
Documents service; mode 43 renders a local HTML file with headless Firefox and
checks the written PNG background. The private session bus has no activation
service directories; accessibility uses its own test bus. Weston is only the
headless display for this test, not a production compositor replacement.

The editor test invokes real accessible controls and checks document content,
chooser results and service errors. Confirmed compatibility failures are printed
as `CONFIRMED LIMITATION`, not represented as successful Open/Save workflows.
This is diagnostic evidence, not full GUI acceptance. See
[real application results](../evidence/real-home.md).

## Trusted document startup with real Open/Save

Use the real-app environment above with GNOME Text Editor installed. Rebuild the
portal probe and stage the current `check-real-home.py`. Run:

```sh
sudo python3 hdae/gates-todo/6.98-flatpak-application-management/tools/check-real-workspaces.py --trusted-documents
```

This selects mode 44 and `real-documents`: the Rust test runner starts its private
bus, permission store and document mount before finalizing application privileges,
then removes `/dev/fuse`. The GUI checker reuses that bus and starts Weston,
accessibility, the GTK chooser and portal frontend after privilege finalization.
It verifies the actual editor process UID, NoNewPrivs and effective capabilities,
then uses its real Open and Save As controls and checks the resulting text.
Expected: both profiles pass Open, Save As and application restrictions.
This is privileged startup preparation, not a fully unprivileged mount mechanism.
Production lifecycle/policy integration remains separate. See
[trusted GUI evidence](../evidence/trusted-gui.md).

## Production launcher, policy, shared installation and service cleanup

Use a disposable Rocky VM, fixed UID1000 outpost, the distribution portal/GTK/
FUSE/accessibility packages, and the headless GUI dependencies above. Install
GNOME Text Editor in the user's normal Flatpak installation rather than the
older /opt probe installation. Build the production debug binaries (the debug
supervisor override is the only authentication bypass used by this test):

```sh
cargo build --locked --manifest-path crates/outpost-workspace/Cargo.toml --bins
sudo mkdir -p /opt/outpost-flatpak-proof
sudo install crates/outpost-workspace/target/debug/outpost-workspace-launcher /opt/outpost-flatpak-proof/launcher
sudo install crates/outpost-workspace/target/debug/outpost-workspace-supervisor /opt/outpost-flatpak-proof/supervisor
sudo install hdae/gates-todo/6.98-flatpak-application-management/tools/check-real-home.py /opt/outpost-flatpak-proof/check-real-home.py
sudo python3 hdae/gates-todo/6.98-flatpak-application-management/tools/check-production-portals.py
```

Use the packaged `/usr/share/xdg-desktop-portal/outpost-portals.conf` generated by
`tools/rpm/install.sh` (`[preferred]`, `default=gtk`). Expected: both profiles pass
real Open/Save, UID/NNP/capability checks, read-only host installation mapping,
FUSE denial, normal shutdown and required-service crash cleanup. The missing-
executable case fails startup before readiness. The harness temporarily renames
the document portal executable and restores it in finally; never use on a user's
running desktop. Weston is solely the fixture display. This is not visual,
full portal-suite or clean-RPM acceptance.

## Native worker and GTK checkpoint

In the disposable Rocky VM, build the locked `crates/outpost-flatpak`,
`crates/outpost-shell` and `crates/outpost-workspace` manifests. `check-worker.py
/path/to/outpost-flatpak /tmp/worker-fixture` exercises a v1 fixture built by
`build-fixture.sh`, rejection/cancellation, v2 update and removal. It uses a
private temporary installation and its signed local remote.

`check-native-manager.py` expects this checkout at `/home/outpost`, the editor
installed in the disposable user's account, worker/shell debug builds, Weston
and python3-pyatspi. Run with `dbus-run-session -- python3 ...`. It drives the
actual Applications panel through AT-SPI, including install/remove/confirmation,
data retention, catalog search and sources. Its fake shell-control socket checks
only launch intent; it does not prove compositor attribution. The explicit
accessibility test services avoid VM D-Bus activation restrictions.

`check-typed-launch.py` separately runs as root only in that disposable VM, with
root-owned debug launcher/supervisor staged at `/opt/outpost-flatpak-proof` as
above and the normal editor installation. It exercises the typed launch protocol
in both profiles, checks the running editor's privileges and teardown. Weston
is only a test display. Never run these destructive install/remove harnesses on
the owner's review VM or personal desktop.

## Storefront UI regression

On Linux with GTK development libraries and Weston, run
`tools/check-storefront-ui.sh` from this gate directory (or its full path from the
repository root). It creates a private Wayland display and configuration, runs the
production widget tests, and removes only its temporary runtime. Optional
`OUTPOST_UI_REVIEW_DIR` exports fixture-backed production-widget captures;
`CARGO_TARGET_DIR` can reuse an existing build cache. No package transaction runs.
