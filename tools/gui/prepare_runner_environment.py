#!/usr/bin/env python3
"""Remove global per-user paths from a disposable multi-user test runner."""
import os
from pathlib import Path
import re

# Hosted images export the runner's private paths to every PAM/user-manager
# session (actions/runner-images#14649). Let PAM/logind supply each user's own
# paths. Preserve shared paths, toolchain settings, and all unrelated entries.
USER_VARIABLES = frozenset(('HOME', 'USER', 'LOGNAME', 'XDG_RUNTIME_DIR',
    'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME', 'XDG_STATE_HOME',
    'DBUS_SESSION_BUS_ADDRESS'))


def normalize(text):
    kept, removed = [], []
    for line in text.splitlines(keepends=True):
        match = re.match(r'\s*(?:export\s+)?([A-Za-z_][A-Za-z_0-9]*)\s*=', line)
        if match and match[1] in USER_VARIABLES:
            removed.append(match[1])
        else:
            kept.append(line)
    return ''.join(kept), removed


def main():
    if os.geteuid() != 0 or os.environ.get('OUTPOST_TEST_DISPOSABLE') != 'yes':
        raise RuntimeError('Requires an explicitly disposable root test environment')
    path = Path('/etc/environment')
    original = path.read_text()
    updated, removed = normalize(original)
    if removed:
        backup = Path('/run/outpost-original-environment')
        with backup.open('x') as stream:
            backup.chmod(0o600)
            stream.write(original)
        path.write_text(updated)
        print('Removed global per-user environment entries: ' + ', '.join(removed))


if __name__ == '__main__':
    main()
