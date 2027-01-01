# Managing Outpost

Outpost is designed for managed Rocky Linux workstations without making the
desktop hostile to its users. Users control their environment by default. An
administrator can provide an editable default or explicitly restrict a value or
action. Restrictions apply only to their declared scope and must remain visible
in the interface.

## Authority and policy precedence

Effective authority is the intersection of:

1. organization and SELinux policy;
2. root-owned Outpost machine policy;
3. user preferences;
4. product defaults.

Each higher layer may remove authority. Machine policy cannot silently force on
root access, networking, sharing, or another capability. A malformed or
untrusted machine-policy file fails the session closed rather than falling back
to weaker behavior.

Administrator policy can restrict privilege, Workspace profiles, networking,
folder sharing, devices, media, persistence, package and service changes,
remote access, applications, themes, keybindings, locking, and screen-saver
timing. Enforcement occurs at the Workspace, compositor, process, filesystem,
or service boundary rather than only by disabling a first-party control.

## SELinux

SELinux remains owned by Rocky Linux and the organization. Outpost does not
invent MLS levels or MCS categories, relabel organizational data, enter
permissive mode, or create allow rules from AVC denials.

The Outpost Login Manager and greeter run under the distribution display-manager
policy. PAM transitions an authenticated session into the administrator-mapped
SELinux user, role, type, level, and categories. Invalid, unavailable, or denied
contexts fail before a graphical session begins. Session teardown closes the
same bounded PAM and logind lifecycle.

## MLS and STIG-hardened environments

Outpost has been verified on disposable Rocky Linux 10.3 AArch64 systems under:

- SELinux targeted enforcing;
- the full MLS policy with administrator-provided mappings and levels;
- the RHEL 10 DISA STIG profile; and
- the RHEL 10 DISA STIG with GUI profile.

The matrices cover login, Workspace startup, logout, greeter recovery,
invalid-context denial, PAM lockout, audit, password expiry, filesystem and
service hardening, forced child failure, and reboot. Retained evidence includes
AVC and audit records, journals, OpenSCAP ARF and results, reports, serial logs,
QEMU logs, and exit status.

These results establish that the tested Outpost lifecycle remains functional in
the qualified hardened environments. They do not certify the complete operating
system, deployment, network, or organization as STIG compliant. Residual SCAP
findings remain deployment evidence for the responsible administrator.

## Workspace isolation

Every Workspace owns one attributable process tree and one containerized
isolation domain. Host Access, Ephemeral, and Sandboxed profiles determine
filesystem and persistence behavior. Root, network, and folder-sharing choices
are sealed before the first application starts.

Ephemeral and Sandboxed Workspaces use private mount, process, IPC, hostname,
and network views. Explicit read-only or read-write folder shares are the only
host paths granted to those environments. Cross-Workspace clipboard and sharing
are controlled rather than ambient.

Read the [Workspace isolation contract](GATE-6-ISOLATION.md) for the complete
threat model, enforcement boundaries, and limitations.

## Auditing and compliance

Outpost records effective policy and security-relevant Workspace lifecycle
events without recording file contents or credentials. Compliance should be
evaluated from the effective running configuration, denials, audit records, and
reproducible hardened-environment tests rather than from the presence of a
settings control.

The [desktop capability checklist](DESKTOP-CHECKLIST.md) defines the broader
release target. A blank status cell means the capability has not yet been
assessed and must not be represented as verified.

## Updates and recovery

The RPM installs the native session, login manager, isolation helpers,
applications, resources, systemd units, and SELinux integration as one package.
Administrator configuration is preserved across package updates. Installation
selects Outpost for the next graphical boot and does not terminate an active
desktop session.

Development RPMs are currently unsigned. Resolve package signing, repository
publication, licensing, and release policy before production deployment.

### Login background and controls

On first run, login randomly selects one of the eight generated abstract designs
and saves it as the login background. It does not choose again on restart.
Photographic/scenic artwork is excluded from this initial selection. New users'
Overview starts with that same design, unless they select another background on
the login form before their first successful sign-in; that selection then seeds
their new Overview. The machine's initial choice is recorded
in `/var/lib/outpost/initial-background`; later login and Overview changes remain
independent and do not overwrite the original first-boot choice.
Existing user-selected and administrator-configured backgrounds remain in effect.
Global Settings → Background → Use this background for login copies the selected
artwork through the login manager. Login settings also offer the installed
background catalog; choices persist after successful authentication. Administrator
background and presentation locks continue to apply.

Login settings use native GTK4 menu, dropdown and switch controls. Login surfaces,
buttons and focus accents are sampled from the selected image using the same
bounded sampler and palette as the desktop. Selecting a different login background
updates those colors immediately; grayscale artwork produces neutral accents.
Replacement logo PNGs retain their own artwork colors.

### Login startup logo

The login screen starts black, fades in its logo, crossfades through four clockwise highlighted squares during one gentle pulse,
then reveals the login form. Frames advance every half second and repeat. Startup takes about 2.8 seconds, including on fast boots.
While waiting for a password, the logo loops with five-second crossfades and no
pulsing. The form remains stationary. Reduced motion stops this loop immediately.
Reduced motion uses the first frame with a fade and quiet hold instead of pulsing. Lock screens skip
this startup sequence.

To replace the Outpost splash mark, install a readable transparent PNG at
`/etc/outpost/login-logo.png` (for example, root-owned with mode `0644`). The next
login-screen startup uses it automatically, preserving its colors, transparency,
and aspect ratio. Include any desired lettering in the image; replacement artwork
does not receive an additional Outpost caption. The image is fitted to a 240-pixel
logical icon size. Use a PNG no larger than 4096×4096 pixels and 8 MiB. Missing or
invalid artwork falls back to the built-in Outpost mark. RPM updates do not replace
this optional administrator-owned file.

For a replacement animation, install four transparent PNGs named `01.png` through
`04.png` in `/etc/outpost/login-animation/`. Use matching canvas sizes and artwork
alignment for a smooth crossfade. Each frame has the same limits as the single
logo above; all four are decoded once before playback. A complete valid sequence
takes precedence over the single logo. An incomplete or invalid sequence falls
back to the single logo, then the bundled four-frame mark. These optional files
are administrator-owned and are not replaced by RPM updates.

After successful sign-in, the login form fades to the same logo, completes a four-frame cycle over 3.2 seconds,
and holds that logo while the desktop starts. The final branding frame is carried
into the desktop's first display buffers and crossfades directly into the desktop
over 600 ms once its active rails have submitted their first buffers. The previous
greeter remains alive until the desktop acknowledges presentation (bounded to ten
seconds). The desktop uses a free virtual terminal while the greeter retains its
previous display buffer; the login manager activates the appropriate terminal on
both entry and return. If no spare terminal is available, normal sequential login
remains available. Only the branding widget is transferred, never credentials or a desktop
capture; missing or invalid frame data falls back to black. An eight-second
startup fallback keeps shell recovery visible if a rail fails to start. Authentication
failures stay on the login form; screen unlocking retains its existing short fade.

## Sleep mode

Global Settings → Power stores `sleep-mode=deep|s2idle|system` in the existing
per-user preferences. Missing settings default to `deep`; no hibernate mode is
accepted. A computer without the stored mode uses the same mode as `System
default`. The Power Actions capability governs UI changes.

The RPM installs `systemd-suspend.service.d/50-outpost-sleep.conf`. Its root-only
OLM preparation command reads the current OLM session's bounded, owner-checked
preferences, writes only `/sys/power/mem_sleep`, and verifies the selected mode
before systemd suspends. It runs for each request, including logind lid events.
Without an active OLM-managed session it leaves the operating system untouched.
Failures abort the service and are recorded in its journal. The existing
asynchronous sleep request only reports request-submission errors. No permission
is granted to unprivileged clients to write sysfs and no new service is added.

`System default` uses `/run/outpost/sleep-default`, captured before Outpost's first
mode write and retained across OLM restarts. Stopping OLM and removing its runtime
directory resets this snapshot. Explicit administrator `MemorySleepMode=` systemd
configuration can supersede the runtime choice; avoid configuring competing mode
policies when delegating sleep-mode selection to Outpost.
