# Flatpak Workspace theme propagation

Review VM 2222, Maelstrom 4.0.2 (`org.libsdl.Maelstrom`, aarch64/stable),
Freedesktop runtime 26.08. Live process maps show SDL3, libdecor's GTK plugin
and GTK3. GTK_THEME was Outpost-Workspace-1, but no generated theme was visible
in its sandbox; only Default and Emacs existed under /usr/share/themes.

The existing shared theme generator now writes prefix/share/themes. Launch adds
`--filesystem=<prefix>/share/themes/<validated-workspace-theme>:ro`,
`--env=GTK_DATA_PREFIX=<prefix>` and the selected GTK_THEME. No whole-runtime,
home, global override, replacement renderer or copied application theme is used.
GTK's lookup contract: https://docs.gtk.org/gtk3/class.CssProvider.html

## Actual runtime probe

Compile `tools/gtk-theme-probe.c` with `gcc -ldl` into
`/tmp/outpost-theme-probe`. Use a separate headless Weston socket, exporting
XDG_RUNTIME_DIR, WAYLAND_DISPLAY and GDK_BACKEND=wayland. This does not open a
window or affect the owner's visible compositor. Run:

```
flatpak run --user --command=/tmp/outpost-theme-probe \
  --filesystem=/tmp/outpost-theme-probe:ro org.libsdl.Maelstrom
flatpak run --user --command=/tmp/outpost-theme-probe \
  --filesystem=/tmp/outpost-theme-probe:ro \
  --filesystem=/run/user/1000/outpost-theme/share/themes/Outpost-Workspace-1:ro \
  --env=GTK_DATA_PREFIX=/run/user/1000/outpost-theme org.libsdl.Maelstrom
```

For this existing session, copied its generated theme to the new share layout
as test preparation; production compositor writes there directly after upgrade.
Without mapping: 617679 bytes of fallback CSS. With mapping: 9929 bytes of
Workspace CSS; window background rgb(14,10,7), foreground rgb(225,216,206),
accent rgb(248,197,150), matching the generated file. GTK3 ignores the existing
GTK4-only -gtk-icon-size property with a warning; remaining palette parses.
Headless Weston lacks a keyboard seat and emits an unrelated Gdk warning.
Initial probe used a GTK4-only load symbol and crashed; corrected GTK3 get_named
probe succeeded. Weston terminated after verification. No game was restarted.

## Regression checks

- Native Rocky Workspace library: 37 passed, 2 existing privileged tests ignored.
- Supervisor: 18 passed, including selected-only read-only grant, absent theme,
  invalid name and path traversal rejection. Ptyxis scope: 1 passed.
- Native Workspace all-target strict Clippy: passed.
- Tokens: 33 passed, 1 failed (`appearance_variants_do_not_override_widget_geometry`).
  Recompiled exact pre-change HEAD source independently: same min-width assertion
  fails. Unrelated existing failure retained, not silently fixed.
- Formatting and diff whitespace checks pass.

Not yet deployed to the owner's desktop. Visual title-bar acceptance and full
private-profile end-to-end rerun remain for the next deployment. This verifies
GTK theme availability, not universal styling of Qt/custom/libadwaita clients.
