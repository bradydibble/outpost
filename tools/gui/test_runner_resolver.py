import tempfile
import unittest
from pathlib import Path
from prepare_runner_resolver import prepare, usable


class ResolverTests(unittest.TestCase):
    def test_matches_broker_requirements(self):
        for contents in ('nameserver 127.0.0.53', 'nameserver ::1', 'nameserver 0.0.0.0',
                         'nameserver 224.0.0.1', 'nameserver 255.255.255.255', 'garbage'):
            self.assertFalse(usable(contents))
        self.assertTrue(usable('nameserver 10.0.0.2'))

    def test_existing_dns_is_preserved_and_stub_requires_real_upstream(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'etc').mkdir()
            upstream = root / 'run/systemd/resolve/resolv.conf'
            upstream.parent.mkdir(parents=True)
            current = root / 'etc/resolv.conf'
            current.write_text('nameserver 10.0.0.2\n')
            self.assertFalse(prepare(root))
            current.write_text('nameserver 127.0.0.53\n')
            with self.assertRaisesRegex(RuntimeError, 'No usable upstream'):
                prepare(root)
            self.assertFalse(current.is_symlink())
            upstream.write_text('nameserver 10.0.0.3\n')
            self.assertTrue(prepare(root))
            self.assertEqual(current.resolve(), upstream.resolve())
            self.assertFalse(prepare(root))
            self.assertEqual((root / 'run/outpost-original-resolv.conf').read_text(),
                             'nameserver 127.0.0.53\n')
