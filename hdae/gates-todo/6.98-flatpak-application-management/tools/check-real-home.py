#!/usr/bin/env python3
"""Disposable Workspace only. 41=no portals, 42=chooser only, 43=Firefox, 44=trusted Documents, 45=production services."""
import os
from pathlib import Path
import subprocess as sp
import sys
import time

home = Path('/home/outpost')
mode = int(sys.argv[1])
assert mode in (41, 42, 43, 44, 45)
assert os.getuid() == os.geteuid() == 1000
status = Path('/proc/self/status').read_text()
assert 'NoNewPrivs:\t1' in status and 'CapEff:\t0000000000000000' in status
assert not Path('/dev/fuse').exists()
children = []
logs = []

def start(args, name):
    handle = (home/name).open('w')
    logs.append(handle)
    process = sp.Popen(args, stdout=handle, stderr=sp.STDOUT)
    children.append(process)
    return process

def check_document_state():
    assert not Path('/dev/fuse').exists()
    if mode in (44, 45):
        assert Path('/run/user/1000/doc').is_dir()
        return
    assert not Path('/run/user/1000/doc').exists()
    for proc in Path('/proc').glob('[0-9]*'):
        try:
            assert not (proc/'comm').read_text().startswith('xdg-document')
        except (FileNotFoundError, ProcessLookupError):
            pass

try:
    if mode == 43:
        (home/'page.html').write_text('<!doctype html><title>Outpost file test</title>'
            '<body style="background:#123456;color:white"><h1>Workspace file opened</h1></body>')
        result = sp.run(['flatpak', 'run', '--user', '--filesystem=home',
            'org.mozilla.firefox', '--headless', '--no-remote', '--screenshot',
            str(home/'page.png'), 'file:///home/outpost/page.html'],
            capture_output=True, text=True, timeout=30)
        print('Firefox diagnostics:', result.stderr, flush=True)
        assert result.returncode == 0, result.stdout
        import gi
        gi.require_version('GdkPixbuf', '2.0')
        from gi.repository import GdkPixbuf
        image = GdkPixbuf.Pixbuf.new_from_file(str(home/'page.png'))
        assert image.get_pixels()[:3] == bytes([0x12, 0x34, 0x56])
        check_document_state()
        print('PASS Firefox: local HTML rendered expected background; PNG saved; no portal/FUSE', flush=True)
        sys.exit(0)

    (home/'sample.txt').write_text('Outpost real app input\n')
    (home/'choose.txt').write_text('Chosen through GUI\n')
    os.environ.update(WAYLAND_DISPLAY=os.environ.get('OUTPOST_WAYLAND_DISPLAY', 'proof'), GDK_BACKEND='wayland',
                      GSK_RENDERER='cairo', XDG_CURRENT_DESKTOP='GNOME')
    config = home/'bus.conf'
    # No service directories: Documents cannot be implicitly activated.
    config.write_text('<busconfig><type>session</type>'
        '<listen>unix:path=/run/user/1000/bus</listen><auth>EXTERNAL</auth>'
        '<policy context="default"><allow send_destination="*" eavesdrop="true"/>'
        '<allow eavesdrop="true"/><allow own="*"/></policy></busconfig>')
    os.environ['DBUS_SESSION_BUS_ADDRESS'] = 'unix:path=/run/user/1000/bus'
    if mode not in (44, 45):
        start(['dbus-daemon', '--nofork', '--config-file='+str(config)], 'bus.log')
    if mode != 45:
        start(['weston', '--backend=headless', '--renderer=pixman', '--socket=proof',
               '--idle-time=0', '--width=1280', '--height=900'], 'weston.log')
    time.sleep(2)
    if mode != 45:
        start(['/usr/libexec/at-spi-bus-launcher', '--launch-immediately'], 'a11y.log')
    if mode not in (44, 45):
        start(['dbus-monitor', '--session'], 'monitor.log')
    if mode in (42, 44):
        start(['/usr/libexec/xdg-desktop-portal-gtk'], 'gtk-portal.log')
        start(['/usr/libexec/xdg-desktop-portal', '--verbose'], 'desktop-portal.log')
    time.sleep(3)
    app = start(['flatpak', 'run', '--user', '--filesystem=home', '--socket=wayland',
                 'org.gnome.TextEditor', str(home/'sample.txt')], 'editor.log')
    time.sleep(3)
    assert app.poll() is None, (home/'editor.log').read_text()
    import pyatspi
    desktop = pyatspi.Registry.getDesktop(0)

    def nodes(node, depth=0):
        if depth > 45:
            return
        yield node
        for child in node:
            yield from nodes(child, depth+1)

    def find(name, role, root=None):
        return next(n for n in nodes(root or desktop)
                    if n.name == name and n.getRoleName() == role)

    def click(name, role='button', root=None):
        assert find(name, role, root).queryAction().doAction(0)
        time.sleep(1)

    def contents():
        return [n.queryText().getText(0, -1) for n in nodes(desktop)
                if n.getRoleName() == 'text']

    assert 'Outpost real app input' in contents()
    clients=[]
    for proc in Path('/proc').glob('[0-9]*'):
        try:
            if (proc/'comm').read_text().startswith('gnome-text-edit'):
                app_status=(proc/'status').read_text()
                assert 'NoNewPrivs:\t1' in app_status
                assert 'CapEff:\t0000000000000000' in app_status
                assert 'Uid:\t1000\t1000\t1000\t1000' in app_status
                clients.append(proc.name)
        except (FileNotFoundError, ProcessLookupError):
            pass
    assert clients, 'editor process not identified'
    print('PASS editor: supplied filename opened; app UID1000, NNP1, CapEff0 verified', flush=True)
    click('Open', 'toggle button')
    click('Open New Document')
    time.sleep(2)
    if mode == 41:
        assert not any(n.getRoleName() == 'file chooser' for n in nodes(desktop))
        monitor = (home/'monitor.log').read_text()
        assert 'interface=org.freedesktop.portal.FileChooser; member=OpenFile' in monitor
        assert 'error_name=org.freedesktop.DBus.Error.ServiceUnknown' in monitor
        print('CONFIRMED LIMITATION: no portals -> OpenFile request, ServiceUnknown, no chooser', flush=True)
    else:
        chooser = find('Pick Files', 'file chooser')
        widget = find('Files', 'table', chooser)
        widget.querySelection().clearSelection()
        table = widget.queryTable()
        for row in range(table.nRows):
            if any(n.name == 'choose.txt' for n in nodes(table.getAccessibleAt(row, 0))):
                assert table.addRowSelection(row)
                break
        else:
            raise AssertionError('test file absent from chooser')
        click('Open', root=chooser)
        time.sleep(2)
        log = (home/'desktop-portal.log').read_text() if mode != 45 else ''
        if mode in (44, 45):
            assert 'Chosen through GUI' in contents(), contents()
            print('PASS real editor Open: selected file delivered, document contents verified', flush=True)
        else:
            assert 'Chosen through GUI' not in contents()
            assert 'Failed to register file:///home/outpost/choose.txt' in log
            assert 'org.freedesktop.portal.Documents was not provided' in log
            print('CONFIRMED LIMITATION: chooser opens, selected file not delivered; Documents registration fails', flush=True)
        click('Main Menu', 'toggle button')
        click('Save As…', 'menu item')
        time.sleep(2)
        chooser = find('Save a File', 'file chooser')
        entry = next(n for n in nodes(chooser) if n.getRoleName() == 'text')
        assert entry.queryEditableText().setTextContents('saved.txt')
        click('Save', root=chooser)
        time.sleep(2)
        log = (home/'desktop-portal.log').read_text() if mode != 45 else ''
        if mode in (44, 45):
            assert (home/'saved.txt').read_text() == 'Chosen through GUI\n'
            assert 'Failed to register file:' not in log
            print('PASS real editor Save As: destination created with exact expected content', flush=True)
        else:
            assert 'Failed to register file:///home/outpost/saved.txt' in log
            assert not (home/'saved.txt').exists()
            print('CONFIRMED LIMITATION: Save As selection fails Documents registration; output absent', flush=True)
        for line in log.splitlines():
            if 'Failed to register file:' in line:
                print(line, flush=True)
    if mode == 45:
        store = Path(os.environ['FLATPAK_USER_DIR'])
        assert str(store) == '/run/outpost/flatpak'
        try:
            (store/'unexpected-write').write_text('forbidden')
        except OSError as error:
            import errno
            assert error.errno == errno.EROFS, error
        else:
            raise AssertionError('host Flatpak installation is writable')
        assert (store/'.outpost-host-store-marker').read_text() == 'host installation only'
        assert not (home/'.local/share/flatpak/.outpost-host-store-marker').exists()
        print('PASS account installation staged read-only; application home stays private', flush=True)
    check_document_state()
    print('PASS constraints: root blocked, no FUSE device; document service ' + ('prepared by trusted startup' if mode in (44, 45) else 'absent'), flush=True)
finally:
    for process in reversed(children):
        process.terminate()
        try:
            process.wait(timeout=3)
        except sp.TimeoutExpired:
            process.kill()
            process.wait()
    for handle in logs:
        handle.close()
