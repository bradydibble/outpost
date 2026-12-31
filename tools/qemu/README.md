# Rocky Linux QEMU test laboratory

## Clean RPM installation

`make qemu-rpm-test` always builds source and binary RPMs from the current
working-tree snapshot in a disposable build VM, then discards that VM. It boots
a separate new overlay of the original, checksum-verified Rocky cloud image,
enables the package repositories, installs QEMU kernel drivers, and installs the
new binary RPM using DNF. No prepared desktop image, compiler, source checkout,
or preinstalled desktop dependency set is used in the installation VM.

The RPMs remain in the project root and are ignored. The installation VM reboots
to verify the package-selected Outpost Login Manager, then remains open for review
(login `outpost` / `outpost`). Closing QEMU discards the install overlay. Every
invocation rebuilds both RPMs and starts from the clean cloud image again.

For automated startup verification and shutdown:

```sh
OUTPOST_QEMU_RPM_TEST_HEADLESS=1 make qemu-rpm-test
```

This additionally authenticates and checks the live desktop before shutting down.
The existing `qemu-test`/`qemu-rpm-verify` development workflows remain available.

## Development VM

`make qemu-test` is the routine development and visual-review entry point. It:

1. downloads and verifies the pinned Rocky Linux 10.3 AArch64 GenericCloud
   image;
2. prepares and caches a reusable Rocky base with pristine Rocky/EPEL
   direct-session development packages, GTK 4, and upstream Rust;
3. creates a new copy-on-write overlay for every run;
4. snapshots the current working tree, including uncommitted edits and new
   non-ignored source files, without modifying the Git index;
5. installs the matching Outpost RPM through DNF, building it with `make rpm`
   inside the guest when no matching root artifact exists, and verifies ownership
   and integrity of installed files;
6. starts Outpost on `tty1` as the direct DRM/libseat Wayland session; and
7. requires the session infrastructure: one compositor, a Wayland socket, at
   least one compositor-owned GTK shell rail, and a live Overview framebuffer
   marker before reporting the session ready for human validation. Readiness
   deliberately ignores mutable Workspace and client-window counts so using
   the visible VM cannot make a healthy session time out.

After editing, use `make qemu-redeploy` to update the already-running
VM on the configured SSH port. It installs the RPM matching the source snapshot,
building it in the guest when needed, restarts OLM, and waits for the greeter.
It does not create another VM. Locally modified administrator configuration is
preserved by RPM; package payloads are no longer copied into place by the harness.

`make qemu-rpm-verify` runs a bounded headless installation/startup check: DNF
installation over an enabled GDM fixture, RPM identity/ownership/integrity,
repeat installation, automatic Outpost startup after reboot, greeter,
authentication and live desktop readiness, then guest shutdown. Display-manager
selection is performed by the RPM scriptlets and only asserted by the harness. `make qemu-test` and the existing full
`make qemu-verify` use the same RPM installation path. Prebuild with `make qemu-rpm`
to reuse its exact-commit binary RPM when the working tree is clean. Modified
trees use a `.worktree.<content-hash>` release and cannot reuse a clean-commit
RPM. Ignored files and Finder metadata are excluded. Release builds through
`make rpm` and `make qemu-rpm` still require committed source.

It intentionally does not replay prior gate suites or run the performance,
final-close, and recovery matrix. Use `make qemu-verify` when fresh automated
Gate 4 evidence is required. That target runs the accepted regressions, current
runtime checks, shell and live-view probes, active and idle performance soaks,
final close, and forced recovery before shutting down its disposable VM.
Overview is the startup view. Click either live Workspace card to enter it,
then use the visible rail buttons (`OV`, `1`, and `2`) or the macOS-safe
`Control+Shift+Space` shortcut to return to Overview. From Overview,
`Control+1` through `Control+9` then `Control+Q` through `Control+P` select
Workspaces 1 through 19 when present.

GNOME/Mutter is not started in the Outpost runtime chain. The RPM startup test
installs GDM only as a fixture to verify replacement of its boot selection. The visible
milestone is two real XDG clients rendered into independent authoritative
Workspace framebuffers and sampled side by side in Overview, with libinput
routed through the same card geometry and inverse transform used for rendering.
The accepted Gate 4 record preserves the original runtime evidence. Use
`make qemu-verify` when a change requires fresh complete runtime, performance,
failure, and recovery evidence.

Closing QEMU or pressing `Ctrl-C` destroys the test overlay. The downloaded
cloud image, VM-only SSH key, and prepared base remain under
`.cache/outpost-qemu/` and are ignored by Git. A provisioning-script or source
image change invalidates the prepared base automatically.

## Workspace GUI regressions

Run `make qemu-gui-test` for the real Workspace lifecycle suite. It builds/installs
an RPM matching the source snapshot, boots a fresh disposable visible VM, signs
in the fixture account, and uses QMP keyboard/tablet events to operate Outpost.
It never sends Workspace control-socket commands or substitutes a fake launcher.
An occupied SSH port is rejected; it cannot attach to your existing review VM.
For example, keep a review VM on 2222 and run:

```sh
OUTPOST_QEMU_SSH_PORT=2224 make qemu-gui-test
```

The fixed reference display is 1280×800 at 100% zoom. Do not interact with QEMU
while the suite runs. Native AT-SPI is used only to observe controls; compositor
controls and GTK controls with incomplete accessibility coordinates use calibrated
pointer positions for this fixture. A changed layout must fail and be recalibrated,
not silently fall back to calling a backend API.

Checks cover cancellation; creation of Host Access, Sandboxed and Ephemeral;
Editor launch and matching process ancestry/window state; expected namespaces;
Overview navigation; close and descendant cleanup; invalid folder feedback and
retry with root access blocked. Private applications must lack setup capabilities
and the temporary FUSE device; root-blocked applications must retain NO_NEW_PRIVS.
SELinux remains enforcing. Ephemeral with networking enabled follows its existing
host-network contract; Sandboxed uses its private network. This is a Workspace
smoke suite, not broad application, network-security or hardware qualification.

Each run retains `result.json`, actual scanout PNGs, input events, native control
observations, package/binary identity, bounded journal/audit logs and final runtime
state under `.cache/outpost-qemu/gui-*`. A missing control, wrong outcome or timeout
returns nonzero and captures failure evidence before the VM is discarded. A pass
powers off and discards the VM too. The GUI run is bounded to ten minutes after
installation; image download and native package compilation take additional time.
Use `python3 tests/test-gui-workspaces.py` for fast runner failure-handling checks.

## Host requirements

The supported reference host is an Apple Silicon Mac with Homebrew QEMU:

```sh
brew install qemu
make qemu-check
make qemu-test
# For the complete automated Gate 4 matrix:
make qemu-verify
```

The target also supports an AArch64 Linux host with QEMU, AArch64 UEFI firmware,
an ISO creation tool, `ssh`, and `rsync`. It uses KVM when available and TCG
otherwise. On Linux, set `OUTPOST_QEMU_DISPLAY` if the QEMU build does not offer
the default GTK display backend.

Useful overrides are:

- `OUTPOST_QEMU_SSH_PORT` (default `2222`)
- `OUTPOST_QEMU_CPUS` (default `4`)
- `OUTPOST_QEMU_MEMORY` in MiB (default `16384`, also configurable in the Makefile)
- `OUTPOST_QEMU_DISK_SIZE` (default `40G`)
- `OUTPOST_QEMU_ACCEL` (`hvf`, `kvm`, or `tcg`)
- `OUTPOST_QEMU_DISPLAY` (default `cocoa` on macOS, `gtk` elsewhere)
- `OUTPOST_QEMU_FIRMWARE` (explicit AArch64 UEFI firmware path)
- `OUTPOST_QEMU_CACHE_DIR` (downloaded and prepared image location)

The cached image is a test laboratory input, not a performance result. Gate 4
verification keeps active CPU at or below 35% of one vCPU as its primary QEMU
constraint. At least 99.9% of active frames must complete within 33,333 us and
no render may exceed 100,000 us; these redraw limits may not be met by forcing
extra work or increasing CPU use. Memory, idle, input-latency, and wakeup
budgets remain unchanged.
