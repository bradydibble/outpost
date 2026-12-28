"""Exercise the native client probe without contacting a display."""

import os
from pathlib import Path
import runpy
import sys
import unittest
from unittest.mock import Mock, patch

renderer = runpy.run_path(str(Path(__file__).with_name("wayland-renderer-probe.py")))["renderer"]


class RendererTest(unittest.TestCase):
    def setUp(self):
        self.gdk = Mock()
        self.display = self.gdk.Display.get_default.return_value
        self.context = self.display.create_gl_context.return_value
        self.gdk.GLContext.get_current.return_value = self.context
        repo = Mock(Gdk=self.gdk, GLib=Mock(Error=RuntimeError))
        self.gtk = repo.Gtk
        self.gl = Mock()
        self.load = Mock(return_value=self.gl)
        for change in (patch.dict(os.environ, {"WAYLAND_DISPLAY": "test"}, clear=True),
                       patch.dict(sys.modules, {"gi": Mock(), "gi.repository": repo}),
                       patch("ctypes.CDLL", self.load)):
            change.start()
            self.addCleanup(change.stop)

    def test_socket_override(self):
        os.environ["WAYLAND_SOCKET"] = "9"
        with self.assertRaises(RuntimeError) as failure:
            renderer()
        self.assertEqual(str(failure.exception), "Inherited WAYLAND_SOCKET overrides the display name")
        self.gtk.init.assert_not_called()
        self.gdk.Display.get_default.assert_not_called()

    def test_unset(self):
        del os.environ["WAYLAND_DISPLAY"]
        with self.assertRaisesRegex(RuntimeError, "Wayland session"):
            renderer()

    def test_es(self):
        self.context.get_use_es.return_value = True
        self.gl.glGetString.return_value = b"ES GPU"
        self.assertEqual(renderer(), "ES GPU")
        self.load.assert_called_once_with("libGLESv2.so.2")

    def test_older_gtk(self):
        del self.display.create_gl_context
        with self.assertRaisesRegex(RuntimeError, "GTK 4[.]6 or newer"):
            renderer()

    def test_missing_display(self):
        self.gdk.Display.get_default.return_value = None
        with self.assertRaisesRegex(RuntimeError, "Cannot open"):
            renderer()

    def test_missing_context(self):
        self.display.create_gl_context.return_value = None
        with self.assertRaisesRegex(RuntimeError, "realize"):
            renderer()

    def test_context_failure(self):
        self.context.realize.side_effect = RuntimeError("GL unavailable")
        with self.assertRaisesRegex(RuntimeError, "GL unavailable"):
            renderer()
        self.context.make_current.assert_not_called()

    def test_wrong_context(self):
        self.gdk.GLContext.get_current.return_value = None
        with self.assertRaisesRegex(RuntimeError, "current"):
            renderer()
        self.gl.glGetString.assert_not_called()
        self.gdk.GLContext.clear_current.assert_called_once()

    def test_empty_name(self):
        self.gl.glGetString.return_value = None
        with self.assertRaisesRegex(RuntimeError, "renderer"):
            renderer()
        self.gdk.GLContext.clear_current.assert_called_once()

    def test_renderer(self):
        def check_backend():
            self.assertEqual(os.environ.get("GDK_BACKEND"), "wayland")

        self.gtk.init.side_effect = check_backend
        self.context.get_use_es.return_value = False
        self.gl.glGetString.return_value = b"Test GPU"
        self.assertEqual(renderer(), "Test GPU")
        self.load.assert_called_once_with("libGL.so.1")
        self.gl.glGetString.assert_called_once_with(0x1F01)
        self.gdk.GLContext.clear_current.assert_called_once()
        self.gtk.init.assert_called_once()


if __name__ == "__main__":
    unittest.main()
