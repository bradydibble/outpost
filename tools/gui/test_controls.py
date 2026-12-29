"""Locator contract tests. These are unit tests, not desktop E2E evidence."""
import unittest
from dataclasses import replace

from controls import Control, ControlError, Locator, Rect, WindowGeometry, locate


BUTTON = Control(42, (0, 1), "Applications", (0, 1, 2), "push button", "Editor",
                 True, True, Rect(10, 20, 80, 40))
GEOMETRY = WindowGeometry(42, (0, 1), (100, 200), Rect(100, 200, 400, 300),
                          1.0, (1280, 800))


class RecordingBackend:
    def __init__(self):
        self.rows = [BUTTON]
        self.mapping = GEOMETRY
        self.inputs = []

    def controls(self):
        return self.rows

    def geometry(self, control):
        return self.mapping

    def click(self, x, y):
        self.inputs.append((x, y))


class ControlsTest(unittest.TestCase):
    def find(self, rows):
        return locate(rows, application_pid=42, window_name="Applications",
                      role="push button", name="Editor")

    def test_exact_application_and_window_scope(self):
        other = replace(BUTTON, application_pid=99)
        self.assertEqual(self.find([other, BUTTON]), BUTTON)

    def test_missing_hidden_disabled_and_duplicate_fail(self):
        for rows in ([], [replace(BUTTON, showing=False)],
                     [replace(BUTTON, enabled=False)],
                     [BUTTON, replace(BUTTON, path=(0, 1, 3))],
                     [BUTTON, replace(BUTTON, window_path=(0, 2))]):
            with self.subTest(rows=rows), self.assertRaises(ControlError):
                self.find(rows)

    def test_missing_and_invalid_bounds_fail(self):
        for rect in (None, Rect(0, 0, 0, 10), Rect(float('nan'), 0, 10, 10)):
            with self.subTest(rect=rect), self.assertRaises(ControlError):
                self.find([replace(BUTTON, bounds=rect)])

    def test_window_origin_and_scale(self):
        self.assertEqual(GEOMETRY.point(BUTTON), (150, 240))
        self.assertEqual(replace(GEOMETRY, scale=1.5).point(BUTTON), (225, 360))

    def test_wrong_identity_clipped_offscreen_and_invalid_scale_fail(self):
        for geometry in (replace(GEOMETRY, application_pid=99),
                         replace(GEOMETRY, window_path=(4,)),
                         replace(GEOMETRY, clip=Rect(0, 0, 5, 5)),
                         replace(GEOMETRY, physical_size=(50, 50)),
                         replace(GEOMETRY, scale=float('inf')),
                         replace(GEOMETRY, scale=0)):
            with self.subTest(geometry=geometry), self.assertRaises(ControlError):
                geometry.point(BUTTON)

    def test_locator_resolves_fresh_bounds_each_click(self):
        backend = RecordingBackend()
        locator = Locator(backend, 42, "Applications", "push button", "Editor")
        locator.click()
        backend.mapping = replace(GEOMETRY, origin=(200, 200),
                                  clip=Rect(200, 200, 400, 300), scale=1.5)
        locator.click()
        self.assertEqual(backend.inputs, [(150, 240), (375, 360)])

    def test_changed_target_during_resolution_sends_no_input(self):
        backend = RecordingBackend()
        def changes(control):
            backend.rows = [replace(BUTTON, bounds=Rect(50, 50, 80, 40))]
            return GEOMETRY
        backend.geometry = changes
        with self.assertRaises(ControlError):
            Locator(backend, 42, "Applications", "push button", "Editor").click()
        self.assertEqual(backend.inputs, [])

    def test_disappearing_target_sends_no_input(self):
        backend = RecordingBackend()
        def disappears(control):
            backend.rows = []
            return GEOMETRY
        backend.geometry = disappears
        with self.assertRaises(ControlError):
            Locator(backend, 42, "Applications", "push button", "Editor").click()
        self.assertEqual(backend.inputs, [])


if __name__ == '__main__':
    unittest.main()
