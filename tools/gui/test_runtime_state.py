"""Published runtime records may disappear while a Workspace closes."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from runtime_state import read_records


class RuntimeStateTests(unittest.TestCase):
    def test_ignores_atomic_write_temporaries_and_removed_records(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            prefix = 'outpost-windows-v2-'
            for name in ('1', '2', '3.tmp', 'invalid'):
                (root / (prefix + name)).write_text(name)
            read = Path.read_text
            def racing_read(path):
                if path.name == prefix + '2':
                    path.unlink()
                return read(path)
            with patch.object(Path, 'read_text', racing_read):
                self.assertEqual(read_records(root, prefix), {prefix + '1': '1'})

    def test_permission_failures_are_not_hidden(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'outpost-workspace-policy-v1-1').write_text('workspace=1')
            with patch.object(Path, 'read_text', side_effect=PermissionError):
                with self.assertRaises(PermissionError):
                    read_records(root, 'outpost-workspace-policy-v1-')
