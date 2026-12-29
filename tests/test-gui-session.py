"""Runner failure guards; these are unit checks, not GUI coverage."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('session_gui', Path(__file__).resolve().parents[1] / 'tools/qemu/gui-session.py')
session = importlib.util.module_from_spec(spec)
spec.loader.exec_module(session)


class SessionTests(unittest.TestCase):
    def test_password_keycodes_are_redacted_even_on_failure(self):
        with tempfile.TemporaryDirectory() as directory:
            desktop = session.SessionDesktop('unused', 'unused', 2226, directory)
            desktop.events.append({'input': 'earlier event'})
            def failing_qmp(self, command, arguments=None):
                self.events.append({'input': arguments})
                raise RuntimeError('input unavailable')
            with patch.object(session.workspace_gui.Desktop, 'qmp', failing_qmp):
                with self.assertRaises(RuntimeError):
                    desktop.password('secret')
            self.assertFalse(desktop.secret_input)
            self.assertEqual(desktop.events, [{'input': 'earlier event'}])

    def test_observer_failure_waits_without_inventing_controls(self):
        with tempfile.TemporaryDirectory() as directory:
            desktop = session.SessionDesktop('unused', 'unused', 2226, directory)
            error = session.subprocess.CalledProcessError(75, 'observer', stderr='bus not ready')
            with patch.object(desktop, 'guest', side_effect=error):
                self.assertEqual(desktop.greeter_controls(), [])
            self.assertIn('bus not ready', Path(directory, 'greeter-observer-error.txt').read_text())

    def test_candidate_allows_only_exact_olm_change(self):
        with tempfile.TemporaryDirectory() as directory:
            desktop = session.SessionDesktop('unused', 'unused', 2226, directory)
            desktop.olm_sha256 = 'a' * 64
            drift = session.subprocess.CalledProcessError(1, 'rpm', output='S.5....T. /usr/local/sbin/outpost-login-manager\n')
            with patch.object(desktop, 'guest', side_effect=[drift, 'a'*64+' file']):
                desktop.verify_installation()
            with patch.object(desktop, 'guest', side_effect=[drift, 'b'*64+' file']):
                with self.assertRaisesRegex(AssertionError, 'checksum'):
                    desktop.verify_installation()
            other = session.subprocess.CalledProcessError(1, 'rpm', output='S.5....T. /usr/local/bin/outpost-shell\n')
            with patch.object(desktop, 'guest', side_effect=other):
                with self.assertRaisesRegex(AssertionError, 'Unexpected RPM drift'):
                    desktop.verify_installation()

    def test_missing_owner_does_not_touch_gui_or_collect_guest_evidence(self):
        with tempfile.TemporaryDirectory() as directory:
            with patch('sys.argv', ['gui-session.py', '--monitor', 'unused', '--key', 'unused',
                                   '--port', '2226', '--owner', 'expected', '--artifacts', directory]), \
                 patch.object(session.SessionDesktop, 'guest', return_value='different'), \
                 patch.object(session.SessionDesktop, 'capture') as capture, \
                 patch.object(session.SessionDesktop, 'evidence') as evidence:
                self.assertEqual(session.main(), 1)
                capture.assert_not_called()
                evidence.assert_not_called()


if __name__ == '__main__':
    unittest.main()
