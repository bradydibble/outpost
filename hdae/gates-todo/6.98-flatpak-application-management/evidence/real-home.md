# Real applications without the document portal

Owner authorized continuing the direct-home proof with real application workflows.
No production behavior changed. Tests use the production isolation functions in
the gate-only runner, then finalize root-blocked privileges before all GUI tools,
services and applications. Weston supplies a headless Wayland display; this is
not the production Outpost GUI launcher or full B acceptance.

## Inputs
Disposable Rocky AArch64 VM, separate from the review VM. Packages:
Flatpak 1.18.0-2.el10_3.7, bubblewrap 0.10.0-5.el10_2,
Weston 14.0.1-3.el10_0, xdg-desktop-portal 1.20.0-2.el10_3.3,
xdg-desktop-portal-gtk 1.15.3-1.el10.

[Exact app refs and commits](real-app-versions.log): GNOME Text Editor 51.0 and
Firefox 162.0.2 from Flathub. Network is disabled inside the Workspace; files are
local fixtures. Applications receive explicit `--filesystem=home`.

## Observed compatibility
| Workflow | Result |
| --- | --- |
| Editor launched with an existing filename | Opens; accessibility text matches the file |
| Editor Open with all portals absent | Calls FileChooser.OpenFile; ServiceUnknown; no chooser |
| Editor Open with GTK chooser/frontend running, Documents absent | Chooser appears; selected file fails document registration and is not delivered |
| Editor Save As with GTK chooser/frontend running, Documents absent | Chooser appears; chosen destination fails document registration; no output file |
| Firefox headless local HTML render and screenshot | Completes; PNG has the exact expected HTML background color |

These results are checked in both Sandboxed and Ephemeral profiles by
[the six-case diagnostic matrix](real-home.log). Confirmed failures are explicitly
printed as limitations, not counted as successful user workflows. The assertions
validate the diagnosis, not acceptance of broken Open/Save behavior.

All cases retain UID 1000, NoNewPrivs=1 and zero effective capabilities at the
application launcher. No `/dev/fuse`, document mount or document-portal process
appears. The chooser-only variant uses a private session bus with no activation
service directories, starts the GTK backend/frontend explicitly, and never
starts Documents. The accessibility bus exists solely for GUI testing.

## Interpretation and limits
Direct file access works, but home permission is not a universal replacement for
the document portal. This installed portal frontend still registers chooser
results with Documents, even when the selected file is already in the app's
permitted home. Stock Open/Save compatibility for this editor therefore needs a
working document service or a separately evaluated application-specific behavior.
No workaround, Flatpak replacement or upstream patch was implemented.

Firefox's test is headless local rendering/output, not its interactive file
picker, downloads, audio, authentication or complete browser sandbox qualification.
Firefox emits `CanCreateUserNamespace() clone() failure: EPERM`; retained in the
log, not suppressed or worked around. Rendering succeeds, but browser internal
namespace behavior needs separate verification before a support claim.

The previously verified trusted portal-startup approach can keep application
root escalation blocked. This experiment does not require exposing host data or
loosening Workspace restrictions. Full B integration and human review remain open.

## Reproduction and checks
Follow [tools/README.md](../tools/README.md#real-application-compatibility-without-documents).
Real GTK controls are activated with AT-SPI, document contents are inspected, and
portal registration errors are checked. Each outer case has a 75-second limit;
Firefox has a 30-second limit. Production credentials and user files are unused.

Locked Rocky Rust build, strict Clippy, formatting, Python syntax and Git
whitespace checks passed. Early exploratory attempts targeted a non-exported
GAction and a non-actionable accessibility wrapper; the final harness operates
the actual actionable Open toggle, chooser table and buttons. These tooling
failures are not attributed to Flatpak compatibility.
