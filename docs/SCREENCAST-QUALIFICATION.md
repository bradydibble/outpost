# NET-05 · Can a meeting app request this source type?

This fork-only diagnostic covers [NET-05](DESKTOP-CHECKLIST.md). See
[remote access discussion](https://github.com/gmkurtzer/outpost/issues/32)
for related work. No maintainer decision is assumed. No remote input is tested.

From the app's session, with Python 3, PyGObject and Gio, run

    p=tests/screencast-sources-probe.py
    python3 "$p" monitor
    python3 "$p" window
    python3 "$p" monitor window

The public portal may activate on demand. No capture session is created.
Check the printed mask against each exit status. For mask 1 only the first
command succeeds, for 2 only the second succeeds, for 3 all succeed. For
zero or only unrelated bits all fail. A malformed property also fails.

    DBUS_SESSION_BUS_ADDRESS=unix:path=/dev/null python3 "$p" monitor

Expect a query error and nonzero status. Re-run on the original bus to
confirm recovery. Advertising sources alone cannot qualify sharing. In
Outpost, verify cancellation produces no stream, a consenting client receives
changing frames only from the selected source, and stop, lock and client exit
end access. Check restricted Workspace policy before enabling any source.

Run the regression matrix with `python3 tests/check-screencast-sources.py`.
The matrix requires dbus-run-session on PATH and PyGObject with Gio and GLib.
It starts a private bus and supplies controlled replies. Any nonzero matrix
status means the test failed. For the probe alone, exit 1 means a requested source is absent. Exit 2 indicates a usage or query
error. Do not interpret a failed query as a measured capability.
