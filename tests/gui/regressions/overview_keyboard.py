"""Regression: arrow keys and Enter choose a Workspace in Overview."""
import time

BACKEND = "system-session"


def test_arrow_and_enter_open_another_workspace(desktop, report):
    desktop.login()
    baseline = desktop.workspace_baseline()
    desktop.overview()
    desktop.new_workspace('Host Access')
    desktop.press('New Workspace', 'Create Workspace')
    policy = desktop.wait(lambda: desktop.running(desktop.state()).get('2'), 'second Workspace created')
    desktop.wait(lambda: not desktop.state()['creation_pending']
                 and not desktop.control('New Workspace', 'Cancel', 'button'), 'creation dialog dismissed')
    desktop.enter_workspace()
    desktop.wait(lambda: 'view=workspace-1' in desktop.state()['metrics'], 'Workspace 1 shown')
    desktop.overview()
    desktop.key('right')
    desktop.key('ret')
    desktop.wait(lambda: 'view=workspace-2' in desktop.state()['metrics'],
                 'Right and Enter opened Workspace 2')
    time.sleep(.7)  # Complete the transition before Overview opens again.
    desktop.capture('workspace-2')
    descendants = desktop.descendants(desktop.state(), policy['supervisor-pid'])
    desktop.close_workspace('2', descendants, baseline)
    desktop.logout()
    report['checks'].append('Overview opened with the keyboard, Right and Enter opened the other Workspace')
