"""Bounded request/reply transport for a persistent read-only AT-SPI helper."""
import atexit
import json
import os
import select
import signal
import subprocess
import time


class Observer:
    def __init__(self, command):
        self.command = command
        self.process = None
        atexit.register(self.close)

    def close(self):
        process, self.process = self.process, None
        if process is not None:
            process.stdin.close()
            try:
                process.wait(timeout=1)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait(timeout=1)
            process.stdout.close()

    def query(self, arguments, timeout=5):
        if self.process is None or self.process.poll() is not None:
            self.close()
            self.process = subprocess.Popen(self.command, stdin=subprocess.PIPE,
                                            stdout=subprocess.PIPE, bufsize=0, start_new_session=True)
        try:
            self.process.stdin.write(json.dumps(arguments).encode() + b'\n')
            deadline = time.monotonic() + timeout
            response = bytearray()
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not select.select([self.process.stdout], [], [], remaining)[0]:
                    raise TimeoutError('Accessibility observer response deadline exceeded')
                chunk = os.read(self.process.stdout.fileno(), 65536)
                if not chunk:
                    raise RuntimeError('Accessibility observer exited before responding')
                response.extend(chunk)
                if len(response) > 2 * 1024 * 1024:
                    raise RuntimeError('Accessibility observer response exceeded limit')
                if b'\n' in response:
                    if not response.endswith(b'\n') or response.count(b'\n') != 1:
                        raise RuntimeError('Invalid accessibility observer framing')
                    result = json.loads(response)
                    if 'error' in result:
                        raise RuntimeError(result['error'])
                    rows = result['rows']
                    # The AT-SPI bus can restart while the user-session bus keeps
                    # its inode. A root traversal error invalidates this worker.
                    if isinstance(rows, list):
                        for row in rows:
                            if isinstance(row, dict) and row.get('path') == [] and 'error' in row:
                                raise RuntimeError('Accessibility connection failed: ' + row['error'])
                    return rows
        except Exception:
            self.close()
            raise
