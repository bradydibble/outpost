# Developing Outpost

Outpost is a native Rust, Smithay, Wayland, and GTK 4 project targeting Rocky
Linux 10. Contributors should preserve the small architecture: one
authoritative Workspace scene, one live rendering path, one shared design
system, and one attributable isolation domain per Workspace.

Read the [engineering contract](ENGINEERING-CONTRACT.md) and
[architecture](../hdae/ARCHITECTURE.md) before changing a subsystem boundary.

## Repository map

- `crates/outpost-compositor/` owns Wayland, rendering, input, Overview, and
  Workspace scene integration.
- `crates/outpost-shell/` owns native GTK shell surfaces and workflows.
- `crates/outpost-login-manager/` and `crates/outpost-greeter/` own
  authentication and session lifecycle.
- `crates/outpost-workspace/` owns Workspace supervision and isolation.
- `crates/outpost-platform/` owns bounded platform integration.
- `crates/outpost-tokens/` owns shared visual tokens.
- `applications/` contains first-party applications.
- `platform/` contains installed policy, PAM, systemd, and platform files.
- `packaging/` contains the RPM specification and build support.
- `tools/qemu/` contains the disposable Rocky Linux laboratory.
- `hdae/` contains product, architecture, gate, status, and evidence records.

## Build RPMs

On Rocky Linux 10:

```sh
sudo dnf install rpm-build dnf-plugins-core
sudo dnf builddep packaging/outpost.spec
make rpm
```

On an Apple Silicon Mac or another supported QEMU host:

```sh
make qemu-rpm
```

Both workflows create source and binary RPMs in the repository root without
installing Outpost. To prepare only a vendored source package on Linux:

```sh
make srpm
```

Package from a clean, committed checkout: local edits must be committed first,
and untracked files are not included. Source preparation needs network access
for locked Cargo dependencies; subsequent SRPM compilation uses vendored sources.
Run `make help` for a quick command reference. Read
[Building Outpost RPMs](../packaging/README.md) for source vendoring,
prerequisites, offline rebuilds, and package behavior.

## Run a clean installation

Use a separate clean Rocky cloud image to test package installation and the
complete login path:

```sh
make qemu-rpm-test
```

Use a headless bounded check in automation:

```sh
OUTPOST_QEMU_RPM_TEST_HEADLESS=1 make qemu-rpm-test
```

For iterative visual development, start the disposable development VM with:

```sh
make qemu-test
```

After editing, redeploy into the running VM with:

```sh
make qemu-redeploy
```

Read the [QEMU laboratory guide](../tools/qemu/README.md) for requirements,
ports, caches, lifecycle, and complete verification targets.

## Test proportionally

Run the focused crate or component tests while iterating. Before delivery, run
the aggregate checks appropriate to the changed boundaries. Common targets
include:

```sh
make architecture-check
make qemu-check
make rpm-check
```

Use `make qemu-verify` when the complete disposable runtime, performance,
failure, and recovery matrix is required. Native GTK visual behavior and
subjective composition still require review in the running desktop.

## Contribution workflow

The preferred contribution is an issue or request for enhancement. Begin there
before writing a substantial feature, architectural change, or behavioral
patch. State:

- the user or administrator problem;
- the intended observable behavior;
- important constraints and non-goals;
- positive and negative evidence of success; and
- the affected security, compatibility, or operational boundaries.

Aligning those points before implementation avoids pull requests that force
maintainers to reconstruct product intent and then repeat broad validation.
Pull requests generally require more maintainer time than a clear issue or RFE.
Small fixes and previously agreed work may begin as focused pull requests. Keep
unrelated changes separate, add deterministic regressions for behavior, and
include the commands and runtime evidence used for verification. All commits
must carry a Developer Certificate of Origin sign-off created with
`git commit -s`.

See [Contributing to Outpost](../CONTRIBUTING.md) for the complete contribution
and licensing terms.

## HDAE project records

Outpost uses Human-Directed Agentic Engineering. The human owns product intent,
architecture, constraints, risk, and acceptance. Agents may iterate inside an
approved gate, but tests alone do not replace a required human checkpoint.

- [Product intent](../hdae/PROJECT.md)
- [Architecture](../hdae/ARCHITECTURE.md)
- [Plan](../hdae/PLAN.md)
- [Current status](../hdae/STATUS.md)
- [Accepted gates](../hdae/gates-done/)

## Direct display routing

The greeter and desktop use the same optional machine configuration at
`/etc/outpost/displays.conf`. With no file, the compositor probes cards on its
seat, preferring connected displays, then the boot GPU. It tries another
card on failure. It uses the connected outputs of one card in connector-name
order at their preferred modes. Outputs require distinct CRTCs.

Example for a landscape monitor followed by two portrait monitors, left to right:

```
# Optional. Use a stable card symlink from /dev/dri/by-path.
card /dev/dri/by-path/pci-0000:00:02.0-card
output HDMI-A-1 normal
output DP-1 90
output DP-2 90
refresh DP-2 30
```

Replace the sample PCI address and connector names with local values. Read
`/sys/class/drm/card*-*/status` for connection state. A card line restricts
selection to that seat device. Output lines restrict the connector set and
choose order and rotation (normal, Wayland 90 or 270). Missing outputs are skipped.
If none match, the session cannot start. Remove the file from a TTY or SSH
to restore automatic selection. The optional refresh line selects an advertised
integer rate in Hz at the preferred resolution. Unsupported rates fall back
to the preferred mode. The compositor checks connector settings every two
seconds. Restart the session to change GPUs.

When attaching a display, Outpost reserves active controllers before assigning
spares. If the driver rejects a new mode, check the compositor journal for
`DRM modeset rejected` and the connector, mode, refresh rate and driver error.
Repeated failures preparing or applying the same automatic layout back off
from four seconds to one minute. Recovery after a failed rollback, reconnect
after all outputs disconnected, and temporary DRM access errors use a shorter
one-second delay. Connector detection continues during these intervals.
A changed layout or a manual display test bypasses the delay.

If a driver reports `DRM link-status BAD` after accepting a mode, Outpost
retries the affected output with backoff even when its mode is unchanged.
A display trial with a reported bad link reverts. For Thunderbolt diagnostics,
check both `rx_speed` and `rx_lanes` (and their TX equivalents) under
`/sys/bus/thunderbolt/devices/`. Linux reports these speeds per lane.

Each connected monitor has its own Wayland output and native scanout.
The first listed connected output hosts the rail, greeter and Overview controls.
Displays are top-aligned. Add `zoom DP-2 125` to magnify one output by 125%
of the desktop scale (100–300, default 100). This scales the composited scene
at scanout, so text can soften.

Inside a Workspace, point to a monitor and press Super+Ctrl+1 through
Super+Ctrl+9 to switch its virtual desktop. Each monitor starts on desktop 1.
The other monitors keep their windows. Selecting a hidden window from the
rail returns its monitor to that window’s desktop. These desktops share the
Workspace’s applications, clipboard and policy. They provide no extra isolation.

New windows follow the pointer. Tiling, maximizing, snapping and fullscreen
use individual monitor bounds. Drag windows between monitors to move them.
Monitor changes preserve offsets by connector name and move orphaned windows
onto the primary display. Losing all monitors after startup retains the session
until an eligible output returns. Moving the whole desktop to another GPU
still requires a new session.

A single unrotated monitor can use direct GPU scanout and a hardware cursor.
For multiple monitors or rotation, GLES copies native rectangles from the
shared scene into separate double-buffered GBM scanouts. A slow output
coalesces intermediate frames while faster outputs continue. CPU fallback
uses synchronized page flips. The software cursor is part of the shared
scene. The bounding rectangle is limited to 16,384 pixels wide and 32 Mi
pixels in total, subject to device texture and memory limits.

Check the journal for selected DRM device, desktop GPU selected, display
topology updated and CPU fallback. Run the hardware test on a render node
to exercise real GBM allocation and readback without changing display modes.

```sh
OUTPOST_RENDER_NODE=/dev/dri/renderD128 cargo test --locked \
  --manifest-path crates/outpost-compositor/Cargo.toml monitor_gpu_parity \
  -- --ignored --nocapture
```

For integration testing on a disposable VM, configure three connected
VKMS heads (one normal and two rotated). Check the Wayland output globals,
maximize a client, request fullscreen on the second head and disconnect it.
Check the new fullscreen size and global removal. Cycle through one, zero
and three outputs. Confirm the same compositor and shell processes survive
and each active CRTC updates after returning to a workspace.
