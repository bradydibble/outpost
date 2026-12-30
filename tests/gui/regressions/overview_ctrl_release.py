"""Regression: after Ctrl and a number in Overview the window gets plain keys, not Ctrl with each key."""
import time

BACKEND = "system-session"
FRAME = 'Outpost Shell Workspace 1'


def test_window_gets_plain_keys_after_the_shortcut(desktop, report):
    desktop.login()
    desktop.launch_editor('1')
    desktop.click(74, 766)
    desktop.keyboard_focus(FRAME, 'Terminal')
    desktop.key('ret')
    desktop.wait(lambda: 'ptyxis' in desktop.state()['windows'].get('outpost-windows-v2-1', '').lower(),
                 'Terminal window')
    time.sleep(1)
    desktop.overview()
    desktop.key('ctrl-1')
    desktop.wait(lambda: 'view=workspace-1' in desktop.state()['metrics'], 'Workspace 1 shown')
    time.sleep(.7)  # Complete the production Workspace transition.
    desktop.type('touch /tmp/outpost-plain-keys')
    desktop.key('ret')
    desktop.wait(lambda: desktop.guest('ls /tmp/outpost-plain-keys 2>/dev/null || true').strip(),
                 'command typed after the shortcut')
    desktop.logout()
    report['checks'].append('the window got plain keys after Ctrl and a number in Overview')
