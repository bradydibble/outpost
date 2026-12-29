#!/usr/bin/env python3
"""Install regular staged files without changing existing directory metadata."""
import os
from pathlib import Path
import shutil
import stat
import sys


def install(stage, destination):
    assert stage.is_dir() and destination.is_dir()
    for source in sorted(stage.rglob('*')):
        target = destination / source.relative_to(stage)
        if source.is_symlink():
            raise ValueError('Unexpected staged symlink: ' + str(source))
        if source.is_dir():
            target.mkdir(mode=stat.S_IMODE(source.stat().st_mode), exist_ok=True)
        elif source.is_file():
            shutil.copyfile(source, target)
            os.chown(target, os.geteuid(), os.getegid())
            shutil.copystat(source, target)
        else:
            raise ValueError('Unexpected staged special file: ' + str(source))


if __name__ == '__main__':
    install(Path(sys.argv[1]), Path(sys.argv[2]))
