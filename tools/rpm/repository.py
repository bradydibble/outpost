#!/usr/bin/env python3
"""Build a portable, unsigned two-architecture DNF repository."""
import argparse
from pathlib import Path
import shutil
import subprocess
from urllib.parse import urlsplit

ARCHES = ('aarch64', 'x86_64')


def create(packages, output, base_url, max_bytes=None):
    url = urlsplit(base_url)
    if url.scheme != 'https' or not url.netloc or url.query or url.fragment or any(c.isspace() for c in base_url):
        raise ValueError('repository URL must be an HTTPS URL without query or fragment')
    if output.exists():
        raise ValueError('output must not exist; build each repository in a fresh directory')
    selected = {}
    versions = set()
    for package in sorted(packages.rglob('*.rpm')):
        fields = subprocess.check_output([
            'rpm', '-qp', '--qf', '%{NAME}\t%{ARCH}\t%{VERSION}-%{RELEASE}\t%{SOURCEPACKAGE}', str(package)
        ], text=True).split('\t')
        name, arch, version, source = fields
        if source == '1':
            continue
        if name != 'outpost' or arch not in ARCHES or arch in selected:
            raise ValueError(f'unexpected or duplicate package: {package}')
        selected[arch] = package
        versions.add(version)
    if set(selected) != set(ARCHES) or len(versions) != 1:
        raise ValueError('require matching Outpost versions for aarch64 and x86_64')
    for arch, package in selected.items():
        directory = output / 'rocky' / '10' / arch
        (directory / 'Packages').mkdir(parents=True)
        shutil.copy2(package, directory / 'Packages' / package.name)
        subprocess.run(['createrepo_c', '--checksum', 'sha256', str(directory)], check=True)
    (output / 'outpost.repo').write_text(
        '# Unsigned development packages built from main.\n'
        '[outpost-development]\n'
        'name=Outpost development - Rocky Linux 10 - $basearch\n'
        f'baseurl={base_url.rstrip("/")}/rocky/10/$basearch/\n'
        'enabled=1\ngpgcheck=0\nrepo_gpgcheck=0\nsslverify=1\nmetadata_expire=5m\n'
    )
    (output / 'VERSION').write_text(next(iter(versions)) + '\n')
    size = sum(path.stat().st_size for path in output.rglob('*') if path.is_file())
    if max_bytes is not None and size > max_bytes:
        raise ValueError(f'repository size {size} exceeds publication budget {max_bytes}')
    print(f'Repository ready: {size} bytes')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('packages', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('base_url')
    parser.add_argument('--max-bytes', type=int)
    args = parser.parse_args()
    create(args.packages, args.output, args.base_url, args.max_bytes)
