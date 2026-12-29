#!/usr/bin/env python3
"""Offline real libflatpak install/decline/update/remove; backend integration, not GUI."""
import json
import os
from pathlib import Path
import platform
import selectors
import subprocess
import sys
import tempfile
import time

assert os.environ.get('OUTPOST_TEST_DISPOSABLE') == 'yes', 'Disposable test environment required'
root = Path(__file__).resolve().parents[1]
worker = Path(sys.argv[1]).resolve()
artifacts = Path(sys.argv[2]).resolve()
artifacts.mkdir(parents=True, exist_ok=True)
fixture = Path(tempfile.mkdtemp(prefix='outpost-flatpak-'))
env = dict(os.environ, FLATPAK_USER_DIR=str(fixture / 'installation'))
reference = 'app/org.outpost.Proof/' + platform.machine() + '/stable'

def command(*args):
    return subprocess.run(args, env=env, check=True, text=True, capture_output=True, timeout=90).stdout


def transaction(action, *args, accept=True):
    events = []
    with subprocess.Popen([str(worker), action, 'user', *args], env=env,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, text=True, bufsize=1) as process:
        selector = selectors.DefaultSelector()
        selector.register(process.stdout, selectors.EVENT_READ)
        deadline = time.monotonic() + 90
        try:
            while time.monotonic() < deadline:
                if not selector.select(1):
                    if process.poll() is not None:
                        break
                    continue
                line = process.stdout.readline()
                if not line:
                    break
                version, *fields = line.strip().split('\t')
                assert version == 'v1', line
                event = [bytes.fromhex(field).decode() for field in fields]
                events.append(event)
                if event[0] == 'consent':
                    process.stdin.write('accept\n' if accept else 'reject\n')
                    process.stdin.flush()
            else:
                raise TimeoutError('Flatpak transaction timed out')
            process.wait(timeout=5)
            (artifacts / (action + ('-accept' if accept else '-reject') + '.json')).write_text(json.dumps(events, indent=2))
            if accept:
                assert process.returncode == 0 and ['done'] in events, (events, process.stderr.read())
            else:
                assert process.returncode != 0 and any(e[0] == 'consent' for e in events), events
        finally:
            selector.close()
            if process.poll() is None:
                process.kill()
                process.wait()
    return events

command('sh', str(root / 'tests/fixtures/flatpak/build.sh'), str(fixture), 'v1')
command('flatpak', '--user', 'remote-add', '--gpg-import=' + str(fixture / 'public.gpg'),
        'fixture', str(fixture / 'repo'))
transaction('install', 'fixture', reference, accept=False)
assert 'org.outpost.Proof' not in command('flatpak', '--user', 'list', '--app', '--columns=application').splitlines()
transaction('install', 'fixture', reference)
assert any(reference in e for e in transaction('installed'))
old = command('flatpak', '--user', 'info', '--show-commit', 'org.outpost.Proof').strip()
command('sh', str(root / 'tests/fixtures/flatpak/build.sh'), str(fixture), 'v2')
transaction('update', reference)
new = command('flatpak', '--user', 'info', '--show-commit', 'org.outpost.Proof').strip()
assert old != new, 'Update did not replace the installed commit'
transaction('remove', reference)
assert not any(reference in e for e in transaction('installed'))
print('PASS offline Flatpak consent rejection, installation, update and removal')
