# Trusted document startup: real editor Open and Save As

Owner authorized testing the previously proven trusted startup with real dialogs.
Both Sandboxed and Ephemeral root-blocked profiles passed. The same GNOME Text
Editor 51.0 Flatpak commit used in the failed no-Documents tests was installed:
`7140864da12545692965872567115dce08e8a41551f5d6e0d0d85c7df696358c`.
[Retained output](trusted-gui.log) includes the exact app inventory and both cases.

## Setup and result
The gate-only Rust runner uses production Workspace isolation functions. Before
starting any application it creates the private FUSE device, starts the private
session bus, permission store and document portal, and waits for the FUSE mount.
It then removes `/dev/fuse`, restores the read-only device mount where applicable,
and applies the existing root-blocked privilege finalization to the GUI checker.

The unprivileged checker starts the headless Weston display, accessibility bus,
GTK portal backend and desktop portal frontend. It launches the real editor via
stock Flatpak with explicit home access, just as in the previous experiment.

Verified in each profile:
- Supplied initial filename loads with the expected document text.
- The actual editor process has real/effective/saved/fs UID 1000,
  `NoNewPrivs=1` and zero effective capabilities.
- The editor's accessible Open controls display the real chooser. Selecting
  `choose.txt` delivers it to the editor; visible document text matches exactly.
- The editor's Save As controls display the real chooser. Entering `saved.txt`
  creates that Workspace file with exactly `Chosen through GUI\n`.
- The frontend log has no failed file registration, the prepared document mount
  remains available, and `/dev/fuse` remains absent after both workflows.

## Meaning and limits
Trusted preparation resolves the specific Open/Save failures from
[the no-Documents experiment](real-home.md), without enabling application root
escalation. FUSE is still used by the prepared document service. This is not a
fully rootless startup path and does not enable arbitrary app-requested FUSE mounts.

Only test tools and evidence changed. The fixed-UID, root-invoked harness is not
an installable privileged helper or production authorization mechanism. Weston
is a headless test display, not a change to Outpost's compositor. Review VM 2222
was untouched; the disposable VM was powered off after evidence collection.

This proves the editor's Open/Save As compatibility under these restrictions,
not all applications, browser dialogs, capture, audio, teardown robustness or
full gate B acceptance. The approved capability and production service lifecycle
still need integration and review. The Firefox namespace warning from the prior
experiment remains a separate unverified compatibility point.

## Reproduction and checks
See [the test command](../tools/README.md#trusted-document-startup-with-real-opensave).
The outer runner bounds each case to 75 seconds and kills its process group on
timeout. The final Python client name cleanup does not change behavior.
Locked Rocky build, strict Clippy, Rust formatting, Python syntax and Git
whitespace checks passed. No upstream patches, production settings, deploy,
push or merge were performed.
