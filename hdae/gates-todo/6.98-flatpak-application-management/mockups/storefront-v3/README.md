# Storefront visual refinement — pending review

The owner requested an app-store Discover catalog with categories and real
popularity/rating metrics only if available. They then authorized implementation
and review-VM deployment together with equal-width/full-width launcher tiles and
removal of the obsolete Applications Design Preview launcher.

During investigation the owner requested a more beautiful interface and explicitly
selected **Show revised mockups before implementing the visual changes**.
Implementation and deployment are paused at that visual checkpoint. The unfinished
catalog experiment was removed from production sources; the current product and
VM were not changed by this task. A separate concurrent sleep-mode commit is
unrelated and has been preserved.

## Revised direction

- [Your apps](installed.png): open, homogeneous six-column layout using the full
  content width; quiet hover/focus surfaces; app menus; no permanent tile borders
  or prototype entry. Installed count and immediate post-install feedback remain.
- [Discover](discover.png): illustrated category collections; clear headings;
  compact app rows; category filters; Browse all apps and See all entry points.
  A real catalog must remain fully searchable/browsable; these six illustrative
  listings are not a proposed catalog limit.
- Shared compact header/search and underline navigation leave more room for
  content. Background and accent continue to come from shared Outpost tokens.
- Top rated or Most installed collections must only appear with real, attributable
  metrics. These mockups do not invent ranks, reviews, installation counts or
  verified-publisher badges. Featured category artwork is first-party Outpost
  artwork, not a claim about app popularity or publisher screenshots.
- App detail screenshot galleries remain part of the proposed experience when
  publisher metadata supplies images. This revision captures only the launcher
  and storefront; the banners are category art, not screenshot galleries.

## Known implementation findings, not fixed yet

The launcher Grid uses Align::Start without homogeneous columns, and long titles
change column widths. Discover's worker stops at 100 app records. Current
AppStream extraction has names, summaries and Flatpak refs but no categories,
icons or ratings. Full-catalog browsing needs bounded card rendering/pagination
and richer metadata. The old design-preview .desktop entry must be removed from
the review VM explicitly; it is not a production package feature.

## Native review artifacts

`tools/native-mockup/src/bin/storefront.rs` is a review-only variant using the same
GTK 4 / outpost-tokens dependencies as the first proposal. Navigation/visuals are
fixtures, not live install/update/search operations. Retained earlier mockups are
unchanged. Captures use GTK WidgetPaintable and Cairo; the host build passed and
both PNGs were visually inspected after fixing columns and a missing icon.

From repository root, build with:

```sh
cargo build --locked --manifest-path hdae/gates-todo/6.98-flatpak-application-management/tools/native-mockup/Cargo.toml --bin storefront
```

On Linux, use the existing private Weston harness with
`OUTPOST_MOCKUP_PAGES='installed discover'`, the storefront executable and an
output directory. Host captures use `OUTPOST_MOCKUP_CAPTURE` and optional
`OUTPOST_MOCKUP_THEME_ICONS` for missing stock Adwaita SVGs, as described in the
v2 proposal. Native Outpost app/action icons and existing original category art
are referenced directly; no external images or new production dependencies.

Next: owner review of this visual direction, then resume the authorized working
interface, tile cleanup, preview removal, validation and VM deployment. Do not
present these mockups as a deployed or functional storefront.
