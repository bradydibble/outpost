"""Runs only when typed into the test Workspace's Terminal; no namespace entry."""
import errno
import json
import os
from pathlib import Path
import socket
import ast
import subprocess
import sys

# Opening without O_TRUNC/O_CREAT and never writing tests the permission boundary
# without changing account, configuration, or package files.
def system_paths():
    result = {}
    for name, path in [('accounts', '/etc/passwd'), ('configuration', '/etc/hostname'),
                       ('packages', '/usr/bin/true')]:
        try:
            fd = os.open(path, os.O_WRONLY)
            os.close(fd)
            result[name] = 0
        except OSError as error:
            result[name] = error.errno
    return result

if sys.argv[1:] == ['root']:
    assert os.geteuid() == 0
    print(json.dumps(system_paths()))
    raise SystemExit(0)

fixture = Path(__file__).resolve().parent
config = json.loads((fixture / 'config.json').read_text())
assert os.geteuid() == config['uid'], 'Probe must start as the ordinary Workspace user'
result = {'token': config['token'], 'uid': os.getuid(),
          'namespaces': {name: os.readlink('/proc/self/ns/' + name) for name in ('mnt', 'pid', 'net')},
          'read': (fixture / 'input.txt').read_text()}
try:
    (fixture / 'written.txt').write_text(config['token'])
    result['write_errno'] = 0
except OSError as error:
    result['write_errno'] = error.errno
if config.get('capabilities'):
    sudo = subprocess.run(['sudo', '-n', 'python3', str(Path(__file__).resolve()), 'root'],
                          capture_output=True, text=True, timeout=10)
    result['sudo_status'] = sudo.returncode
    result['system_paths'] = json.loads(sudo.stdout) if sudo.returncode == 0 else None
    result['system_bus_address'] = os.environ.get('DBUS_SYSTEM_BUS_ADDRESS', '')
    if result['system_bus_address'] == 'unix:path=/run/outpost/system-bus':
        # Exercise the GIO client used by Outpost. The sd-bus CLI reported
        # transport errors in this private-PID fixture while GIO succeeded.
        bus = subprocess.run(['gdbus', 'call', '--address', result['system_bus_address'],
                              '--dest', 'org.freedesktop.DBus',
                              '--object-path', '/org/freedesktop/DBus',
                              '--method', 'org.freedesktop.DBus.ListNames'],
                             capture_output=True, text=True, timeout=10)
        result['proxy_status'] = bus.returncode
        result['proxy_names'] = ast.literal_eval(bus.stdout)[0] if bus.returncode == 0 else []
        result['proxy_error'] = bus.stderr
    result['upstream_bus'] = {}
    for path in ('/run/dbus/system_bus_socket', '/run/outpost/system-bus-upstream'):
        try:
            with socket.socket(socket.AF_UNIX) as bus:
                bus.connect(path)
            result['upstream_bus'][path] = True
        except OSError:
            result['upstream_bus'][path] = False
    result['devices'] = {}
    for name, path in config['devices'].items():
        try:
            fd = os.open(path, os.O_RDWR)
            os.close(fd)
            result['devices'][name] = 0
        except OSError as error:
            result['devices'][name] = error.errno
    result['document_mount'] = any(f' /run/user/{os.geteuid()}/doc ' in row and 'fuse' in row
                                   for row in Path('/proc/self/mountinfo').read_text().splitlines())
    try:
        with socket.create_connection(tuple(config['endpoint']), timeout=3) as connection:
            result['network'] = connection.recv(128).decode() == config['token']
    except OSError:
        result['network'] = False
report = Path('/tmp/outpost-probe-' + config['token'] + '.json')
temporary = report.with_suffix('.tmp')
temporary.write_text(json.dumps(result))
temporary.replace(report)
print('Workspace probe complete', flush=True)
