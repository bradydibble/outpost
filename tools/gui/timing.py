"""Inclusive operation timings; never record arguments or credentials."""
from functools import wraps
import time


def measure(function, totals, clock=time.monotonic):
    name = function.__name__

    @wraps(function)
    def measured(*args, **kwargs):
        started = clock()
        try:
            return function(*args, **kwargs)
        finally:
            entry = totals.setdefault(name, {'calls': 0, 'seconds': 0.0})
            entry['calls'] += 1
            entry['seconds'] += clock() - started
    return measured
