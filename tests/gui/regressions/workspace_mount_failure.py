"""Namespace mount setup fails cleanly and can be corrected in the same dialog."""
BACKEND = 'qemu-session'


def test_mount_setup_failure_and_retry(desktop, report):
    desktop.login()
    desktop.mount_failure_journey(report)
    desktop.logout()
