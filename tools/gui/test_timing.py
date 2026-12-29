import unittest
from timing import measure


class TimingTests(unittest.TestCase):
    def test_timings_count_success_and_failure_without_arguments(self):
        totals = {}
        ticks = iter([0, 2, 3, 7])
        def operation(secret, fail=False):
            if fail:
                raise ValueError('failed')
            return 42
        wrapped = measure(operation, totals, lambda: next(ticks))
        self.assertEqual(wrapped('credential'), 42)
        with self.assertRaises(ValueError):
            wrapped('credential', fail=True)
        self.assertEqual(totals, {'operation': {'calls': 2, 'seconds': 6.0}})
