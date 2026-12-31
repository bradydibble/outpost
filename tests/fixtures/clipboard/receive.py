"""Receive actual terminal input as data, without shell parsing or echo."""
import os
from pathlib import Path
import select
import sys
import termios
import time
import tty

path = Path(sys.argv[1])
size = int(sys.argv[2])
assert 0 < size <= 4096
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
