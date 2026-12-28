# First functional native management checkpoint

Implemented on hdae/flatpak-application-management after the owner assigned
functional verification to the agent and authorized C. This is a partial gate,
ready for initial UI/UX review, not final turnkey acceptance.

- Native GTK Applications now provides Installed, Discover, Updates and Sources.
  Search uses real AppStream metadata; package actions use libflatpak. Software
  opens the same controls. User/system scope, origin, access, confirmations,
  progress, cancellation, manual refresh and retained-data removal are visible.
- The separate unprivileged worker keeps its GLib version outside GTK and uses
  bounded inherited pipes. Disconnection does not claim rollback or success.
- Typed launches go through the existing compositor/supervisor and named Wayland
  socket. Actual editor startup remains NNP1/CapEff0 in both isolated profiles;
  teardown removes all captured descendants. No host launch fallback.
- Account-store preparation occurs as the session user, before private mounts,
  so installations made later remain visible to existing isolated Workspaces.

## Evidence

Disposable Rocky ARM64 VM on SSH 2224, separate from owner review VM 2222.
[Result log](native-management.log) records:

- Signed local fixture install, rejected consent, cancellation, v2 update,
  removal and inventory reconciliation through the worker; invalid ref rejected.
- Actual GNOME Text Editor installation from Flathub through the worker.
- AT-SPI actions in the real GTK shell: installed inventory, remove cancellation,
  confirmed removal with retained-data marker, install/confirmation/reconciliation,
  source display, search and exact typed launch intent. The test control socket is
  a fixture; actual launcher/supervisor execution is verified separately.
- Actual typed editor launch and teardown in Sandboxed and Ephemeral domains,
  with the app still alive after startup and its privilege state checked.
- Host platform/protocol tests, portable Workspace tests; Linux Workspace tests,
  worker metadata tests, strict worker/shell/Workspace Clippy; compositor check;
  make rpm-check. Locked dependencies and the signed fixture are reproducible.

The UI run caught developer names being appended to app titles; the parser now
accepts only direct component names, with entity/translation regression coverage.
An unsupported Flatpak descriptor-forwarding option was removed during testing;
the final path uses the already-attributed Workspace-named display socket.

## Remaining acceptance

Human layout review remains open. Full compositor visual/scale/performance evidence,
clean-RPM/upgrade acceptance, authenticated enterprise sources, notification and
automatic-update scheduling, explicit per-Workspace data deletion, and the complete
portal matrix including ScreenCast remain incomplete. Named system installations
beyond the default system store and local .flatpakref import are not implemented.
Search returns at most 100 matches; refine the query for further results.
Final Linux verification: Workspace library 37 passed / 2 ignored, launcher 1
passed and portal lifecycle 17 passed; worker metadata 2 passed. Strict shell and
worker Clippy passed on the final sources. The ignored library tests remain
explicitly ignored, not counted as passes.

Implementation commits: 3f58b3b (worker and scoped launch), 02d6389 (native UI).
No release, push or gate closure is implied by these checks.

## Review deployment

`make qemu-redeploy` completed successfully with the standard source/binary RPM
build, package integrity checks, installation and OLM restart. Review VM 2222 runs
`outpost-0.1.0-0.1.git02d63895e21e.el10.aarch64`. The packaged outpost-flatpak
worker is executable and resolves libflatpak; OLM is active. Existing configuration
was preserved. Completed reproducible build caches were removed, leaving 5.2 GiB
free for application testing. Disposable verification VM 2224 was shut down and
its task overlay removed. Owner UI/UX review is next; final gate acceptance is open.
