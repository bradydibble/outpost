# Production portal lifecycle integration

Actual production launcher and supervisor, debug authentication override only,
Rocky ARM64 disposable VM on SSH 2224; review VM 2222 untouched. Native GTK controls
reuse the shared capability catalog. No release or clean-RPM acceptance claimed.

## Verified

- Sandboxed and Ephemeral: GNOME Text Editor 51.0 Open and Save As through actual
  file chooser controls; resulting contents checked, actual editor UID1000,
  NoNewPrivs=1 and CapEff=0 checked. No /dev/fuse remains when apps run.
- Both profiles: FUSE denied leaves no device or document mount, with scoped bus
  and root restriction intact.
- Both profiles: terminate the scoped bus while the real supervisor runs; domain
  exits with failure and every captured descendant PID disappears.
- Missing document executable fails startup before application readiness.
- Linux workspace tests and all-target strict Clippy pass. Host platform tests,
  portable workspace library tests and make rpm-check pass.

The harness is tools/check-production-portals.py plus check-real-home.py mode 45.
Install the production debug launcher/supervisor as launcher/supervisor under
/opt/outpost-flatpak-proof; use the existing real-app installation and GNOME Text
Editor dependencies from tools/README.md. Run the harness as root only in the
throwaway VM. Full command output: [production-portals.log](production-portals.log).

## Corrections established by production testing

The initial bus config path was read-only. A sealed memfd keeps config immutable
without writing in the restricted root. Accessibility must start before GTK opens
its bus connection. Ephemeral's OverlayFS lower tree does not reproduce nested
socket mounts: preserve the already-private Outpost runtime subtree across pivot.
Each corrected path passed the final matrix.

## Limits

This is launcher/service integration, not the complete application manager.
The fixture installation is at /opt/outpost-flatpak-proof/installation; per-user
shared payload staging and production inventory/launch remain to integrate.
Headless Weston has no input seat/parent export, producing GTK seat/parent warnings.
Portal diagnostics also note unavailable optional host services and missing
normal-home Flatpak metadata. Verified file contents establish these two file
workflows only. Audio, URI, notifications, ScreenCast and full Firefox sandbox
qualification remain open; neither full checkpoint B nor turnkey acceptance passes.

## Account-installation follow-up

The production launcher now stages the existing per-user Flatpak installation
read-only under its private runtime before hiding the host home. It honors the
standard FLATPAK_USER_DIR / XDG_DATA_HOME / HOME lookup, and gives services and
apps the staged path. Package mutations stay outside the isolated domain.
No package installation or catalog worker is implemented by this mapping.

The final matrix uses the normal /home/outpost/.local/share/flatpak installation,
not the earlier /opt fixture location. Both profiles pass Open/Save again, writes
to the shared installation return EROFS, and a marker in that installation is
absent from the private home. Normal shutdown and bus-crash shutdown each remove
all captured descendants in both profiles; denial and missing-executable tests
remain passing. See [final output](production-payload.log). The earlier missing
normal-home Flatpak metadata warnings are resolved. Compositor and GTK shell
cargo check --locked also pass on Rocky. Native management UI, other integration
workflows and clean-RPM acceptance remain unimplemented/unqualified as above.
