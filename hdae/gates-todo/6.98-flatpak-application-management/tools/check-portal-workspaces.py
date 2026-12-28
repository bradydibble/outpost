#!/usr/bin/env python3
"""Disposable VM/root only. Two concurrent domains using production isolation.

Feasibility evidence, not production supervisor/graphical integration. Fixed paths
and UID are deliberate fixture constraints. No installed setuid executable.
"""
import json
import os
from pathlib import Path
import selectors
import subprocess
import sys
import time

assert os.geteuid() == 0, 'disposable VM root required'
def credentials():
    os.setgroups([1000])
    os.setresgid(1000, 0, 0)
    os.setresuid(1000, 0, 0)
env = dict(os.environ, HOME='/home/outpost', XDG_RUNTIME_DIR='/run/user/1000')
env.pop('DBUS_SESSION_BUS_ADDRESS', None)
for profile in ('sandboxed', 'ephemeral'):
    for attempt in (1, 2):
        processes = []
        try:
            for workspace in (31, 32):
                p = subprocess.Popen(['/opt/outpost-flatpak-proof/portal-probe', profile, str(workspace)], env=env,
                    preexec_fn=credentials, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
                processes.append(p)
            selector = selectors.DefaultSelector()
            for i, p in enumerate(processes): selector.register(p.stdout, selectors.EVENT_READ, i)
            exported = {}
            deadline = time.monotonic() + 30
            while len(exported) < 2:
                assert time.monotonic() < deadline, 'export timeout'
                for key, _ in selector.select(1):
                    line = key.fileobj.readline()
                    assert line, 'probe exited before export'
                    print(line, end='', flush=True)
                    if line.startswith('EXPORTED '):
                        exported[key.data] = json.loads(line.removeprefix('EXPORTED '))
                        selector.unregister(key.fileobj)
            selector.close()
            for i, p in enumerate(processes):
                p.stdin.write(json.dumps(exported[1-i])+'\n'); p.stdin.flush()
            for p in processes:
                out, _ = p.communicate(timeout=25)
                print(out, end='', flush=True)
                assert p.returncode == 0, f'probe exit={p.returncode}'
            for item in exported.values(): assert not Path(item['path']).exists(), 'export leaked to host'
            print(f'PASS profile={profile} attempt={attempt}: concurrent domains and fresh restart', flush=True)
        finally:
            for p in processes:
                if p.poll() is None: p.kill()
                p.wait(timeout=5)
