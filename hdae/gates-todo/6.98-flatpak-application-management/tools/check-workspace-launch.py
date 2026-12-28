#!/usr/bin/env python3
"""Disposable VM/root only: use the unchanged debug Workspace launcher isolation.

Not a compositor/Wayland integration test. Its test-supervisor hook runs Flatpak
instead, so this discriminates namespace/storage feasibility before UI integration.
"""
import os
from pathlib import Path
import socket
import subprocess
import sys

if os.geteuid() != 0:
    sys.exit("run only as root in the disposable VM")
launcher = str(Path(sys.argv[1]).resolve())
profile = sys.argv[2]
if profile not in ("host-access", "sandboxed", "ephemeral"):
    sys.exit("invalid profile")
# Mirror the launcher's real UID / effective root credential setup without
# installing a setuid executable. This child is discarded after the probe.
control, peer = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
ready, ready_peer = socket.socketpair()
env = dict(os.environ, HOME="/home/outpost", XDG_RUNTIME_DIR="/run/user/1000",
           OUTPOST_WORKSPACE_CONTROL_FD=str(control.fileno()),
           OUTPOST_WORKSPACE_READY_FD=str(ready.fileno()),
           OUTPOST_TEST_WORKSPACE_SUPERVISOR="/opt/outpost-flatpak-proof/run.sh",
           OUTPOST_WORKSPACE_POLICY=f"version=3\nworkspace=31\nprofile={profile}\nroot=blocked\nnetwork=disabled\ndisabled-capabilities=none\n")
env.pop("DBUS_SESSION_BUS_ADDRESS", None)
def credentials():
    os.setgroups([1000])
    os.setresgid(1000, 0, 0)
    os.setresuid(1000, 0, 0)
p = subprocess.run([launcher], env=env, pass_fds=(control.fileno(), ready.fileno()),
                   preexec_fn=credentials, timeout=30, capture_output=True, text=True)
print(f"profile={profile} exit={p.returncode}\n{p.stdout}{p.stderr}", flush=True)
sys.exit(p.returncode)
