"""Unit tests for runner truthfulness, not GUI coverage."""
import tempfile
import unittest
from pathlib import Path
import xml.etree.ElementTree as ET
import cases


class CaseTests(unittest.TestCase):
    def test_selection_rejects_unknown_and_empty(self):
        with self.assertRaises(ValueError):
            cases.select({}, [])
        with self.assertRaises(ValueError):
            cases.select({'features/a::test_one': lambda *_: None}, ['missing'])

    def test_module_and_exact_case_selection(self):
        inventory = {'features/a::test_one': None, 'features/a::test_two': None,
                     'features/b::test_one': None}
        self.assertEqual(len(cases.select(inventory, ['features/a'])), 2)
        self.assertEqual(len(cases.select(inventory, ['features/a::test_one'])), 1)

    def test_discovery_requires_matching_backend(self):
        with tempfile.TemporaryDirectory() as directory:
            Path(directory, 'one.py').write_text('BACKEND="system"\ndef test_one(*args): pass\n')
            Path(directory, 'two.py').write_text('BACKEND="headless"\ndef test_two(*args): pass\n')
            self.assertEqual(list(cases.discover(directory, 'system')), ['one::test_one'])

    def test_failure_is_recorded_and_stops_dependent_cases(self):
        calls = []
        def fail(*_):
            raise AssertionError('visible result missing')
        report = {}
        with self.assertRaises(AssertionError):
            cases.execute({'one': fail, 'two': lambda *_: calls.append(1)}, None, report)
        self.assertEqual(calls, [])
        self.assertEqual(report['cases'][0]['status'], 'failed')
        self.assertIn('visible result missing', report['cases'][0]['error'])

    def test_evidence_failure_cannot_produce_green_junit(self):
        report = {'status': 'failed', 'coverage': 'system', 'evidence_error': 'disk full',
                  'cases': [{'name': 'one', 'status': 'passed'}]}
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory, 'junit.xml')
            cases.junit(report, path)
            root = ET.parse(path).getroot()
            self.assertEqual(root.attrib['failures'], '1')
            self.assertEqual(root.attrib['tests'], '2')


if __name__ == '__main__':
    unittest.main()
