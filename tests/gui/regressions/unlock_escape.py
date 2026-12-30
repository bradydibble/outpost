"""Regression: Escape on the unlock form must keep the user name, which cannot be typed there."""
BACKEND = "system-session"


def test_password_unlocks_after_escape(desktop, report):
    desktop.login()
    record = desktop.session_record()
    desktop.key('meta_l-l')
    desktop.wait(lambda: desktop.control('Outpost Login', 'Session locked', 'label'), 'lock screen')
    desktop.password('half')
    desktop.key('esc')
    desktop.capture('escape')
    # The right password is refused when the user name is gone.
    desktop.password('outpost')
    desktop.key('ret')
    desktop.wait(lambda: not desktop.control('Outpost Login', 'Session locked', 'label'),
                 'unlocked after Escape', timeout=30)
    assert desktop.session_record() == record, 'Unlock replaced the session'
    desktop.logout()
    report['checks'].append('Escape on the unlock form kept the user name and the right password unlocked')
