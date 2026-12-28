# HW-02 · Which GPU did the app select?

See [HW-02](DESKTOP-CHECKLIST.md). Record GTK, Mesa and driver versions.
Keep display routing unchanged. Can we offer a launch-time choice for a single
native Wayland app within its existing device permissions? Decide how to tell
the user when the selected GPU is unavailable before adding launcher policy.

Run this diagnostic in a disposable hybrid session with Python 3, PyGObject,
[GTK 4.6 or newer](https://docs.gtk.org/gdk4/method.Display.create_gl_context.html)
and the matching GL or GLES library. Start with no offload overrides. On Intel/NVIDIA, compare
three independent processes from the same terminal.

    p=tests/wayland-renderer-probe.py
    python3 "$p"
    __NV_PRIME_RENDER_OFFLOAD=1 python3 "$p"
    python3 "$p"

Each success prints the GL renderer for one GTK context. Record all three.
Intel, NVIDIA, Intel would demonstrate selection for this client. Three Intel
results mean this request did not demonstrate offload. Software rendering
also fails the offload criterion. A zero exit alone only means we got a name.

    env -u WAYLAND_DISPLAY python3 "$p"
    WAYLAND_DISPLAY=/dev/null python3 "$p"
    WAYLAND_SOCKET=9 python3 "$p"

All three must exit nonzero even with a working X display. For the third
check require the exact message `Inherited WAYLAND_SOCKET overrides the display name`.
An invalid descriptor error is a failure of this check. Descriptor 9 is a
sentinel to verify rejection before opening any connection.

For future acceptance,
repeat through Outpost's launcher, check an unavailable GPU and a restricted
Workspace, and verify actual frame presentation. This probe cannot establish
Vulkan selection, power savings or compositor routing.

The probe refuses inherited Wayland sockets because they override display
names. Use a fresh terminal without WAYLAND_SOCKET. Before recording results, require
`python3 tests/check-wayland-renderer.py` to succeed. This independent
failure-path suite mocks gi and needs only the Python 3 standard library.
