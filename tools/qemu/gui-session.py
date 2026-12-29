#!/usr/bin/env python3
"""Real greeter -> authenticated desktop -> logout, on an owned disposable VM."""
import argparse
import importlib.util
import json
from pathlib import Path
import runpy
import signal
import time

spec = importlib.util.spec_from_file_location('workspace_gui', Path(__file__).with_name('gui-workspaces.py'))
workspace_gui = importlib.util.module_from_spec(spec)
spec.loader.exec_module(workspace_gui)


class SessionDesktop(workspace_gui.Desktop):
    secret_input = False

    def qmp(self, command, arguments=None):
        # Never retain password keycodes, including when a command fails.
        before = len(self.events)
        try:
            return super().qmp(command, arguments)
        finally:
            if self.secret_input:
                del self.events[before:]

    def password(self, value):
        self.secret_input = True
        try:
            self.type(value)
        finally:
            self.secret_input = False
        self.events.append({'input': 'password entry redacted'})

    def evidence(self):
        super().evidence()
        (self.artifacts / 'active-session.txt').write_text(self.session_record()+'\n')
        (self.artifacts / 'login-binaries.txt').write_text(self.guest(
            'sha256sum /usr/local/sbin/outpost-login-manager '
            '/usr/local/bin/outpost-greeter /usr/local/bin/outpost-shell'))

    def greeter_controls(self):
        output = self.guest("uid=$(id -u outpost-greeter); sudo -u outpost-greeter env "
                            "XDG_RUNTIME_DIR=/run/user/$uid "
                            "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$uid/bus "
                            "python3 /run/outpost-gui-observe.py")
        rows = json.loads(output)
        (self.artifacts / 'greeter-accessibility.json').write_text(json.dumps(rows, indent=2))
        return rows

    def greeter_label(self, label):
        return any(row.get('name') == label and row.get('showing')
                   for row in self.greeter_controls())

    def greeter_field(self, role):
        rows = self.greeter_controls()
        frames = [r for r in rows if r.get('role') == 'frame'
                  and r.get('name') == 'Outpost Login' and r.get('showing')]
        if len(frames) != 1 or frames[0]['bounds'] != [0, 0, self.width, self.height]:
            raise AssertionError('Greeter does not match the fullscreen test geometry')
        path = frames[0]['path']
        matches = [r for r in rows if r.get('role') == role and r.get('showing')
                   and r.get('enabled') and r['path'][:len(path)] == path]
        assert len(matches) == 1, 'Expected one greeter field: '+role
        return matches[0]

    def focus_greeter_field(self, role):
        item = self.greeter_field(role)
        x, y, width, height = item['bounds']
        self.click(x+width/2, y+height/2)
        self.wait(lambda: self.greeter_field(role).get('focused'), 'focused '+role)

    def session_record(self):
        return self.guest('cat /run/outpost/active-session-v1 2>/dev/null || true').strip()

    def login(self):
        assert not self.session_record(), 'Expected greeter with no authenticated session'
        self.wait(lambda: self.greeter_label('Sign In'), 'greeter ready', timeout=60)
        self.capture('greeter')
        # Wait for the greeter's startup animation, then establish and verify focus.
        time.sleep(2)
        self.focus_greeter_field('text')
        self.key('ctrl-a')
        self.type('outpost')
        self.focus_greeter_field('password text')
        self.password('incorrect-test-password')
        self.key('ret')
        self.wait(lambda: self.greeter_label('That sign-in could not be completed.'),
                  'visible invalid-password rejection', timeout=30)
        assert not self.session_record(), 'Rejected login created a session'
        self.capture('login-rejected')
        self.focus_greeter_field('password text')
        self.password('outpost')
        self.key('ret')
        record = self.wait(self.session_record, 'OLM registered session', timeout=60)
        self.authenticated_record = record
        self.wait(lambda: self.control('Outpost Overview', 'Power', 'button'),
                  'authenticated desktop', timeout=60)
        self.capture('desktop')

    def editor(self):
        self.launch_editor('1')
        self.type('gui smoke')
        def entered_text():
            rows = json.loads(self.guest(
                'XDG_RUNTIME_DIR=/run/user/1000 '
                'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus '
                'python3 /home/outpost/src/tools/qemu/gui-observe.py editor-text'))
            return any('gui smoke' in row.get('text', '') for row in rows)
        self.wait(entered_text, 'Editor received typed text')
        self.key('ctrl-a')
        self.key('backspace')
        # Empty new document closes without a save prompt.
        root, close = self.wait(lambda: self.control('Outpost Editor', 'Close', 'button'),
                                'Editor close button')
        _, _, width, height = root['bounds']
        x, y, w, h = close['bounds']
        assert (self.width, self.height) == (1280, 800), 'Unsupported system-test geometry'
        # Fresh single floating window is centered in the Workspace above its 56px rail.
        self.click((self.width-width)/2+x+w/2, (self.height-56-height)/2+y+h/2)
        self.wait(lambda: 'outpost-editor' not in self.state()['windows'].get('outpost-windows-v2-1', ''),
                  'Editor window closed')

    def logout(self):
        state = self.state()
        root = dict(line.split('=', 1) for line in self.authenticated_record.splitlines() if '=' in line)['pid']
        owned = self.descendants(state, root)
        self.overview()
        self.press('Outpost Overview', 'Power')
        # Move focus through the real GTK dialog; label bounds exclude CSS padding.
        for _ in range(12):
            root_control, item = self.wait(
                lambda: self.control('Power and session', 'Log Out', 'label'), 'Log Out control')
            buttons = [row for row in self.accessible() if row.get('role') == 'button'
                       and item['path'][:len(row['path'])] == row['path']]
            assert len(buttons) == 1, 'Expected one button owning the Log Out label'
            if buttons[0].get('focused'):
                self.key('ret')
                break
            self.key('tab')
        else:
            raise AssertionError('Could not focus Log Out through keyboard navigation')
        self.wait(lambda: not self.session_record(), 'OLM session removed', timeout=30)
        self.wait(lambda: self.greeter_label('Sign In'), 'returned greeter', timeout=60)
        self.wait(lambda: not owned.intersection(self.guest('ps -eo pid=').split()),
                  'session descendants cleaned')
        self.capture('returned-greeter')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('monitor', 'key', 'owner', 'artifacts'):
        parser.add_argument('--'+name, required=True)
    parser.add_argument('--port', required=True, type=int)
    args = parser.parse_args()
    desktop = SessionDesktop(args.monitor, args.key, args.port, args.artifacts)
    report = {'status': 'failed', 'coverage': 'full-system-gui-session', 'checks': []}
    owned = False
    started = time.monotonic()
    try:
        marker = desktop.guest('cat /run/outpost-gui-test-owner').strip()
        if not args.owner or marker != args.owner:
            raise RuntimeError('Refusing a VM not owned by this disposable test run')
        owned = True
        def expired(_signal, _frame):
            raise TimeoutError('Session GUI suite exceeded five-minute deadline')
        signal.signal(signal.SIGALRM, expired)
        signal.alarm(300)
        desktop.capture('initial')
        assert (desktop.width, desktop.height) == (1280, 800), 'Expected 1280x800 laboratory fixture'
        module = Path(__file__).resolve().parents[2] / 'tests/gui/features/session.py'
        runpy.run_path(str(module))['test_login_desktop_logout'](desktop, report)
        report['status'] = 'passed'
    except Exception as error:
        report['error'] = str(error)
        if owned:
            try:
                desktop.capture('failure')
            except Exception as capture_error:
                report['capture_error'] = str(capture_error)
    finally:
        signal.alarm(0)
        if owned:
            try:
                desktop.evidence()
            except Exception as error:
                report['evidence_error'] = str(error)
                report['status'] = 'failed'
        report['duration_seconds'] = time.monotonic()-started
        (desktop.artifacts/'result.json').write_text(json.dumps(report, indent=2)+'\n')
        print(json.dumps(report, indent=2))
    return 0 if report['status'] == 'passed' else 1


if __name__ == '__main__':
    raise SystemExit(main())
