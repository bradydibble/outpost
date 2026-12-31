"""Paste clipboard and primary selections across real Wayland clients into Ptyxis."""
import re

BACKEND = "system-session"


def test_copy_from_another_application_to_terminal(desktop, report):
    transfer_to_terminal(desktop, report, primary=False)


def test_highlighted_text_middle_click_to_terminal(desktop, report):
    # Reproduce distributions where selection paste is disabled by default.
    # Outpost must publish its own behavior when the real session starts.
    # Reuse the user's real bus when present. A second dconf writer on a
    # separate bus can leave the existing service's settings cache stale.
    runtime = f'/run/user/{desktop.user_uid}'
    setting = 'gsettings set org.gnome.desktop.interface gtk-enable-primary-paste false'
    desktop.guest(f'if [ -S {runtime}/bus ]; then '
                  f'XDG_RUNTIME_DIR={runtime} DBUS_SESSION_BUS_ADDRESS=unix:path={runtime}/bus '
                  + setting + '; else dbus-run-session -- ' + setting + '; fi')
    transfer_to_terminal(desktop, report, primary=True)


def transfer_to_terminal(desktop, report, primary):
    desktop.login()
    directory = desktop.guest('mktemp -d /home/outpost/gui-clipboard.XXXXXX').strip()
    assert re.fullmatch(r'/home/outpost/gui-clipboard[.][A-Za-z0-9]+', directory)
    path = directory + '/pasted.txt'
    text = 'clipboard transfer between separate applications'
    desktop.launch_editor('1')
    if primary:
        desktop.type('explicit clipboard is different from highlighted text')
        desktop.key('ctrl-a')
        desktop.key('ctrl-c')
    desktop.type(text)
    desktop.wait(lambda: text in desktop.editor_text(), 'source text entered')
    desktop.key('ctrl-a')
    # Input acknowledgement is not a GTK completion barrier. Keep Editor
    # focused until it has processed Select All before opening Applications.
    desktop.wait(lambda: any(text in row.get('selection', [])
                            for row in desktop.observe(desktop.user_uid, ['editor-text'])),
                 'source text visibly selected before focus changes')
    if not primary:
        desktop.key('ctrl-c')
        desktop.capture('copy-toast')
        # Explicit copies survive removal of the source selection.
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
    if primary:
        # Locate the focused Terminal from observed geometry, including floating layouts.
        windows = desktop.state()['windows']['outpost-windows-v2-1'].splitlines()[1:]
        focused = [line.split('\t', 3) for line in windows
                   if 'ptyxis' in line.lower() and '\tfocused\t' in line]
        assert len(focused) == 1, 'Terminal must remain focused before paste'
        snapshot = desktop.backend().command('snapshot').splitlines()
        scale = float(snapshot[0].split('\t')[3])
        matches = [line.split('\t') for line in snapshot[1:]
                   if bytes.fromhex(line.split('\t')[2]).decode() == focused[0][3]]
        assert len(matches) == 1, 'Expected one visible Terminal window'
        _, _, _, _, _, x, y, width, height = matches[0]
        desktop.click((float(x) + float(width) / 2) * scale,
                      (float(y) + float(height) / 2) * scale, button='middle')
    else:
        desktop.key('ctrl-shift-v')
    desktop.wait(lambda: desktop.guest('cat ' + path + ' 2>/dev/null || true')
                 == text, 'exact cross-application clipboard contents')
    desktop.capture('terminal-pasted')
    desktop.logout()
    report['checks'].append(
        'Middle-click pastes highlighted text independently of explicit Copy' if primary else
        'Ctrl+Shift+V transfers exact text from a separate client into Ptyxis')
