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

    def test_launcher_candidate_requires_exact_hash_and_rejects_other_drift(self):
        with tempfile.TemporaryDirectory() as directory:
            desktop = session.SessionDesktop('unused', 'unused', 2226, directory)
            desktop.launcher_sha256 = 'c' * 64
            drift = session.subprocess.CalledProcessError(1, 'rpm', output=
                'S.5....T. /usr/local/bin/outpost-workspace-launcher\n')
            with patch.object(desktop, 'guest', side_effect=[drift, 'c'*64+' file']):
                desktop.verify_installation()
            with patch.object(desktop, 'guest', side_effect=[drift, 'd'*64+' file']):
                with self.assertRaisesRegex(AssertionError, 'checksum'):
                    desktop.verify_installation()
            other = session.subprocess.CalledProcessError(1, 'rpm', output=
                'S.5....T. /usr/local/bin/outpost-shell\n')
            with patch.object(desktop, 'guest', side_effect=other):
                with self.assertRaisesRegex(AssertionError, 'Unexpected RPM drift'):
                    desktop.verify_installation()

    def test_workspace_probe_rejects_saved_workspaces_from_a_failed_run(self):
        with tempfile.TemporaryDirectory() as directory:
            desktop = session.SessionDesktop('unused', 'unused', 2226, directory)
            with patch.object(desktop, 'state', return_value={}), \
                 patch.object(desktop, 'running', return_value={
                     '1': {'supervisor-pid': '100'}, '2': {'supervisor-pid': '200'}}):
                with self.assertRaisesRegex(AssertionError, 'only initial Workspace'):
                    desktop.workspace_baseline()

    def test_ambiguous_native_control_is_not_selected(self):
        with tempfile.TemporaryDirectory() as directory:
            desktop = session.SessionDesktop('unused', 'unused', 2226, directory)
            rows = [{'role': 'frame', 'name': 'Fixture', 'path': [0], 'showing': True}]
            rows += [{'role': 'button', 'name': 'Open', 'path': [0, i],
                      'showing': True, 'enabled': True} for i in (0, 1)]
            with patch.object(desktop, 'accessible', return_value=rows):
                self.assertIsNone(desktop.control('Fixture', 'Open', 'button'))

    def test_press_waits_until_the_control_stays_in_place(self):
        with tempfile.TemporaryDirectory() as directory:
            desktop = session.SessionDesktop('unused', 'unused', 2226, directory)
            desktop.width, desktop.height = 1280, 800
            def rows(window, label):
                return [{'role': 'frame', 'name': 'New Workspace', 'path': [0],
                         'showing': True, 'bounds': [0, 0, *window]},
                        {'role': 'label', 'name': 'Sandboxed', 'path': [0, 1],
                         'showing': True, 'enabled': True, 'bounds': [*label, 202, 18]}]
            opening = [rows((0, 0), (534, 191)), rows((0, 0), (534, 191)),
                       rows((800, 560), (534, 230)), rows((800, 560), (534, 191)),
                       rows((800, 560), (534, 191))]
            with patch.object(desktop, 'accessible', side_effect=opening), \
                 patch.object(desktop, 'click') as click:
                desktop.press('New Workspace', 'Sandboxed', 'label')
                click.assert_called_once_with(875, 320)

    def test_switch_roles_are_portable_and_ambiguity_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            desktop = session.SessionDesktop('unused', 'unused', 2226, directory)
            frame = {'role': 'frame', 'name': 'New Workspace', 'path': [0], 'showing': True}
            roles = ('switch', 'check box')
            for role in roles:
                item = {'role': role, 'name': 'Allow writing', 'path': [0, 1],
                        'showing': True, 'enabled': True, 'focused': True, 'checked': True}
                with patch.object(desktop, 'accessible', return_value=[frame, item]), \
                     patch.object(desktop, 'key') as key:
                    desktop.set_creation_switch('Allow writing', True)
                    key.assert_not_called()
                    def toggle(*_):
                        item['checked'] = False
                    key.side_effect = toggle
                    desktop.set_creation_switch('Allow writing', False)
                    key.assert_called_once_with('spc')
                duplicate = dict(item, role=roles[1], path=[0, 2])
                with patch.object(desktop, 'accessible', return_value=[frame, item, duplicate]):
                    self.assertIsNone(desktop.control('New Workspace', 'Allow writing', roles))
                for field in ('enabled', 'showing'):
                    with patch.object(desktop, 'accessible', return_value=[frame, dict(item, **{field: False})]):
                        self.assertIsNone(desktop.control('New Workspace', 'Allow writing', roles))

    def test_locator_requests_only_its_exact_frame(self):
        with tempfile.TemporaryDirectory() as directory:
            desktop = session.SessionDesktop('unused', 'unused', 2226, directory)
            with patch.object(desktop, 'accessible', return_value=[]) as observe:
                self.assertIsNone(desktop.control('Exact frame', 'Button', 'button'))
                observe.assert_called_once_with('Exact frame')
            with patch.object(desktop, 'guest', return_value='[]') as guest:
                desktop.accessible("Frame's title")
                import shlex
                arguments = shlex.split(guest.call_args.args[0])
                self.assertEqual(arguments[-2:], ['frame', "Frame's title"])

    def test_invalid_password_is_explicit_dedicated_coverage(self):
        from contextlib import ExitStack
        for reject in (False, True):
            with tempfile.TemporaryDirectory() as directory, ExitStack() as stack:
                desktop = session.SessionDesktop('unused', 'unused', 2226, directory)
                for name in ('capture', 'focus_greeter_field', 'key', 'type'):
                    stack.enter_context(patch.object(desktop, name))
                password = stack.enter_context(patch.object(desktop, 'password'))
                stack.enter_context(patch.object(desktop, 'greeter_label', return_value=True))
                stack.enter_context(patch.object(desktop, 'control', return_value=True))
                stack.enter_context(patch.object(desktop, 'session_record',
                    side_effect=[''] + ([''] if reject else []) + ['pid=42']))
                desktop.login(reject_invalid=reject)
                self.assertEqual([call.args[0] for call in password.call_args_list],
                    (['incorrect-test-password'] if reject else []) + ['outpost'])
                self.assertEqual(desktop.authenticated_record, 'pid=42')

    def test_keyboard_focus_has_bounded_failure(self):
        with tempfile.TemporaryDirectory() as directory:
            desktop = session.SessionDesktop('unused', 'unused', 2226, directory)
            with patch.object(desktop, 'control', return_value=None), \
                 patch.object(desktop, 'key') as key:
                with self.assertRaisesRegex(AssertionError, 'cannot reach'):
                    desktop.keyboard_focus('Fixture', 'Missing')
                self.assertEqual(key.call_count, 40)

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
