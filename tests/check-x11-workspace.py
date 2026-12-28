"""Check the X atom visibility contract without a live X server."""

import io
import os
from pathlib import Path
import runpy
import sys
import unittest
from unittest.mock import Mock, call, patch

probe = runpy.run_path(str(Path(__file__).with_name("x11-workspace-probe.py")))
TOKEN = probe["checked"]("a" * 32)


class VisibilityTest(unittest.TestCase):
    def setUp(self):
        self.x = Mock()
        self.loader = Mock(return_value=self.x)

    def check(self, args, status, display=":1", message=None):
        with patch.dict(os.environ, DISPLAY=display), patch.object(sys, "argv", ["probe", *args]), \
                patch("ctypes.CDLL", self.loader), patch("sys.stderr", new_callable=io.StringIO) as stderr:
            if status:
                with self.assertRaises(SystemExit) as error:
                    probe["main"]()
                self.assertEqual(error.exception.code, status)
                if message:
                    self.assertIn(message, stderr.getvalue())
            else:
                probe["main"]()

    def test_visibility(self):
        for atom, shared, separate in [(5, 0, 1), (0, 1, 0)]:
            with self.subTest(atom=atom):
                self.x.reset_mock()
                self.x.XInternAtom.return_value = atom
                self.check(["shared", TOKEN], shared)
                self.check(["separate", TOKEN], separate)
                lookup = call(self.x.XOpenDisplay.return_value,
                              ("_OUTPOST_TEST_" + TOKEN).encode(), True)
                self.assertEqual(self.x.XInternAtom.call_args_list, [lookup, lookup])
                self.assertEqual(self.x.XCloseDisplay.call_count, 2)

    def test_help_is_not_an_observation(self):
        for mode in ("shared", "separate"):
            for token in ("-h", "--help"):
                self.check([mode, token], 2)
        self.x.XOpenDisplay.assert_not_called()

    def test_bad_copy(self):
        for token in (None, "bad", "b" + TOKEN[1:], "b" * 32):
            self.check(["separate", token] if token else ["separate"], 2)
        self.x.XOpenDisplay.assert_not_called()

    def test_unavailable(self):
        self.check(["separate", TOKEN], 2, display="", message="No X display")
        self.x.XOpenDisplay.assert_not_called()

    def test_failed_connection(self):
        self.x.XOpenDisplay.return_value = None
        self.check(["separate", TOKEN], 2, message="Cannot open DISPLAY")
        self.x.XInternAtom.assert_not_called()

    def test_missing_library(self):
        self.loader.side_effect = OSError("libX11 unavailable")
        self.check(["separate", TOKEN], 2, message="libX11 unavailable")
        self.x.XOpenDisplay.assert_not_called()

    def test_marker_lifetime(self):
        for outcome, status in [("", 0), (EOFError(), 2)]:
            with self.subTest(status=status), patch("builtins.print") as output, \
                    patch("secrets.token_hex", return_value="a" * 32), \
                    patch("builtins.input", side_effect=[outcome]):
                self.x.reset_mock()
                self.x.XInternAtom.return_value = 42
                self.check(["mark"], status)
                output.assert_any_call(TOKEN, flush=True)
                self.x.XInternAtom.assert_called_once_with(
                    self.x.XOpenDisplay.return_value, ("_OUTPOST_TEST_" + TOKEN).encode(), False)
                self.x.XCloseDisplay.assert_called_once()

    def test_creation_failure(self):
        self.x.XInternAtom.return_value = 0
        self.check(["mark"], 2)
        self.assertFalse(self.x.XInternAtom.call_args.args[-1])
        self.x.XCloseDisplay.assert_called_once()


if __name__ == "__main__":
    unittest.main()
