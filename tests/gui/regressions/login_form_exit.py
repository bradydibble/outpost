"""Regression: a login form that ends must come back on its own."""
BACKEND = "system-session"


def test_login_form_comes_back(desktop, report):
    desktop.wait(lambda: desktop.greeter_label('Sign In'), 'greeter ready', timeout=60)
    first = desktop.guest('pgrep -x outpost-greeter').split()
    desktop.guest('sudo kill -KILL ' + first[0])

    def restarted():
        forms = desktop.guest('pgrep -x outpost-greeter || true').split()
        return len(forms) == 1 and forms != first

    desktop.wait(restarted, 'login form started again', timeout=30)
    desktop.login()
    desktop.logout()
    report['checks'].append('A killed login form came back and a GUI login succeeded')
