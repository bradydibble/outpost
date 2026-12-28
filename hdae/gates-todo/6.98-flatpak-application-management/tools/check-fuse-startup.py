#!/usr/bin/env python3
"""Disposable Rocky VM/root only: device exposure vs trusted FUSE preparation."""
import os
from pathlib import Path
import signal
import subprocess

assert os.geteuid() == 0, 'disposable VM root required'
PROBE = '/opt/outpost-flatpak-proof/portal-probe'

def credentials():
    os.setgroups([1000])
    os.setresgid(1000, 0, 0)
    os.setresuid(1000, 0, 0)

env = dict(os.environ, HOME='/home/outpost', XDG_RUNTIME_DIR='/run/user/1000')
for profile in ('sandboxed', 'ephemeral'):
    for root in ('blocked', 'allowed'):
        for mode in ('disabled', 'device-only', 'trusted-startup'):
            process = subprocess.Popen([PROBE, profile, '35', mode, root], env=env,
                preexec_fn=credentials, start_new_session=True,
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            try:
                output, _ = process.communicate(timeout=20)
            finally:
                if process.poll() is None:
                    os.killpg(process.pid, signal.SIGKILL)
                    process.wait(timeout=5)
            expected_success = mode == 'trusted-startup'
            assert (process.returncode == 0) == expected_success, output
            if expected_success:
                assert 'PASS prepared mount usable' in output, output
                if root == 'blocked':
                    assert 'NoNewPrivs:\t1' in output, output
                assert not Path('/run/user/1000/doc').exists(), 'mount leaked onto host'
            else:
                assert 'portal exited' in output, output
                assert ('Operation not permitted' in output if mode == 'device-only'
                        else 'device not found' in output), output
            print(f'PASS profile={profile} root={root} mode={mode} '
                  f'expected_mount={expected_success}', flush=True)
            for line in output.splitlines():
                if any(term in line for term in ('fuse:', 'fusermount', 'NoNewPrivs:', 'CapEff:', 'PASS prepared')):
                    print('  ' + line, flush=True)
