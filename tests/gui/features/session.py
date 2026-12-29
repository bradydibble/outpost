"""Real OLM login, desktop use and logout. Requires an owned disposable Linux system."""


BACKEND = "system-session"

def test_login_desktop_logout(desktop, report):
    desktop.login(reject_invalid=True)
    report['checks'].append('GUI rejected wrong password and accepted valid login')
    desktop.editor()
    report['checks'].append('Editor launched and closed through GUI input')
    desktop.logout()
    report['checks'].append('GUI logout returned to greeter and cleaned session descendants')


def test_second_login_logout(desktop, report):
    """The returned greeter must support another real session without restarting OLM."""
    desktop.login()
    desktop.logout()
    report['checks'].append('Second consecutive GUI login/logout passed')


def test_lock_rejects_wrong_password_and_restores_session(desktop, report):
    desktop.login()
    desktop.lock_unlock()
    desktop.editor()
    desktop.logout()
    report['checks'].append('Lock rejects wrong password and unlock restores the same usable session')
