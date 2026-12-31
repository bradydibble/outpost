"""Adapter for the compositor's opt-in test build, not a desktop replacement."""
import json
from pathlib import Path
import socket
import subprocess
import sys
import time

from controls import Control, ControlError, Locator, Rect, WindowGeometry


class MemoryDesktop:
    def __init__(self, runtime):
        self.directory = Path(runtime) / 'outpost-headless-test'

    def command(self, text):
        with socket.socket(socket.AF_UNIX) as stream:
            stream.settimeout(5)
            stream.connect(str(self.directory / 'input.sock'))
            stream.sendall((text + '\n').encode())
            data = bytearray()
            while True:
                part = stream.recv(4096)
                if not part:
                    break
                data.extend(part)
                if len(data) > 1024 * 1024:
                    raise ControlError('Oversized compositor observation')
        reply = data.decode()
        if reply.startswith('error '):
            raise ControlError(reply.strip())
        return reply

    def controls(self):
        output = subprocess.run([sys.executable, str(Path(__file__).with_name('atspi.py'))],
                                capture_output=True, text=True, timeout=8, check=True)
        rows = json.loads(output.stdout)
        controls = []
        for row in rows:
            row['path'] = tuple(row['path'])
            row['window_path'] = tuple(row['window_path'])
            if row['bounds'] is not None:
                row['bounds'] = Rect(**row['bounds'])
            controls.append(Control(**row))
        return controls

    def geometry(self, control):
        lines = self.command('snapshot').splitlines()
        version, width, height, scale, _ = lines[0].split('\t')
        if version != 'v1':
            raise ControlError('Unsupported compositor observation version')
        matches = []
        for line in lines[1:]:
            kind, pid, title, ox, oy, x, y, w, h = line.split('\t')
            if (kind == 'surface' and int(pid) == control.application_pid
                    and bytes.fromhex(title).decode() == control.window_name):
                matches.append(WindowGeometry(
                    int(pid), control.window_path, (float(ox), float(oy)),
                    Rect(float(x), float(y), float(w), float(h)), float(scale),
                    (int(width), int(height))))
        if len(matches) != 1:
            raise ControlError(f'Expected one compositor mapping for {control.window_name!r}; '
                               f'found {len(matches)}')
        return matches[0]

    def button(self, name):
        # GTK versions differ in their English role names. Selection stays exact.
        matches = [c for c in self.controls() if c.showing and c.name == name
                   and c.role in ('push button', 'button', 'toggle button')]
        if len(matches) != 1:
            raise ControlError(f'Expected one visible button {name!r}; found {len(matches)}')
        control = matches[0]
        return Locator(self, control.application_pid, control.window_name,
                       control.role, control.name)

    def click(self, x, y, button='left'):
        if button not in ('left', 'middle', 'right'):
            raise ValueError('Unknown pointer button: ' + button)
        self.command(f'pointer {x} {y}')
        self.command(f'button {button} down')
        self.command(f'button {button} up')

    def key(self, code, pressed):
        self.command(f'key {code} {"down" if pressed else "up"}')

    def chord(self, *codes):
        try:
            for code in codes:
                self.key(code, True)
        except Exception:
            for code in reversed(codes):
                try:
                    self.key(code, False)
                except (OSError, ControlError):
                    pass
            raise
        else:
            for code in reversed(codes):
                self.key(code, False)

    def capture(self):
        self.command('capture')
        return self.directory / 'frame.png'

    def wait(self, predicate, description, timeout=10):
        deadline = time.monotonic() + timeout
        last = None
        while time.monotonic() < deadline:
            try:
                result = predicate()
                if result:
                    return result
            except (ControlError, FileNotFoundError, ConnectionRefusedError, TimeoutError) as error:
                last = str(error)
            time.sleep(.1)
        raise ControlError(f'Timed out: {description}; last observation: {last}')

    def press(self, chord):
        keys = {'CTRL': 37, 'SHIFT': 50, 'ALT': 64, 'SPACE': 65, '1': 10,
                'F4': 70, 'ESC': 9, 'BACKSPACE': 22}
        self.chord(*(keys[key] for key in chord.split('+')))

    def wait_for_button(self, name):
        return self.wait(lambda: self.button(name), f'button {name!r}', 20)

    def expect_window(self, name):
        return self.wait(lambda: any(c.window_name == name and c.showing
                                    for c in self.controls()), f'window {name!r}')
