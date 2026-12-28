#!/usr/bin/env python3
"""Disposable VM/root only; two concurrent Workspaces, then fresh restart."""
import os
from pathlib import Path
import signal
import subprocess

assert os.geteuid() == 0
assert Path('/home/outpost/host-only.txt').read_text() == 'host sentinel\n'
def credentials():
    os.setgroups([1000])
    os.setresgid(1000, 0, 0)
    os.setresuid(1000, 0, 0)
for profile in ('sandboxed', 'ephemeral'):
    for attempt in (1, 2):
        processes = []
        try:
            for workspace in (41, 42):
                processes.append(subprocess.Popen(
                    ['/opt/outpost-flatpak-proof/portal-probe', profile, str(workspace), 'direct-home'],
                    env=dict(os.environ, HOME='/home/outpost', XDG_RUNTIME_DIR='/run/user/1000'),
                    preexec_fn=credentials, start_new_session=True,
                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True))
            for p in processes:
                out, _ = p.communicate(timeout=45)
                assert p.returncode == 0, out
                print(out, end='', flush=True)
            assert not Path('/home/outpost/direct-input.txt').exists()
            assert Path('/home/outpost/host-only.txt').read_text() == 'host sentinel\n'
            print(f'PASS profile={profile} attempt={attempt}: concurrent homes, clean restart, host unchanged', flush=True)
        finally:
            for p in processes:
                if p.poll() is None: os.killpg(p.pid, signal.SIGKILL)
                p.wait(timeout=5)
