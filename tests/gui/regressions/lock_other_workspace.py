"""Regression: the unlock form is drawn when the screen locks from another Workspace."""
import time

BACKEND = "system-session"


def workspace_1_frames(desktop):
    values = dict(line.split('=', 1) for line in desktop.state()['metrics'].splitlines() if '=' in line)
    return int(values.get('workspace_1_frames', 0))


def test_lock_from_another_workspace_draws_the_unlock_form(desktop, report):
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
    desktop.wait(lambda: 'view=workspace-2' in desktop.state()['metrics'], 'Workspace 2 shown')
    time.sleep(2)  # Complete the transition and let the metrics, written once a second, catch up.
    before = workspace_1_frames(desktop)
    desktop.key('meta_l-l')
    desktop.wait(lambda: desktop.control('Outpost Login', 'Session locked', 'label'), 'lock screen')
    # The form belongs to the first Workspace, so drawing it counts there.
    desktop.wait(lambda: workspace_1_frames(desktop) > before, 'unlock form drawn')
    desktop.capture('locked-from-workspace-2')
    desktop.password('outpost')
    desktop.key('ret')
    desktop.wait(lambda: not desktop.control('Outpost Login', 'Session locked', 'label'),
                 'lock screen dismissed', timeout=30)
    desktop.wait(lambda: 'view=workspace-2' in desktop.state()['metrics'], 'Workspace 2 shown again')
    descendants = desktop.descendants(desktop.state(), policy['supervisor-pid'])
    desktop.close_workspace('2', descendants, baseline)
    desktop.logout()
    report['checks'].append('Lock from Workspace 2 drew the unlock form and returned to Workspace 2')
