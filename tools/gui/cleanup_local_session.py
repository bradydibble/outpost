#!/usr/bin/env python3
"""Terminate only the authenticated test session recorded by OLM, never SSH."""
import json
import os
from pathlib import Path
import pwd
import subprocess
import sys


def terminate_owned_session(record_path=Path('/run/outpost/active-session-v1')):
    if not record_path.exists():
        return None
    record = dict(line.split('=', 1) for line in record_path.read_text().splitlines() if '=' in line)
    uid = pwd.getpwnam('outpost').pw_uid
    assert int(record['uid']) == uid and uid != 0, 'Unexpected session owner'
    pid = int(record['pid'])
    try:
        fields = Path(f'/proc/{pid}/stat').read_text().rsplit(') ', 1)[1].split()
    except FileNotFoundError:
        return None
    assert int(fields[19]) == int(record['start_time']), 'Session PID was reused'
    environment = Path(f'/proc/{pid}/environ').read_bytes().split(bytes([0]))
    session_id = next(item.split(b'=', 1)[1].decode() for item in environment
                      if item.startswith(b'XDG_SESSION_ID='))
    output = subprocess.run(['loginctl', 'show-session', session_id,
                             '-p', 'User', '-p', 'Service', '-p', 'Type'],
                            check=True, text=True, capture_output=True, timeout=10).stdout
    properties = dict(line.split('=', 1) for line in output.splitlines() if '=' in line)
    assert properties == {'User': str(uid), 'Service': 'outpost', 'Type': 'wayland'}, properties
    # Explicitly kill the verified disposable scope: terminate-session alone can
    # leave an abandoned scope alive when KillUserProcesses is disabled.
    subprocess.run(['loginctl', 'kill-session', '--signal=KILL', session_id],
                   check=True, timeout=20)
    # Killing the scope can remove the session before this request arrives.
    # The scope kill above must succeed; a now-absent session is already clean.
    subprocess.run(['loginctl', 'terminate-session', session_id], check=False,
                   capture_output=True, timeout=20)
    return session_id


def main():
    if os.geteuid() != 0 or os.environ.get('OUTPOST_TEST_DISPOSABLE') != 'yes':
        raise RuntimeError('Requires root in the explicitly disposable test environment')
    report = {'status': 'failed'}
    try:
        report['session'] = terminate_owned_session()
        report['status'] = 'passed'
    except Exception as error:
        report['error'] = str(error)
    Path(sys.argv[1], 'session-cleanup.json').write_text(json.dumps(report, indent=2))
    return 0 if report['status'] == 'passed' else 1


if __name__ == '__main__':
    raise SystemExit(main())
