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


class InstallationTests(unittest.TestCase):
    def test_staging_does_not_change_existing_directory_permissions(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stage, destination = root / 'stage', root / 'destination'
            stage.mkdir(mode=0o700)
            destination.mkdir(mode=0o755)
            (stage / 'etc').mkdir(mode=0o755)
            (destination / 'etc').mkdir(mode=0o750)
            (stage / 'etc/file').write_text('fixture')
            (stage / 'etc/file').chmod(0o4755)
            subprocess.run([sys.executable, str(local.ROOT / 'tools/gui/install_staged.py'),
                            str(stage), str(destination)], check=True)
            self.assertEqual(destination.stat().st_mode & 0o777, 0o755)
            self.assertEqual((destination / 'etc').stat().st_mode & 0o777, 0o750)
            self.assertEqual((destination / 'etc/file').read_text(), 'fixture')
            expected_mode = (stage / 'etc/file').stat().st_mode & 0o7777
            if sys.platform == 'linux':
                self.assertEqual(expected_mode, 0o4755)
            self.assertEqual((destination / 'etc/file').stat().st_mode & 0o7777, expected_mode)


class CleanupTests(unittest.TestCase):
    def test_cleanup_rejects_reused_pid_and_ssh_session(self):
        import cleanup_local_session as cleanup
        from types import SimpleNamespace
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            record, stat, environ = root / 'record', root / 'stat', root / 'environ'
            record.write_text('v1\nuid=1234\npid=456\nstart_time=99\n')
            stat.write_text('456 (compositor) ' + ' '.join(['S', '123'] + ['0'] * 17 + ['99']))
            environ.write_bytes(b'XDG_SESSION_ID=test-session\0')
            paths = {'/proc/456/stat': stat, '/proc/456/environ': environ}
            with patch.object(cleanup, 'Path', side_effect=lambda p: paths[p]), \
                 patch.object(cleanup.pwd, 'getpwnam', return_value=SimpleNamespace(pw_uid=1234)), \
                 patch.object(cleanup.subprocess, 'run') as run:
                run.return_value = SimpleNamespace(stdout='User=1234\nService=sshd\nType=tty\n')
                with self.assertRaises(AssertionError):
                    cleanup.terminate_owned_session(record)
                self.assertEqual(run.call_count, 1)  # Only read; no termination.
                run.reset_mock()
                record.write_text('v1\nuid=1234\npid=456\nstart_time=98\n')
                with self.assertRaisesRegex(AssertionError, 'reused'):
                    cleanup.terminate_owned_session(record)
                run.assert_not_called()
                record.write_text('v1\nuid=1234\npid=456\nstart_time=99\n')
                run.return_value = SimpleNamespace(stdout='User=1234\nService=outpost\nType=wayland\n')
                self.assertEqual(cleanup.terminate_owned_session(record), 'test-session')
                self.assertEqual([call.args[0] for call in run.call_args_list][1:], [
                    ['loginctl', 'kill-session', '--signal=KILL', 'test-session'],
                    ['loginctl', 'terminate-session', 'test-session'],
                ])


class RunnerEnvironmentTests(unittest.TestCase):
    def test_per_user_paths_are_not_shared_across_pam_sessions(self):
        from prepare_runner_environment import normalize
        source = ('# fixture\nPATH=/usr/bin\nXDG_RUNTIME_DIR=/run/user/1001\n'
                  'XDG_CONFIG_HOME=/home/runner/.config\nexport HOME=/home/runner\n'
                  'XDG_DATA_DIRS=/usr/share\nLANG=C.UTF-8\n')
        clean, removed = normalize(source)
        self.assertEqual(clean, '# fixture\nPATH=/usr/bin\nXDG_DATA_DIRS=/usr/share\nLANG=C.UTF-8\n')
        self.assertEqual(removed, ['XDG_RUNTIME_DIR', 'XDG_CONFIG_HOME', 'HOME'])
        self.assertEqual(normalize(clean), (clean, []))
