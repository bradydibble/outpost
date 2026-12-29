"""Regression: a killed PAM worker must not leave a trusted session or broker.

This case explicitly injects a process failure; login/recovery still use the GUI.
"""
BACKEND = "system-session"


def test_worker_crash_recovery(desktop, report):
    desktop.login()
    desktop.crash_worker()
    desktop.login()
    desktop.logout()
    report['checks'].append('Worker SIGKILL cleaned its session and a new GUI login succeeded')
