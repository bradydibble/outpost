#!/usr/bin/env python3
"""Runs inside a disposable root-blocked Workspace; no portal/bus is started."""
import os
from pathlib import Path
import subprocess
import sys

workspace = sys.argv[1]
home = Path('/home/outpost')
assert os.geteuid() == 1000
status = Path('/proc/self/status').read_text()
assert 'NoNewPrivs:\t1' in status and 'CapEff:\t0000000000000000' in status
assert not Path('/dev/fuse').exists()
assert not Path('/run/user/1000/doc').exists()
assert not (home/'host-only.txt').exists()
assert not (home/'direct-input.txt').exists(), 'old private home survived'
(home/'direct-input.txt').write_text(f'workspace-{workspace}\n')

def run(args, success=True):
    p = subprocess.run(['flatpak', 'run', '--user', *args], capture_output=True,
                       text=True, timeout=15)
    if success:
        assert p.returncode == 0, p.stdout + p.stderr
    else:
        assert p.returncode == 5, p.stdout + p.stderr
    return p.stdout

app = 'org.outpost.Proof'
# Negative control: application cannot read this path without the home grant.
run([app, 'read', str(home/'direct-input.txt')], success=False)
assert run(['--filesystem=home', app, 'read', str(home/'direct-input.txt')]).strip() == f'document=workspace-{workspace}'
print(run(['--filesystem=home', app, 'home-io', str(home/'app-created'), workspace]), end='')
# Granting the visible home cannot restore the original host home.
run(['--filesystem=home', app, 'read', str(home/'host-only.txt')], success=False)
assert not (home/'app-created').exists()
assert not Path('/run/user/1000/doc').exists()
assert not Path('/run/user/1000/bus').exists()
for proc in Path('/proc').glob('[0-9]*'):
    try:
        name = (proc/'comm').read_text().strip()
    except (FileNotFoundError, ProcessLookupError):
        continue
    assert not name.startswith('xdg-document'), 'document portal unexpectedly running'
print(f'PASS workspace={workspace}: explicit home grant, no portal/FUSE, host home hidden', flush=True)
