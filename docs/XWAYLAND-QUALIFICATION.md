# HW-01 · Do these X11 clients see the same test atom?

See [HW-01](DESKTOP-CHECKLIST.md). Copy the entire token including its checksum.
Should legacy apps opt in to XWayland within an existing trust boundary?
Host Access clients can share a session. Decide which isolated Workspaces,
if any, should support X11 before implementing server lifecycle or bridging.

First run `python3 tests/check-x11-workspace.py` and require success.
The diagnostic passes its two-server control only if every result below
matches. A deliberately shared X server cannot serve as the separate control.
Xlib can terminate on protocol or transport errors outside the Python exit
contract. Treat those errors as inconclusive, never as a visibility mismatch.

Use disposable sessions with Python 3 and libX11. This test creates one
random, non-sensitive atom that persists until X server reset. It can
activate XWayland. Never forward another Workspace's socket or credentials.

1. In terminal A run `python3 tests/x11-workspace-probe.py mark; echo "marker status $?"`. Keep it
   running. In a second terminal on A, run `read -r T`, paste the token and press Enter. Repeat this assignment on B.
2. In A, run both commands in Bash with errexit disabled. Require status
   0 then status 1 with a message containing "Unexpected X atom visibility".

       python3 tests/x11-workspace-probe.py shared "$T"; echo "shared status $?"
       python3 tests/x11-workspace-probe.py separate "$T"; echo "separate status $?"

3. On an independent XWayland server B repeat the pair with the identical
   token. Require status 1 with the same visibility message then status 0.
   Also run this negative control. Require status 2 and "No X display in
   this Workspace".

       env -u DISPLAY python3 tests/x11-workspace-probe.py separate "$T"; echo "missing status $?"

4. Repeat step 2 on A before pressing Enter in the marker. Require marker
   status 0 in the original marker terminal (or successful wait below). Discard the
   entire run for any missing or unexpected status or message, changed
   token, connection failure or server restart.

An unseen atom alone cannot prove isolation. Separately test window access,
input, clipboard policy, cleanup and native Wayland operation with X11 off
before accepting any Outpost implementation.

Exit 0 means the observation matched, 1 with the visibility message means
a mismatch, and 2 means a usage or setup error. Discard any other failure.
The checksum catches common transcription errors. Verify the entire token
against A because another valid token can still give a false negative.

For a local control on Linux with Mutter, XWayland and dbus-run-session,
run this in two separate interactive terminals. Each nested shell inherits
its own compositor's DISPLAY. Use A for the marker and B for the second
server. Use the background marker below with the headless sessions.

    (
        runtime=$(mktemp -d /tmp/x11-test.XXXXXXXX) || exit 1
        trap 'rm -rf --one-file-system -- "$runtime"' EXIT
        GIO_USE_VFS=local XDG_RUNTIME_DIR="$runtime" dbus-run-session -- mutter --headless --virtual-monitor 1024x768 -- bash -c 'exec bash --norc -i </dev/tty'
    )

In A's inner Bash shell, use a coprocess for the live marker and run the
controls in that same shell. Copy T into B's inner shell manually.

    coproc MARKER { python3 tests/x11-workspace-probe.py mark; }
    pid=$MARKER_PID
    read -r T <&"${MARKER[0]}" || exit 1
    echo "$T"

After both controls, finish the marker in A. Discard the entire result if
either command fails or either session exits unexpectedly.

    echo >&"${MARKER[1]}" || exit 1
    wait "$pid" || exit 1

Exit both inner shells to stop the sessions and clean up their temporary
runtime directories.
