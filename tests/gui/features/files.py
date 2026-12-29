"""Files navigates to a real directory; Workspace search filters its results."""
BACKEND = "system-session"


def test_files_navigation_and_workspace_search(desktop, report):
    desktop.login()
    desktop.files_and_search()
    desktop.logout()
    report['checks'].append('Files listed the fixture directory and Workspace search filtered application results')
