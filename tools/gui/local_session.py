#!/usr/bin/env python3
"""Run the same real OLM/Workspace GUI cases locally, without QEMU or SSH.

Requires an explicitly provisioned disposable Linux machine. Run as root so
the driver can send input to both the greeter and authenticated user's private
test sockets; applications still run as the authenticated, unprivileged user.
"""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import pwd
import shlex
import struct
import subprocess
import time

from memory_backend import MemoryDesktop
from timing import measure
from runtime_state import runtime_state
from observer import Observer

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location('session_gui', ROOT / 'tools/qemu/gui-session.py')
session_gui = importlib.util.module_from_spec(spec)
spec.loader.exec_module(session_gui)

# XKB codes used by the production keyboard handler, not accessibility actions.
KEYS = dict(zip('1234567890', range(10, 20)))
KEYS.update(dict(zip('qwertyuiop', range(24, 34))))
KEYS.update(dict(zip('asdfghjkl', range(38, 47))))
KEYS.update(dict(zip('zxcvbnm', range(52, 59))))
KEYS.update(ctrl=37, shift=50, alt=64, meta_l=133, ret=36, tab=23,
            backspace=22, spc=65, esc=9, minus=20, dot=60, slash=61,
            left=113, right=114, up=111, down=116, home=110, end=115,
            delete=119, f4=70)


class LocalSessionDesktop(session_gui.SessionDesktop):
    def __init__(self, artifacts):
        if os.geteuid() != 0:
            raise RuntimeError('Local system-session driver requires root in a disposable machine')
        self.timings = {}
        for name in ('guest', 'key', 'click', 'type', 'capture', 'accessible',
                     'greeter_controls', 'state', 'login', 'logout'):
            setattr(self, name, measure(getattr(self, name), self.timings))
        self.user_uid = pwd.getpwnam('outpost').pw_uid
        self.greeter_uid = pwd.getpwnam('outpost-greeter').pw_uid
        self.artifacts = Path(artifacts).resolve()
        self.artifacts.mkdir(parents=True, exist_ok=True)
        self.events = []
        self.observers = {}
        self.width, self.height = 1280, 800
        self.expected_selinux = self.guest('getenforce').strip()
        if self.expected_selinux not in ('Enforcing', 'Permissive', 'Disabled'):
            raise RuntimeError('Unknown host SELinux state')

    def guest(self, command, timeout=15):
        return subprocess.run(['sudo', '-H', '-u', 'outpost', 'sh', '-c', command],
                              check=True, text=True, capture_output=True, timeout=timeout).stdout

    def observe(self, uid, arguments):
        bus = Path(f'/run/user/{uid}/bus')
        identity = (uid, bus.stat().st_ino, self.session_record())
        for key in list(self.observers):
            if key != identity:
                self.observers.pop(key).close()
        if identity not in self.observers:
            self.observers[identity] = Observer([
                'sudo', '-H', '-u', pwd.getpwuid(uid).pw_name, 'env',
                f'XDG_RUNTIME_DIR=/run/user/{uid}',
                f'DBUS_SESSION_BUS_ADDRESS=unix:path={bus}',
                'python3', '-u', '/run/outpost-gui-observe.py', '--serve'])
        return self.observers[identity].query(arguments)

    def accessible(self, frame=None):
        rows = self.observe(self.user_uid, [] if frame is None else ['frame', frame])
        (self.artifacts / 'accessibility.json').write_text(json.dumps(rows, indent=2))
        return rows

    def greeter_controls(self):
        try:
            rows = self.observe(self.greeter_uid, [])
        except (OSError, RuntimeError, TimeoutError) as error:
            (self.artifacts / 'greeter-observer-error.txt').write_text(str(error))
            return []  # Greeter/bus may be restarting; caller owns the deadline.
        (self.artifacts / 'greeter-accessibility.json').write_text(json.dumps(rows, indent=2))
        return rows

    def editor_text(self):
        return [row['text'] for row in self.observe(self.user_uid, ['editor-text']) if 'text' in row and row.get('showing')]

    def state(self):
        return runtime_state(self.user_uid)

    def session_record(self):
        try:
            return Path('/run/outpost/active-session-v1').read_text().strip()
        except FileNotFoundError:
            return ''

    def backend(self):
        uid = self.user_uid if self.session_record() else self.greeter_uid
        return MemoryDesktop(Path('/run/user') / str(uid))

    def login(self, reject_invalid=False):
        super().login(reject_invalid=reject_invalid)
        record = dict(line.split('=', 1) for line in self.authenticated_record.splitlines() if '=' in line)
        pid = int(record['pid'])
        command = "sudo python3 - <<'PY'\nfrom pathlib import Path\n"
        command += f"items = Path('/proc/{pid}/environ').read_bytes().split(bytes([0]))\n"
        command += "print(next(item.split(b'=', 1)[1].decode() for item in items if item.startswith(b'XDG_SESSION_ID=')))\nPY"
        session_id = self.guest(command).strip()
        assert session_id, 'PAM did not create a logind session'
        properties = self.guest('loginctl show-session ' + shlex.quote(session_id)
                                + ' -p User -p Type -p Class -p Seat -p TTY')
        properties = dict(line.split('=', 1) for line in properties.splitlines() if '=' in line)
        assert properties['User'] == str(self.user_uid), properties
        assert properties['Type'] == 'wayland', properties
        assert properties['Seat'] == properties['TTY'] == '', properties
        name = self.case_name.replace('/', '-').replace('::', '-')
        (self.artifacts / (name + '-logind.json')).write_text(json.dumps(properties, indent=2))

    def key(self, key):
        codes = [KEYS[name] for name in key.split('-')]
        if not self.secret_input:
            self.events.append({'input': 'key', 'key': key})
        self.backend().chord(*codes)
        # Key release is acknowledged synchronously; callers assert UI outcomes.

    def click(self, x, y, button='left'):
        self.events.append({'input': 'click', 'x': x, 'y': y, 'button': button})
        self.backend().click(x, y, button)

    def qmp(self, *args, **kwargs):
        raise AssertionError('QEMU input is unavailable in the local backend')

    def capture(self, name):
        self.backend().wait(lambda: self.backend().command('snapshot'), 'memory display ready', 60)
        case = getattr(self, 'case_name', '').replace('/', '-').replace('::', '-')
        path = self.artifacts / ((case + '-' if case else '') + name + '.png')
        data = self.backend().capture().read_bytes()
        assert data[:8] == b'\x89PNG\r\n\x1a\n', 'Invalid framebuffer capture'
        self.width, self.height = struct.unpack('!II', data[16:24])
        path.write_bytes(data)
        return path

    def verify_installation(self):
        manifest = Path('/run/outpost-headless-install.json')
        info = manifest.stat()
        assert info.st_uid == 0 and info.st_mode & 0o022 == 0, 'Untrusted installation manifest'
        entries = json.loads(manifest.read_text())
        required = {'/usr/bin/' + name for name in (
            'outpost-compositor', 'outpost-shell', 'outpost-greeter', 'outpost-editor',
            'outpost-workspace-launcher', 'outpost-workspace-supervisor')}
        required.add('/usr/sbin/outpost-login-manager')
        assert required <= entries.keys(), 'Incomplete installation manifest'
        for path, digest in entries.items():
            assert hashlib.sha256(Path(path).read_bytes()).hexdigest() == digest, 'Installed drift: ' + path
        (self.artifacts / 'installed-sha256.json').write_text(json.dumps(entries, indent=2))

    def installation_identity_command(self):
        return 'uname -a; cat /etc/os-release; cat /run/outpost-headless-install.json'

    def source_identity(self, root):
        exported = os.environ.get('OUTPOST_TEST_SOURCE_IDENTITY')
        if exported:
            identity = json.loads(Path(exported).read_text())
            assert identity.get('head') and 'status' in identity and identity.get('tracked_diff_sha256'), 'Incomplete source identity'
            return identity
        return super().source_identity(root)

    def evidence(self):
        (self.artifacts / 'timings.json').write_text(json.dumps(self.timings, indent=2))
        super().evidence()
        # Ubuntu runs its native security configuration; do not label it Rocky
        # SELinux qualification. The shared journeys require no mode changes.
        (self.artifacts / 'environment.json').write_text(json.dumps({
            'backend': 'local-memory-output', 'qemu': False, 'ssh': False,
            'uid': self.user_uid, 'selinux': self.expected_selinux,
            'os_release': Path('/etc/os-release').read_text(),
        }, indent=2))
        self.verify_installation()


if __name__ == '__main__':
    raise SystemExit(session_gui.main(LocalSessionDesktop, local=True))
