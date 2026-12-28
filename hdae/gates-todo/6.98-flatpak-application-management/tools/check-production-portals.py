#!/usr/bin/env python3
"""Disposable root VM only. Actual launcher/supervisor with their debug test hook."""
import os
from pathlib import Path
import signal
import socket
import subprocess as sp
import time

assert os.geteuid() == 0
root = Path('/opt/outpost-flatpak-proof')
base = dict(os.environ, HOME='/home/outpost', XDG_RUNTIME_DIR='/run/user/1000',
            OUTPOST_WAYLAND_DISPLAY='portal-production')
base.pop('FLATPAK_USER_DIR', None)
base.pop('XDG_DATA_HOME', None)

def credentials():
    os.setgroups([1000]); os.setresgid(1000, 0, 0); os.setresuid(1000, 0, 0)

def user():
    os.setgroups([]); os.setresgid(1000, 1000, 1000); os.setresuid(1000, 1000, 1000)

def descendants(pid):
    found = []
    pending = [pid]
    while pending:
        parent = pending.pop()
        try:
            children = [int(p) for p in Path(f'/proc/{parent}/task/{parent}/children').read_text().split()]
        except FileNotFoundError:
            continue
        found.extend(children); pending.extend(children)
    return found

def start(profile, target, denied=False):
    control, child_control = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
    ready, child_ready = socket.socketpair()
    env = dict(base, OUTPOST_WORKSPACE_CONTROL_FD=str(child_control.fileno()),
               OUTPOST_WORKSPACE_READY_FD=str(child_ready.fileno()),
               OUTPOST_TEST_WORKSPACE_SUPERVISOR=str(root/target),
               OUTPOST_WORKSPACE_POLICY=f'version=3\nworkspace=45\nprofile={profile}\nroot=blocked\nnetwork=disabled\ndisabled-capabilities={"fuse" if denied else "none"}\n')
    p = sp.Popen([str(root/'launcher')], env=env, preexec_fn=credentials,
                 pass_fds=(child_control.fileno(), child_ready.fileno()),
                 stdout=sp.PIPE, stderr=sp.STDOUT, text=True, start_new_session=True)
    child_control.close(); child_ready.close()
    return p, control, ready

def finish(p, control, ready, expected=True):
    try:
        out, _ = p.communicate(timeout=75)
        print(out, end='', flush=True)
        assert (p.returncode == 0) == expected, p.returncode
    finally:
        control.close(); ready.close()
        if p.poll() is None:
            os.killpg(p.pid, signal.SIGKILL); p.wait(timeout=5)

(root/'check-gui').write_text('#!/usr/bin/python3\nimport runpy,sys\nsys.argv=["check", "45"]\nrunpy.run_path("/opt/outpost-flatpak-proof/check-real-home.py",run_name="__main__")\n')
(root/'check-denial').write_text('''#!/usr/bin/python3
from pathlib import Path
assert not Path('/dev/fuse').exists()
assert not Path('/run/user/1000/doc').exists()
assert Path('/run/user/1000/bus').exists()
s=Path('/proc/self/status').read_text()
assert 'NoNewPrivs:\\t1' in s and 'CapEff:\\t0000000000000000' in s
print('PASS production FUSE denial: no device/document mount; private bus; root blocked', flush=True)
''')
for name in ('check-gui', 'check-denial'):
    (root/name).chmod(0o755)

store_marker = Path('/home/outpost/.local/share/flatpak/.outpost-host-store-marker')
assert not store_marker.exists()
store_marker.write_text('host installation only')
weston_log = (root/'weston.log').open('w')
weston = sp.Popen(['weston', '--backend=headless', '--renderer=pixman',
                   '--socket=portal-production', '--idle-time=0'],
                  env=base, preexec_fn=user, stdout=weston_log, stderr=sp.STDOUT)
try:
    for _ in range(100):
        if Path('/run/user/1000/portal-production').exists(): break
        assert weston.poll() is None
        time.sleep(.05)
    else: raise AssertionError('Weston socket missing')
    for profile in ('sandboxed', 'ephemeral'):
        print('CASE production GUI', profile, flush=True)
        finish(*start(profile, 'check-gui'))
        print('CASE capability denial', profile, flush=True)
        finish(*start(profile, 'check-denial', True))
        print('CASE normal shutdown', profile, flush=True)
        p, control, ready = start(profile, 'supervisor')
        ready.settimeout(15)
        if ready.recv(64) != b'ready\n':
            finish(p, control, ready)
            raise AssertionError('supervisor readiness absent')
        children = descendants(p.pid)
        control.send(b'v2 shutdown')
        finish(p, control, ready)
        assert all(not Path(f'/proc/{pid}').exists() for pid in children)
        print('PASS normal shutdown removes every scoped service', flush=True)
        print('CASE supervised service failure', profile, flush=True)
        p, control, ready = start(profile, 'supervisor')
        ready.settimeout(15)
        message = ready.recv(64)
        if message != b'ready\n':
            finish(p, control, ready)
            raise AssertionError(f'unexpected readiness: {message!r}')
        children = descendants(p.pid)
        bus = next(pid for pid in children if Path(f'/proc/{pid}/comm').read_text().strip() == 'dbus-daemon')
        os.kill(bus, signal.SIGTERM)
        finish(p, control, ready, expected=False)
        assert all(not Path(f'/proc/{pid}').exists() for pid in children)
        print('PASS supervisor detects service exit and tears down the domain', flush=True)
    binary = Path('/usr/libexec/xdg-document-portal')
    hidden = binary.with_name('xdg-document-portal.test-hidden')
    assert not hidden.exists()
    binary.rename(hidden)
    try:
        print('CASE missing document executable', flush=True)
        finish(*start('sandboxed', 'check-gui'), expected=False)
        print('PASS startup fails before application readiness', flush=True)
    finally:
        hidden.rename(binary)
finally:
    weston.terminate()
    try: weston.wait(timeout=5)
    except sp.TimeoutExpired: weston.kill(); weston.wait()
    weston_log.close()
    store_marker.unlink(missing_ok=True)
