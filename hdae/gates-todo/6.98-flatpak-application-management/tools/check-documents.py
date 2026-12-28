#!/usr/bin/env python3
"""In-Workspace client for portal-probe; never run directly on the host."""
import json
import os
from pathlib import Path
import subprocess
import sys

workspace = int(sys.argv[1])
status = Path('/proc/self/status').read_text()
assert 'NoNewPrivs:\t1' in status
assert 'CapEff:\t0000000000000000' in status
assert not Path('/dev/fuse').exists()
assert not Path('/home/outpost/host-only.txt').exists()
source = Path(f'/home/outpost/document-{workspace}.txt')
assert not source.exists(), 'ephemeral document resurrected'
source.write_text(f'workspace-{workspace}\n')
def call(*args, success=True):
    p = subprocess.run(args, capture_output=True, text=True, timeout=15)
    if success and p.returncode:
        raise AssertionError(f'{args}: {p.returncode}\n{p.stdout}\n{p.stderr}')
    return p
export = call('flatpak', 'document-export', '--app=org.outpost.Proof', str(source)).stdout.strip()
assert export.startswith('/run/user/1000/doc/'), export
# GetMountPoint readiness also confirms the D-Bus name is owned, not just FUSE.
result = call('flatpak', 'run', '--user', 'org.outpost.Proof', 'read', export)
assert f'document=workspace-{workspace}' in result.stdout, result.stdout
print('EXPORTED ' + json.dumps({'workspace':workspace, 'path':export}), flush=True)
peer = json.loads(sys.stdin.readline())
assert peer['workspace'] != workspace
assert not Path(peer['path']).exists(), 'other Workspace export visible'
assert call('flatpak', 'run', '--user', 'org.outpost.Proof', 'read', peer['path'], success=False).returncode != 0
call('flatpak', 'document-unexport', str(source))
assert call('flatpak', 'run', '--user', 'org.outpost.Proof', 'read', export, success=False).returncode != 0
assert not Path('/dev/fuse').exists()
print(f'PASS workspace={workspace}: granted read, cross-Workspace denial, revoke, NNP, no fuse device', flush=True)
