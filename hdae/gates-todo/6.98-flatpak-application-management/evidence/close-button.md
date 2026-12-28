# Maelstrom title-bar pointer routing

Owner reported that the game's close button did nothing before the theme fix.
The prior runtime inspection identified SDL3/libdecor GTK decorations. Source
inspection found that view_target selected the correct window, but pointer
motion always targeted its root wl_surface. Decorations rendered as subsurfaces
therefore received no pointer focus or button events.

Pointer routing now resolves the scene-selected root through pristine Smithay's
under_from_surface_tree, including stacking, surface offsets and input regions.
The original root still owns keyboard focus and Workspace/window attribution.
Existing button dispatch and implicit grabs use the resolved pointer focus.
No close interception, forced process kill, application patch or second scene
hit-test path was introduced. Touch/native-shell routing is unchanged.

A real in-process Wayland server/client regression creates committed SHM buffers
for a game root, title-bar subsurface at negative Y, and nested close button.
It verifies the selected surface, exact local coordinates, narrower input region,
body targeting and no hit outside the tree. This failed setup initially opened
its SHM file write-only; the fixture was corrected to read/write before passing.

The test-only pristine wayland-client 0.31.15 dependency supplies protocol bindings.
It is absent from production dependencies; compositor maintainers own updates
alongside Smithay/Wayland. Removing it removes this fixture only. No unrelated
locked dependency versions changed.

Verification and deployment status are recorded in the active checkpoint.
Actual Maelstrom close-button UI confirmation remains for the next deployment;
the passing surface-routing fixture is not claimed as a live game-close test.

Native Rocky checks passed: subsurface fixture (1), pointer (7), popup (4),
geometry (12 plus one existing hardware-only ignore), focus (2; one overlaps
pointer). Strict all-target compositor Clippy passed. Full suite attempts were
stopped in unrelated expensive cosmic animation simulations; no full-suite pass
is claimed. Formatting/diff checks passed. This fix is not yet deployed.
