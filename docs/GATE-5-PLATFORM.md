# Gate 5 workflow and platform contract

Outpost Gate 5 keeps application workflows native and Workspace-scoped. GTK 4
owns first-party panels and accessible controls; the compositor owns window,
focus, notification, permission, and Workspace authority. Their local Unix
socket protocol is versioned as `v1` and rejects unknown operations.

## Application workflows

Applications, Files, Search, and Settings are distinct rail-launched panels
with one shared size, token set, transition, and dismissal contract. Successful
launches dismiss the panel; failed launches retain it and show a bounded error.
Representative Rocky applications are Ptyxis, Firefox, Nautilus, GNOME Text
Editor, and GNOME Software. New windows remain in their originating Workspace.

Supported GTK 3 and GTK 4 applications receive the Outpost color-scheme,
font-density, square-window, compact-header, and decoration preferences through
standard settings and user-priority styles. Outpost does not restyle web page
content, patch GTK/libadwaita, or claim support for arbitrary third-party
toolkit internals. Applications with independent supported preferences, such as
Ptyxis and GNOME Text Editor, receive their corresponding setting explicitly.

## Notifications and portals

The first Workspace shell owns `org.freedesktop.Notifications`. Application
notifications are bounded, forwarded through the versioned compositor contract,
never receive keyboard focus, and retain the configured location and timeout.
The direct session publishes its Wayland and desktop environment to the user
D-Bus activation environment so standard Rocky portal services can connect to
the Outpost session.

Sensitive Outpost permission requests name a request identifier, Workspace,
application ID, and capability. Creating a request grants nothing. Only an
explicit `allow-once` decision grants one-use authority; denial and backend
unavailability are terminal fail-closed states. A retry is a new explicit
request, not reuse of an earlier grant. Gate 5 demonstrates this contract in
Settings > Privacy. Persistent grants, managed policy, and capability
enforcement inside isolated Workspace process trees belong to Gate 6.

## Extensions

Extensions use strict version-1 manifests, absolute executables, and an explicit
capability list. Discovery does not enable an extension. The
`outpost-extensionctl` lifecycle supports list, enable, disable, start, stop,
status, and retry. Extensions run out of process in transient user systemd
units with `NoNewPrivileges`, private temporary storage, a read-only system,
and a read-only home. A failed extension remains contained; retry resets its
failed unit and starts a fresh process. There is no in-process privileged plugin
path.
Without `shell-extensions` in the administrator policy, enable, start and retry
are refused.

The example manifest is installed at
`/usr/share/outpost/extensions/org.resf.outpost.Example.toml`. User state is a
versioned file at `~/.config/outpost/extensions.conf` and defaults to disabled.
