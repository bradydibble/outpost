"""Real OLM login, desktop use and logout. Requires an owned Rocky QEMU VM."""


def test_login_desktop_logout(desktop, report):
    desktop.login()
    report['checks'].append('GUI rejected wrong password and accepted valid login')
    desktop.editor()
    report['checks'].append('Editor launched and closed through GUI input')
    desktop.logout()
    report['checks'].append('GUI logout returned to greeter and cleaned session descendants')
