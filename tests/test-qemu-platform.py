"""Exercise QEMU argument construction without launching a VM or touching a disk."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / 'tools/qemu/qemu-test.sh'


class PlatformTests(unittest.TestCase):
    def test_native_architecture_and_private_firmware(self):
        for arch in ('aarch64', 'x86_64'):
            for mode in ('gui', 'verify', 'prepare'):
                with self.subTest(arch=arch, mode=mode), tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    firmware = root / 'OVMF_CODE.fd'
                    firmware.write_bytes(b'code fixture')
                    (root / 'OVMF_VARS.fd').write_bytes(b'variables fixture')
                    for name, body in {
                        'uname': '#!/bin/sh\ncase "$1" in -m) echo ' + arch + ';; *) echo Linux;; esac\n',
                        'qemu-system-' + arch: '#!/bin/sh\nprintf "%s\\n" "$@" > "$ARGUMENTS"\n',
                    }.items():
                        path = root / name
                        path.write_text(body)
                        path.chmod(0o700)
                    definitions = SCRIPT.read_text().split('\ncase "${1:-test}" in')[0]
                    code = definitions + '\nrun_dir="$FIXTURE"\nstart_qemu ' + mode + ' disk seed "$FIXTURE/serial"\nwait "$qemu_pid"\n'
                    env = dict(os.environ, PATH=str(root) + ':' + os.environ['PATH'],
                               FIXTURE=directory, ARGUMENTS=str(root / 'arguments'),
                               OUTPOST_QEMU_FIRMWARE=str(firmware), OUTPOST_QEMU_ACCEL='tcg',
                               OUTPOST_QEMU_DISPLAY='none')
                    subprocess.run(['sh', '-c', code, str(SCRIPT)], env=env, check=True,
                                   capture_output=True, text=True, timeout=5)
                    args = (root / 'arguments').read_text().splitlines()
                    self.assertIn('-display', args)
                    self.assertIn('none', args)
                    if mode in ('gui', 'verify'):
                        self.assertIn('virtio-gpu-pci,xres=1280,yres=800', args)
                        if arch == 'x86_64':
                            self.assertIn('-vga', args)
                            self.assertEqual(args[args.index('-vga') + 1], 'none')
                        else:
                            self.assertNotIn('-vga', args)
                    else:
                        self.assertNotIn('-vga', args)
                        self.assertFalse(any('virtio-gpu' in arg for arg in args))
                    if arch == 'x86_64':
                        self.assertIn('q35,accel=tcg', args)
                        self.assertNotIn('-bios', args)
                        self.assertIn('if=pflash,format=raw,file=' + str(root / 'efivars.fd'), args)
                        self.assertEqual((root / 'efivars.fd').read_bytes(), b'variables fixture')
                    else:
                        self.assertIn('virt,accel=tcg,gic-version=3', args)
                        self.assertIn('-bios', args)
                        self.assertFalse((root / 'efivars.fd').exists())
                    self.assertEqual(firmware.read_bytes(), b'code fixture')
                    self.assertEqual((root / 'OVMF_VARS.fd').read_bytes(), b'variables fixture')


if __name__ == '__main__':
    unittest.main()
