"""Regression: Restart on the login screen asks before it acts."""
BACKEND = "system-session"
ACTIONS = 'reboot.target poweroff.target'


def test_restart_asks_and_cancel_returns(desktop, report):
    def button(name):
        rows = [row for row in desktop.greeter_controls() if row.get('role') == 'button'
                and row.get('name') == name and row.get('showing') and row.get('enabled')]
        return rows[0] if len(rows) == 1 else {}

    def form_ready():
        return any(row.get('role') == 'text' and row.get('focused') for row in desktop.greeter_controls())

    def asks():
        return desktop.greeter_label('Restart this computer?')

    def requests():
        return desktop.guest('sudo journalctl -b -u outpost-login-manager --no-pager').count('system-action-requested')

    # The form takes the keyboard when the startup animation ends. Clicks before that are lost.
    desktop.wait(form_ready, 'login form ready', timeout=60)
    before = requests()
    try:
        # Safety: a build that does not ask must not restart the test machine.
        desktop.guest('sudo systemctl mask --runtime ' + ACTIONS)
        x, y, width, height = desktop.wait(lambda: button('Restart'), 'Restart button')['bounds']
        desktop.click(x + width / 2, y + height / 2)
        desktop.wait(lambda: asks() or requests() > before, 'reaction to Restart')
        assert requests() == before, 'Restart acted without a question'
        desktop.capture('question')
        desktop.wait(lambda: button('Cancel').get('focused'), 'Cancel has the focus')
        desktop.key('ret')
        desktop.wait(form_ready, 'login form ready after Cancel')
        assert not asks(), 'Cancel left the question open'
        assert requests() == before, 'Cancel restarted the computer'
    finally:
        desktop.guest('sudo systemctl unmask --runtime ' + ACTIONS)
    desktop.login()
    desktop.logout()
    report['checks'].append('Restart asked first, Cancel requested nothing and the login form still worked')
