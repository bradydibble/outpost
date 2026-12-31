#!/usr/bin/env python3
"""Exercise real RPM metadata and DNF installs/upgrades in disposable roots.

Run as root on Rocky 10 with rpm-build, createrepo_c and python3 installed.
The small fixture packages contain only a marker file, not the Outpost runtime.
"""
import functools
import http.server
import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import unittest

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('repository', ROOT / 'tools/rpm/repository.py')
repository = importlib.util.module_from_spec(spec)
spec.loader.exec_module(repository)


def run(*args):
    return subprocess.check_output(args, text=True, stderr=subprocess.STDOUT)


class RepositoryTest(unittest.TestCase):
    def test_dnf_install_upgrade_and_incomplete_build(self):
        with tempfile.TemporaryDirectory(prefix='outpost-repository-test-') as temporary:
            work = Path(temporary)
            for number in (10, 11):
                packages = work / str(number)
                packages.mkdir()
                for arch in repository.ARCHES:
                    top = work / f'build-{number}-{arch}'
                    top.mkdir()
                    prefix = '/usr/local/bin' if number == 10 else '/usr/bin'
                    fixture = top / 'fixture.spec'
                    fixture.write_text(f'''Name: outpost
Version: 0.1.0
Release: 0.2.{number}.1.gitabcdef.el10
Summary: Repository test fixture only
License: Apache-2.0
%description
Small package to test metadata and DNF upgrade ordering.
%install
mkdir -p %{{buildroot}}/usr/share/outpost-poc
printf '{number}' > %{{buildroot}}/usr/share/outpost-poc/version
mkdir -p %{{buildroot}}{prefix}
printf 'fixture' > %{{buildroot}}{prefix}/outpost-fixture
%files
/usr/share/outpost-poc/version
{prefix}/outpost-fixture
''')
                    run('rpmbuild', '-ba', '--target', arch, '--define', f'_topdir {top}', str(fixture))
                    for package in top.rglob('*.rpm'):
                        (packages / package.name).write_bytes(package.read_bytes())
            old = work / 'old'
            new = work / 'new'
            repository.create(work / '10', old, 'https://example.invalid/outpost/repo')
            repository.create(work / '11', new, 'https://example.invalid/outpost/repo')
            config = (new / 'outpost.repo').read_text()
            self.assertIn('gpgcheck=0\nrepo_gpgcheck=0\nsslverify=1', config)
            self.assertIn('baseurl=https://example.invalid/outpost/repo/rocky/10/$basearch/', config)
            server = http.server.ThreadingHTTPServer(
                ('127.0.0.1', 0), functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(work)))
            worker = threading.Thread(target=server.serve_forever, daemon=True)
            worker.start()
            try:
                for arch in repository.ARCHES:
                    installroot = work / f'root-{arch}'
                    common = ['dnf', '-y', '--nogpgcheck', '--releasever=10', f'--forcearch={arch}',
                              f'--installroot={installroot}', '--disablerepo=*', '--setopt=install_weak_deps=False']
                    for location, operation, expected in [('old', 'install', '10'), ('new', 'upgrade', '11')]:
                        url = f'http://127.0.0.1:{server.server_port}/{location}/rocky/10/{arch}'
                        run(*common, f'--repofrompath=poc-{location},{url}', operation, 'outpost')
                        self.assertEqual((installroot / 'usr/share/outpost-poc/version').read_text(), expected)
                        installed = 'usr/local/bin' if expected == '10' else 'usr/bin'
                        self.assertTrue((installroot / installed / 'outpost-fixture').exists())
                        if expected == '11':
                            self.assertFalse((installroot / 'usr/local/bin/outpost-fixture').exists())
                        self.assertEqual(run('rpm', '--root', str(installroot), '-q', '--qf', '%{ARCH}', 'outpost'), arch)
            finally:
                server.shutdown()
                server.server_close()
                worker.join()
            # Never expose a repository with a missing architecture or mixed builds.
            incomplete = work / 'incomplete'
            incomplete.mkdir()
            first = next((work / '10').glob('*.aarch64.rpm'))
            (incomplete / first.name).write_bytes(first.read_bytes())
            with self.assertRaises(ValueError):
                repository.create(incomplete, work / 'rejected', 'https://example.invalid')
            self.assertFalse((work / 'rejected').exists())
            second = next((work / '11').glob('*.x86_64.rpm'))
            (incomplete / second.name).write_bytes(second.read_bytes())
            with self.assertRaises(ValueError):
                repository.create(incomplete, work / 'rejected', 'https://example.invalid')
            with self.assertRaisesRegex(ValueError, 'exceeds publication budget'):
                repository.create(work / '11', work / 'oversize', 'https://example.invalid', max_bytes=1)
            with self.assertRaises(ValueError):
                repository.create(work / '11', new, 'https://example.invalid')
            with self.assertRaises(ValueError):
                repository.create(work / '11', work / 'rejected', 'http://example.invalid')


if __name__ == '__main__':
    if os.geteuid() != 0:
        raise SystemExit('Run inside a disposable Rocky container/VM as root; DNF uses temporary installroots.')
    unittest.main()
