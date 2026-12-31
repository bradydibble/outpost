"""Receive actual terminal input as data, without shell parsing or echo."""
import os
import json
from pathlib import Path
import select
import sys
import termios
import time
import tty

path = Path(sys.argv[1])
size = int(sys.argv[2])
assert 0 < size <= 4096
# Record settings from the launched application's environment, not a separate
# test-runner session. No clipboard contents are inspected here.
try:
    import gi
    gi.require_version('Gtk', '4.0')
    from gi.repository import Gio, Gtk
    os.environ.pop('WAYLAND_SOCKET', None)
    Gtk.init()
    diagnostic = {
        'gtk_primary_paste': Gtk.Settings.get_default().get_property('gtk-enable-primary-paste'),
        'gsettings_primary_paste': Gio.Settings.new('org.gnome.desktop.interface').get_boolean('gtk-enable-primary-paste'),
    }
except Exception as error:
    diagnostic = {'settings_error': str(error)}
path.with_suffix('.settings.json').write_text(json.dumps(diagnostic))
settings = termios.tcgetattr(0)
try:
    tty.setraw(0)
    # This receiver, unlike a readline prompt, wants the text without bracketed
    # paste delimiters. Do not send Return ahead of the asynchronous GTK paste.
    os.write(1, b'\x1b[?2004l')
    termios.tcdrain(1)
    path.with_suffix('.ready').touch(exist_ok=False)
    data = bytearray()
    deadline = time.monotonic() + 15
    while len(data) < size:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([0], [], [], remaining)[0]:
            raise TimeoutError('No complete terminal paste received')
        chunk = os.read(0, size - len(data))
        if not chunk:
            raise EOFError('Terminal input closed before paste completed')
        data.extend(chunk)
    path.write_bytes(data)
finally:
    termios.tcsetattr(0, termios.TCSADRAIN, settings)
