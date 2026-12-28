# Applications experience proposal

Status: proposed for owner review; not approved or deployed. The owner confirmed
the Maelstrom close-button fix, then requested investigation, mockups and a UI/UX
recommendation. This is a design-only continuation on the same branch.

## Findings in the current product

Reviewed the supplied owner screenshots and current `applications_panel` in
`crates/outpost-shell/src/main.rs` and `crates/outpost-shell/src/applications.rs`.
This was source/screenshot inspection, not a new live VM interaction audit.

The existing launcher has useful search, categories, favorites and real installed
app discovery. The shared matte palette and native controls should remain.
However, management is below the main grid, with a separate search and a large
Back transition. Manager navigation has weak selected-state styling; results
lack recognizable icons and structured metadata. Progress replaces results,
disables navigation/search and is separated from the app being changed. Unmapping
the manager cancels its operation. Current removal starts immediately, with data
retention explained only in a tooltip. Exact substring filtering can also reject
natural multi-word queries such as GNOME Text Editor.

## Recommended structure

Keep one Applications popup with stable header, search and three views:

- **Your apps:** default opening view, fast local search, favorites/categories,
  one-click launch. Per-app menu exposes favorite, details and supported removal.
  New installs appear immediately with a temporary, dismissible ready message.
- **Discover:** enabled catalogs, category browsing, clear app name/description,
  origin and installed state. Search returns local results promptly, then catalog
  results in a separately labelled section; never wait for the network to launch
  an installed app. Token-aware matching covers app IDs, names and metadata.
- **Updates:** count, release notes, Update all, per-app actions, distinct running,
  queued, downloading, installing, complete and failed states. Do not close apps.
  Proposed default: queue updates of running apps until they close; review any
  additional permissions first. Automatic updates remain optional in settings.

A single Software settings entry holds sources, installation scope and update
preferences. Per-user installation stays the ordinary default. System scope and
its OS authorization remain available explicitly. Do not imply GUI app blocking.

## Journeys and mockups

1. [Your apps](installed.png): installation completes; Maelstrom is visible and
   ready to launch in the current Workspace. Menus make management discoverable
   without putting Remove beside every routine launch action.
2. [Discover](discover.png): browsable cards with source and installed state;
   persistent activity strip lets the user continue exploring during downloads.
3. [App details](details.png): pre-install variant, description, source, app ID,
   account scope, real download/disk totals and permission summary. Publisher
   screenshots and identity should be shown when catalog metadata provides them;
   no invented rankings or verification badges. This capture uses illustrative
   size/permission data, not measured Maelstrom metadata.
4. [Updates](updates.png): clear queue and a promise that work remains open.
5. [Removal](remove.png): explicit account-wide availability impact and retained
   data. Default confirmation never deletes Workspace data. A separate advanced
   action may explicitly delete only the relevant Workspace's data, consistent
   with the approved gate; it is not combined with ordinary uninstall.

The screenshots represent separate states, not a continuous recorded transaction.
Icons for catalog apps are native symbolic stand-ins; production should use their
actual exported/catalog icons. Counts, progress and size/permission metadata are
illustrative. Text Editor is distinct from Outpost's built-in Editor. Host/RPM
apps remain launchable but must not receive nonfunctional Flatpak Remove controls.

## What makes this feel finished

- Search focuses on opening; keyboard arrows/Enter launch, Escape returns or
  dismisses. Keyboard context menus expose the same app actions. Restore a user's
  query and scroll when returning from details.
- Cached catalogs remain browsable during refresh. First sync says what is being
  fetched and exposes progress/cancellation; unavailable network gets a useful
  Retry action without disabling installed apps.
- Closing the popup does not silently cancel an accepted install/update. This
  requires worker lifecycle changes, not just CSS. Activity and completion are
  recoverable when reopening; explicit cancellation is phase-aware.
- Errors remain beside the affected app with concrete recovery (Retry, free disk
  space, reconnect, authorization). Cancellation is distinct from success.
- Installed state and launcher visibility update from confirmed backend results.
  Open appears immediately after success; failed installs never claim readiness.
- Layout scrolls/reflows on smaller screens; targets, focus visibility, accessible
  names and reduced motion are part of the eventual implementation validation.
- No separate design-preview launcher in the normal product experience.

## Native prototype and reproduction

The new review-only binary is `tools/native-mockup/src/bin/experience.rs` relative
to the gate. It reuses GTK 4 and the shared outpost-tokens palette/stylesheet;
no production crate or dependency changed. Navigation and the Maelstrom menu can
show the proposed pages. Search, installation, activity, settings and package
controls are fixtures, not functional backend UI.

From the repository root:

```sh
cargo build --locked --manifest-path hdae/gates-todo/6.98-flatpak-application-management/tools/native-mockup/Cargo.toml --bin experience
OUTPOST_MOCKUP_PAGES='installed discover details updates remove' \
  hdae/gates-todo/6.98-flatpak-application-management/tools/capture-mockup.sh \
  "$PWD/hdae/gates-todo/6.98-flatpak-application-management/tools/native-mockup/target/debug/experience" \
  /tmp/outpost-experience-review
```

Linux capture uses the existing private Weston harness and the installed icon
theme. Run the executable without OUTPOST_MOCKUP_CAPTURE for navigation review.
The retained images were captured through GTK's WidgetPaintable on the macOS host
with the Cairo renderer, shared Outpost app SVGs, and six stock Adwaita symbolic
icons copied temporarily from the review VM. Optional OUTPOST_MOCKUP_THEME_ICONS
points to that flat SVG directory on hosts missing those theme assets. No icon
source copies were added to the repository. GTK/Adwaita icons are symbolic
placeholders, not final third-party app artwork.

Validation: locked native build passed; five captures inspected for layout,
missing icons and clipping after correction. This establishes review artifacts,
not production accessibility, performance, backend or Rocky visual acceptance.

Next: owner feedback on this information hierarchy and the mockups. No product
implementation, VM redeployment, push or gate closure is authorized by this review.
