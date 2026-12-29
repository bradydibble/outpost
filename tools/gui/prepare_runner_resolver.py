#!/usr/bin/env python3
"""Expose the disposable runner's actual upstream DNS to private net namespaces.

A loopback systemd-resolved stub is not reachable from another network namespace.
Never invent a public resolver or weaken the network broker's validation.
"""
import ipaddress
import os
from pathlib import Path


def usable(contents):
    for line in contents.splitlines():
        fields = line.split()
        if len(fields) != 2 or fields[0] != 'nameserver':
            continue
        try:
            address = ipaddress.IPv4Address(fields[1])
        except ipaddress.AddressValueError:
            continue
        if not (address.is_unspecified or address.is_loopback or address.is_multicast
                or str(address) == '255.255.255.255'):
            return True
    return False


def prepare(root):
    current = root / 'etc/resolv.conf'
    if usable(current.read_text()):
        return False
    upstream = root / 'run/systemd/resolve/resolv.conf'
    if not upstream.is_file() or not usable(upstream.read_text()):
        raise RuntimeError('No usable upstream IPv4 DNS for isolated Workspace tests')
    backup = root / 'run/outpost-original-resolv.conf'
    if not backup.exists():
        backup.write_text(current.read_text())
        backup.chmod(0o600)
    # Retain resolved's dynamic upstream updates without following its stub link.
    replacement = current.with_name('resolv.conf.outpost-test')
    replacement.symlink_to(upstream)
    replacement.replace(current)
    return True


if __name__ == '__main__':
    if os.geteuid() != 0 or os.environ.get('OUTPOST_TEST_DISPOSABLE') != 'yes':
        raise SystemExit('Requires root in an explicitly disposable runner')
    print('Using runner upstream DNS' if prepare(Path('/')) else 'Runner DNS already usable')
