"""Regression: logind's lock request locks the session, its unlock request never opens it."""
import time

BACKEND = 'system-session'


def test_logind_lock_request(desktop, report):
    desktop.login()
    session = desktop.guest(f'loginctl show-user {desktop.user_uid} -p Display --value').strip()
    hint = lambda: desktop.guest(f'loginctl show-session {session} -p LockedHint --value').strip()
    locked = lambda: desktop.control('Outpost Login', 'Session locked', 'label')
    assert hint() == 'no'
    desktop.guest(f'sudo loginctl lock-session {session}')
    desktop.wait(locked, 'lock screen')
    desktop.wait(lambda: hint() == 'yes', 'logind knows the lock')
    desktop.guest(f'sudo loginctl unlock-session {session}')
    time.sleep(2)
    assert locked(), 'unlock request opened the session without a password'
    desktop.password('outpost')
    desktop.key('ret')
    desktop.wait(lambda: not locked(), 'lock screen dismissed', timeout=30)
    desktop.wait(lambda: hint() == 'no', 'logind knows the unlock')
    desktop.logout()
    report['checks'].append('logind locked the session, did not open it, and knew both states')
