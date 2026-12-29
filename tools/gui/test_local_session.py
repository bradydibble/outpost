"""Local transport guards; GUI behavior is tested by the shared system cases."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import local_session as local


class LocalSessionTests(unittest.TestCase):
    def test_both_drivers_discover_all_system_cases(self):
        root = local.ROOT
        qemu = subprocess.check_output([sys.executable, str(root / 'tools/qemu/gui-session.py'), '--list'], text=True)
        direct = subprocess.check_output([sys.executable, str(root / 'tools/gui/local_session.py'), '--list'], text=True)
        self.assertEqual(qemu, direct)
        self.assertGreaterEqual(len(direct.splitlines()), 18)
        for module in ('workspace_capabilities', 'workspace_volumes', 'workspace_mount_failure'):
            self.assertIn(module, direct)

    def desktop(self):
        desktop = object.__new__(local.LocalSessionDesktop)
        desktop.events = []
        desktop.user_uid = 1234
        desktop.greeter_uid = 987
        return desktop

    def test_transport_uses_the_real_session_owner(self):
        desktop = self.desktop()
        with patch.object(desktop, 'session_record', return_value=''):
            self.assertEqual(desktop.backend().directory, Path('/run/user/987/outpost-headless-test'))
        with patch.object(desktop, 'session_record', return_value='uid=1234'):
            self.assertEqual(desktop.backend().directory, Path('/run/user/1234/outpost-headless-test'))
        with self.assertRaisesRegex(AssertionError, 'unavailable'):
            desktop.qmp('input-send-event')

    def test_password_input_is_redacted_when_transport_fails(self):
        desktop = self.desktop()
        with patch.object(desktop, 'backend') as backend:
            backend.return_value.chord.side_effect = RuntimeError('disconnected')
            with self.assertRaises(RuntimeError):
                desktop.password('secret')
        self.assertEqual(desktop.events, [])
        self.assertFalse(desktop.secret_input)

    def test_unknown_key_never_sends_partial_input(self):
        desktop = self.desktop()
        with patch.object(desktop, 'backend') as backend:
            with self.assertRaises(KeyError):
                desktop.key('ctrl-unknown')
            backend.assert_not_called()

    def test_source_export_must_identify_the_checkout(self):
        desktop = self.desktop()
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory, 'identity.json')
            path.write_text('{}')
            with patch.dict(local.os.environ, OUTPOST_TEST_SOURCE_IDENTITY=str(path)):
                with self.assertRaisesRegex(AssertionError, 'Incomplete'):
                    desktop.source_identity(Path(directory))
