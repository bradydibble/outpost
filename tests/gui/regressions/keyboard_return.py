"""Regression: a window gets the keyboard back when a panel of the bar or the window in front closes."""
import time

BACKEND = "system-session"
FRAME = 'Outpost Shell Workspace 1'


def terminals(desktop):
    lines = desktop.state()['windows'].get('outpost-windows-v2-1', '').lower().splitlines()
    return sum('ptyxis' in line for line in lines)


def open_terminal(desktop):
    before = terminals(desktop)
    desktop.click(74, 766)
    desktop.keyboard_focus(FRAME, 'Terminal')
    desktop.key('ret')
    desktop.wait(lambda: terminals(desktop) == before + 1, 'Terminal window')
    time.sleep(1)


def keys_arrive(desktop, name):
    desktop.type('touch /tmp/' + name)
    desktop.key('ret')
    desktop.wait(lambda: desktop.guest('ls /tmp/' + name + ' 2>/dev/null || true').strip(),
                 'command typed for ' + name)


def test_window_gets_the_keys_after_a_panel_closed(desktop, report):
    desktop.login()
    desktop.launch_editor('1')
    open_terminal(desktop)
    desktop.click(74, 766)
    desktop.keyboard_focus(FRAME, 'Terminal')
    desktop.key('esc')
    time.sleep(.7)  # Let the panel close.
    keys_arrive(desktop, 'outpost-keys-after-panel')
    desktop.logout()
    report['checks'].append('the window got the keys after Escape closed Applications')


def test_window_gets_the_keys_after_another_window_closed(desktop, report):
    desktop.login()
    desktop.launch_editor('1')
    open_terminal(desktop)
    open_terminal(desktop)
    desktop.type('exit')
    desktop.key('ret')
    desktop.wait(lambda: terminals(desktop) == 1, 'one Terminal window left')
    time.sleep(.7)
    keys_arrive(desktop, 'outpost-keys-after-window')
    desktop.logout()
    report['checks'].append('the window behind got the keys after the window in front closed')
