# Quieter Applications refinement

Owner-approved refinement on the existing Flatpak branch:
- Heading-level compact primary navigation, separate installed filter chips.
- Favorites first on opening; star/remove actions on hover or keyboard focus.
  OS-managed removal remains disabled with an explanatory tooltip.
- Discover category tiles with actual counts and one expanded category below its
  tile row. Collapse returns to the overview. Search spans all categories unless
  the explicit category-only checkbox is selected. A–Z/Z–A sorting uses real
  names; no unavailable popularity/rating metrics are invented.
- Confirmation retains explicit accept/reject and new-source choices. Download
  totals and application access remain visible; dependency records are expandable.
  Buttons name the action. Selected Install buttons show preparation/progress.

Verification before deployment:
- Host shell strict Clippy passes; 62 portable tests pass (23 native tests ignored
  on host); make rpm-check passes.
- Rocky Linux worker strict Clippy passes.
- Isolated production GTK tests pass: category overview contains no app strips,
  expansion displays only its category, descending sort, all-catalog search,
  category-only search, collapse, explicit installation acceptance/new-source
  rejection, uniform full-width installed grid, Favorites reset and system removal.
- Native captures inspected. An initial capture ran before GTK's layout frame;
  adding the normal settle step fixed the capture, not application behavior.
- Shared header assembly is used in production and native verification.

Reproduce native checks with
`OUTPOST_SOURCE_ROOT=/home/outpost/src CARGO_TARGET_DIR=/home/outpost/storefront-test-target sh hdae/gates-todo/6.98-flatpak-application-management/tools/check-storefront-ui.sh`.
Captures/logs are retained in `.cache/outpost-rpm/storefront-refinement/`.

Owner visual acceptance is pending. Gate 6.98 remains open;
this bounded UI iteration does not claim the remaining B/D release criteria.

## Review deployment

Standard `make qemu-redeploy` installed
`outpost-0.1.0-0.1.gitaa1730ca95e0.el10.aarch64` on VM 2222. Package integrity
passes, OLM is active, and the running greeter SHA256 matches the installed file.
Owner configuration and installed apps are preserved. Native captures and matching
source/binary RPMs are retained alongside deployment and installed-check logs.

The installed worker was exercised through
[check-confirmation-review.py](../tools/check-confirmation-review.py). Actual
removal review says data is retained; Calculator install review reports 3.6 MB,
2 components and actual socket/device/shared-resource access. Both transactions
were explicitly rejected and before/after installed inventory matches. This
non-mutating smoke check requires an installed user Flatpak and Flathub access.
Temporary build swap/job limit were removed; no permanent VM settings changed.
