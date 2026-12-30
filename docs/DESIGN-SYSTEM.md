# Design-system contract

The design system is a first-class module, not a collection of local CSS.

## Layers

1. **Tokens** — semantic color, typography, spacing, radius, stroke, elevation,
   motion, focus, and density names.
2. **Primitives** — text, icon, surface, stack, row, column, separator, scroll,
   and focus ring.
3. **Components** — rail item, button, field, list row, card, menu, popover,
   dialog, toast, status, and chooser.
4. **Patterns** — Workspace empty state, Overview card, application selection,
   Settings section, confirmation, progress, failure, and recovery.

Components consume semantic tokens only. Product surfaces compose shared
components and cannot create private token palettes or duplicate controls.

## Product terminology and behavior

- **Workspace** is the only user-visible name for an environment containing
  applications and windows; an individual Workspace is never called a desktop.
- **Overview** presents always-live views of every Workspace. Designs may scale
  or transform the authoritative Workspace framebuffer but may not imply a
  screenshot, cached preview, reconstruction, or independently rendered card.
- Tiled/floating mode and pointer-focus behavior are configurable and must have
  discoverable, accessible controls and visible current state.

## Visual principles

- Matte graphite and mineral tones provide structure without washed color.
- Warm light is reserved for hierarchy and selection, not decoration everywhere.
- Typography is compact, calm, aligned, and never used to compensate for weak
  hierarchy.
- Borders and shadows explain containment and depth; they are not stacked for
  ornament.
- Motion explains state change and obeys reduced-motion settings.
- Native application content remains native. The shell styles only shell-owned
  surfaces and supported platform integration points.

## Source of truth

Gate 2 created the token schema, behavioral references, and canonical component
gallery. The authoritative product-level visual architecture is now the
accepted set under [`../design/architecture/`](../design/architecture/).
Production surfaces must match those references through the shared token and
component system rather than local styling.

The retained files under `design/mockups/` define the original visual lineage
and end-theme quality. The files under `design/canonical/` define Gate 2
behavior and state coverage; they are not the intended final theme.

## Conformance

Every first-party surface must prove:

- all style values resolve through semantic tokens;
- controls come from the shared component library;
- keyboard, pointer, focus, screen-reader, scale, contrast, and reduced-motion
  states are present;
- normal, empty, pending, error, disabled, and recovery states are covered when
  applicable; and
- a human visual checkpoint compares the live Rocky QEMU result with the
  accepted reference.

## Matte panels and continuity

The approved material reference is the smooth, flat part of Ember Reach: quiet
matte shading, not fibers, leather, noise or animated grain. Rail, Files, Settings
and status panels share the existing background-derived palette and a very faint
broad gradient. Settings controls sit on shallow grouped surfaces; screensaver
stills fill proportional preview frames. Overview groups its bottom actions on one background-tinted matte strip, adds a
thin matte frame and a persistent Workspace name/profile/application-count caption
below each live view. The live Workspace is never replaced with a screenshot.

Workflow panels default to 1120×780 logical pixels, capped at 1440×1000, with
screen-relative height and space outside the rail. Small outputs constrain those
sizes; compact status panels are 380 wide and as high as their content, which
scrolls above 360 or when the screen is lower, without resize handles or
remembered custom sizes. Dragging a workflow panel edge
or corner changes its size around its existing rail/center anchor. Each workflow
panel remembers the chosen size; temporarily clamping it on a smaller
display does not replace the saved preference. Monitor geometry changes reapply
bounds. No dimming is added around sidebar panels.

Files restores folder, sort, selection and scroll; a missing or inaccessible saved
folder falls back to available Workspace locations through the same file service.
Workspace Settings restores its page and scroll per Workspace. Global Settings
restores shared navigation, while explicit search links still open their requested
page. The native controls remain authoritative; restoration never replays commands,
opens a confirmation, or resumes shortcut capture. State lives in private atomic
files beneath `$XDG_CONFIG_HOME/outpost/panels` (or `~/.config/outpost/panels`).

Hot Corners uses four existing acknowledged selectors arranged around a display
diagram. Rail selection has a shallow raised treatment; keyboard focus remains
visible on rail buttons and Files rows. Dropdown text explicitly follows the same
palette rather than inheriting the platform theme foreground.
