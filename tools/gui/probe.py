#!/usr/bin/env python3
"""Phase A live probe; run under a new dbus-run-session in a disposable Linux VM."""
import argparse
from dataclasses import asdict
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time

from memory_backend import MemoryDesktop


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--compositor', required=True)
    parser.add_argument('--artifacts', required=True)
    parser.add_argument('--zoom', type=int, choices=(100, 150), default=100)
    args = parser.parse_args()
    artifacts = Path(args.artifacts).resolve()
    artifacts.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix='outpost-headless-'))
    for name in ('home', 'runtime', 'config', 'cache', 'data'):
        (root / name).mkdir(mode=0o700)
    os.environ.update(HOME=str(root / 'home'), XDG_RUNTIME_DIR=str(root / 'runtime'),
                      XDG_CONFIG_HOME=str(root / 'config'), XDG_CACHE_HOME=str(root / 'cache'),
                      XDG_DATA_HOME=str(root / 'data'), GTK_A11Y='atspi',
                      GSETTINGS_BACKEND='memory', GDK_BACKEND='wayland',
                      GSK_RENDERER='cairo', LC_ALL='C.UTF-8')
    for key in ('DISPLAY', 'WAYLAND_DISPLAY', 'AT_SPI_BUS_ADDRESS'):
        os.environ.pop(key, None)
    config = root / 'config/outpost'
    config.mkdir()
    (config / 'preferences.conf').write_text(
        'version=1\nreduced-motion=enabled\nworkspace-count=1\n'
        'workspace.1.profile=host-access\nworkspace.1.root=blocked\n'
        f'zoom-percent={args.zoom}\nzoom-output=1280x800\n')
    result = {'status': 'failed', 'zoom': args.zoom, 'runtime': str(root),
              'coverage': 'phase-a-probe', 'started': time.time()}
    process = None
    desktop = MemoryDesktop(root / 'runtime')
    try:
        with (artifacts / 'compositor.log').open('w') as log:
            process = subprocess.Popen([args.compositor, '--test-headless', '1280x800'],
                                       stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
        def ready():
            if process.poll() is not None:
                raise RuntimeError(f'Compositor exited {process.returncode}; see compositor.log')
            # A bound socket is not readiness: startup must reach the event loop.
            try:
                return desktop.command('snapshot').startswith('v1\t')
            except (ConnectionError, FileNotFoundError):
                if process.poll() is not None:
                    raise RuntimeError(f'Compositor exited {process.returncode}; see compositor.log')
                return False
        desktop.wait(ready, 'test backend readiness', timeout=20)
        import runpy
        module = Path(__file__).resolve().parents[2] / 'tests/gui/features/applications_smoke.py'
        runpy.run_path(str(module))['test_launch_editor'](desktop)
        (artifacts / 'after-controls.json').write_text(
            json.dumps([asdict(c) for c in desktop.controls()], indent=2))
        result['status'] = 'passed'
    except Exception as error:
        result['error'] = str(error)
        raise
    finally:
        try:
            (artifacts / 'controls.json').write_text(json.dumps([asdict(c) for c in desktop.controls()], indent=2))
        except Exception as error:
            result['accessibility_error'] = str(error)
        try:
            (artifacts / 'surfaces.tsv').write_text(desktop.command('snapshot'))
            (artifacts / 'frame.png').write_bytes(desktop.capture().read_bytes())
        except Exception as error:
            result['capture_error'] = str(error)
        if process is not None:
            try:
                os.killpg(process.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait(timeout=5)
        result['duration_seconds'] = time.time() - result['started']
        (artifacts / 'result.json').write_text(json.dumps(result, indent=2))
        # Retain this probe's isolated state for diagnosis; no other paths touched.
        print(json.dumps(result), flush=True)


if __name__ == '__main__':
    main()
