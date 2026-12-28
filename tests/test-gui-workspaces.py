#!/usr/bin/env python3
"""The GUI runner must fail promptly and retain failures, never silently pass."""
import importlib.util
import pathlib
import unittest
from unittest import mock
import tempfile
import contextlib
import io
import json

spec = importlib.util.spec_from_file_location(
    "gui", pathlib.Path(__file__).resolve().parents[1] / "tools/qemu/gui-workspaces.py")
gui = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gui)


class FailureDetection(unittest.TestCase):
    def test_disconnected_monitor_is_a_failure(self):
        with self.assertRaisesRegex(RuntimeError, "disconnected"):
            gui.Desktop.response(io.BytesIO(b""))

    def test_events_do_not_count_as_command_acknowledgements(self):
        stream = io.BytesIO(b'{"event":"RESUME"}\n{"return":{"ok":true}}\n')
        self.assertEqual(gui.Desktop.response(stream), {"ok": True})

    def test_monitor_rejection_is_a_failure(self):
        with self.assertRaisesRegex(RuntimeError, "unknown command"):
            gui.Desktop.response(io.BytesIO(b'{"error":{"desc":"unknown command"}}\n'))

    def test_wrong_vm_is_refused_without_gui_input(self):
        with tempfile.TemporaryDirectory() as artifacts:
            argv = ["gui-workspaces.py", "--monitor", "unused", "--key", "unused",
                    "--port", "2224", "--owner", "this-run", "--artifacts", artifacts]
            with (mock.patch("sys.argv", argv),
                  mock.patch.object(gui.Desktop, "guest", return_value="another-run"),
                  mock.patch.object(gui.Desktop, "capture") as capture,
                  mock.patch.object(gui.Desktop, "evidence") as evidence,
                  contextlib.redirect_stdout(io.StringIO())):
                self.assertEqual(gui.main(), 1)
                capture.assert_not_called()
                evidence.assert_not_called()
            result = json.loads((pathlib.Path(artifacts) / "result.json").read_text())
            self.assertEqual(result["status"], "failed")
            self.assertIn("Refusing", result["error"])

    def test_failed_journey_retains_screenshot_diagnostics_and_nonzero_status(self):
        with tempfile.TemporaryDirectory() as artifacts:
            argv = ["gui-workspaces.py", "--monitor", "unused", "--key", "unused",
                    "--port", "2224", "--owner", "this-run", "--artifacts", artifacts]
            with (mock.patch("sys.argv", argv),
                  mock.patch.object(gui.Desktop, "guest", return_value="this-run"),
                  mock.patch.object(gui.Desktop, "capture") as capture,
                  mock.patch.object(gui.Desktop, "journeys", side_effect=AssertionError("missing window")),
                  mock.patch.object(gui.Desktop, "evidence") as evidence,
                  contextlib.redirect_stdout(io.StringIO())):
                self.assertEqual(gui.main(), 1)
                self.assertEqual(capture.call_args_list, [mock.call("initial"), mock.call("failure")])
                evidence.assert_called_once()
            result = json.loads((pathlib.Path(artifacts) / "result.json").read_text())
            self.assertEqual(result["status"], "failed")
            self.assertEqual(result["error"], "missing window")

    def test_missing_outcome_is_a_failure(self):
        with self.assertRaisesRegex(AssertionError, "Timed out: missing workspace"):
            gui.Desktop.wait(lambda: False, "missing workspace", timeout=0)


if __name__ == "__main__":
    unittest.main()
