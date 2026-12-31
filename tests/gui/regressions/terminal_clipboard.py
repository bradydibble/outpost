"""Paste across real Wayland clients into Ptyxis with its standard shortcut."""
import re

BACKEND = "system-session"


def test_copy_from_another_application_to_terminal(desktop, report):
    desktop.login()
    directory = desktop.guest('mktemp -d /home/outpost/gui-clipboard.XXXXXX').strip()
    assert re.fullmatch(r'/home/outpost/gui-clipboard[.][A-Za-z0-9]+', directory)
    path = directory + '/pasted.txt'
    text = 'clipboard transfer between separate applications'
    desktop.launch_editor('1')
    desktop.type(text)
    desktop.wait(lambda: text in desktop.editor_text(), 'source text entered')
    desktop.key('ctrl-a')
    desktop.key('ctrl-c')
    desktop.capture('copy-toast')
    # Remove the selection without copying again. The clipboard must retain it.
    desktop.key('backspace')
    desktop.wait(lambda: desktop.editor_text() == [''], 'source text removed')
    desktop.click(74, 766)
    desktop.keyboard_focus('Outpost Shell Workspace 1', 'Terminal')
    desktop.key('ret')
    desktop.wait(lambda: any('ptyxis' in line.lower() and '\tfocused\t' in line
                            for line in desktop.state()['windows'].get(
                                'outpost-windows-v2-1', '').splitlines()), 'Terminal focused')
    # The receiver reads actual terminal input without executing clipboard text.
    # Wait for it to be ready, then for asynchronous paste delivery, not a sleep
    # followed by Return that could overtake the clipboard transfer.
    desktop.type('python3 /home/outpost/src/tests/fixtures/clipboard/receive.py '
                 + path + ' ' + str(len(text)))
    desktop.key('ret')
    ready = directory + '/pasted.ready'
    desktop.wait(lambda: desktop.guest('test -f ' + ready + ' && echo ready || true').strip(),
                 'Terminal receiver ready')
    desktop.key('ctrl-shift-v')
    desktop.wait(lambda: desktop.guest('cat ' + path + ' 2>/dev/null || true')
                 == text, 'exact cross-application clipboard contents')
    desktop.capture('terminal-pasted')
    desktop.logout()
    report['checks'].append('Ctrl+Shift+V transfers exact text from a separate client into Ptyxis')
