# Direct home access without the document portal

Owner authorized this bounded test after discussing direct filesystem grants.
No production launcher, capability or portal configuration was changed.

## Result
Passed on disposable Rocky AArch64 VM (SSH 2224), using Flatpak 1.18.0 and
bubblewrap 0.10.0. The gate-only Rust runner invokes the production Workspace
isolation functions, then finalizes application privileges before starting
Python and Flatpak. It starts no session bus or document portal and exposes no
`/dev/fuse`. This is a feasibility harness, not a deployed launcher.

Two concurrent Workspaces (41 and 42) in each of Sandboxed and Ephemeral profiles
were tested, then destroyed and recreated. The complete matrix passed twice;
[the retained second run](direct-home.log) includes package versions and Clippy.

Each Workspace verified:
- Without `--filesystem=home`, the fixture cannot read its Workspace-home input.
- With that grant, the real Flatpak reads its distinct Workspace input and
  creates, writes, renames, reads and deletes a file and directory there.
- The app runs as UID/EUID 1000 with `NoNewPrivs=1`; the launching process has
  zero effective capabilities. The payload verifies it is inside Flatpak.
- Granting home access does not expose the original unshared host-home sentinel.
- No FUSE device, document mount, session-bus socket or document-portal process
  appears. The host sentinel remains unchanged and no test input reaches host home.
- Recreated Workspaces have fresh private homes.

## Scope and limitations
This establishes direct filesystem I/O with stock Flatpak under root-blocked
Workspace restrictions. Existing privileged Workspace creation is still used;
it does not establish an entirely unprivileged Outpost container launcher.

The tested grant exposes the home visible *inside the Workspace*, not the host's
hidden home. It broadens this app's access to that Workspace home compared with
per-file portal grants. No host-launch fallback or isolation relaxation was used.

A deterministic command-line fixture is not evidence of GUI chooser compatibility.
Applications that require portals may still fail those workflows. Representative
real applications, file dialogs, other portals and full B acceptance remain open.
This test deliberately omits the session bus entirely; it does not test selectively
disabling only Documents while leaving other portals running.

## Reproduction
Follow the direct-home instructions in [tools](../tools/README.md). Both Python
scripts use bounded subprocess timeouts and assertions. Rust locked build and
strict Clippy passed; the fixture compiled with `-Wall -Wextra -Werror`; Rust
formatting, Python syntax and Git whitespace checks passed.
