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
    # Remove the selection without copying again. The clipboard must retain it.
    desktop.key('backspace')
    desktop.wait(lambda: desktop.editor_text() == [''], 'source text removed')
    desktop.click(74, 766)
    desktop.keyboard_focus('Outpost Shell Workspace 1', 'Terminal')
    desktop.key('ret')
    desktop.wait(lambda: any('ptyxis' in line.lower() and '\tfocused\t' in line
                            for line in desktop.state()['windows'].get(
                                'outpost-windows-v2-1', '').splitlines()), 'Terminal focused')
    # cat treats the pasted bytes as data, never as a shell command. The unique
    # output path prevents a stale file from turning a failed paste into a pass.
    desktop.type('cat > ' + path)
    desktop.key('ret')
    desktop.wait(lambda: desktop.guest('test -f ' + path + ' && echo ready || true').strip(),
                 'Terminal is reading paste as data')
    desktop.key('ctrl-shift-v')
    desktop.key('ret')
    desktop.key('ctrl-d')
    desktop.wait(lambda: desktop.guest('cat ' + path + ' 2>/dev/null || true')
                 == text + '\n', 'exact cross-application clipboard contents')
    desktop.capture('terminal-pasted')
    desktop.logout()
    report['checks'].append('Ctrl+Shift+V transfers exact text from a separate client into Ptyxis')
