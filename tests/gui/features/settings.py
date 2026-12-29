"""User appearance survives a complete OLM logout/login cycle."""
BACKEND = "system-session"


def test_appearance_persists_across_sessions(desktop, report):
    desktop.login()
    desktop.appearance('Light')
    desktop.logout()
    desktop.login()
    desktop.expect_appearance('Light')
    desktop.appearance('Dark')
    desktop.logout()
    report['checks'].append('Workspace appearance saved through GUI and remained selected after a new session')
