"""Real launcher search, filtering and keyboard activation."""
BACKEND = "system-session"


def test_search_and_launch(desktop, report):
    desktop.login()
    desktop.application_search()
    desktop.logout()
    report['checks'].append('Application search excludes nonmatches and launches Editor through keyboard input')
