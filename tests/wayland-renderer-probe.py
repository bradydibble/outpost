#!/usr/bin/env python3
"""Report the GL renderer selected by a native Wayland client (HW-02)."""

import ctypes
import os
import sys


def renderer():
    # Force the native client path even on a system that also has XWayland.
    if "WAYLAND_SOCKET" in os.environ:
        raise RuntimeError("Inherited WAYLAND_SOCKET overrides the display name")
    if not os.environ.get("WAYLAND_DISPLAY"):
        raise RuntimeError("Run inside the target Wayland session")
    os.environ["GDK_BACKEND"] = "wayland"
    import gi

    gi.require_version("Gdk", "4.0")
    gi.require_version("Gtk", "4.0")
    from gi.repository import Gdk, Gtk, GLib

    Gtk.init()

    display = Gdk.Display.get_default()
    if display is None:
        raise RuntimeError("Cannot open the Wayland display")
    if not hasattr(display, "create_gl_context"):
        raise RuntimeError("Creating a display GL context requires GTK 4.6 or newer")
    try:
        context = display.create_gl_context()
        if context is None or not context.realize():
            raise RuntimeError("Could not realize the GL context")
        context.make_current()
    except GLib.Error as error:
        raise RuntimeError(str(error)) from error
    try:
        if Gdk.GLContext.get_current() != context:
            raise RuntimeError("Could not make the GL context current")
        gl = ctypes.CDLL("libGLESv2.so.2" if context.get_use_es() else "libGL.so.1")
        gl.glGetString.argtypes = [ctypes.c_uint]
        gl.glGetString.restype = ctypes.c_char_p
        value = gl.glGetString(0x1F01)  # GL_RENDERER
        if not value:
            raise RuntimeError("GL did not return a renderer")
        return value.decode()
    finally:
        Gdk.GLContext.clear_current()


if __name__ == "__main__":
    try:
        print(renderer())
    except (ImportError, OSError, RuntimeError, ValueError) as error:
        sys.exit(str(error))
