"""The observer transport must reuse workers and fail closed on bad responses."""
import sys
import unittest
from observer import Observer


class ObserverTests(unittest.TestCase):
    def worker(self, source):
        worker = Observer([sys.executable, '-u', '-c', source])
        self.addCleanup(worker.close)
        return worker

    def test_fresh_requests_reuse_process(self):
        worker = self.worker("import sys,json,os\nfor line in sys.stdin: print(json.dumps({'rows':[os.getpid(),json.loads(line)]}), flush=True)")
        first = worker.query(['frame', 'Editor'])
        second = worker.query(['editor-text'])
        self.assertEqual(first[0], second[0])
        self.assertEqual(second[1], ['editor-text'])

    def test_exit_and_invalid_json_fail_closed(self):
        for source in ("raise SystemExit(0)", "print('invalid', flush=True)"):
            with self.subTest(source=source):
                worker = self.worker(source)
                with self.assertRaises((RuntimeError, ValueError, BrokenPipeError)):
                    worker.query([])
                self.assertIsNone(worker.process)

    def test_partial_reply_is_bounded(self):
        worker = self.worker("import sys,time; sys.stdout.write('partial'); sys.stdout.flush(); time.sleep(30)")
        with self.assertRaises(TimeoutError):
            worker.query([], timeout=.1)
        self.assertIsNone(worker.process)

    def test_server_error_is_not_an_empty_success(self):
        worker = self.worker("print('{\"error\":\"incomplete tree\"}', flush=True)")
        with self.assertRaisesRegex(RuntimeError, 'incomplete tree'):
            worker.query([])

    def test_closed_accessibility_bus_retires_worker(self):
        worker = self.worker("import sys,json; sys.stdin.readline(); print(json.dumps({'rows':[{'path':[], 'error':'Connection is closed'}]}), flush=True); sys.stdin.read()")
        with self.assertRaisesRegex(RuntimeError, 'Connection is closed'):
            worker.query([])
        self.assertIsNone(worker.process)

    def test_exited_worker_is_replaced(self):
        worker = self.worker("import sys,json,os; sys.stdin.readline(); print(json.dumps({'rows':[os.getpid()]}), flush=True)")
        first = worker.query([])
        worker.process.wait(timeout=2)
        second = worker.query([])
        self.assertNotEqual(first, second)
