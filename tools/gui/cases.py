"""Small Python feature-module loader; no implicit skips or empty green suites."""
from pathlib import Path
import runpy
import time
import xml.etree.ElementTree as ET


def discover(root, backend):
    cases = {}
    for path in sorted(Path(root).rglob('*.py')):
        if path.name.startswith('_'):
            continue
        namespace = runpy.run_path(str(path))
        if namespace.get('BACKEND') != backend:
            continue
        for name, function in sorted(namespace.items()):
            if name.startswith('test_') and callable(function):
                key = str(path.relative_to(root).with_suffix('')) + '::' + name
                cases[key] = function
    return cases


def select(cases, requested):
    selected = {key: fn for key, fn in cases.items()
                if not requested or any(key == item or key.split('::')[0] == item for item in requested)}
    for item in requested:
        if not any(key == item or key.split('::')[0] == item for key in selected):
            raise ValueError('Unknown GUI case/module: ' + item)
    if not selected:
        raise ValueError('No GUI cases selected')
    return selected


def execute(cases, desktop, report):
    report['cases'] = []
    for name, function in cases.items():
        result = {'name': name, 'status': 'failed'}
        report['cases'].append(result)
        if desktop is not None:
            desktop.case_name = name
        print('START ' + name, flush=True)
        started = time.monotonic()
        try:
            function(desktop, report)
            result['status'] = 'passed'
        except Exception as error:
            result['error'] = str(error)
            raise
        finally:
            result['duration_seconds'] = time.monotonic() - started
            print(f"{result['status'].upper()} {name} ({result['duration_seconds']:.2f}s)", flush=True)


def junit(report, path):
    cases = list(report.get('cases', []))
    if report['status'] != 'passed' and not any(c['status'] != 'passed' for c in cases):
        cases.append({'name': 'harness', 'status': 'failed',
                      'error': report.get('error', report.get('evidence_error', 'Harness failed'))})
    suite = ET.Element('testsuite', name=report['coverage'], tests=str(len(cases)),
                       failures=str(sum(c['status'] != 'passed' for c in cases)))
    for case in cases:
        node = ET.SubElement(suite, 'testcase', name=case['name'],
                             time=str(case.get('duration_seconds', 0)))
        if case['status'] != 'passed':
            ET.SubElement(node, 'failure', message=case.get('error', 'Failed'))
    ET.ElementTree(suite).write(path, encoding='utf-8', xml_declaration=True)
