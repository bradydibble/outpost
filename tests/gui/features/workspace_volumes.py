"""Real mounted folders, app reads/writes and denied writes in both private profiles."""
BACKEND = 'system-session'


def test_ephemeral_read_only_and_read_write(desktop, report):
    desktop.login()
    desktop.volume_journey('Ephemeral', False, report)
    desktop.volume_journey('Ephemeral', True, report)
    desktop.logout()


def test_sandboxed_read_only_and_read_write(desktop, report):
    desktop.login()
    desktop.volume_journey('Sandboxed', False, report)
    desktop.volume_journey('Sandboxed', True, report)
    desktop.logout()
